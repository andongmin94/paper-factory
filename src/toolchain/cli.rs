//! Native vendor packages only. Preparing a CLI never starts a model or a login flow.
use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::Mutex,
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result, bail, ensure};
use serde::{Deserialize, Deserializer, de::Error as _};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::{download, no_window, uv::check_path};

const OPENAI: &str = "https://releases.openai.com/codex";
const ANTHROPIC: &str = "https://downloads.claude.ai/claude-code-releases";
const MAX_SIZE: &str = "805306368";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Engine {
    Claude,
    #[default]
    Codex,
}

/// A study names its agent only when it is Claude Code. Without a name it is Codex.
pub fn recorded<'de, D: Deserializer<'de>>(record: D) -> Result<Engine, D::Error> {
    match String::deserialize(record)?.as_str() {
        "claude" => Ok(Engine::Claude),
        other => Err(D::Error::custom(format!(
            "이 앱이 모르는 AI를 사용한 연구입니다. {other:?}"
        ))),
    }
}

fn version_number(text: &str) -> Result<&str> {
    let text = text.trim();
    ensure!(
        text.split('.').count() == 3
            && text
                .split('.')
                .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())),
        "공식 CLI의 정식 버전을 확인할 수 없습니다."
    );
    Ok(text)
}

fn platform(engine: Engine, os: &str, arch: &str) -> Result<String> {
    ensure!(
        matches!(arch, "x86_64" | "aarch64"),
        "지원하지 않는 CPU입니다."
    );
    let cpu = if arch == "x86_64" { "x64" } else { "arm64" };
    Ok(match (engine, os) {
        (Engine::Codex, "windows") => format!("{arch}-pc-windows-msvc"),
        (Engine::Codex, "macos") => format!("{arch}-apple-darwin"),
        (Engine::Codex, "linux") => format!("{arch}-unknown-linux-musl"),
        (Engine::Claude, "windows") => format!("win32-{cpu}"),
        (Engine::Claude, "macos") => format!("darwin-{cpu}"),
        (Engine::Claude, "linux") if cfg!(target_env = "musl") => format!("linux-{cpu}-musl"),
        (Engine::Claude, "linux") => format!("linux-{cpu}"),
        _ => bail!("지원하지 않는 운영체제입니다."),
    })
}

fn verify(file: &Path, expected: &str) -> Result<()> {
    let mut hash = Sha256::new();
    io::copy(&mut fs::File::open(file)?, &mut hash)?;
    ensure!(
        expected == format!("{:x}", hash.finalize()),
        "CLI의 SHA-256이 공식 배포 파일과 다릅니다."
    );
    Ok(())
}

fn codex_asset<'a>(release: &'a Value, target: &str) -> Result<(&'a str, &'a str, &'a str)> {
    let version = version_number(
        release["tag_name"]
            .as_str()
            .and_then(|tag| tag.strip_prefix("rust-v"))
            .context("Codex 버전을 확인할 수 없습니다.")?,
    )?;
    let name = format!("codex-package-{target}.tar.gz");
    let file = release["assets"]
        .as_array()
        .and_then(|files| files.iter().find(|f| f["name"] == name))
        .context("이 PC용 Codex 패키지가 없습니다.")?;
    let url = file["browser_download_url"]
        .as_str()
        .context("Codex 배포 주소가 없습니다.")?;
    ensure!(
        url == format!("{OPENAI}/releases/{version}/{name}"),
        "Codex 배포 주소를 확인하세요."
    );
    let sha = file["digest"]
        .as_str()
        .and_then(|d| d.strip_prefix("sha256:"))
        .context("Codex SHA-256이 없습니다.")?;
    Ok((version, url, sha))
}

fn download_codex(stage: &Path, target: &str) -> Result<String> {
    download::fetch(
        stage,
        &format!("{OPENAI}/channels/latest"),
        "latest",
        "2097152",
    )?;
    let release = serde_json::from_slice(&fs::read(stage.join("latest"))?)?;
    let (version, url, sha) = codex_asset(&release, target)?;
    download::fetch(stage, url, "codex.tar.gz", MAX_SIZE)?;
    verify(&stage.join("codex.tar.gz"), sha)?;
    // Keep ripgrep, the sandbox and the other executables beside the entry point.
    let dir = download::unpack(stage, "codex.tar.gz", "package")?;
    download::check_links(&dir.canonicalize()?, &dir)?;
    Ok(version.to_owned())
}

fn download_claude(stage: &Path, target: &str) -> Result<String> {
    download::fetch(stage, &format!("{ANTHROPIC}/latest"), "latest", "1024")?;
    let latest = fs::read_to_string(stage.join("latest"))?;
    let version = version_number(&latest)?;
    let url = format!("{ANTHROPIC}/{version}");
    download::fetch(
        stage,
        &format!("{url}/manifest.json"),
        "manifest.json",
        "2097152",
    )?;
    let manifest: Value = serde_json::from_slice(&fs::read(stage.join("manifest.json"))?)?;
    let entry = &manifest["platforms"][target];
    let name = Engine::Claude.binary();
    ensure!(
        manifest["version"] == version && entry["binary"] == name,
        "이 PC용 Claude Code가 없습니다."
    );
    let checksum = entry["checksum"]
        .as_str()
        .context("Claude Code SHA-256이 없습니다.")?;
    let dir = stage.join("package/bin");
    fs::create_dir_all(&dir)?;
    download::fetch(&dir, &format!("{url}/{target}/{name}"), &name, MAX_SIZE)?;
    let file = dir.join(name);
    ensure!(
        entry["size"].as_u64() == Some(file.metadata()?.len()),
        "Claude Code 파일 크기가 다릅니다."
    );
    verify(&file, checksum)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(file, fs::Permissions::from_mode(0o755))?;
    }
    Ok(version.to_owned())
}

impl Engine {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
        }
    }

    /// The Think Tank option that lets a research command use this agent.
    pub fn consent(self) -> &'static str {
        match self {
            Self::Claude => "--allow-claude",
            Self::Codex => "--allow-codex",
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
        }
    }

    pub fn binary(self) -> String {
        format!("{}{}", self.id(), env::consts::EXE_SUFFIX)
    }

    pub fn cached(self, tools: &Path) -> PathBuf {
        tools
            .join(".agent-bin")
            .join(self.id())
            .join("bin")
            .join(self.binary())
    }

    fn executable(self, root: &Path) -> Result<PathBuf> {
        let bin = root.join("bin");
        let exe = bin.join(self.binary());
        for path in [root, &bin, &exe] {
            check_path(path)?;
        }
        ensure!(
            exe.is_file(),
            "{} 폴더에 실행 파일이 없습니다. 기존 파일은 보존했습니다.",
            root.display()
        );
        Ok(exe)
    }

    pub fn local(self, tools: &Path, offline: bool, test_home: Option<&Path>) -> Result<PathBuf> {
        static CODEX: Mutex<()> = Mutex::new(());
        static CLAUDE: Mutex<()> = Mutex::new(());
        let _lock = match self {
            Self::Codex => &CODEX,
            Self::Claude => &CLAUDE,
        }
        .lock()
        .map_err(|_| anyhow::anyhow!("CLI 설치 상태를 확인하세요."))?;
        let base = tools.join(".agent-bin");
        let dest = base.join(self.id());
        ensure!(tools.is_absolute(), "앱 전용 도구 폴더가 필요합니다.");
        for dir in [tools, &base, &dest] {
            check_path(dir)?;
        }
        if dest.try_exists()? {
            let exe = self.executable(&dest)?;
            self.version(&exe, test_home)?;
            return Ok(exe);
        }
        ensure!(
            !offline,
            "UV_OFFLINE이 설정되어 {}를 받을 수 없습니다. 온라인에서 먼저 설치하세요.",
            self.name()
        );
        let target = platform(self, env::consts::OS, env::consts::ARCH)?;
        fs::create_dir_all(&base)?;
        let stage = base.join(format!(".{}-{}", self.id(), std::process::id()));
        fs::create_dir(&stage)?;
        let result = (|| {
            let version = match self {
                Self::Codex => download_codex(&stage, &target)?,
                Self::Claude => download_claude(&stage, &target)?,
            };
            let package = stage.join("package");
            let exe = self.executable(&package)?;
            ensure!(
                self.version(&exe, test_home)? == version,
                "{} 설치 버전이 다릅니다.",
                self.name()
            );
            ensure!(!dest.try_exists()?, "기존 CLI를 덮어쓰지 않습니다.");
            fs::rename(package, &dest)?;
            self.executable(&dest)
        })();
        let _ = fs::remove_dir_all(&stage);
        let site = match self {
            Self::Codex => "https://developers.openai.com/codex/cli",
            Self::Claude => "https://code.claude.com/docs/en/setup",
        };
        result
            .with_context(|| format!("{} 전용 설치를 완료하지 못했습니다", self.name()))
            .map_err(|e| download::advise(e, self.name(), site))
    }

    pub fn version(self, exe: &Path, test_home: Option<&Path>) -> Result<String> {
        let mut cmd = Command::new(exe);
        if let Some(home) = test_home {
            // Do not inherit the developer's CLI credentials or discover Node in the install test.
            cmd.env_clear();
            for key in [
                "SystemRoot",
                "SystemDrive",
                "WINDIR",
                "COMSPEC",
                "PATHEXT",
                "LANG",
            ] {
                if let Some(value) = env::var_os(key) {
                    cmd.env(key, value);
                }
            }
            for key in [
                "HOME",
                "USERPROFILE",
                "LOCALAPPDATA",
                "APPDATA",
                "TMP",
                "TEMP",
                "TMPDIR",
            ] {
                cmd.env(key, home);
            }
            cmd.env("PATH", home)
                .env("CODEX_HOME", home.join(".codex"))
                .env("CLAUDE_CONFIG_DIR", home.join(".claude"));
        }
        let output = probe(cmd, &["--version"])?;
        let text = String::from_utf8_lossy(&output.stdout);
        let version = match self {
            Self::Codex => text
                .trim()
                .strip_prefix("codex-cli ")
                .or_else(|| text.trim().strip_prefix("codex ")),
            Self::Claude => text.trim().strip_suffix(" (Claude Code)"),
        };
        let version = version
            .filter(|_| output.status.success())
            .with_context(|| {
                format!(
                    "{} --version 응답을 확인하세요. {}",
                    self.name(),
                    exe.display()
                )
            })?;
        version_number(version.split('-').next().unwrap())?;
        Ok(version.to_owned())
    }

    pub fn check_login(self, exe: &Path) -> Result<()> {
        let args = match self {
            Self::Codex => ["login", "status"],
            Self::Claude => ["auth", "status"],
        };
        // Never log status output. It may include account details.
        let status = probe(Command::new(exe), &args).with_context(|| {
            format!(
                "{} 로그인 상태를 확인하지 못했습니다. {}",
                self.name(),
                exe.display()
            )
        })?;
        ensure!(
            status.status.success() && self.accepts(&status.stdout, &status.stderr),
            "{} 로그인이 필요합니다. 터미널에서 아래 명령으로 로그인한 뒤 다시 실행하세요.\n{}",
            self.name(),
            self.login_command(exe)
        );
        Ok(())
    }

    fn accepts(self, stdout: &[u8], stderr: &[u8]) -> bool {
        match self {
            Self::Codex => [stdout, stderr].iter().any(|v| {
                String::from_utf8_lossy(v)
                    .to_ascii_lowercase()
                    .contains("chatgpt")
            }),
            Self::Claude => serde_json::from_slice::<Value>(stdout)
                .is_ok_and(|v| v["loggedIn"] == true && v["authMethod"] == "claude.ai"),
        }
    }

    fn login_command(self, exe: &Path) -> String {
        let path = exe.to_string_lossy();
        let args = match self {
            Self::Codex => "login",
            Self::Claude => "auth login",
        };
        if cfg!(windows) {
            format!("& '{}' {args}", path.replace('\'', "''"))
        } else {
            format!("'{}' {args}", path.replace('\'', "'\\''"))
        }
    }
}

// Limit provider settings to the existing interactive account. Never persist them.
pub(crate) fn account_only(cmd: &mut Command) {
    for key in [
        "OPENAI_API_KEY",
        "CODEX_API_KEY",
        "OPENAI_BASE_URL",
        "OPENAI_API_BASE",
        "ANTHROPIC_API_KEY",
        "ANTHROPIC_AUTH_TOKEN",
        "ANTHROPIC_BASE_URL",
        "CLAUDE_CODE_OAUTH_TOKEN",
        "CLAUDE_CODE_USE_BEDROCK",
        "CLAUDE_CODE_USE_VERTEX",
        "CLAUDE_CODE_USE_FOUNDRY",
    ] {
        cmd.env_remove(key);
    }
    cmd.env("DISABLE_AUTOUPDATER", "1")
        .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1");
}

fn probe(cmd: Command, args: &[&str]) -> Result<Output> {
    let mut cmd = no_window(cmd);
    account_only(&mut cmd);
    let dir = Path::new(cmd.get_program())
        .parent()
        .context("CLI 폴더를 찾지 못했습니다.")?
        .to_owned();
    let mut child = cmd
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("CLI를 실행할 수 없습니다.")?;
    let started = Instant::now();
    while child.try_wait()?.is_none() {
        if started.elapsed() >= Duration::from_secs(30) {
            let _ = child.kill();
            let _ = child.wait();
            bail!("CLI 확인 시간이 초과됐습니다.");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(child.wait_with_output()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::research::tests::test_folder;
    use serde_json::json;

    #[test]
    fn packages_are_bound_to_the_version_and_vendor() -> Result<()> {
        let target = platform(Engine::Codex, "linux", "aarch64")?;
        assert_eq!(target, "aarch64-unknown-linux-musl");
        assert_eq!(platform(Engine::Claude, "windows", "x86_64")?, "win32-x64");
        assert_eq!(
            platform(Engine::Claude, "macos", "aarch64")?,
            "darwin-arm64"
        );
        let name = format!("codex-package-{target}.tar.gz");
        let mut release = json!({"tag_name":"rust-v1.2.3","assets":[{
            "name":name, "browser_download_url":format!("{OPENAI}/releases/1.2.3/{name}"), "digest":"sha256:digest"
        }]});
        assert_eq!(codex_asset(&release, &target)?.0, "1.2.3");
        release["assets"][0]["browser_download_url"] = json!("https://wrong.invalid/file");
        assert!(codex_asset(&release, &target).is_err());
        for invalid in ["1.2", "../1.2.3", "1.2.3-rc"] {
            assert!(version_number(invalid).is_err());
        }
        let root = test_folder("agent-conflict");
        let dir = root.join(".agent-bin/claude");
        fs::create_dir_all(&dir)?;
        let keep = dir.join("keep");
        fs::write(&keep, b"keep")?;
        assert!(Engine::Claude.local(&root, false, None).is_err());
        assert!(Engine::Codex.local(&root, true, None).is_err());
        assert!(verify(&keep, "incorrect").is_err());
        assert_eq!(fs::read(&keep)?, b"keep");
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn user_login_only() {
        assert!(Engine::Codex.accepts(b"", b"Logged in using ChatGPT"));
        assert!(!Engine::Codex.accepts(b"Logged in using an API key", b""));
        assert!(Engine::Claude.accepts(br#"{"loggedIn":true,"authMethod":"claude.ai"}"#, b""));
        assert!(!Engine::Claude.accepts(br#"{"loggedIn":true,"authMethod":"api_key"}"#, b""));
        assert!(!Engine::Claude.accepts(br#"{"loggedIn":false}"#, b""));
        let path = Path::new("local folder/claude");
        assert!(Engine::Claude.login_command(path).ends_with(" auth login"));
        assert!(
            Engine::Codex
                .login_command(Path::new("local folder/codex"))
                .ends_with(" login")
        );
        let mut cmd = Command::new("unused");
        account_only(&mut cmd);
        assert!(
            cmd.get_envs()
                .any(|(key, value)| key == "OPENAI_API_KEY" && value.is_none())
        );
    }

    #[test]
    #[ignore = "downloads the official native CLIs and runs only --version"]
    fn fresh_vendor_clis() -> Result<()> {
        ensure!(
            !super::super::uv::offline(),
            "첫 설치 검사는 인터넷 연결이 필요합니다."
        );
        let root = test_folder("cli");
        let tools = root.join("앱 도구");
        let home = root.join("home");
        fs::create_dir(&home)?;
        for engine in [Engine::Codex, Engine::Claude] {
            assert!(engine.local(&tools, true, Some(&home)).is_err());
            let exe = engine.local(&tools, false, Some(&home))?;
            assert_eq!(exe, engine.cached(&tools));
            if engine == Engine::Codex {
                let package = tools.join(".agent-bin/codex");
                assert!(package.join("codex-package.json").is_file());
                let helper = |name: &str| {
                    package
                        .join(format!("{name}{}", env::consts::EXE_SUFFIX))
                        .is_file()
                };
                assert!(helper("bin/codex-code-mode-host") && helper("codex-path/rg"));
                #[cfg(windows)]
                assert!(
                    helper("codex-resources/codex-command-runner")
                        && helper("codex-resources/codex-windows-sandbox-setup")
                );
                assert!(!tools.join(".agent-bin/claude").exists());
            }
            let version = engine.version(&exe, Some(&home))?;
            let cached = engine.local(&tools, true, Some(&home))?;
            assert_eq!(exe, cached);
            println!(
                "{} {} · {} · offline reuse OK",
                engine.name(),
                version,
                exe.display()
            );
        }
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
