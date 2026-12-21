//! HTTPS downloads and archive handling for app-owned command-line tools.
use std::{
    env, fs,
    path::{Component, Path, PathBuf},
    process::Command,
};

use anyhow::{Context as _, Result, bail, ensure};
use sha2::{Digest, Sha256};

use super::{no_window, run};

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
    run(system_tool("curl", dir)?
        .args([
            "--disable",
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--connect-timeout",
            "20",
            "--max-time",
            "240",
            "--max-filesize",
            limit,
            "--output",
            name,
        ])
        .arg(url))
    .context("공식 배포 서버에서 도구를 받지 못했습니다")?;
    Ok(())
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
}
