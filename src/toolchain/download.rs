//! HTTPS downloads and archive handling for app-owned command-line tools.
use std::{
    env, fmt, fs,
    path::{Component, Path, PathBuf},
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{Context as _, Result, bail, ensure};
use sha2::{Digest, Sha256};

use super::{no_window, run};

/// Why a server gave no file. A damaged or unexpected file is another error.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Failure {
    /// The connection failed or ended early, with the message from curl.
    Offline(String),
    /// The certificate was not accepted, with the message from curl.
    Untrusted(String),
    /// Too many requests, with the minutes to wait when the server gave them.
    Limited(Option<u64>),
    /// Any other HTTP status than success.
    Refused(u16),
    /// The proxy between this computer and the server refused.
    Proxy(u16),
}

#[derive(Debug)]
pub(super) struct Refusal {
    host: String,
    pub reason: Failure,
}

impl Refusal {
    pub fn new(host: &str, reason: Failure) -> Self {
        Self {
            host: host.to_owned(),
            reason,
        }
    }
}

impl std::error::Error for Refusal {}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let host = &self.host;
        match &self.reason {
            Failure::Offline(detail) => write!(
                f,
                "{host}에 연결하지 못했거나 연결이 끊겼습니다. 인터넷 연결을 확인한 뒤 다시 시도하세요. ({detail})"
            ),
            Failure::Untrusted(detail) => write!(
                f,
                "{host}의 보안 인증서를 확인하지 못했습니다. PC의 날짜와 시간, 회사나 학교의 보안 프로그램을 확인하세요. ({detail})"
            ),
            Failure::Limited(minutes) => {
                write!(
                    f,
                    "{host}의 요청 횟수 제한에 걸렸습니다. 인터넷 주소를 함께 쓰는 회사나 학교에서는 다른 사람의 요청도 합산됩니다. "
                )?;
                match minutes {
                    Some(minutes) => write!(f, "약 {minutes}분 뒤에 다시 시도하세요."),
                    None => write!(f, "몇 분 기다린 뒤 다시 시도하세요."),
                }
            }
            Failure::Refused(code @ 500..) => write!(
                f,
                "{host} 서버에 문제가 있습니다. 잠시 뒤에 다시 시도하세요. (HTTP {code})"
            ),
            Failure::Refused(code) => write!(
                f,
                "{host}에서 요청을 거부했습니다. 회사나 학교의 인터넷 차단을 확인하거나 나중에 다시 시도하세요. (HTTP {code})"
            ),
            Failure::Proxy(code) => write!(
                f,
                "프록시가 {host} 접속을 거부했습니다. 프록시 설정을 확인하거나 네트워크 관리자에게 문의하세요. (HTTP {code})"
            ),
        }
    }
}

pub(super) fn refusal(error: &anyhow::Error) -> Option<&Refusal> {
    error.chain().find_map(|cause| cause.downcast_ref())
}

/// Tell the user how to go on without this download. A program installed while
/// the app is open is not on its PATH yet.
pub(super) fn advise(error: anyhow::Error, name: &str, site: &str) -> anyhow::Error {
    match refusal(&error).map(|refusal| &refusal.reason) {
        None | Some(Failure::Offline(_)) => error,
        Some(_) => anyhow::anyhow!(
            "{error:#}\n기다리지 않으려면 {name} 공식 안내에 따라 직접 설치한 뒤 앱을 다시 시작하세요. {site}"
        ),
    }
}

fn asset() -> Result<(String, String)> {
    let arch = env::consts::ARCH;
    ensure!(
        matches!(arch, "x86_64" | "aarch64"),
        "이 CPU에서는 uv를 직접 준비하세요."
    );
    let target = match env::consts::OS {
        "windows" => return Ok((format!("uv-{arch}-pc-windows-msvc.zip"), "uv.exe".into())),
        "macos" => "apple-darwin",
        "linux" if cfg!(target_env = "musl") => "unknown-linux-musl",
        "linux" => "unknown-linux-gnu",
        _ => bail!("이 운영체제에서는 uv를 직접 준비하세요."),
    };
    let name = format!("uv-{arch}-{target}");
    Ok((format!("{name}.tar.gz"), format!("{name}/uv")))
}

pub(super) fn system_tool(name: &str, dir: &Path) -> Result<Command> {
    #[cfg(windows)]
    let bin =
        std::path::PathBuf::from(env::var_os("SystemRoot").context("SystemRoot")?).join("System32");
    #[cfg(not(windows))]
    let bin = Path::new("/usr/bin");
    let exe = bin.join(format!("{name}{}", env::consts::EXE_SUFFIX));
    ensure!(
        exe.is_absolute() && exe.is_file(),
        "도구를 받으려면 {}이 필요합니다.",
        exe.display()
    );
    let mut cmd = no_window(Command::new(exe));
    // GNU tar invokes gzip by name.
    #[cfg(not(windows))]
    cmd.env("PATH", "/usr/bin:/bin");
    cmd.current_dir(dir)
        .env_remove("TAR_OPTIONS")
        .env_remove("GZIP");
    Ok(cmd)
}

pub(super) fn fetch(dir: &Path, url: &str, name: &str, limit: &str) -> Result<()> {
    transfer(system_tool("curl", dir)?, dir, url, name, limit, "=https")
}

// Read the status here instead of --fail, which hides why a request was refused.
fn transfer(
    mut curl: Command,
    dir: &Path,
    url: &str,
    name: &str,
    limit: &str,
    protocol: &str,
) -> Result<()> {
    let output = curl
        .args([
            "--disable",
            "--silent",
            "--show-error",
            "--location",
            "--proto",
            protocol,
            "--proto-redir",
            protocol,
            "--connect-timeout",
            "20",
            "--max-time",
            "240",
            "--max-filesize",
            limit,
            "--dump-header",
            "-",
            "--write-out",
            "\n%{http_code} %{http_connect}",
            "--output",
            name,
        ])
        .arg(url)
        .output()
        .context("curl을 실행하지 못했습니다")?;
    let text = String::from_utf8_lossy(&output.stdout);
    let (headers, codes) = text.rsplit_once('\n').unwrap_or_default();
    let mut codes = codes.split(' ').map(|code| code.parse().unwrap_or(0));
    let (status, connect) = (codes.next().unwrap_or(0), codes.next().unwrap_or(0));
    if output.status.success() && status == 200 {
        return Ok(());
    }
    let file = dir.join(name);
    let limited = matches!(status, 403 | 429)
        && (status == 429
            || header(headers, "x-ratelimit-remaining") == Some("0")
            || header(headers, "retry-after").is_some()
            || fs::read(&file).is_ok_and(|body| {
                String::from_utf8_lossy(&body)
                    .to_lowercase()
                    .contains("rate limit")
            }));
    // Neither an error page nor part of a file may be taken for the download.
    if file.try_exists()? {
        fs::remove_file(&file)?;
    }
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    let reason = match (output.status.code(), status) {
        _ if limited => Failure::Limited(wait(headers)),
        (Some(0), _) | (_, 300..) => Failure::Refused(status),
        _ if connect >= 300 => Failure::Proxy(connect),
        (Some(5 | 6 | 7 | 16 | 18 | 28 | 52 | 55 | 56 | 92), _) => Failure::Offline(stderr),
        (Some(35 | 58 | 60 | 77), _) => Failure::Untrusted(stderr),
        _ => bail!("공식 배포 서버에서 도구를 받지 못했습니다. {stderr}"),
    };
    let host = url.split('/').nth(2).unwrap_or(url);
    Err(Refusal::new(host, reason).into())
}

/// A header of the last response. Redirects and proxies add earlier ones.
fn header<'a>(headers: &'a str, name: &str) -> Option<&'a str> {
    headers
        .lines()
        .rev()
        .take_while(|line| !line.starts_with("HTTP/"))
        .filter_map(|line| line.split_once(':'))
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.trim())
}

/// Minutes until a new request is allowed, rounded up.
fn wait(headers: &str) -> Option<u64> {
    let number = |name| header(headers, name)?.parse::<u64>().ok();
    let seconds = number("retry-after").or_else(|| {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
        // GitHub counts per hour. Another result means that a clock is wrong.
        number("x-ratelimit-reset")?
            .checked_sub(now)
            .filter(|seconds| *seconds <= 3660)
    })?;
    Some(seconds.div_ceil(60).max(1))
}

// dugite-native includes relative symlinks such as git-remote-https -> git-remote-http.
pub(super) fn check_links(root: &Path, dir: &Path) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let kind = entry.file_type()?;
        #[cfg(windows)]
        super::uv::check_path(&path)?;
        if kind.is_symlink() {
            ensure!(
                fs::read_link(&path)?.is_relative() && path.canonicalize()?.starts_with(root),
                "도구 설치 폴더 밖의 연결은 허용하지 않습니다."
            );
        } else if kind.is_dir() {
            check_links(root, &path)?;
        } else {
            ensure!(kind.is_file(), "잘못된 도구 설치 파일입니다.");
        }
    }
    Ok(())
}

pub(super) fn unpack(stage: &Path, name: &str, folder: &str) -> Result<PathBuf> {
    let files = run(system_tool("tar", stage)?.args(["-tf", name]))?;
    ensure!(
        files.lines().all(|name| !name.contains(['\\', ':'])
            && Path::new(name)
                .components()
                .all(|c| matches!(c, Component::CurDir | Component::Normal(_)))),
        "압축 파일 경로가 올바르지 않습니다."
    );
    let extracted = stage.join(folder);
    fs::create_dir(&extracted)?;
    run(system_tool("tar", stage)?.args(["-xf", name, "-C", folder]))
        .context("도구 배포 파일을 풀지 못했습니다")?;
    Ok(extracted)
}

fn verify(name: &str, archive: &[u8], checksum: &str) -> Result<()> {
    let digest = Sha256::digest(archive);
    ensure!(
        checksum
            .trim()
            .eq_ignore_ascii_case(&format!("{digest:x}  {name}")),
        "uv 파일 이름 또는 SHA-256이 공식 체크섬과 일치하지 않습니다."
    );
    Ok(())
}

pub(super) fn install(binary: &Path) -> Result<()> {
    let (name, member) = asset()?;
    let checksum = format!("{name}.sha256");
    let bin = binary.parent().context("uv 설치 경로를 확인하세요.")?;
    fs::create_dir_all(bin)?;
    let stage = bin.join(format!("install-{}", std::process::id()));
    fs::create_dir(&stage)?;
    let staged = stage.join(binary.file_name().unwrap());
    let result = (|| {
        let url = format!("https://github.com/astral-sh/uv/releases/latest/download/{name}");
        fetch(&stage, &format!("{url}.sha256"), &checksum, "1024")?;
        fetch(&stage, &url, &name, "268435456")?;
        verify(
            &name,
            &fs::read(stage.join(&name))?,
            &fs::read_to_string(stage.join(&checksum))?,
        )?;
        // Stream one member to our file. Ignore all paths and permissions in the archive.
        run(system_tool("tar", &stage)?
            .args([if cfg!(windows) { "-xOf" } else { "-xOzf" }, &name, &member])
            .stdout(fs::File::create_new(&staged)?))
        .context("uv 실행 파일을 꺼내지 못했습니다")?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            fs::set_permissions(&staged, fs::Permissions::from_mode(0o755))?;
        }
        // Publish atomically, even if another installer created the destination.
        fs::hard_link(&staged, binary)
            .context("기존 파일을 덮어쓰지 않습니다. .uv-bin 경로를 확인하세요.")
    })();
    for file in [stage.join(name), stage.join(checksum), staged] {
        let _ = fs::remove_file(file);
    }
    let _ = fs::remove_dir(stage);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksum_binds_the_archive_and_its_name() {
        let (name, _) = asset().unwrap();
        let sum = format!("{:x}  {name}\n", Sha256::digest(b"archive"));
        assert!(verify(&name, b"archive", &sum).is_ok());
        assert!(verify(&name, b"changed", &sum).is_err());
        assert!(verify("other.zip", b"archive", &sum).is_err());
        assert!(verify(&name, b"archive", "").is_err());
    }

    /// A server on this computer that gives each connection the next response.
    fn server(responses: Vec<String>) -> (String, std::thread::JoinHandle<()>) {
        use std::io::{Read as _, Write as _};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let thread = std::thread::spawn(move || {
            for response in responses {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    let mut byte = [0];
                    stream.read_exact(&mut byte).unwrap();
                    request.push(byte[0]);
                }
                stream.write_all(response.as_bytes()).unwrap();
            }
        });
        (address, thread)
    }

    fn reply(status: &str, headers: &str, body: &str) -> String {
        format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n{headers}\r\n{body}",
            body.len()
        )
    }

    /// Fetch with the real curl. Only the protocol differs from `fetch`.
    fn get(dir: &Path, address: &str) -> Result<()> {
        let mut curl = system_tool("curl", dir)?;
        curl.env("NO_PROXY", "127.0.0.1");
        let url = format!("http://{address}/file");
        transfer(curl, dir, &url, "file", "1024", "=http")
    }

    fn reason(result: Result<()>) -> Failure {
        let error = result.unwrap_err();
        refusal(&error).expect("a refusal").reason.clone()
    }

    #[test]
    fn a_refusal_a_limit_and_a_lost_connection_are_told_apart() -> Result<()> {
        let dir = crate::research::tests::test_folder("download");
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
        let limit =
            |reset: u64| format!("X-RateLimit-Remaining: 0\r\nx-ratelimit-reset: {reset}\r\n");
        for (status, headers, body, expected) in [
            // The primary limit of GitHub, then a wrong clock on this computer.
            (
                "403 Forbidden",
                limit(now + 1500),
                "",
                Failure::Limited(Some(25)),
            ),
            (
                "429 Too Many Requests",
                limit(now - 9000),
                "",
                Failure::Limited(None),
            ),
            // The secondary limit, with and without a time.
            (
                "403 Forbidden",
                "Retry-After: 61\r\n".into(),
                "",
                Failure::Limited(Some(2)),
            ),
            (
                "403 Forbidden",
                "X-RateLimit-Remaining: 41\r\n".into(),
                "You have exceeded a secondary rate limit.",
                Failure::Limited(None),
            ),
            (
                "403 Forbidden",
                "X-RateLimit-Remaining: 41\r\n".into(),
                "blocked",
                Failure::Refused(403),
            ),
            ("503 Unavailable", String::new(), "", Failure::Refused(503)),
            ("204 No Content", String::new(), "", Failure::Refused(204)),
        ] {
            let (address, thread) = server(vec![reply(status, &headers, body)]);
            assert_eq!(reason(get(&dir, &address)), expected, "{status} {headers}");
            assert!(!dir.join("file").exists(), "an error page was kept");
            thread.join().unwrap();
        }

        // The headers of a redirect do not describe the final response.
        let (address, thread) = server(vec![
            reply(
                "302 Found",
                "X-RateLimit-Remaining: 0\r\nLocation: /next\r\n",
                "",
            ),
            reply("403 Forbidden", "", ""),
        ]);
        assert_eq!(reason(get(&dir, &address)), Failure::Refused(403));
        thread.join().unwrap();

        // Cut off after a part of the file, then nothing listening at all.
        let (address, thread) = server(vec![
            "HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\npart".into(),
        ]);
        assert!(matches!(reason(get(&dir, &address)), Failure::Offline(_)));
        assert!(!dir.join("file").exists(), "a partial file was kept");
        thread.join().unwrap();
        assert!(matches!(reason(get(&dir, &address)), Failure::Offline(_)));

        let (address, thread) = server(vec![reply("403 Forbidden", "", "")]);
        let mut curl = system_tool("curl", &dir)?;
        curl.env_remove("NO_PROXY")
            .env_remove("no_proxy")
            .env("https_proxy", format!("http://{address}"));
        let url = "https://example.invalid/file";
        let result = transfer(curl, &dir, url, "file", "1024", "=https");
        assert_eq!(reason(result), Failure::Proxy(403));
        thread.join().unwrap();

        let (address, thread) = server(vec![reply("200 OK", "", "content")]);
        get(&dir, &address)?;
        assert_eq!(fs::read(dir.join("file"))?, b"content");
        thread.join().unwrap();
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn a_failed_download_says_what_to_do_next() {
        let text = |reason| {
            let error = anyhow::Error::from(Refusal::new("api.github.com", reason));
            let error = error.context("설치 실패");
            format!(
                "{:#}",
                advise(error, "Git", "https://git-scm.com/downloads")
            )
        };
        let limited = text(Failure::Limited(Some(25)));
        assert!(limited.contains("횟수 제한") && limited.contains("약 25분 뒤"));
        for message in [
            limited,
            text(Failure::Refused(403)),
            text(Failure::Proxy(403)),
        ] {
            assert!(message.starts_with("설치 실패: "), "{message}");
            assert!(message.contains("직접 설치한 뒤 앱을 다시 시작"));
            assert!(message.contains("https://git-scm.com/downloads"));
        }
        let offline = text(Failure::Offline("curl: (6)".into()));
        assert!(offline.contains("인터넷 연결을 확인") && !offline.contains("직접 설치"));
        // A checksum error must not send the user elsewhere.
        let other = advise(anyhow::anyhow!("SHA-256"), "Git", "https://git-scm.com");
        assert_eq!(other.to_string(), "SHA-256");
    }
}
