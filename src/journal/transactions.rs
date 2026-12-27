//! A single inline Transactions manuscript. Portal metadata remains local.
use super::{State, hash, read_figure, save_new, typeset};
use anyhow::{Context as _, Result, ensure};
use serde_json::{Value, json};
use std::{fs, path::Path, sync::Arc};

pub(super) fn preflight(bytes: &[u8], profile: &Value) -> Result<usize> {
    let min = profile["min_pages"].as_u64().context("최소 쪽수 누락")?;
    let max = profile["max_pages"].as_u64().context("최대 쪽수 누락")?;
    let limit = profile["max_bytes"].as_u64().context("용량 제한 누락")?;
    // Only called with the output of this app's isolated Tectonic build.
    ensure!(
        bytes.len() as u64 <= limit
            && bytes.starts_with(b"%PDF-")
            && !bytes.windows(8).any(|s| s == b"/Encrypt"),
        "PDF 용량 또는 암호화 설정을 확인하세요."
    );
    let pdf = hayro::hayro_syntax::Pdf::new(Arc::new(bytes.to_vec()))
        .map_err(|_| anyhow::anyhow!("PDF 구조 오류"))?;
    let pages = pdf.pages();
    let n = pages.iter().count();
    ensure!(
        (min..=max).contains(&(n as u64)),
        "{n}쪽입니다. 허용 범위 {min}~{max}쪽을 확인하세요."
    );
    for page in pages.iter() {
        let (w, h) = page.render_dimensions();
        ensure!(
            (w - 612.0).abs() < 1.0 && (h - 792.0).abs() < 1.0,
            "미국 Letter 용지를 확인하세요."
        );
    }
    Ok(n)
}

fn private_record(
    base: &str,
    tex: &[u8],
    pdf: &[u8],
    portal: &[u8],
    figure: Option<&str>,
) -> Value {
    json!({"base":base,"paper.tex":hash(tex),"paper.pdf":hash(pdf),"metadata.md":hash(portal),"Fig1.png":figure})
}

pub(super) fn prepare(state: &mut State, stage: &str, dir: &Path) -> Result<()> {
    let profile = state
        .details
        .get("transactions")
        .context("투고 규정 누락")?;
    let base = &state.files["paper.tex"];
    let figure = state.files.get("Fig1.png").map(String::as_str);
    let destination = dir.join("preparation");
    if state.pdf_verified {
        let pages = preflight(&fs::read(dir.join("paper.pdf"))?, profile)?;
        state.notes.push(format!(
            "익명 PDF · {pages}쪽 · Letter 용지, 용량, 암호화 점검 완료"
        ));
    }
    if stage == "sensor-prepare" {
        ensure!(
            state.pdf_verified && state.current_code && !destination.try_exists()?,
            "기존 저자본을 덮어쓸 수 없습니다. 익명 PDF와 분석 기록도 확인하세요."
        );
        let material = state
            .author_material
            .take()
            .context("개인용 입력 정보 누락")?;
        let portal = material.portal.context("학술지 입력표 누락")?;
        ensure!(
            material.draft
                && !material.pending.is_empty()
                && material.cover.is_empty()
                && !portal.trim().is_empty(),
            "저자 확인이 필요한 내부 초안이어야 합니다."
        );
        let image = read_figure(dir, figure)?;
        let tex = material.paper.as_bytes();
        let pdf = typeset(tex, false, image.as_deref())?;
        preflight(&pdf, profile)?;
        let record = private_record(base, tex, &pdf, portal.as_bytes(), figure);
        fs::create_dir(&destination)?;
        if let Some(image) = image {
            save_new(&destination.join("Fig1.png"), &image)?;
        }
        save_new(&destination.join("paper.tex"), tex)?;
        save_new(&destination.join("paper.pdf"), &pdf)?;
        save_new(&destination.join("metadata.md"), portal.as_bytes())?;
        save_new(
            &destination.join("verification.json"),
            &serde_json::to_vec(&record)?,
        )?;
        state.author_checks = material.pending;
    }
    if destination.try_exists()? {
        ensure!(
            destination.symlink_metadata()?.is_dir(),
            "저자 폴더 경로를 확인하세요."
        );
        let private = |name: &str| -> Result<Vec<u8>> {
            let path = destination.join(name);
            ensure!(
                path.symlink_metadata()?.is_file(),
                "저자본에 연결 파일을 쓸 수 없습니다."
            );
            Ok(fs::read(path)?)
        };
        let pdf = private("paper.pdf")?;
        let record = private_record(
            base,
            &private("paper.tex")?,
            &pdf,
            &private("metadata.md")?,
            figure,
        );
        ensure!(
            serde_json::from_slice::<Value>(&private("verification.json")?)? == record,
            "저자 확인용 PDF 또는 입력표가 원본과 달라졌습니다."
        );
        read_figure(&destination, figure)?;
        let pages = preflight(&pdf, profile)?;
        state.notes.push(format!(
            "저자 확인용 {pages}쪽 · preparation의 입력표를 확인하세요. 외부 전송 없음"
        ));
        state.details.insert(
            "private_pdf".into(),
            json!({"pages":pages,"sha256":hash(&pdf)}),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_protected_or_invalid_transactions() {
        let bounds = json!({"min_pages":5,"max_pages":8,"max_bytes":128});
        assert!(preflight(b"%PDF-1.5 /Encrypt", &bounds).is_err());
        assert!(preflight(b"not a PDF", &bounds).is_err());
        assert!(preflight(&[0; 129], &bounds).is_err());
    }
}
