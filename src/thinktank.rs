//! Keeps an app-owned copy of the Think Tank skill at the latest commit of its
//! repository, so every agent run uses the current skill without installing it
//! into the user's own agent configuration.

use std::{
    env,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context as _, Result, bail};

const REPOSITORY: &str = "https://github.com/andongmin94/think-tank.git";
const BRANCH: &str = "main";

/// The skill checked out at a known commit.
#[derive(Clone, Debug)]
pub struct Skill {
    /// The skill folder; `SKILL.md` is at its root.
    pub dir: PathBuf,
    /// The full commit the folder holds.
    pub commit: String,
}

impl Skill {
    pub fn short_commit(&self) -> &str {
        &self.commit[..self.commit.len().min(7)]
    }
}

/// Where the app keeps its copy, per platform conventions.
pub fn data_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        env::var_os("LOCALAPPDATA").map(|dir| PathBuf::from(dir).join("Paper Factory"))
    } else if cfg!(target_os = "macos") {
        env::home_dir().map(|home| home.join("Library/Application Support/Paper Factory"))
    } else {
        env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| env::home_dir().map(|home| home.join(".local/share")))
            .map(|dir| dir.join("paper-factory"))
    }
}

/// Brings the app's copy to the latest commit of the repository's main branch
/// unless offline mode explicitly requests the cached checkout.
pub fn latest() -> Result<Skill> {
    let dir = data_dir()
        .context("앱 데이터 폴더를 찾지 못했습니다")?
        .join("think-tank");
    if crate::toolchain::uv::offline() {
        if !dir.join(".git").is_dir() {
            bail!(
                "UV_OFFLINE이 설정되어 Think Tank를 받을 수 없습니다. 온라인에서 원고 도구를 먼저 준비하세요."
            );
        }
        // A checkout also selected for local research may predate the .uv-bin ignore rule.
        let uv = format!(":(exclude).uv-bin/uv{}", env::consts::EXE_SUFFIX);
        if !git(&dir, &["status", "--porcelain", "--", ".", &uv])?.is_empty() {
            bail!("앱의 Think Tank 사본이 변경되었습니다. 온라인에서 다시 준비하세요.");
        }
    } else if dir.join(".git").is_dir() {
        git(&dir, &["fetch", "--depth", "1", "origin", BRANCH])
            .context("최신 Think Tank를 받지 못했습니다. 인터넷 연결을 확인하세요")?;
        // The copy belongs to the app, so local changes are discarded.
        git(&dir, &["reset", "--hard", "FETCH_HEAD"])?;
    } else {
        if let Some(parent) = dir.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let parent = dir.parent().context("앱 데이터 폴더가 올바르지 않습니다")?;
        git(
            parent,
            &[
                "clone",
                "--depth",
                "1",
                "--branch",
                BRANCH,
                REPOSITORY,
                "think-tank",
            ],
        )
        .context("Think Tank를 받지 못했습니다. 인터넷 연결과 Git 설치를 확인하세요")?;
    }
    let commit = git(&dir, &["rev-parse", "HEAD"])?.trim().to_owned();
    if !dir.join("SKILL.md").is_file() {
        bail!("받은 Think Tank에 SKILL.md가 없습니다 ({commit})");
    }
    Ok(Skill { dir, commit })
}

fn git(dir: &Path, args: &[&str]) -> Result<String> {
    let mut command = Command::new("git");
    command.args(args).current_dir(dir);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let output = command
        .output()
        .context("git을 실행하지 못했습니다. Git을 설치하세요")?;
    if !output.status.success() {
        bail!(
            "git {} 실패: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    /// Network test: run with `cargo test -- --ignored latest`.
    #[test]
    #[ignore]
    fn latest_matches_the_remote_branch() {
        let first = super::latest().unwrap();
        let again = super::latest().unwrap();
        assert_eq!(first.commit, again.commit);
        let remote =
            super::git(&first.dir, &["ls-remote", super::REPOSITORY, super::BRANCH]).unwrap();
        assert!(
            remote.starts_with(&first.commit),
            "{remote} vs {}",
            first.commit
        );
        assert!(first.dir.join("SKILL.md").is_file());
        println!("think-tank {} at {}", first.commit, first.dir.display());
    }
}
