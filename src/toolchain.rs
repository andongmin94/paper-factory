//! An app-owned Python environment with Think Tank's requirements, including
//! the Pandoc binary that `pypandoc_binary` ships. The user's own Python,
//! packages and `PATH` are left untouched.

pub(crate) mod cli;
mod download;
pub(crate) mod git;
mod python;
pub(crate) mod uv;

pub(crate) use python::{from_path, research_python};

use std::{
    env,
    ffi::{OsStr, OsString},
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context as _, Result, bail, ensure};

use crate::thinktank::{self, Skill};

/// Everything a Think Tank run needs.
#[derive(Clone, Debug)]
pub struct Toolchain {
    pub skill: Skill,
    /// The environment's Python interpreter.
    pub python: PathBuf,
    pub version: String,
    /// The Pandoc executable bundled with the environment.
    pub pandoc: PathBuf,
}

impl Toolchain {
    /// The Python, Pandoc and Git environment for manuscript subprocesses.
    pub fn environment(&self) -> Vec<(&'static str, OsString)> {
        let mut dirs: Vec<PathBuf> = [self.python.parent(), self.pandoc.parent()]
            .into_iter()
            .flatten()
            .map(Path::to_path_buf)
            .collect();
        if let Some(tectonic) = crate::compile::find_engine()
            && let Some(dir) = tectonic.parent()
        {
            dirs.push(dir.to_path_buf());
        }
        self.skill.git.environment(dirs)
    }

    /// A command for one of Think Tank's scripts, run with the environment.
    pub fn script(&self, name: &str) -> Command {
        let mut command = no_window(Command::new(&self.python));
        command
            .args(["-E", "-s", "-B", "-X", "utf8"])
            .arg(self.skill.dir.join("scripts").join(name))
            .envs(self.environment())
            .env("PYPANDOC_PANDOC", &self.pandoc);
        command
    }
}

const STAMP: &str = "think-tank-requirements.txt";

struct Environment {
    dir: PathBuf,
    source: python::Python,
    managed: Option<PathBuf>,
}

impl Environment {
    fn choose(data: &Path, path: &OsStr, skip_315: bool) -> Result<Self> {
        let legacy = data.join("python");
        let series = data.join("python-3.15");
        let exact = data.join("python-3.15.3");
        let tools = data.join("tools");
        uv::check_path(&tools)?;
        uv::check_dirs(&tools)?;
        let mut dirs = python::ENVIRONMENTS.map(|name| tools.join(name)).to_vec();
        dirs.extend([exact.clone(), series.clone(), legacy.clone()]);
        let cached = dirs.iter().filter_map(|dir| python::environment(dir, None));
        let selected = python::select(cached.chain(python::system(path, None, true)), skip_315);
        let source = if !skip_315 && python::needs_install(selected.as_ref()) {
            uv::Uv::ensure(&tools, path, None)?.create(None)?
        } else {
            selected.context("호환되는 Python 3.11 이상을 찾지 못했습니다.")?
        };
        let dir = if let Some(dir) = dirs
            .into_iter()
            .find(|dir| source.executable == python::env_python(dir))
        {
            dir
        } else if source.is_preferred() && series.try_exists()? {
            exact
        } else if source.minor == python::SERIES {
            series
        } else if !legacy.try_exists()? {
            legacy
        } else {
            data.join(format!("python-3.{}", source.minor))
        };
        if dir.starts_with(&tools) {
            ensure!(
                source
                    .base
                    .canonicalize()?
                    .starts_with(tools.canonicalize()?.join(".uv-python")),
                "앱 전용 가상환경이 외부 Python을 가리킵니다. tools 폴더를 확인하세요."
            );
        }
        let managed = dir.starts_with(&tools).then_some(tools);
        Ok(Self {
            dir,
            source,
            managed,
        })
    }

    fn interpreter(&self) -> Result<PathBuf> {
        let exe = python::env_python(&self.dir);
        if exe == self.source.executable {
            return Ok(exe);
        }
        if !self.dir.try_exists()? {
            run(no_window(Command::new(&self.source.executable))
                .args(["-I", "-B", "-X", "utf8", "-m", "venv"])
                .arg(&self.dir))
            .context("앱 전용 Python 환경을 만들지 못했습니다")?;
        }
        let existing = python::environment(&self.dir, None);
        ensure!(
            existing.is_some_and(|p| p.minor == self.source.minor && p.patch == self.source.patch),
            "기존 폴더를 덮어쓰지 않습니다. 앱의 Python {} 환경을 확인하세요. {}",
            self.source.version(),
            self.dir.display()
        );
        Ok(exe)
    }

    fn install(
        &self,
        python: &Path,
        requirements: &Path,
        wanted: &str,
        path: &OsStr,
    ) -> Result<()> {
        let stamp = self.dir.join(STAMP);
        if fs::read_to_string(&stamp).ok().as_deref() == Some(wanted) {
            return Ok(());
        }
        ensure!(
            !uv::offline(),
            "UV_OFFLINE이 설정되어 원고 도구 패키지를 받을 수 없습니다. 온라인에서 먼저 준비하세요."
        );
        if let Some(tools) = &self.managed {
            uv::check_path(&stamp)?;
            uv::Uv::ensure(tools, path, None)?.install(python, requirements)?;
        } else {
            run(no_window(Command::new(python))
                .args([
                    "-I",
                    "-B",
                    "-X",
                    "utf8",
                    "-m",
                    "pip",
                    "--isolated",
                    "--require-virtualenv",
                    "install",
                    "--disable-pip-version-check",
                    "-q",
                    "-r",
                ])
                .arg(requirements))?;
        }
        fs::write(stamp, wanted)?;
        Ok(())
    }
}

// A missing distribution alone can mean a network or index error. Only an
// explicit Python-version rejection from pip permits a second environment.
fn incompatible(stderr: &str) -> bool {
    stderr.to_ascii_lowercase().lines().any(|line| {
        line.contains("requires a different python: 3.15.")
            || line.contains("python 3.15 is not supported")
            || line.contains("does not support python 3.15")
            || line.contains("not supported on python 3.15")
            || (line.starts_with("error: cannot install ")
                && line.contains("require a different python version"))
    })
}

/// Fetch the skill and prepare its private interpreter before any draft or checks.
pub fn prepare() -> Result<Toolchain> {
    let data = thinktank::data_dir().context("앱 데이터 폴더를 찾지 못했습니다")?;
    let path = env::var_os("PATH").unwrap_or_default();
    prepare_in(thinktank::latest()?, &data, &path)
}

fn prepare_in(skill: Skill, data: &Path, path: &OsStr) -> Result<Toolchain> {
    let requirements = skill.dir.join("requirements.txt");
    let wanted = fs::read_to_string(&requirements).context("requirements.txt를 읽지 못했습니다")?;
    let mut selected = Environment::choose(data, path, false)?;
    let mut python = selected.interpreter()?;
    let mut reason = if selected.source.is_preferred() {
        ""
    } else if selected.source.minor == python::SERIES {
        " (3.15.3 환경 없음)"
    } else {
        " (3.15 환경 없음)"
    };
    if let Err(error) = selected.install(&python, &requirements, &wanted, path) {
        if selected.managed.is_some()
            || selected.source.minor != python::SERIES
            || !incompatible(&error.to_string())
        {
            return Err(error.context("Think Tank 패키지를 설치하지 못했습니다"));
        }
        selected = Environment::choose(data, path, true).with_context(|| {
            format!("Python 3.15를 지원하지 않는 패키지가 있고 호환 환경이 없습니다. {error}")
        })?;
        python = selected.interpreter()?;
        selected
            .install(&python, &requirements, &wanted, path)
            .context("호환 환경에 Think Tank 패키지를 설치하지 못했습니다")?;
        reason = " (패키지의 3.15 미지원)";
    }
    Ok(Toolchain {
        skill,
        pandoc: bundled_pandoc(&python)?,
        python,
        version: format!("Python {}{reason}", selected.source.version()),
    })
}

pub(crate) fn bundled_pandoc(python: &Path) -> Result<PathBuf> {
    let path = run(no_window(Command::new(python)).args([
        "-I",
        "-B",
        "-X",
        "utf8",
        "-c",
        // Pin the bundled executable before pypandoc probes PATH or a user override.
        "from pathlib import Path; import os, pypandoc; \
         exe = 'pandoc.exe' if os.name == 'nt' else 'pandoc'; \
         os.environ['PYPANDOC_PANDOC'] = str(Path(pypandoc.__file__).with_name('files') / exe); \
         print(pypandoc.get_pandoc_path())",
    ]))
    .context("Pandoc 위치를 찾지 못했습니다")?;
    let pandoc = PathBuf::from(path.trim());
    let venv = python
        .parent()
        .and_then(Path::parent)
        .context("앱 가상환경의 Python 경로를 확인하세요.")?;
    ensure!(
        pandoc.is_absolute()
            && pandoc.is_file()
            && pandoc.canonicalize()?.starts_with(venv.canonicalize()?),
        "앱 가상환경에 포함된 Pandoc 실행 파일을 확인하세요. {}",
        pandoc.display()
    );
    Ok(pandoc)
}

/// Cached conversions use the same interpreter preference as a new draft.
pub fn pandoc() -> Result<PathBuf> {
    let data = thinktank::data_dir().context("앱 데이터 폴더를 찾지 못했습니다")?;
    let path = env::var_os("PATH").unwrap_or_default();
    let selected = Environment::choose(&data, &path, false)?;
    if selected.dir.join(STAMP).is_file() {
        return bundled_pandoc(&selected.interpreter()?);
    }
    Ok(prepare_in(thinktank::latest()?, &data, &path)?.pandoc)
}

#[cfg_attr(not(windows), allow(unused_mut))]
pub(crate) fn no_window(mut command: Command) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

fn run(command: &mut Command) -> Result<String> {
    let output = command.output().context("명령을 실행하지 못했습니다")?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let tail: Vec<&str> = stderr.lines().rev().take(8).collect();
        bail!("{}", tail.into_iter().rev().collect::<Vec<_>>().join("\n"));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::research::tests::test_folder;

    #[test]
    fn only_explicit_python_incompatibility_can_change_the_environment() {
        assert!(incompatible(
            "ERROR: Package 'x' requires a different Python: 3.15.3 not in '<3.15'"
        ));
        assert!(incompatible("This package does not support Python 3.15"));
        for message in [
            "ERROR: No matching distribution found for missing-package",
            "ERROR: Cannot install a and b because these package versions have conflicting dependencies.",
            "ERROR: Failed building wheel for x",
            "ERROR: [Errno 13] Permission denied",
            "WARNING: Retrying after connection error. ERROR: Could not find a version that satisfies the requirement x",
            "ERROR: Package 'x' requires a different Python: 3.12.7 not in '>=3.13'",
        ] {
            assert!(!incompatible(message));
        }
    }

    #[test]
    #[ignore = "uses an installed Python 3.15.3 with venv and bundled pip, no downloads"]
    fn local_python_environment() -> Result<()> {
        let root = test_folder("python-315");
        let app = root.join("앱 전용 & 환경");
        let legacy = app.join("python");
        fs::create_dir_all(&legacy)?;
        fs::write(legacy.join("keep"), "unchanged")?;
        let path = env::var_os("PATH").unwrap_or_default();
        let series = app.join("python-3.15");
        fs::create_dir(&series)?;
        fs::write(series.join("keep"), "unchanged")?;
        let selected = Environment::choose(&app, &path, false)?;
        assert!(selected.source.is_preferred());
        assert_eq!(selected.dir, app.join("python-3.15.3"));
        let python = selected.interpreter()?;
        let library = run(no_window(Command::new(&python)).args([
            "-I",
            "-B",
            "-X",
            "utf8",
            "-c",
            "import sysconfig; print(sysconfig.get_path('purelib'))",
        ]))?;
        let packages = PathBuf::from(library.trim());
        assert!(
            packages
                .canonicalize()?
                .starts_with(selected.dir.canonicalize()?)
        );
        // A local stand-in lets the real venv, pip and script paths run offline.
        fs::write(
            packages.join("pypandoc.py"),
            "import sys\ndef get_pandoc_path(): return sys.executable\n",
        )?;
        let skill = Skill {
            dir: root.join("도구 폴더"),
            commit: "test".into(),
            git: git::Git::system(root.join("git")),
        };
        fs::create_dir_all(skill.dir.join("scripts"))?;
        fs::write(skill.dir.join("requirements.txt"), "--no-index\n")?;
        fs::write(
            skill.dir.join("scripts/version.py"),
            "import sys; print(sys.version_info[:3])",
        )?;
        let tools = prepare_in(skill.clone(), &app, OsStr::new(""))?;
        assert_eq!(tools.python, python);
        assert_eq!(tools.pandoc, python);
        assert_eq!(tools.version, "Python 3.15.3");
        assert_eq!(run(&mut tools.script("version.py"))?.trim(), "(3, 15, 3)");
        assert_eq!(
            env::split_paths(&tools.environment()[0].1)
                .next()
                .as_deref(),
            python.parent()
        );
        assert_eq!(
            fs::read_to_string(selected.dir.join(STAMP))?,
            "--no-index\n"
        );
        assert_eq!(fs::read_to_string(legacy.join("keep"))?, "unchanged");
        assert_eq!(fs::read_to_string(series.join("keep"))?, "unchanged");

        let local = skill.dir.join(".venv-3.15");
        run(no_window(Command::new(&selected.source.executable))
            .args(["-I", "-B", "-m", "venv", "--without-pip"])
            .arg(&local))?;
        assert_eq!(
            research_python(&skill.dir, &root.join("연구"), true)?,
            python::env_python(&local)
        );
        assert_ne!(
            research_python(&skill.dir, &local, false)?,
            python::env_python(&local)
        );
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    #[ignore = "downloads portable Git, Think Tank, uv, Python and Pandoc in a temporary folder"]
    fn fresh_desktop_environment() -> Result<()> {
        ensure!(!uv::offline(), "첫 설치 검사는 인터넷 연결이 필요합니다.");
        let root = test_folder("desktop");
        let data = root.join("앱 도구");
        let empty = OsStr::new("");
        assert!(thinktank::latest_in(&data, empty, true).is_err());
        assert!(!data.exists());
        let first = thinktank::latest_in(&data, empty, false)?;
        let git = &first.git;
        assert!(git.exe.starts_with(data.join("tools/.git-bin")));
        println!("{} · {}", git.version()?, git.exe.display());
        let skill = thinktank::latest_in(&data, empty, false)?;
        assert_eq!(git.exe, skill.git.exe);
        let fetched = git.run(&skill.dir, &["rev-parse", "FETCH_HEAD"])?;
        assert_eq!(skill.commit, fetched.trim());
        let tools = prepare_in(skill, &data, empty)?;
        assert_eq!(tools.version, "Python 3.15.3");
        assert!(tools.python.starts_with(data.join("tools/.venv")));
        assert!(tools.pandoc.is_file());
        let child = run(no_window(Command::new(&tools.python))
            .envs(tools.environment()).args(["-I", "-B", "-X", "utf8", "-c",
                "import shutil, subprocess, sys, pathlib; git = shutil.which('git'); assert pathlib.Path(git).samefile(sys.argv[1]); subprocess.run([git, '--version'], check=True)"])
            .arg(&git.exe))?;
        assert_eq!(child.trim(), git.version()?);
        let cached = prepare_in(thinktank::latest_in(&data, empty, true)?, &data, empty)?;
        assert_eq!(cached.skill.commit, tools.skill.commit);
        assert_eq!(cached.python, tools.python);
        assert_eq!(cached.pandoc, tools.pandoc);
        println!(
            "Think Tank {} · {} · {}",
            cached.skill.commit,
            cached.version,
            run(no_window(Command::new(&cached.pandoc)).arg("--version"))?
                .lines()
                .next()
                .unwrap()
        );
        let keep = cached.skill.dir.join("SKILL.md");
        fs::write(&keep, "local changes")?;
        assert!(thinktank::latest_in(&data, empty, false).is_err());
        assert_eq!(fs::read_to_string(keep)?, "local changes");
        fs::remove_dir_all(root)?;
        Ok(())
    }

    /// Network test: run with `cargo test -- --ignored prepare`.
    #[test]
    #[ignore]
    fn prepare_installs_requirements_and_finds_pandoc() {
        let tools = super::prepare().unwrap();
        assert!(tools.python.is_file());
        assert!(tools.pandoc.is_file());
        let doctor = tools
            .script("think_tank.py")
            .args(["--lang", "en", "doctor"])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&doctor.stdout);
        println!("{text}");
        assert!(doctor.status.success());
        let data = thinktank::data_dir().unwrap();
        let cached = prepare_in(tools.skill, &data, OsStr::new("")).unwrap();
        assert_eq!(cached.python, tools.python);
        assert_eq!(cached.pandoc, tools.pandoc);
        assert_eq!(pandoc().unwrap(), tools.pandoc);
    }
}
