//! An app-owned Python environment with Think Tank's requirements, including
//! the Pandoc binary that `pypandoc_binary` ships. The user's own Python,
//! packages and `PATH` are left untouched.

use std::{
    env,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context as _, Result, bail};

use crate::thinktank::{self, Skill};

/// Everything a Think Tank run needs.
#[derive(Clone, Debug)]
pub struct Toolchain {
    pub skill: Skill,
    /// The environment's Python interpreter.
    pub python: PathBuf,
    /// The Pandoc executable bundled with the environment.
    pub pandoc: PathBuf,
}

impl Toolchain {
    /// `PATH` with the environment's interpreter and Pandoc first, for the
    /// agent and the scripts it runs.
    pub fn path_env(&self) -> OsString {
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
        dirs.extend(
            env::var_os("PATH")
                .map(|path| env::split_paths(&path).collect::<Vec<_>>())
                .unwrap_or_default(),
        );
        env::join_paths(dirs).unwrap_or_default()
    }

    /// A command for one of Think Tank's scripts, run with the environment.
    pub fn script(&self, name: &str) -> Command {
        let mut command = no_window(Command::new(&self.python));
        command
            .arg(self.skill.dir.join("scripts").join(name))
            .env("PATH", self.path_env())
            .env("PYTHONUTF8", "1");
        command
    }
}

/// Fetches the latest Think Tank and makes sure its requirements are
/// installed in the app's environment. Blocks; run it on a background thread.
pub fn prepare() -> Result<Toolchain> {
    let skill = thinktank::latest()?;
    let env_dir = thinktank::data_dir()
        .context("앱 데이터 폴더를 찾지 못했습니다")?
        .join("python");
    let python = env_python(&env_dir);
    if !python.is_file() {
        let system = system_python()
            .context("Python 3을 찾지 못했습니다. Python을 설치한 뒤 다시 시도하세요")?;
        run(Command::new(&system).arg("-m").arg("venv").arg(&env_dir))
            .context("앱 전용 Python 환경을 만들지 못했습니다")?;
    }
    // Reinstall only when Think Tank's requirements changed.
    let requirements = skill.dir.join("requirements.txt");
    let wanted = fs::read_to_string(&requirements).context("requirements.txt를 읽지 못했습니다")?;
    let stamp = env_dir.join("think-tank-requirements.txt");
    if fs::read_to_string(&stamp).ok().as_deref() != Some(wanted.as_str()) {
        run(no_window(Command::new(&python))
            .args([
                "-m",
                "pip",
                "install",
                "--disable-pip-version-check",
                "-q",
                "-r",
            ])
            .arg(&requirements))
        .context("Think Tank 패키지를 설치하지 못했습니다. 인터넷 연결을 확인하세요")?;
        fs::write(&stamp, &wanted)?;
    }
    let pandoc = run(no_window(Command::new(&python))
        .args(["-c", "import pypandoc; print(pypandoc.get_pandoc_path())"]))
    .context("Pandoc 위치를 찾지 못했습니다")?;
    let mut pandoc = PathBuf::from(pandoc.trim());
    // pypandoc reports the Windows binary without its extension.
    if !pandoc.is_file() && cfg!(windows) {
        pandoc.set_extension("exe");
    }
    if !pandoc.is_file() {
        bail!("Pandoc이 없습니다: {}", pandoc.display());
    }
    Ok(Toolchain {
        skill,
        python,
        pandoc,
    })
}

/// The bundled Pandoc, preparing the environment the first time it is needed.
pub fn pandoc() -> Result<PathBuf> {
    let env_dir = thinktank::data_dir()
        .context("앱 데이터 폴더를 찾지 못했습니다")?
        .join("python");
    let python = env_python(&env_dir);
    if python.is_file() && env_dir.join("think-tank-requirements.txt").is_file() {
        let path = run(no_window(Command::new(&python))
            .args(["-c", "import pypandoc; print(pypandoc.get_pandoc_path())"]))?;
        let mut pandoc = PathBuf::from(path.trim());
        if !pandoc.is_file() && cfg!(windows) {
            pandoc.set_extension("exe");
        }
        if pandoc.is_file() {
            return Ok(pandoc);
        }
    }
    Ok(prepare()?.pandoc)
}

fn env_python(env_dir: &Path) -> PathBuf {
    if cfg!(windows) {
        env_dir.join("Scripts").join("python.exe")
    } else {
        env_dir.join("bin").join("python")
    }
}

/// A Python 3 interpreter on `PATH` that can create an environment.
fn system_python() -> Option<PathBuf> {
    ["python3", "python", "py"].into_iter().find_map(|name| {
        let output = no_window(Command::new(name))
            .args(["-c", "import sys, venv; print(sys.executable)"])
            .output()
            .ok()?;
        let path = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        (output.status.success() && !path.is_empty()).then(|| PathBuf::from(path))
    })
}

#[cfg_attr(not(windows), allow(unused_mut))]
fn no_window(mut command: Command) -> Command {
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
    }
}
