//! A Git installation for the app-managed Think Tank checkout only.
use std::{
    collections::BTreeMap,
    env,
    ffi::{OsStr, OsString},
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context as _, Result, bail, ensure};
use serde::Deserialize;
use sha2::{Digest, Sha256};

use super::{
    download::{self, check_links},
    no_window, python, run,
    uv::check_path,
};

const WINDOWS: &str = "git-for-windows/git";
const UNIX: &str = "desktop/dugite-native";
const HELPERS: &str = if cfg!(windows) {
    if cfg!(target_arch = "aarch64") {
        "clangarm64/bin"
    } else {
        "ucrt64/bin"
    }
} else {
    "libexec/git-core"
};

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    digest: Option<String>,
}

/// The Git builds GitHub Desktop ships, with their SHA-256. These files are not
/// part of the API and its hourly limit. They can be a few weeks behind the
/// latest release, so they are only read when the API gives no answer.
const WINDOWS_LIST: &str =
    "https://raw.githubusercontent.com/desktop/dugite-native/main/dependencies.json";
const UNIX_LIST: &str =
    "https://raw.githubusercontent.com/desktop/dugite/main/script/embedded-git.json";

#[derive(Deserialize)]
struct Listed {
    #[serde(alias = "filename")]
    name: String,
    url: String,
    checksum: String,
}

/// Read a list as a release, so that `asset` checks it like an API response.
fn listed(data: &[u8], os: &str) -> Result<Release> {
    #[derive(Deserialize)]
    struct Dependencies {
        git: Files,
    }
    #[derive(Deserialize)]
    struct Files {
        files: Vec<Listed>,
    }
    let (repo, files) = if os == "windows" {
        let list: Dependencies = serde_json::from_slice(data)?;
        (WINDOWS, list.git.files)
    } else {
        let list: BTreeMap<String, Listed> = serde_json::from_slice(data)?;
        (UNIX, list.into_values().collect())
    };
    let tag = files
        .first()
        .and_then(|file| {
            file.url
                .strip_prefix(&format!("https://github.com/{repo}/releases/download/"))
        })
        .and_then(|path| path.split('/').next())
        .context("Git 배포 목록의 주소를 확인할 수 없습니다.")?;
    Ok(Release {
        tag_name: tag.to_owned(),
        draft: false,
        prerelease: false,
        assets: files
            .into_iter()
            .map(|file| Asset {
                name: file.name,
                browser_download_url: file.url,
                digest: Some(format!("sha256:{}", file.checksum)),
            })
            .collect(),
    })
}

/// Only a failed request permits the second source. An answer with a wrong
/// name, address or checksum stops the installation.
fn find(
    stage: &Path,
    os: &str,
    arch: &str,
    fetch: impl Fn(&Path, &str, &str, &str) -> Result<()>,
) -> Result<Asset> {
    let (repo, list) = if os == "windows" {
        (WINDOWS, WINDOWS_LIST)
    } else {
        (UNIX, UNIX_LIST)
    };
    let read = |name: &str| fs::read(stage.join(name));
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let release = match fetch(stage, &url, "release.json", "2097152") {
        Ok(()) => serde_json::from_slice(&read("release.json")?)
            .context("Git 릴리스 정보를 읽지 못했습니다")?,
        Err(error) if download::refusal(&error).is_some() => {
            if let Err(second) = fetch(stage, list, "list.json", "2097152") {
                return Err(error.context(format!("예비 경로에서도 받지 못했습니다 ({second:#})")));
            }
            listed(&read("list.json")?, os).context("Git 배포 목록을 읽지 못했습니다")?
        }
        Err(error) => return Err(error),
    };
    asset(release, os, arch)
}

fn asset(release: Release, os: &str, arch: &str) -> Result<Asset> {
    let tag = &release.tag_name;
    ensure!(
        !release.draft && !release.prerelease,
        "Git 정식 릴리스가 필요합니다."
    );
    let version = tag
        .strip_prefix('v')
        .context("Git 릴리스 버전을 확인하세요.")?;
    let platform = match (os, arch) {
        ("windows", "x86_64") => "64-bit",
        ("windows", "aarch64") => "arm64",
        ("macos", "x86_64") => "macOS-x64",
        ("macos", "aarch64") => "macOS-arm64",
        ("linux", "x86_64") => "ubuntu-x64",
        ("linux", "aarch64") => "ubuntu-arm64",
        _ => bail!("이 운영체제나 CPU에서는 Git을 직접 준비하세요."),
    };
    let (repo, version, revision) = if os == "windows" {
        let (version, revision) = version
            .split_once(".windows.")
            .context("MinGit 버전이 아닙니다.")?;
        (WINDOWS, version, revision)
    } else {
        let (version, revision) = version.split_once('-').unwrap_or((version, "1"));
        (UNIX, version, revision)
    };
    ensure!(
        version
            .split('.')
            .chain([revision])
            .all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())),
        "Git 릴리스 버전이 올바르지 않습니다."
    );
    let matches = |name: &str| {
        if os == "windows" {
            name == format!("MinGit-{version}.{revision}-{platform}.zip")
                || (revision == "1" && name == format!("MinGit-{version}-{platform}.zip"))
        } else {
            name.strip_prefix(&format!("dugite-native-v{version}-"))
                .and_then(|s| s.strip_suffix(&format!("-{platform}.tar.gz")))
                .is_some_and(|id| {
                    (7..=40).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_hexdigit())
                })
        }
    };
    let mut assets = release
        .assets
        .into_iter()
        .filter(|file| matches(&file.name));
    let file = assets.next().context("이 PC용 Git 배포 파일이 없습니다.")?;
    ensure!(
        assets.next().is_none()
            && file.browser_download_url
                == format!(
                    "https://github.com/{repo}/releases/download/{tag}/{}",
                    file.name
                ),
        "공식 Git 배포 주소와 파일명을 확인할 수 없습니다."
    );
    Ok(file)
}

fn verify(file: &Asset, archive: &[u8]) -> Result<()> {
    let digest = format!("sha256:{:x}", Sha256::digest(archive));
    ensure!(
        file.digest.as_deref() == Some(&digest),
        "Git 배포 파일의 SHA-256이 공식 릴리스와 다릅니다."
    );
    Ok(())
}

fn install(
    tools: &Path,
    dest: &Path,
    fetch: impl Fn(&Path, &str, &str, &str) -> Result<()>,
) -> Result<()> {
    let stage = tools.join(format!(".git-install-{}", std::process::id()));
    fs::create_dir(&stage)?;
    let result = (|| {
        let file = find(&stage, env::consts::OS, env::consts::ARCH, &fetch)?;
        fetch(&stage, &file.browser_download_url, &file.name, "268435456")?;
        verify(&file, &fs::read(stage.join(&file.name))?)?;
        let extracted = download::unpack(&stage, &file.name, "git")?;
        Git::portable(&extracted)?;
        ensure!(!dest.try_exists()?, "기존 Git 폴더를 덮어쓰지 않습니다.");
        fs::rename(extracted, dest)?;
        Ok(())
    })();
    let _ = fs::remove_dir_all(stage);
    result
}

#[derive(Clone, Debug)]
pub(crate) struct Git {
    pub(super) exe: PathBuf,
    root: Option<PathBuf>,
}

impl Git {
    pub(super) fn system(exe: PathBuf) -> Self {
        Self { exe, root: None }
    }

    pub fn ensure(tools: &Path, search: &OsStr, offline: bool) -> Result<Self> {
        let name = format!("git{}", env::consts::EXE_SUFFIX);
        let dest = tools.join(".git-bin");
        for dir in env::split_paths(search) {
            let exe = dir.join(&name);
            if !python::from_path(&exe, None) || exe.starts_with(&dest) {
                continue;
            }
            // Avoid prompting macOS to install the command line developer tools.
            #[cfg(target_os = "macos")]
            if exe
                .canonicalize()
                .is_ok_and(|p| p == Path::new("/usr/bin/git"))
                && !Command::new("/usr/bin/xcode-select")
                    .arg("-p")
                    .output()
                    .is_ok_and(|o| o.status.success())
            {
                continue;
            }
            let git = Self::system(exe);
            if git.version().is_ok() {
                return Ok(git);
            }
        }
        ensure!(tools.is_absolute(), "앱 전용 도구 경로를 확인하세요.");
        check_path(tools)?;
        check_path(&dest)?;
        if !dest.try_exists()? {
            ensure!(
                !offline,
                "UV_OFFLINE이 설정되어 Git을 받을 수 없습니다. 온라인에서 원고 도구를 먼저 준비하세요."
            );
            fs::create_dir_all(tools)?;
            install(tools, &dest, download::fetch)
                .context("앱 전용 Git을 설치하지 못했습니다")
                .map_err(|e| download::advise(e, "Git", "https://git-scm.com/downloads"))?;
        }
        Self::portable(&dest)
    }

    fn portable(root: &Path) -> Result<Self> {
        check_path(root)?;
        let exe = root.join(if cfg!(windows) {
            "cmd/git.exe"
        } else {
            "bin/git"
        });
        check_path(&exe)?;
        let helpers = root.join(HELPERS);
        check_path(&helpers)?;
        ensure!(
            exe.is_file()
                && helpers
                    .join(format!("git-remote-https{}", env::consts::EXE_SUFFIX))
                    .is_file(),
            ".git-bin의 Git 실행 파일과 HTTPS 도우미를 확인하세요."
        );
        check_links(&root.canonicalize()?, root)?;
        let git = Self {
            exe,
            root: Some(root.to_owned()),
        };
        git.version()?;
        Ok(git)
    }

    // Agent and script subprocesses need the same Git and HTTPS transport as clone/fetch.
    pub fn environment(&self, mut dirs: Vec<PathBuf>) -> Vec<(&'static str, OsString)> {
        dirs.push(self.exe.parent().unwrap().to_owned());
        dirs.extend(env::split_paths(&env::var_os("PATH").unwrap_or_default()));
        let mut vars = vec![("PATH", env::join_paths(dirs).unwrap_or_default())];
        if cfg!(windows) {
            vars.push(("NoDefaultCurrentDirectoryInExePath", "1".into()));
        }
        if let Some(root) = &self.root {
            vars.push(("GIT_EXEC_PATH", root.join(HELPERS).into()));
            if cfg!(windows) {
                return vars;
            }
            vars.push((
                "GIT_TEMPLATE_DIR",
                root.join("share/git-core/templates").into(),
            ));
            vars.push(("GIT_CONFIG_SYSTEM", root.join("etc/gitconfig").into()));
            if cfg!(target_os = "linux") {
                vars.push(("PREFIX", root.as_os_str().to_owned()));
                if env::var_os("GIT_SSL_CAINFO").is_none() && root.join("ssl/cacert.pem").is_file()
                {
                    vars.push(("GIT_SSL_CAINFO", root.join("ssl/cacert.pem").into()));
                }
            }
        }
        vars
    }

    pub fn run(&self, dir: &Path, args: &[&str]) -> Result<String> {
        let mut cmd = no_window(Command::new(&self.exe));
        // A calling shell may itself be in the middle of a Git operation.
        for key in [
            "GIT_DIR",
            "GIT_COMMON_DIR",
            "GIT_WORK_TREE",
            "GIT_INDEX_FILE",
            "GIT_OBJECT_DIRECTORY",
            "GIT_ALTERNATE_OBJECT_DIRECTORIES",
            "GIT_SHALLOW_FILE",
            "GIT_NAMESPACE",
            "GIT_EXEC_PATH",
            "GIT_TEMPLATE_DIR",
            "GIT_SSL_NO_VERIFY",
            "GIT_CONFIG_COUNT",
        ] {
            cmd.env_remove(key);
        }
        cmd.current_dir(dir)
            .envs(self.environment(vec![]))
            .env("GIT_TERMINAL_PROMPT", "0")
            .env(
                "GIT_CONFIG_GLOBAL",
                if cfg!(windows) { "NUL" } else { "/dev/null" },
            )
            .args([
                "-c",
                "credential.helper=",
                "-c",
                "core.hooksPath=/dev/null",
                "-c",
                "core.fsmonitor=false",
            ])
            .args(args);
        run(&mut cmd).with_context(|| format!("git {} 실패", args.join(" ")))
    }

    pub fn version(&self) -> Result<String> {
        let version = self.run(self.exe.parent().unwrap(), &["--version"])?;
        ensure!(
            version.starts_with("git version "),
            "Git 버전을 확인할 수 없습니다."
        );
        Ok(version.trim().to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::research::tests::test_folder;

    fn release(repo: &str, tag: &str, name: &str) -> Release {
        Release {
            tag_name: tag.into(),
            draft: false,
            prerelease: false,
            assets: vec![Asset {
                name: name.into(),
                browser_download_url: format!(
                    "https://github.com/{repo}/releases/download/{tag}/{name}"
                ),
                digest: Some(format!("sha256:{:x}", Sha256::digest(b"tested"))),
            }],
        }
    }

    #[test]
    fn only_matching_official_git_archives_are_accepted() -> Result<()> {
        for (repo, os, arch, tag, name) in [
            (
                WINDOWS,
                "windows",
                "x86_64",
                "v2.3.4.windows.2",
                "MinGit-2.3.4.2-64-bit.zip",
            ),
            (
                WINDOWS,
                "windows",
                "aarch64",
                "v2.3.4.windows.1",
                "MinGit-2.3.4-arm64.zip",
            ),
            (
                UNIX,
                "linux",
                "x86_64",
                "v2.3.4-1",
                "dugite-native-v2.3.4-abcdef0-ubuntu-x64.tar.gz",
            ),
            (
                UNIX,
                "macos",
                "aarch64",
                "v2.3.4-1",
                "dugite-native-v2.3.4-abcdef0-macOS-arm64.tar.gz",
            ),
        ] {
            let file = asset(release(repo, tag, name), os, arch)?;
            verify(&file, b"tested")?;
            assert!(verify(&file, b"other").is_err());
            assert!(asset(release("other/repo", tag, name), os, arch).is_err());
            let mut preview = release(repo, tag, name);
            preview.prerelease = true;
            assert!(asset(preview, os, arch).is_err());
        }
        let other = release(
            WINDOWS,
            "v2.3.4.windows.2",
            "MinGit-2.3.4.2-busybox-64-bit.zip",
        );
        assert!(asset(other, "windows", "x86_64").is_err());
        Ok(())
    }

    /// The published format of both lists, with the checksum of `b"tested"`.
    fn list(os: &str, url: &str, name: &str) -> String {
        let checksum = format!("{:x}", Sha256::digest(b"tested"));
        if os == "windows" {
            serde_json::json!({"git": {"version": "v2.3.4", "files": [
                {"platform": "windows", "arch": "amd64", "filename": name,
                 "url": url, "checksum": checksum}]},
                "git-lfs": {"version": "v3.8.1", "files": []}})
        } else {
            serde_json::json!({"linux-x64": {"name": name, "url": url, "checksum": checksum}})
        }
        .to_string()
    }

    #[test]
    fn a_refused_api_uses_the_other_official_list_with_the_same_checks() -> Result<()> {
        use download::{Failure, Refusal};
        let stage = test_folder("git-list");
        let refused = |reason| -> Result<()> { Err(Refusal::new("api.github.com", reason).into()) };
        for (os, repo, tag, name) in [
            (
                "windows",
                WINDOWS,
                "v2.3.4.windows.1",
                "MinGit-2.3.4-64-bit.zip",
            ),
            (
                "linux",
                UNIX,
                "v2.3.4-1",
                "dugite-native-v2.3.4-abcdef0-ubuntu-x64.tar.gz",
            ),
        ] {
            let url = format!("https://github.com/{repo}/releases/download/{tag}/{name}");
            let from = |data: String| {
                find(&stage, os, "x86_64", move |dir, url, name, _| {
                    if url.starts_with("https://api.github.com/") {
                        return refused(Failure::Limited(Some(25)));
                    }
                    assert_eq!(
                        url,
                        if os == "windows" {
                            WINDOWS_LIST
                        } else {
                            UNIX_LIST
                        }
                    );
                    Ok(fs::write(dir.join(name), &data)?)
                })
            };
            let file = from(list(os, &url, name))?;
            assert_eq!(file.browser_download_url, url);
            verify(&file, b"tested")?;
            assert!(verify(&file, b"other").is_err());
            for (url, name) in [
                (url.replace(repo, "other/repo"), name.to_owned()),
                (url.replace("https:", "http:"), name.to_owned()),
                (url.replace(tag, "v2.3.5-rc1"), name.to_owned()),
                (url.clone(), name.replace("2.3.4", "2.3.3")),
            ] {
                assert!(from(list(os, &url, &name)).is_err(), "{url} {name}");
            }
            assert!(from("{}".into()).is_err());
        }

        // Both reasons are shown, and the limit still tells when to retry.
        let error = find(&stage, "windows", "x86_64", |_, url, _, _| {
            refused(if url.starts_with("https://api.github.com/") {
                Failure::Limited(Some(25))
            } else {
                Failure::Refused(403)
            })
        })
        .err()
        .unwrap();
        let text = format!(
            "{:#}",
            download::advise(error, "Git", "https://git-scm.com")
        );
        for part in ["HTTP 403", "약 25분 뒤", "직접 설치"] {
            assert!(text.contains(part), "{text}");
        }

        // An answer that fails a check is not replaced by the other source.
        let result = find(&stage, "windows", "x86_64", |dir, url, name, _| {
            assert!(url.starts_with("https://api.github.com/"), "used the list");
            let release = r#"{"tag_name":"v2.3.4.windows.1","draft":false,"prerelease":false,
                "assets":[{"name":"MinGit-2.3.4-64-bit.zip","digest":null,
                "browser_download_url":"https://example.org/MinGit-2.3.4-64-bit.zip"}]}"#;
            Ok(fs::write(dir.join(name), release)?)
        });
        assert!(result.is_err());
        fs::remove_dir_all(stage)?;
        Ok(())
    }

    #[test]
    #[ignore = "downloads portable Git in a temporary folder without the release API"]
    fn fresh_git_without_the_release_api() -> Result<()> {
        use download::{Failure, Refusal};
        let tools = test_folder("git-fresh");
        let dest = tools.join(".git-bin");
        let fetch = |dir: &Path, url: &str, name: &str, limit: &str| {
            if url.starts_with("https://api.github.com/") {
                return Err(Refusal::new("api.github.com", Failure::Limited(None)).into());
            }
            download::fetch(dir, url, name, limit)
        };
        // The current lists name a file for every supported computer.
        let lists = test_folder("git-lists");
        for os in ["windows", "macos", "linux"] {
            for arch in ["x86_64", "aarch64"] {
                println!("{}", find(&lists, os, arch, fetch)?.browser_download_url);
            }
        }
        fs::remove_dir_all(lists)?;
        install(&tools, &dest, fetch)?;
        let git = Git::portable(&dest)?;
        println!("{} · {}", git.version()?, git.exe.display());
        assert_eq!(fs::read_dir(&tools)?.count(), 1);
        fs::remove_dir_all(tools)?;
        Ok(())
    }

    #[test]
    fn offline_and_occupied_folders_do_not_trigger_installation() -> Result<()> {
        let root = test_folder("git");
        let dest = root.join(".git-bin");
        let path = OsStr::new("");
        assert!(Git::ensure(&root, path, true).is_err());
        assert!(!dest.exists());
        fs::create_dir(&dest)?;
        fs::write(dest.join("keep"), "untouched")?;
        assert!(Git::ensure(&root, path, false).is_err());
        assert_eq!(fs::read(dest.join("keep"))?, b"untouched");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("keep", dest.join("internal"))?;
            check_links(&dest.canonicalize()?, &dest)?;
            std::os::unix::fs::symlink("..", dest.join("escape"))?;
            assert!(check_links(&dest.canonicalize()?, &dest).is_err());
        }
        fs::remove_dir_all(&root)?;
        Ok(())
    }
}
