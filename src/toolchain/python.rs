//! Probe actual interpreters. PATH order and executable names alone do not
//! establish a Python version, and a launcher is never used to run a study.
use std::{
    env,
    ffi::OsStr,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context as _, Result};

use super::no_window;

pub(super) const PREFERRED: u8 = 15;

#[derive(Debug)]
pub(super) struct Python {
    pub executable: PathBuf,
    pub minor: u8,
}

pub(super) fn env_python(dir: &Path) -> PathBuf {
    dir.join(if cfg!(windows) {
        "Scripts/python.exe"
    } else {
        "bin/python"
    })
}

fn allowed(program: &Path, excluded: Option<&Path>) -> bool {
    program.is_absolute()
        && program.is_file()
        && excluded.is_none_or(|root| {
            !program.starts_with(root)
                && program
                    .canonicalize()
                    .is_ok_and(|path| !path.starts_with(root))
        })
}

fn probe(
    exe: &Path,
    selector: Option<&str>,
    excluded: Option<&Path>,
    create_env: bool,
) -> Option<Python> {
    if !allowed(exe, excluded) {
        return None;
    }
    let mut command = no_window(Command::new(exe));
    // Keep the launcher out of the study directory and any unrelated active venv.
    command
        .current_dir(exe.parent()?)
        .env_remove("VIRTUAL_ENV")
        .env_remove("PYLAUNCHER_ALLOW_INSTALL")
        .env_remove("PYLAUNCHER_ALWAYS_INSTALL")
        .env("PYTHON_MANAGER_AUTOMATIC_INSTALL", "false")
        .args(selector)
        .args(["-I", "-S", "-B", "-X", "utf8", "-c"]);
    let imports = if create_env {
        "import venv, ensurepip; "
    } else {
        ""
    };
    let output = command
        .arg(format!(
            "{imports}import json, sys; print(json.dumps([sys.version_info[:2], sys.executable]))"
        ))
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    parse_interpreter(&output.stdout, excluded)
}

fn parse_interpreter(output: &[u8], excluded: Option<&Path>) -> Option<Python> {
    let ((major, minor), executable): ((u8, u8), PathBuf) = serde_json::from_slice(output).ok()?;
    (major == 3 && minor >= 11 && allowed(&executable, excluded))
        .then_some(Python { executable, minor })
}

pub(super) fn environment(dir: &Path, excluded: Option<&Path>) -> Option<Python> {
    if !dir.join("pyvenv.cfg").is_file() {
        return None;
    }
    let exe = env_python(dir);
    let python = probe(&exe, None, excluded, false)?;
    (python.executable == exe).then_some(python)
}

fn candidates(path: &OsStr) -> impl Iterator<Item = (PathBuf, Option<&'static str>)> + '_ {
    [
        ("python3.15", None),
        ("python3", None),
        ("python", None),
        #[cfg(windows)]
        ("py", Some("-3.15")),
        #[cfg(windows)]
        ("py", None),
        ("python3.14", None),
        ("python3.13", None),
        ("python3.12", None),
        ("python3.11", None),
    ]
    .into_iter()
    .flat_map(move |(name, selector)| {
        let exe = format!("{name}{}", env::consts::EXE_SUFFIX);
        env::split_paths(path)
            .filter(|dir| dir.is_absolute())
            .map(move |dir| (dir.join(&exe), selector))
    })
}

pub(super) fn system(
    path: &OsStr,
    excluded: Option<&Path>,
    create_env: bool,
) -> impl Iterator<Item = Python> {
    candidates(path)
        .filter_map(move |(program, selector)| probe(&program, selector, excluded, create_env))
}

// Stop on the first 3.15, retaining the first other usable interpreter only
// if no 3.15 is available or pip has explicitly ruled it out.
pub(super) fn select(
    candidates: impl Iterator<Item = Python>,
    skip_preferred: bool,
) -> Option<Python> {
    let mut other = None;
    for python in candidates {
        if python.minor == PREFERRED {
            if !skip_preferred {
                return Some(python);
            }
        } else if skip_preferred {
            return Some(python);
        } else if other.is_none() {
            other = Some(python);
        }
    }
    other
}

pub(crate) fn research_python(tool: &Path, project: &Path) -> Result<PathBuf> {
    let project = if project.try_exists()? {
        project.canonicalize()?
    } else {
        project.to_owned()
    };
    let local = [".venv-3.15", ".venv", ".venv-3.12"]
        .into_iter()
        .filter_map(|name| environment(&tool.join(name), Some(&project)));
    let path = env::var_os("PATH").unwrap_or_default();
    select(local.chain(system(&path, Some(&project), false)), false)
        .map(|p| p.executable)
        .context("연구 실행에는 Python 3.15.x가 권장됩니다. Think Tank 가상환경이나 PATH에 Python 3.11 이상이 필요합니다.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::research::tests::test_folder;
    use std::fs;

    #[test]
    fn search_checks_shadowed_executables_and_versioned_names() -> Result<()> {
        let root = test_folder("python-path");
        let old = root.join("먼저 찾은 환경");
        let new = root.join("다음 환경");
        fs::create_dir(&old)?;
        fs::create_dir(&new)?;
        let paths = env::join_paths([Path::new("."), &old, &new])?;
        let exe = |name: &str| format!("{name}{}", env::consts::EXE_SUFFIX);
        let shadowed = old.join(exe("python"));
        let target = new.join(exe("python"));
        let versioned = old.join(exe("python3.15"));
        for program in [&shadowed, &target, &versioned] {
            fs::write(program, b"")?;
        }
        let report =
            |version: [u8; 2], program: &Path| serde_json::to_vec(&(version, program)).unwrap();
        let find = |skip| {
            select(
                candidates(&paths).filter_map(|(program, _)| {
                    assert!(program.is_absolute());
                    let minor = if program == target { 15 } else { 12 };
                    parse_interpreter(&report([3, minor], &program), None)
                }),
                skip,
            )
        };
        // Even a versioned name must report the version it claims.
        assert_eq!(find(false).unwrap().executable, target);
        assert_eq!(find(true).unwrap().minor, 12);
        fs::remove_file(&target)?;
        assert_eq!(find(false).unwrap().minor, 12);
        let only = select(
            candidates(&paths).filter_map(|(program, _)| {
                (program == versioned)
                    .then(|| parse_interpreter(&report([3, 15], &program), None))
                    .flatten()
            }),
            false,
        )
        .unwrap();
        assert_eq!(only.executable, versioned);
        assert!(parse_interpreter(&report([3, 10], &shadowed), None).is_none());
        assert!(parse_interpreter(&report([4, 15], &shadowed), None).is_none());
        assert!(parse_interpreter(&report([3, 15], Path::new("python")), None).is_none());
        assert!(
            parse_interpreter(&report([3, 15], &shadowed), Some(&old.canonicalize()?)).is_none()
        );
        assert!(parse_interpreter(b"not an interpreter", None).is_none());
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
