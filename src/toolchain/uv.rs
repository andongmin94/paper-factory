//! Bootstrap only under an app-owned or explicitly selected tool root.
use std::{
    env,
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context as _, Result, ensure};

use super::{
    no_window,
    python::{self, Python},
    run,
};

const VERSION: &str = "3.15.3";

pub(crate) fn offline() -> bool {
    env::var("UV_OFFLINE")
        .is_ok_and(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"))
}

// Reject redirected installation directories, including Windows junctions.
// The uv executable itself may be a WinGet symlink.
pub(crate) fn check_path(path: &Path) -> Result<()> {
    let meta = match path.symlink_metadata() {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    #[cfg(windows)]
    let linked = {
        use std::os::windows::fs::MetadataExt as _;
        meta.file_attributes() & 0x400 != 0
    };
    #[cfg(not(windows))]
    let linked = meta.is_symlink();
    ensure!(
        !linked,
        "연결된 도구 설치 경로를 사용할 수 없습니다. {}",
        path.display()
    );
    Ok(())
}

pub(super) fn check_dirs(root: &Path) -> Result<()> {
    check_path(&root.join(".uv-python"))?;
    for name in python::ENVIRONMENTS {
        let dir = root.join(name);
        check_path(&dir)?;
        if dir.is_dir() {
            #[cfg(windows)]
            let paths = [
                "pyvenv.cfg",
                "Scripts",
                "Scripts/python.exe",
                "Lib",
                "Lib/site-packages",
            ];
            #[cfg(not(windows))]
            let paths = [
                "pyvenv.cfg",
                "bin",
                "lib",
                "lib/python3.15",
                "lib/python3.15/site-packages",
            ];
            for path in paths {
                check_path(&dir.join(path))?;
            }
        }
    }
    Ok(())
}

pub(crate) struct Uv {
    binary: PathBuf,
    root: PathBuf,
}

impl Uv {
    fn on_path(path: &OsStr, project: Option<&Path>) -> Option<PathBuf> {
        let name = format!("uv{}", env::consts::EXE_SUFFIX);
        env::split_paths(path)
            .map(|dir| dir.join(&name))
            .find(|file| python::from_path(file, project))
    }

    fn local(root: &Path, project: Option<&Path>, offline: bool) -> Result<PathBuf> {
        let bin = root.join(".uv-bin");
        let exe = bin.join(format!("uv{}", env::consts::EXE_SUFFIX));
        check_path(&bin)?;
        check_path(&exe)?;
        if !exe.try_exists()? {
            ensure!(
                !offline,
                "UV_OFFLINE이 설정되어 uv를 받을 수 없습니다. 온라인에서 먼저 도구를 준비하세요."
            );
            super::download::install(&exe)
                .context("앱 전용 uv를 설치하지 못했습니다")
                .map_err(|e| {
                    let site = "https://docs.astral.sh/uv/getting-started/installation/";
                    super::download::advise(e, "uv", site)
                })?;
        }
        ensure!(
            python::allowed(&exe, project),
            ".uv-bin 안의 uv 실행 파일을 확인하세요."
        );
        Ok(exe)
    }

    pub fn ensure(root: &Path, path: &OsStr, project: Option<&Path>) -> Result<Self> {
        ensure!(root.is_absolute(), "도구 폴더에 절대 경로가 필요합니다.");
        check_path(root)?;
        fs::create_dir_all(root)?;
        check_dirs(root)?;
        let resolved = root.canonicalize()?;
        for name in [
            ".git-bin",
            ".agent-bin",
            ".uv-bin",
            ".uv-python",
            ".venv",
            ".venv-3.15",
            ".venv-3.15.3",
            ".venv-3.12",
        ] {
            let dir = root.join(name);
            ensure!(
                project.is_none_or(|p| !resolved.starts_with(p)
                    && !p.starts_with(resolved.join(name))
                    && !p.starts_with(&dir)),
                "연구 데이터와 Python 도구 폴더를 분리하세요."
            );
        }
        let binary = match Self::on_path(path, project) {
            Some(binary) if !binary.starts_with(root.join(".uv-bin")) => binary,
            _ => Self::local(root, project, offline())?,
        };
        Ok(Self {
            binary,
            root: root.to_owned(),
        })
    }

    fn command(&self, exe: &Path) -> Command {
        let mut cmd = no_window(Command::new(exe));
        for key in [
            "VIRTUAL_ENV",
            "UV_PYTHON_DOWNLOADS_JSON_URL",
            "UV_PYTHON_INSTALL_MIRROR",
            "UV_VENV_CLEAR",
            "UV_PROJECT_ENVIRONMENT",
            "UV_PYTHON",
            "UV_TARGET",
            "UV_PREFIX",
            "UV_PIP_TARGET",
            "UV_PIP_PREFIX",
            "UV_PIP_SYSTEM_PYTHON",
        ] {
            cmd.env_remove(key);
        }
        if offline() {
            cmd.env("UV_OFFLINE", "1");
        }
        cmd.current_dir(&self.root)
            .env("UV_NO_CACHE", "1")
            .env("UV_LINK_MODE", "copy")
            .env("UV_NO_CONFIG", "1")
            .env("UV_PYTHON_DOWNLOADS", "manual")
            .env("UV_PYTHON_INSTALL_DIR", self.root.join(".uv-python"));
        cmd
    }

    fn managed_python(&self, project: Option<&Path>) -> Result<PathBuf> {
        let install = self.root.join(".uv-python");
        let root = self.root.canonicalize()?;
        run(self
            .command(&self.binary)
            .args(["python", "install", "--install-dir"])
            .arg(&install)
            .args(["--no-bin", "--no-registry", VERSION]))
        .context("uv로 전용 Python 3.15.3을 설치하지 못했습니다")?;
        let found = run(self.command(&self.binary).args([
            "python",
            "find",
            "--managed-python",
            "--system",
            "--no-project",
            VERSION,
        ]))
        .context("uv가 설치한 Python을 찾지 못했습니다")?;
        let exe = PathBuf::from(found.trim());
        let local = root.join(".uv-python");
        ensure!(
            python::allowed(&exe, project) && exe.canonicalize()?.starts_with(&local),
            "uv가 전용 .uv-python 밖의 Python을 반환했습니다."
        );
        let checked = python::probe(&exe, None, project, false)
            .context("설치된 Python 버전을 읽지 못했습니다.")?;
        ensure!(
            checked.is_preferred()
                && checked.executable.canonicalize()? == exe.canonicalize()?
                && checked.base.canonicalize()?.starts_with(local),
            "전용 Python 3.15.3 경로와 버전을 확인하세요."
        );
        Ok(exe)
    }

    pub(super) fn create(&self, project: Option<&Path>) -> Result<Python> {
        let dir = [".venv", ".venv-3.15", ".venv-3.15.3"]
            .iter()
            .map(|name| self.root.join(name))
            .find(|dir| {
                dir.symlink_metadata()
                    .is_err_and(|err| err.kind() == std::io::ErrorKind::NotFound)
            })
            .context(
                "기존 가상환경을 덮어쓰지 않습니다. 도구 폴더의 .venv와 .venv-3.15를 확인하세요.",
            )?;
        let base = self.managed_python(project)?;
        // Reserve an empty directory. uv must never clear a user's environment.
        fs::create_dir(&dir)?;
        run(self
            .command(&self.binary)
            .args(["venv", "--no-project", "--python"])
            .arg(&base)
            .arg(&dir))
        .context("uv로 전용 가상환경을 만들지 못했습니다")?;
        let py = python::environment(&dir, project)
            .context("새 가상환경의 Python을 확인할 수 없습니다.")?;
        ensure!(
            py.is_preferred()
                && py
                    .base
                    .canonicalize()?
                    .starts_with(self.root.canonicalize()?.join(".uv-python")),
            "새 가상환경이 설치한 Python 3.15.3과 일치하지 않습니다."
        );
        Ok(py)
    }

    fn training_command(&self, base: &Path, cuda: bool, llm: bool) -> Result<Command> {
        let path = env::var_os("PATH").unwrap_or_default();
        let mut cmd = self.command(base);
        cmd.env(
            "PATH",
            env::join_paths(
                self.binary
                    .parent()
                    .into_iter()
                    .map(Path::to_owned)
                    .chain(env::split_paths(&path)),
            )?,
        )
        .env("NoDefaultCurrentDirectoryInExePath", "1")
        .args([
            "-E",
            "-s",
            "-B",
            "-X",
            "utf8",
            "scripts/bootstrap.py",
            "--device",
            if cuda { "cuda" } else { "cpu" },
        ]);
        if llm {
            cmd.arg("--llm");
        }
        Ok(cmd)
    }

    pub fn training(&self, project: &Path, cuda: bool, llm: bool) -> Result<PathBuf> {
        let base = self.managed_python(Some(project))?;
        let mut cmd = self.training_command(&base, cuda, llm)?;
        // A new Think Tank bootstrap can reuse the manuscript Git without another download.
        if self.root.join("scripts/_git_runtime.py").is_file()
            && let Some(data) = crate::thinktank::data_dir()
            && data.join("tools/.git-bin").is_dir()
        {
            let path = env::var_os("PATH").unwrap_or_default();
            let git = super::git::Git::ensure(&data.join("tools"), &path, true)?;
            cmd.envs(git.environment(vec![self.binary.parent().unwrap().to_owned()]));
        }
        #[derive(serde::Deserialize)]
        struct Prepared {
            python: PathBuf,
        }
        let output = run(&mut cmd).context("선택한 실험 환경을 준비하지 못했습니다")?;
        let prepared: Prepared =
            serde_json::from_str(&output).context("실험 환경 준비 응답을 확인하세요.")?;
        // Never run a path from stdout. Check it against a known local venv.
        let dir = python::ENVIRONMENTS
            .into_iter()
            .map(|name| self.root.join(name))
            .find(|dir| python::env_python(dir) == prepared.python)
            .context("도구 폴더 외부의 실험 환경을 사용할 수 없습니다.")?;
        let py = python::environment(&dir, Some(project))
            .context("실험 환경의 Python이 올바르지 않습니다.")?;
        ensure!(
            py.is_preferred()
                && py
                    .base
                    .canonicalize()?
                    .starts_with(self.root.canonicalize()?.join(".uv-python")),
            "전용 Python 3.15.3으로 실험 환경을 준비하세요."
        );
        Ok(py.executable)
    }

    pub fn install(&self, python: &Path, requirements: &Path) -> Result<()> {
        check_dirs(&self.root)?;
        run(self
            .command(&self.binary)
            .args(["pip", "install", "--python"])
            .arg(python)
            .args(["--only-binary", ":all:", "-r"])
            .arg(requirements))
        .context("uv로 원고 도구 패키지를 설치하지 못했습니다")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::research::tests::test_folder;

    #[test]
    #[ignore = "requires uv in a directory without Python and network access for the first install"]
    fn uv_only_manuscript_environment() -> Result<()> {
        let binary = Uv::on_path(&env::var_os("PATH").unwrap_or_default(), None)
            .context("uv is required for the first install")?;
        let search = env::join_paths([binary.parent().unwrap()])?;
        manuscript(&search)
    }

    #[test]
    #[ignore = "downloads the latest stable uv, Python and Pandoc into a fresh test folder"]
    fn fresh_manuscript_environment() -> Result<()> {
        manuscript(OsStr::new(""))
    }

    fn manuscript(search: &OsStr) -> Result<()> {
        use crate::{thinktank::Skill, toolchain::prepare_in};

        let root = test_folder("uv");
        let app = root.join("앱 도구");
        ensure!(
            python::system(search, None, false).next().is_none(),
            "The test needs a uv directory without Python"
        );
        let skill = Skill {
            dir: root.join("think-tank"),
            commit: "test".into(),
            git: crate::toolchain::git::Git::system(root.join("git")),
        };
        fs::create_dir(&skill.dir)?;
        fs::write(
            skill.dir.join("requirements.txt"),
            "pypandoc_binary>=1.17,<2\n",
        )?;
        let first = prepare_in(skill.clone(), &app, search)?;
        let tools = app.join("tools");
        let bin = tools.join(".uv-bin");
        if search.is_empty() {
            let local = Uv::ensure(&tools, search, None)?;
            assert_eq!(
                local.binary,
                bin.join(format!("uv{}", env::consts::EXE_SUFFIX))
            );
            assert_eq!(fs::read_dir(bin)?.count(), 1);
            let version = run(local.command(&local.binary).arg("--version"))?;
            assert!(version.starts_with("uv "));
            println!("{}", version.trim());
        } else {
            assert!(!bin.exists());
        }
        let venv = app.join("tools/.venv");
        assert_eq!(first.python, python::env_python(&venv));
        assert_eq!(first.version, "Python 3.15.3");
        assert!(
            first
                .pandoc
                .canonicalize()?
                .starts_with(venv.canonicalize()?),
            "Pandoc {} is outside {}",
            first.pandoc.display(),
            venv.display()
        );
        let version = run(no_window(Command::new(&first.pandoc)).arg("--version"))?;
        assert!(version.starts_with("pandoc "));
        println!(
            "{} · {} · {}",
            first.version,
            first.python.display(),
            version.lines().next().unwrap()
        );
        let cached = prepare_in(skill, &app, OsStr::new(""))?;
        assert_eq!(cached.python, first.python);
        assert_eq!(cached.pandoc, first.pandoc);
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn local_uv_does_not_replace_conflicting_files() -> Result<()> {
        let root = test_folder("uv-conflict");
        let bin = root.join(".uv-bin");
        let exe = bin.join(format!("uv{}", env::consts::EXE_SUFFIX));
        let error = Uv::local(&root, None, true).unwrap_err();
        assert!(error.to_string().contains("UV_OFFLINE"));
        assert!(!bin.exists());
        fs::create_dir_all(&exe)?;
        assert!(Uv::ensure(&root, OsStr::new(""), None).is_err());
        assert!(exe.is_dir());
        fs::remove_dir(&exe)?;
        fs::write(&exe, b"existing")?;
        assert_eq!(Uv::local(&root, None, true)?, exe);
        assert_eq!(fs::read(&exe)?, b"existing");
        assert!(Uv::ensure(&root, OsStr::new(""), Some(&bin.canonicalize()?)).is_err());
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn setup_keeps_the_project_and_worker_options_separate() -> Result<()> {
        let root = test_folder("uv");
        let project = root.join(".venv");
        fs::create_dir(&project)?;
        let name = format!("uv{}", env::consts::EXE_SUFFIX);
        fs::write(project.join(&name), "")?;
        let trusted = root.join("tools");
        fs::create_dir(&trusted)?;
        fs::write(trusted.join(&name), "")?;
        let paths = env::join_paths([Path::new("."), &project, &trusted])?;
        let project = project.canonicalize()?;
        assert_eq!(
            Uv::on_path(&paths, Some(&project)),
            Some(trusted.join(name))
        );
        let err = Uv::ensure(&root, &paths, Some(&project)).err().unwrap();
        assert!(err.to_string().contains("분리"));
        assert!(!root.join(".uv-python").exists());
        let uv = Uv::ensure(&root, &paths, None)?;
        for (cuda, llm) in [(false, false), (true, false), (false, true), (true, true)] {
            let cmd = uv.training_command(Path::new("python"), cuda, llm)?;
            assert_eq!(cmd.get_current_dir(), Some(root.as_path()));
            let args: Vec<_> = cmd.get_args().collect();
            assert!(args.contains(&OsStr::new("scripts/bootstrap.py")));
            assert!(args.contains(&OsStr::new(if cuda { "cuda" } else { "cpu" })));
            assert_eq!(args.contains(&OsStr::new("--llm")), llm);
            assert!(!args.contains(&project.as_os_str()));
        }
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
