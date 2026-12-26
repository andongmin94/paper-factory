//! Journal projects use the same local Think Tank and one confirmed action from the CLI or desktop.
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::SystemTime,
};

use anyhow::{Context as _, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use crate::{
    agent::Engine,
    compile,
    research::{Script, Tool, checked_output},
};

#[derive(Debug, Deserialize)]
struct AuthorMaterial {
    paper: String,
    cover: String,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct State {
    pub kind: String,
    pub next_stage: Option<String>,
    pub article: String,
    pub token: Option<String>,
    pub preview: Option<String>,
    pub requests: u32,
    pub references: usize,
    pub records: usize,
    pub errors: Vec<String>,
    pub notes: Vec<String>,
    pub author_checks: Vec<String>,
    pub accepted_as_written: bool,
    pub corrections_verified: bool,
    #[serde(default)]
    pub current_code: bool,
    #[serde(default)]
    pub exported: bool,
    #[serde(default)]
    pub files: BTreeMap<String, String>,
    #[serde(default)]
    pub pdf_verified: bool,
    pub review: Option<serde_json::Value>,
    pub resolution: Option<serde_json::Value>,
    #[serde(default)]
    pub required: Vec<serde_json::Value>,
    #[serde(default)]
    pub archives: usize,
    #[serde(skip_serializing)]
    author_material: Option<AuthorMaterial>,
    #[serde(default)]
    pub author_files_created: bool,
    #[serde(flatten)]
    pub details: BTreeMap<String, serde_json::Value>,
    #[serde(skip)]
    pub search_plan: Option<PathBuf>,
}

#[derive(Clone, Debug)]
pub enum Action {
    Local(String),
    Plan(&'static str, PathBuf),
    Preview,
    Search(PathBuf, String),
    Request(String, String),
}

const PLANS: &[&str] = &[
    "register",
    "run",
    "replay",
    "queries",
    "evidence",
    "check-texts",
    "context",
    "correct",
    "references",
    "plan-followup",
    "followup",
    "replay-followup",
    "provenance",
    "check-archives",
    "reproduce",
    "author",
];
const REQUESTS: &[&str] = &[
    "write",
    "audit",
    "revise",
    "check",
    "polish",
    "integrate",
    "review",
    "respond",
    "resolve",
];

impl Action {
    pub fn local(name: &str) -> Self {
        Self::Local(name.to_string())
    }

    fn arguments(&self) -> Result<(&str, Option<&Path>, Option<&str>)> {
        let args = match self {
            Self::Local(stage)
                if matches!(stage.as_str(), "verify" | "export" | "pdf" | "reproduce") =>
            {
                (
                    if stage == "pdf" {
                        "verify"
                    } else {
                        stage.as_str()
                    },
                    None,
                    None,
                )
            }
            Self::Plan(stage, path) if PLANS.contains(stage) => {
                (*stage, Some(path.as_path()), None)
            }
            Self::Preview => ("verify", None, None),
            Self::Search(path, token) => ("search", Some(path.as_path()), Some(token.as_str())),
            Self::Request(stage, token) if REQUESTS.contains(&stage.as_str()) => {
                (stage.as_str(), None, Some(token.as_str()))
            }
            _ => bail!("지원하지 않는 학술지 작업입니다."),
        };
        if let Some(path) = args.1 {
            ensure!(
                path.is_absolute() && path.is_file(),
                "선택한 JSON 파일의 전체 경로를 확인하세요."
            );
        }
        if let Some(token) = args.2 {
            ensure!(
                token.len() == 64 && token.bytes().all(|c| c.is_ascii_hexdigit()),
                "전송할 내용을 다시 확인하세요."
            );
        }
        Ok(args)
    }
}

pub fn execute(tool: &Tool, project: &Path, action: Action) -> Result<State> {
    let (stage, plan, token) = action.arguments()?;
    let agent = matches!(action, Action::Request(..)).then_some(Engine::Codex);
    let mut command = tool
        .clone()
        .with_agent(agent)
        .script(project, Script::Journal, false)?;
    command.arg(stage).arg(project);
    if let Some(path) = plan {
        command.arg("--plan").arg(path);
    }
    if let Some(key) = token {
        command
            .arg(if stage == "search" {
                "--allow-search"
            } else {
                "--allow-codex"
            })
            .arg(key);
    }
    if matches!(action, Action::Preview) {
        command.arg("--preview");
    }
    let mut state: State = serde_json::from_slice(&checked_output(&mut command)?)
        .context("학술지 원고 검증 결과를 읽지 못했습니다.")?;
    if stage == "queries" {
        state.search_plan = plan.map(Path::to_owned);
    }
    if state.exported {
        let folder = project.join("journal");
        let expected = state
            .files
            .get("paper.tex")
            .context("검증한 TeX 원고가 없습니다.")?;
        if matches!(&action,Action::Local(name) if name=="pdf") {
            ensure!(
                state.current_code,
                "측정 도구가 바뀌었습니다. 원자료 검증이 필요합니다."
            );
            export_pdf(&folder, expected)?;
        }
        state.pdf_verified = verified_pdf(&folder, expected)?;
        if stage == "author" {
            ensure!(state.pdf_verified, "익명 원고의 PDF부터 확인하세요.");
            let material = state
                .author_material
                .take()
                .context("저자용 문서가 없습니다.")?;
            export_author(&folder, material)?;
            state.author_files_created = true;
        }
    } else if matches!(&action,Action::Local(name) if name=="pdf") {
        bail!("검토를 마치고 원고와 보충 자료를 먼저 내보내세요.");
    }
    Ok(state)
}

fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn verified_pdf(dir: &Path, expected: &str) -> Result<bool> {
    let file = dir.join("paper.pdf");
    let receipt = dir.join("pdf.json");
    if !file.try_exists()? && !receipt.try_exists()? {
        return Ok(false);
    }
    for path in [&file, &receipt] {
        ensure!(
            path.symlink_metadata()
                .is_ok_and(|m| m.file_type().is_file()),
            "PDF 또는 확인 기록을 점검하세요."
        );
    }
    let hashes: BTreeMap<String, String> = serde_json::from_slice(&fs::read(receipt)?)?;
    ensure!(
        hashes.get("paper.tex").map(String::as_str) == Some(expected)
            && hashes.get("paper.pdf") == Some(&hash(&fs::read(file)?)),
        "저장된 PDF가 검증한 원고와 일치하지 않습니다."
    );
    Ok(true)
}

fn save_new(file: &Path, bytes: &[u8]) -> Result<()> {
    let mut output = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(file)?;
    output.write_all(bytes)?;
    output.flush()?;
    Ok(())
}

fn export_pdf(dir: &Path, expected: &str) -> Result<()> {
    let file = dir.join("paper.pdf");
    let receipt = dir.join("pdf.json");
    ensure!(
        !file.try_exists()? && !receipt.try_exists()?,
        "기존 PDF와 확인 기록을 덮어쓰지 않습니다."
    );
    let tex = fs::read(dir.join("paper.tex"))?;
    ensure!(hash(&tex) == expected, "원고가 확인한 뒤 변경됐습니다.");
    let bytes = typeset(&tex, false)?;
    ensure!(
        fs::read(dir.join("paper.tex"))? == tex,
        "조판 중 원고가 변경되었습니다."
    );
    let hashes = serde_json::json!({"paper.tex":expected,"paper.pdf":hash(&bytes)});
    save_new(&file, &bytes)?;
    save_new(&receipt, &serde_json::to_vec(&hashes)?)?;
    Ok(())
}

fn export_author(dir: &Path, material: AuthorMaterial) -> Result<()> {
    let destination = dir.join("submission");
    ensure!(
        !destination.try_exists()?,
        "기존 제출용 폴더를 덮어쓰지 않습니다."
    );
    let paper = typeset(material.paper.as_bytes(), false)?;
    let cover = typeset(material.cover.as_bytes(), true)?;
    fs::create_dir(&destination)?;
    save_new(&destination.join("paper.tex"), material.paper.as_bytes())?;
    save_new(&destination.join("paper.pdf"), &paper)?;
    save_new(&destination.join("cover.tex"), material.cover.as_bytes())?;
    save_new(&destination.join("cover.pdf"), &cover)?;
    Ok(())
}

fn typeset(tex: &[u8], cover: bool) -> Result<Vec<u8>> {
    let engine = compile::find_engine().context("Tectonic을 찾을 수 없습니다.")?;
    // Only typeset the verified bytes. Never load a class, package or auxiliary file from the study.
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)?
        .as_nanos();
    let work = std::env::temp_dir().join(format!("pf-tex-{}-{stamp}", std::process::id()));
    fs::create_dir(&work)?;
    let rendered = (|| -> Result<Vec<u8>> {
        let path = work.join("paper.tex");
        save_new(&path, tex)?;
        let out = compile::compile_tex(&engine, &path, true)?;
        let pdf = out.pdf.context(out.log.clone())?;
        let log = fs::read_to_string(path.with_extension("log"))?;
        if let Some(msg) = compile::missing_glyphs(&log) {
            bail!("{msg}");
        }
        if let Some(alert) = log
            .lines()
            .find(|s| s.contains("Overfull \\hbox") || s.contains("Overfull \\vbox"))
        {
            bail!("조판 영역을 벗어난 문장 또는 표가 있습니다. {alert}");
        }
        let document = crate::pdf::PdfDocument::open(&pdf)?;
        ensure!(!document.page_sizes.is_empty(), "본문이 없는 PDF입니다.");
        ensure!(
            !cover || document.page_sizes.len() == 1,
            "커버레터를 한 쪽 이내로 줄여 주세요."
        );
        let bytes = fs::read(pdf)?;
        ensure!(bytes.starts_with(b"%PDF-"), "PDF 형식이 아닙니다.");
        Ok(bytes)
    })();
    for name in ["paper.tex", "paper.log", "paper.pdf"] {
        let _ = fs::remove_file(work.join(name));
    }
    let _ = fs::remove_dir(work);
    rendered
}

fn parse(stage: &str, extra: &[OsString]) -> Result<Action> {
    match (stage, extra) {
        ("verify" | "export" | "pdf" | "reproduce", []) => Ok(Action::local(stage)),
        ("verify", [flag]) if flag == "--preview" => Ok(Action::Preview),
        ("search", [a, p, b, t]) if a == "--plan" && b == "--allow-search" => {
            Ok(Action::Search(p.into(), t.to_string_lossy().into_owned()))
        }
        (s, [f, t]) if f == "--allow-codex" && REQUESTS.contains(&s) => Ok(Action::Request(
            s.to_string(),
            t.to_string_lossy().into_owned(),
        )),
        (s, [f, p]) if f == "--plan" && PLANS.contains(&s) => Ok(Action::Plan(
            PLANS.iter().copied().find(|&x| x == s).unwrap(),
            p.into(),
        )),
        _ => bail!(
            "자료에는 --plan, 공개 검색에는 --plan과 --allow-search, Codex 단계에는 --allow-codex와 확인값이 필요합니다."
        ),
    }
}

fn compare(states: impl Iterator<Item = Result<State>>) -> Result<serde_json::Value> {
    let mut identities = [BTreeSet::new(), BTreeSet::new(), BTreeSet::new()];
    let mut kinds = BTreeSet::new();
    let mut reports = Vec::new();
    let (mut as_written, mut addressed, mut no_major) = (0, 0, 0);
    for result in states {
        let s = result?;
        ensure!(
            s.exported
                && s.pdf_verified
                && s.current_code
                && s.errors.is_empty()
                && s.next_stage.is_none()
                && s.details.contains_key("arithmetic"),
            "최종 원고와 PDF 검증을 마친 연구만 비교할 수 있습니다."
        );
        for (field, seen) in ["question_id", "measurement_id", "article_hash"]
            .into_iter()
            .zip(&mut identities)
        {
            let value = s
                .details
                .get(field)
                .and_then(|v| v.as_str())
                .context("연구 식별값이 없습니다.")?;
            ensure!(
                seen.insert(value.to_owned()),
                "같은 질문, 측정 기록 또는 원고를 다시 셀 수 없습니다."
            );
        }
        let verdict = s
            .review
            .as_ref()
            .and_then(|v| v["verdict"].as_str())
            .context("내부 검토가 필요합니다.")?;
        kinds.insert(s.kind.clone());
        if s.accepted_as_written {
            as_written += 1;
        } else if s.corrections_verified {
            addressed += 1;
        }
        if matches!(verdict, "accept" | "minor_revision") {
            no_major += 1;
        }
        reports.push(serde_json::json!({
            "kind":s.kind,"title":s.article.lines().next().unwrap_or_default().trim_start_matches("# "),
            "article_hash":s.details["article_hash"],"reviewed_hash":s.details["reviewed_hash"],
            "verdict":verdict,"required":s.required.len(),"corrections_verified":s.corrections_verified,
            "references":s.references,"codex_requests":s.requests,"followup":s.details.get("followup"),
            "author_checks":s.author_checks, "arithmetic":s.details.get("arithmetic")
        }));
    }
    ensure!(
        reports.len() >= 2,
        "서로 다른 연구 두 건 이상을 선택하세요."
    );
    Ok(serde_json::json!({
        "total":reports.len(),"kinds":kinds,"accepted_as_written":as_written,
        "no_major_revision":no_major,"corrections_verified":addressed,
        "reports":reports, "scope":"Internal checks only. No prediction of journal acceptance or author approval."
    }))
}

pub fn cli(args: Vec<OsString>) -> Result<()> {
    if let [stage, root, projects @ ..] = args.as_slice()
        && stage == "compare"
    {
        let tool = Tool::select(root.into())?;
        let summary = compare(
            projects
                .iter()
                .map(|p| execute(&tool, Path::new(p), Action::local("verify"))),
        )?;
        println!("{}", serde_json::to_string(&summary)?);
        return Ok(());
    }
    let [stage, project, root, extra @ ..] = args.as_slice() else {
        bail!(
            "--journal STAGE PROJECT THINK_TANK [--plan FILE] [--preview | --allow-codex HASH | --allow-search HASH]"
        );
    };
    let action = parse(stage.to_str().context("명령을 읽을 수 없습니다.")?, extra)?;
    let state = execute(&Tool::select(root.into())?, Path::new(project), action)?;
    println!("{}", serde_json::to_string(&state)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compare_keeps_initial_judgments_and_rejects_reused_results() -> Result<()> {
        fn sample(name: &str, id: &str, accepted: bool) -> Result<State> {
            Ok(serde_json::from_value(serde_json::json!({
                "article":format!("# {name}"), "kind":name, "question_id":name, "measurement_id":id,
                "article_hash":name,"reviewed_hash":if accepted {name} else {"earlier"},"requests":7,
                "notes":[],"references":3,"records":12,"errors":[],"author_checks":["Identity"],
                "accepted_as_written":accepted,"corrections_verified":!accepted,
                "review":{"verdict": if accepted {"accept"} else {"minor_revision"}},
                "arithmetic":{},"exported":true,"current_code":true,"pdf_verified":true
            }))?)
        }
        let a = || sample("first", "measurements-a", true);
        let b = || sample("second", "measurements-b", false);
        let score = compare([a(), b()].into_iter())?;
        assert_eq!(score["accepted_as_written"], 1);
        assert_eq!(score["no_major_revision"], 2);
        assert_eq!(score["corrections_verified"], 1);
        assert!(compare([a(), sample("another", "measurements-a", false)].into_iter()).is_err());
        assert!(compare([a(), sample("first", "measurements-b", true)].into_iter()).is_err());
        let mut incomplete = b()?;
        incomplete.pdf_verified = false;
        assert!(compare([a(), Ok(incomplete)].into_iter()).is_err());
        Ok(())
    }
    #[test]
    fn only_explicit_stage_confirmation_can_reach_codex() {
        assert!(parse("review", &[]).is_err());
        assert!(parse("export", &["--allow-codex".into(), "a".repeat(64).into()]).is_err());
        assert!(
            parse("review", &["--allow-codex".into(), "bad".into()])
                .unwrap()
                .arguments()
                .is_err()
        );
        assert!(parse("verify", &["--preview".into()]).is_ok());
        assert!(parse("reproduce", &[]).is_ok());
        assert!(
            parse(
                "reproduce",
                &["--allow-codex".into(), "b".repeat(64).into()]
            )
            .is_err()
        );
        for name in REQUESTS {
            let a = parse(name, &["--allow-codex".into(), "b".repeat(64).into()]).unwrap();
            assert_eq!(a.arguments().unwrap().0, *name);
        }
    }
    #[test]
    fn exported_pdf_and_source_must_match_the_same_record() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("journal-test-{}", std::process::id()));
        fs::create_dir(&dir)?;
        assert!(!verified_pdf(&dir, "a")?);
        let f = dir.join("paper.pdf");
        save_new(&f, b"%PDF-1.7")?;
        assert!(verified_pdf(&dir, "a").is_err());
        let receipt = dir.join("pdf.json");
        let record = serde_json::json!({"paper.tex":"a","paper.pdf":hash(b"%PDF-1.7")});
        save_new(&receipt, &serde_json::to_vec(&record)?)?;
        assert!(verified_pdf(&dir, "a")?);
        assert!(verified_pdf(&dir, "b").is_err());
        assert!(save_new(&f, b"changed").is_err());
        fs::write(&f, b"changed")?;
        assert!(verified_pdf(&dir, "a").is_err());
        fs::remove_file(f)?;
        fs::remove_file(receipt)?;
        fs::remove_dir(dir)?;
        Ok(())
    }
}
