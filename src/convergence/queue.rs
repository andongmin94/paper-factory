//! A batch is local to the folder the user selects. Recompute the entire decision
//! path before opening the table in a new draft, including newly created batches.
use std::{fs, path::Path};

use anyhow::{Context as _, Result, ensure};
use serde::Deserialize;
use sha2::{Digest as _, Sha256};

use super::Model;
use crate::research::{Script, Tool, checked_output};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    Rate,
    Change,
    Input,
}

impl Order {
    fn key(self) -> &'static str {
        match self {
            Self::Rate => "rate",
            Self::Change => "change",
            Self::Input => "input",
        }
    }
}

#[derive(Deserialize)]
struct Receipt {
    verified: bool,
    file_sha256: String,
    record_sha256: String,
    count: usize,
    retried: usize,
    elapsed_ns: u64,
    extra_ns: u64,
    markdown: Option<String>,
}

impl Receipt {
    fn check(&self, file: &Path, verify: bool) -> Result<()> {
        ensure!(
            self.verified == verify
                && self.count > 0
                && self.retried <= self.count
                && self.elapsed_ns >= self.extra_ns
                && self.markdown.is_some() == verify
                && self.record_sha256.len() == 64
                && self.record_sha256.bytes().all(|c| c.is_ascii_hexdigit()),
            "묶음 검산 수, 소요 시간 또는 확인 상태가 다릅니다."
        );
        ensure!(
            file.is_file()
                && !file.is_symlink()
                && self.file_sha256 == format!("{:x}", Sha256::digest(fs::read(file)?)),
            "묶음 검산 기록이 바뀌었습니다. 원고를 열지 않았습니다."
        );
        Ok(())
    }
}

pub fn seconds(value: &str) -> Result<f64> {
    let seconds = value
        .trim()
        .parse::<f64>()
        .context("추가 검산에 쓸 시간을 초로 입력하세요. 첫 검산만 하려면 0을 입력하세요.")?;
    ensure!(
        seconds.is_finite() && seconds >= 0. && seconds * 1e9 < u64::MAX as f64,
        "검산에 쓸 수 있는 초 단위 값을 확인하세요."
    );
    Ok(seconds)
}

pub fn verified_table(
    tool: &Tool,
    project: &Path,
    folder: &Path,
    model: Model,
    run: Option<(f64, Order)>,
) -> Result<String> {
    let file = folder.join("basis-queue.json");
    let fast = model == Model::ThreeBody && tool.fast_three_body_sha256.is_some();
    let invoke = |request: Option<(f64, Order)>| -> Result<Receipt> {
        let verify = request.is_none();
        let mut cmd = tool.script_with_kernel(project, Script::BasisQueue, !verify, fast)?;
        cmd.arg(if verify { "verify" } else { "run" })
            .arg(folder)
            .arg("--bodies")
            .arg(model.bodies().to_string());
        if let Some((seconds, order)) = request {
            cmd.arg("--budget-seconds")
                .arg(seconds.to_string())
                .arg("--order")
                .arg(order.key());
        }
        let reply: Receipt = serde_json::from_slice(&checked_output(&mut cmd)?)?;
        reply.check(&file, verify)?;
        Ok(reply)
    };
    let new = run.map(|request| invoke(Some(request))).transpose()?;
    let checked = invoke(None)?;
    if let Some(created) = new {
        ensure!(
            created.file_sha256 == checked.file_sha256
                && created.record_sha256 == checked.record_sha256,
            "실행한 결과와 대조한 기록이 다릅니다."
        );
    }
    let text = checked.markdown.context("검산한 표가 없습니다.")?;
    ensure!(
        text.contains(&checked.record_sha256),
        "원고 표와 검산 기록의 식별값이 다릅니다."
    );
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::research::tests::test_folder;

    #[test]
    fn only_a_verified_matching_file_can_supply_text() -> Result<()> {
        let folder = test_folder("budget-receipt");
        fs::create_dir_all(&folder)?;
        let path = folder.join("basis-queue.json");
        fs::write(&path, "original")?;
        let mut receipt = Receipt {
            verified: true,
            file_sha256: format!("{:x}", Sha256::digest(b"original")),
            record_sha256: "0".repeat(64),
            count: 3,
            retried: 1,
            elapsed_ns: 5,
            extra_ns: 4,
            markdown: Some("verified".into()),
        };
        receipt.check(&path, true)?;
        assert!(receipt.check(&path, false).is_err());
        receipt.retried = 4;
        assert!(receipt.check(&path, true).is_err());
        receipt.retried = 1;
        fs::write(&path, "changed")?;
        assert!(receipt.check(&path, true).is_err());
        for s in ["", "-1", "nan", "inf", "1e30", "0.5s"] {
            assert!(seconds(s).is_err());
        }
        assert_eq!(seconds(" 0.25 ")?, 0.25);
        assert_eq!(seconds("0")?, 0.);
        fs::remove_file(path)?;
        fs::remove_dir(folder)?;
        Ok(())
    }

    #[test]
    #[ignore = "requires THINK_TANK_ROOT and a fresh input folder in QUEUE_DIR"]
    fn local_batch_replay_opens_only_a_verified_table() -> Result<()> {
        let tool = Tool::select(std::env::var_os("THINK_TANK_ROOT").unwrap().into())?;
        let folder = std::path::PathBuf::from(std::env::var_os("QUEUE_DIR").unwrap());
        let model = match std::env::var("QUEUE_BODIES")?.as_str() {
            "2" => Model::TwoBody,
            "3" => Model::ThreeBody,
            _ => anyhow::bail!("choose 2 or 3"),
        };
        let order = match model {
            Model::TwoBody => Order::Change,
            Model::ThreeBody => Order::Rate,
        };
        let text = verified_table(&tool, &folder, &folder, model, Some((5., order)))?;
        ensure!(text.contains("경험적 구간") && text.contains("최종 판정"));
        ensure!(text.contains(&format!("`{}`", order.key())));
        ensure!(verified_table(&tool, &folder, &folder, model, Some((1., Order::Input))).is_err());
        ensure!(verified_table(&tool, &folder, &folder, model, None)? == text);
        println!(
            "{}",
            text.lines().skip(2).take(2).collect::<Vec<_>>().join(" ")
        );
        Ok(())
    }
}
