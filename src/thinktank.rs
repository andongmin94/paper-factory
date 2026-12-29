//! Keeps an app-owned copy of the Think Tank skill at the latest commit of its
//! repository, so every agent run uses the current skill without installing it
//! into the user's own agent configuration.

use std::{
    env,
    ffi::OsStr,
    path::{Path, PathBuf},
};

use anyhow::{Context as _, Result, ensure};

use crate::toolchain::{git::Git, uv};

const REPOSITORY: &str = "https://github.com/andongmin94/think-tank.git";
const BRANCH: &str = "main";

/// The skill checked out at a known commit.
#[derive(Clone, Debug)]
pub struct Skill {
    /// The skill folder; `SKILL.md` is at its root.
    pub dir: PathBuf,
    /// The full commit the folder holds.
    pub commit: String,
    pub git: Git,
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
    let data = data_dir().context("앱 데이터 폴더를 찾지 못했습니다")?;
    if let Some(dir) = env::var_os("PAPER_FACTORY_THINK_TANK") {
        let dir = PathBuf::from(dir);
        ensure!(
            dir.is_absolute()
                && dir.join("SKILL.md").is_file()
                && dir.join("scripts/think_tank.py").is_file()
                && dir.join("requirements.txt").is_file(),
            "PAPER_FACTORY_THINK_TANK에 신뢰하는 Think Tank 저장소의 절대 경로를 지정하세요."
        );
        let git = Git::ensure(
            &data.join("tools"),
            &env::var_os("PATH").unwrap_or_default(),
            uv::offline(),
        )?;
        // Local worktrees may contain uncommitted changes. Never reset or update them.
        return Ok(Skill {
            dir,
            commit: "local".into(),
            git,
        });
    }
    latest_in(
        &data,
        &env::var_os("PATH").unwrap_or_default(),
        uv::offline(),
    )
}

pub(crate) fn latest_in(data: &Path, path: &OsStr, offline: bool) -> Result<Skill> {
    let dir = data.join("think-tank");
    ensure!(data.is_absolute(), "앱 데이터 경로를 확인하세요.");
    for folder in [data.to_owned(), dir.clone(), dir.join(".git")] {
        uv::check_path(&folder)?;
    }
    let existing = dir.join(".git").is_dir();
    ensure!(
        existing || !offline,
        "UV_OFFLINE이 설정되어 Think Tank를 받을 수 없습니다. 온라인에서 원고 도구를 먼저 준비하세요."
    );
    ensure!(
        existing || !dir.try_exists()? || dir.read_dir()?.next().is_none(),
        "앱의 think-tank 폴더에 다른 파일이 있습니다. 기존 폴더를 보존했습니다."
    );
    let git = Git::ensure(&data.join("tools"), path, offline)?;
    if existing {
        ensure!(
            git.run(&dir, &["remote", "get-url", "origin"])?.trim() == REPOSITORY,
            "앱의 Think Tank 원격 주소가 다릅니다. 기존 폴더를 확인하세요."
        );
        // Older checkouts used for local research may predate the .uv-bin ignore rule.
        let uv = format!(":(exclude).uv-bin/uv{}", env::consts::EXE_SUFFIX);
        ensure!(
            git.run(&dir, &["status", "--porcelain", "--", ".", &uv])?
                .is_empty(),
            "앱의 Think Tank 사본에 변경 사항이 있습니다. 기존 작업을 보존했습니다."
        );
        if !offline {
            git.run(&dir, &["fetch", "--depth", "1", "origin", BRANCH])
                .context("최신 Think Tank를 받지 못했습니다. 인터넷 연결을 확인하세요")?;
            // Never reset a branch or silently overwrite ignored files.
            git.run(
                &dir,
                &[
                    "checkout",
                    "--detach",
                    "--no-overwrite-ignore",
                    "FETCH_HEAD",
                ],
            )?;
        }
    } else {
        std::fs::create_dir_all(data)?;
        git.run(
            data,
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
        .context("Think Tank를 받지 못했습니다. 인터넷 연결을 확인하세요")?;
    }
    let commit = git.run(&dir, &["rev-parse", "HEAD"])?.trim().to_owned();
    ensure!(
        dir.join("SKILL.md").is_file(),
        "받은 Think Tank에 SKILL.md가 없습니다 ({commit})"
    );
    Ok(Skill { dir, commit, git })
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
        let remote = first
            .git
            .run(&first.dir, &["ls-remote", super::REPOSITORY, super::BRANCH])
            .unwrap();
        assert!(
            remote.starts_with(&first.commit),
            "{remote} vs {}",
            first.commit
        );
        assert!(first.dir.join("SKILL.md").is_file());
        println!("think-tank {} at {}", first.commit, first.dir.display());
    }
}
