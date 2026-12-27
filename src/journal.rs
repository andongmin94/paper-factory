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

mod sensors;
mod transactions;
mod venue;
pub use venue::lines as venue_lines;

use crate::{
    agent::Engine,
    compile,
    research::{Script, Tool, checked_output},
};

#[derive(Debug, Deserialize)]
struct AuthorMaterial {
    paper: String,
    cover: String,
    portal: Option<String>,
    graphical: Option<String>,
    disclosure: Option<String>,
    #[serde(default)]
    pending: Vec<String>,
    #[serde(default)]
    draft: bool,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Assessment {
    pub article: String,
    pub verdict: String,
    pub required: usize,
}

#[derive(Debug, Deserialize, Serialize, PartialEq)]
pub struct Validation {
    pub samples: Vec<PanelResult>,
    pub reversals: usize,
    pub prior_work: Vec<String>,
}

#[derive(Debug, Deserialize, Serialize, PartialEq)]
pub struct PanelResult {
    pub sample: String,
    pub network: String,
    pub role: String,
    pub units: usize,
    pub cases: usize,
    pub events: usize,
    pub interval_source: String,
    pub reversal: String,
    pub budget: String,
    pub interval: String,
}

impl Validation {
    fn check(&self) -> Result<()> {
        let mut seen = BTreeSet::new();
        let mut original = BTreeSet::new();
        let mut external = BTreeSet::new();
        for panel in &self.samples {
            let network = panel.network.trim().to_lowercase();
            ensure!(
                !network.is_empty()
                    && seen.insert(panel.sample.trim().to_lowercase())
                    && panel.units > 0
                    && panel.cases >= panel.units
                    && panel.events <= panel.cases
                    && matches!(
                        panel.interval_source.as_str(),
                        "none" | "derived" | "observed"
                    )
                    && (panel.interval_source == "none") == (panel.interval == "unused")
                    && [&panel.reversal, &panel.budget, &panel.interval]
                        .iter()
                        .all(|v| matches!(v.as_str(), "met" | "failed" | "untested" | "unused")),
                "자료 범위나 검증 판정이 맞지 않습니다."
            );
            match panel.role.as_str() {
                "development" | "temporal" => {
                    original.insert(network);
                }
                "external" => {
                    external.insert(network);
                }
                _ => bail!("알 수 없는 검증 표본입니다."),
            }
        }
        ensure!(
            !external.is_empty() && !original.is_empty() && external.is_disjoint(&original),
            "외부 검증에 기존 자료원이 포함됐거나 비교 표본이 없습니다."
        );
        Ok(())
    }
}

#[derive(Debug, Deserialize, Serialize, PartialEq)]
pub struct ValidationDetail {
    parameters: serde_json::Value,
    tables: Vec<serde_json::Value>,
}

impl ValidationDetail {
    /// Extract only the aggregate rows used by the desktop and verified against S1.
    pub fn lines(&self, sample: &PanelResult) -> Result<Vec<String>> {
        let params = &self.parameters;
        let pair = &params["pair"];
        let row = |title: &str, n: usize| {
            self.tables
                .iter()
                .find(|t| t["title"] == title)
                .and_then(|t| t["rows"].as_array())
                .and_then(|rows| rows.iter().find(|r| r[0] == sample.sample))
                .and_then(|r| r.as_array())
                .filter(|r| r.len() == n)
                .and_then(|r| r.iter().map(|v| v.as_str()).collect::<Option<Vec<_>>>())
                .context("표본에 대응하는 검증 표의 행이 없습니다.")
        };
        let mut lines = Vec::new();
        let counts = row("Large errors after averaging and at fixed settings", 6)?;
        ensure!(
            counts[1].parse::<usize>()? == sample.events,
            "위험 비교 분모가 다릅니다."
        );
        if sample.events > 0 {
            let [avg, low, high, other] =
                [counts[2], counts[3], counts[4], counts[5]].map(str::parse::<usize>);
            let (avg, low, high, other) = (avg?, low?, high?, other?);
            let reversal = avg < other && other < low;
            ensure!(
                low <= high
                    && high.max(avg).max(other) <= sample.events
                    && (sample.reversal == "untested" || (sample.reversal == "met") == reversal),
                "평균 후 집계와 고정 조건별 건수의 순위가 판정과 다릅니다."
            );
            lines.push(format!(
                "오차 {} 이상 · {} 평균 후 {avg}건 · 고정 {low}~{high}건 · {} {other}건",
                params["threshold"],
                pair[0].as_str().context("첫 비교 방법이 없습니다.")?,
                pair[1].as_str().context("둘째 비교 방법이 없습니다.")?
            ));
        } else {
            ensure!(
                sample.reversal == "untested",
                "대상 사례가 없는 비교는 판정할 수 없습니다."
            );
        }
        if sample.budget != "unused" {
            let cost = &params["budget"];
            let values = row("Strongest alternative within the declared budget", 5)?;
            lines.push(format!(
                "상한 {} {} · 평균 절대오차 {} {} · 최선의 비교 방법 {} {}",
                cost["limit"],
                cost["unit"].as_str().context("비용 단위가 없습니다.")?,
                cost["candidate"]
                    .as_str()
                    .context("비용 비교 대상이 없습니다.")?,
                values[3],
                values[1],
                values[2]
            ));
        }
        if sample.interval != "unused" {
            let r = row("Coverage and accuracy on common cases", 8)?;
            let rules = &params["intervals"]["pair"];
            lines.push(format!(
                "{} → {} · 공통 {}건 · 이탈 {} → {}건 · 오차 {} → {} · 폭 {} → {}",
                rules[0].as_str().context("첫 구간 규칙이 없습니다.")?,
                rules[1].as_str().context("둘째 구간 규칙이 없습니다.")?,
                r[1],
                r[2],
                r[3],
                r[4],
                r[5],
                r[6],
                r[7]
            ));
        }
        Ok(lines)
    }
}

#[derive(Debug, Deserialize, Serialize, PartialEq)]
pub struct ReportView {
    pub scope: String,
    pub conclusion: String,
    pub levels: String,
}

#[derive(Debug, Deserialize, Serialize, PartialEq)]
pub struct ReportTable {
    title: String,
    columns: Vec<String>,
    rows: Vec<Vec<String>>,
    note: String,
}

impl ReportView {
    pub fn lines(&self, tables: &[ReportTable], sample: &PanelResult) -> Result<Vec<String>> {
        let [decisions, signs, comparisons] = tables else {
            bail!("예측 판정과 비교 대상별 표가 모두 필요합니다.");
        };
        let mut lines = Vec::new();
        let row = decisions
            .rows
            .iter()
            .find(|r| r.first() == Some(&sample.sample))
            .context("표본별 예측 판정이 없습니다.")?;
        let mut checked = 0;
        for r in signs
            .rows
            .iter()
            .filter(|r| r.first() == Some(&sample.sample))
        {
            let [
                _,
                first,
                subtract,
                event,
                sign,
                cells,
                cases,
                observed,
                status,
            ] = r.as_slice()
            else {
                bail!("방향 검증표의 열이 맞지 않습니다.");
            };
            let n = cells.parse::<usize>()?;
            let k = cases.parse::<usize>()?;
            ensure!(
                n <= k && k <= sample.events && matches!(sign.as_str(), "+" | "-"),
                "방향 검증의 표본 수나 예상 부호를 확인하세요."
            );
            let hit = if n == 0 {
                ensure!(
                    k == 0 && observed == "NA",
                    "비교할 짝이 없는 표본에 측정값이 있습니다."
                );
                false
            } else {
                let delta = observed.parse::<f64>()?;
                ensure!(delta.is_finite(), "유효한 대응 차이가 아닙니다.");
                if sign == "+" {
                    delta > 0.0
                } else {
                    delta < 0.0
                }
            };
            let expected = if sample.role == "development" {
                "descriptive"
            } else if n == 0 || sample.reversal == "untested" {
                "untested"
            } else if hit {
                "met"
            } else {
                "failed"
            };
            let column = 4 + checked;
            let label = format!("{first} minus {subtract} on {event} ({sign})");
            ensure!(
                status == expected
                    && row.get(column) == Some(status)
                    && decisions.columns.get(column) == Some(&label),
                "예상 방향과 실제 차이 또는 요약 판정이 다릅니다."
            );
            if expected != "descriptive" {
                let word = match expected {
                    "met" => "일치",
                    "failed" => "불일치",
                    _ => "판정 보류",
                };
                lines.push(format!("{event} · {first} − {subtract} · 예상 {sign} · 관측 {observed} · {cells}개 조합 {cases}건 · {word}"));
            }
            checked += 1;
        }
        ensure!(
            checked > 0 && row.len() == 4 + checked,
            "방향 판정이 일부 누락됐습니다."
        );
        let mut pairs = BTreeSet::new();
        for r in comparisons
            .rows
            .iter()
            .filter(|r| r.first() == Some(&sample.sample))
        {
            let [_, method, reference, events, avg, low, high, base, status] = r.as_slice() else {
                bail!("비교 대상별 역전표의 열이 맞지 않습니다.");
            };
            ensure!(
                pairs.insert((method, reference)) && events.parse::<usize>()? == sample.events,
                "비교 쌍이 중복됐거나 분모가 다릅니다."
            );
            if sample.reversal == "untested" {
                ensure!(status == "untested", "표본이 부족한 비교를 판정했습니다.");
                continue;
            }
            let (mean, min, max, other) = (
                avg.parse::<usize>()?,
                low.parse::<usize>()?,
                high.parse::<usize>()?,
                base.parse::<usize>()?,
            );
            let flip = mean < other && other < min;
            ensure!(
                min <= max
                    && mean.max(max).max(other) <= sample.events
                    && status == if flip { "met" } else { "failed" },
                "고정 조건과 평균의 순위 역전 판정이 맞지 않습니다."
            );
            if sample.role != "development" {
                let label = if flip { "역전" } else { "역전 없음" };
                lines.push(format!("{method} 대 {reference} · 평균 후 {avg}건 · 고정 {low}~{high}건 · 기준 {base}건 · {label}"));
            }
        }
        ensure!(!pairs.is_empty(), "비교 대상이 없습니다.");
        Ok(lines)
    }
}

#[derive(Debug, Deserialize, Serialize)]
pub struct State {
    pub kind: String,
    #[serde(default)]
    pub refined: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report_view: Option<ReportView>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub report_tables: Vec<ReportTable>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub validation: Option<Validation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub validation_detail: Option<ValidationDetail>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub validation_lock: Option<String>,
    #[serde(default)]
    pub revision: bool,
    #[serde(default)]
    pub editable: bool,
    #[serde(default)]
    pub assessments: Vec<Assessment>,
    pub criterion_met: Option<bool>,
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
    "sensor-plan",
    "sensor-reserve",
    "sensor-run",
    "sensor-check",
    "sensor-paper",
    "sensor-prepare",
    "venues",
    "target",
    "prepare",
    "refine",
    "plan-validation",
    "paired-check",
    "baseline",
    "plan-revision",
    "reanalyze",
    "replay-revision",
    "additional-analysis",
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
    "redraft",
    "scrutinize",
    "amend",
    "referee",
    "rereview",
    "postcheck",
    "evidence-review",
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

pub fn has_project(folder: &Path) -> bool {
    folder.join("journal/protocol.json").is_file()
        || folder.join("journal/sensor-plan.json").is_file()
        || folder.join("journal/refinement.json").is_file()
        || folder.join("journal/baseline.json").is_file()
        || folder.join("journal/validation-plan.json").is_file()
}

fn verify_validation(state: &State, dir: &Path) -> Result<()> {
    let Some(key) = &state.validation_lock else {
        ensure!(
            state.validation.is_none()
                && state.validation_detail.is_none()
                && state.report_view.is_none()
                && state.report_tables.is_empty()
                && !state.refined,
            "외부 검증 기록에 계획 지문이 없습니다."
        );
        return Ok(());
    };
    let (file, field) = if state.refined {
        ("refinement.json", "lock")
    } else {
        ("validation-plan.json", "sha256")
    };
    let plan: serde_json::Value = serde_json::from_slice(&fs::read(dir.join(file))?)?;
    ensure!(
        key.len() == 64
            && key.bytes().all(|v| v.is_ascii_hexdigit())
            && plan[field].as_str() == Some(key),
        "고정한 검증 기준과 실행 기록이 다릅니다."
    );
    let Some(result) = &state.validation else {
        ensure!(
            matches!(state.next_stage.as_deref(), Some("register" | "run")) && !state.exported,
            "외부 검증 결과를 찾을 수 없습니다."
        );
        return Ok(());
    };
    result.check()?;
    let detail = state
        .validation_detail
        .as_ref()
        .context("비교 판정의 근거 표가 없습니다.")?;
    ensure!(
        state.report_view.is_some() == (state.refined || dir.join("reporting.json").is_file())
            && state.report_view.is_some() != state.report_tables.is_empty(),
        "비교 범위와 방향 검증 자료가 누락됐습니다."
    );
    for panel in &result.samples {
        detail.lines(panel)?;
        if let Some(view) = &state.report_view {
            view.lines(&state.report_tables, panel)?;
        }
    }
    if let Some(view) = &state.report_view
        && state.errors.is_empty()
    {
        let section = |title: &str| {
            state
                .article
                .split_once(title)
                .and_then(|(_, s)| s.split("\n## ").next())
        };
        ensure!(
            section("## Abstract\n").is_some_and(|s| s.contains(&view.scope))
                && section("## Conclusions\n").is_some_and(|s| s.contains(&view.conclusion))
                && state.article.contains(&view.levels),
            "초록·결론의 비교 범위 또는 신뢰구간 설명이 검산과 다릅니다."
        );
    }
    if state.exported {
        let raw = fs::read(dir.join("S1_File.json"))?;
        let file: serde_json::Value = serde_json::from_slice(&raw)?;
        let stored: Validation = serde_json::from_value(file["validation"].clone())?;
        if let Some(view) = &state.report_view {
            let support = file["support"]
                .as_array()
                .context("검증 보충표가 없습니다.")?;
            ensure!(
                serde_json::to_value(view)? == file["report_view"]
                    && state
                        .report_tables
                        .iter()
                        .all(|t| serde_json::to_value(t).is_ok_and(|v| support.contains(&v)))
                    && file["measurements"][0]["note"]
                        .as_str()
                        .is_some_and(|s| s.contains(&view.levels)),
                "화면의 대상별 판정 또는 신뢰구간과 보충자료가 다릅니다."
            );
        }
        ensure!(
            detail.parameters == file["validation"]["parameters"]
                && file["measurements"]
                    .as_array()
                    .is_some_and(|tables| detail.tables.iter().all(|t| tables.contains(t))),
            "화면의 비교 수치와 보충자료의 표가 다릅니다."
        );
        if let Some(extra) = state.details.get("exploratory") {
            ensure!(
                extra == &file["exploratory"]
                    && extra["artifacts"]
                        .as_object()
                        .is_some_and(|files| !files.is_empty()
                            && files.iter().all(|(name, digest)| state
                                .files
                                .get(name)
                                .is_some_and(|hash| digest == hash))),
                "사후 분석 코드와 보충자료가 다릅니다."
            );
        }
        let same_article = state.details.get("reviewed_hash") == state.details.get("article_hash");
        ensure!(
            state.files.get("S1_File.json") == Some(&hash(&raw))
                && file["protocol"]["validation"]["lock"].as_str() == Some(key)
                && file["validation_locked"] == plan["locked"]
                && file["article_sha256"] == hash(state.article.as_bytes())
                && state.accepted_as_written
                    == (same_article
                        && state.required.is_empty()
                        && state.review.as_ref().and_then(|v| v["verdict"].as_str())
                            == Some("accept"))
                && &stored == result
                && file["comparisons"]
                    .as_array()
                    .is_some_and(|c| c.len() == result.prior_work.len()),
            "검증 기준, 선행연구, 심사본과 보충자료가 일치하지 않습니다."
        );
    }
    Ok(())
}

fn verify_revision(state: &State) -> Result<()> {
    if !state.revision {
        return Ok(());
    }
    if state.details.get("sensitivity").and_then(|v| v.as_bool()) == Some(true) {
        let claims = state.details.get("claim_links").and_then(|v| v.as_array());
        ensure!(
            claims.is_some_and(|links| !links.is_empty()
                && links.iter().all(|link| link["cells"]
                    .as_array()
                    .is_some_and(|cells| !cells.is_empty())))
                && state.files.contains_key("Fig1.png")
                && state.files.contains_key("Fig1.tif"),
            "표의 수치와 본문을 연결한 기록 또는 그림이 없습니다."
        );
    }
    let latest = state
        .assessments
        .last()
        .context("독립 심사 기록이 없습니다.")?;
    let verdict = state.review.as_ref().and_then(|r| r["verdict"].as_str());
    ensure!(
        state
            .details
            .get("baseline_verified")
            .and_then(|x| x.as_bool())
            == Some(true)
            && state.criterion_met.is_some()
            && state.details.get("article_hash").and_then(|x| x.as_str())
                == Some(latest.article.as_str())
            && state.details.get("article_hash") == state.details.get("reviewed_hash")
            && latest.article == hash(state.article.as_bytes())
            && verdict == Some(latest.verdict.as_str())
            && latest.required == state.required.len()
            && state.accepted_as_written == (verdict == Some("accept") && latest.required == 0)
            && state.files.get("paper.md") == Some(&latest.article)
            && ["S1_File.json", "S2_Code.zip", "S3_Inputs.json"]
                .iter()
                .all(|name| state.files.contains_key(*name)),
        "현재 원고, 마지막 독립 심사 및 보충 자료의 일치 여부를 확인하세요."
    );
    Ok(())
}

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
    verify_validation(&state, &project.join("journal"))?;
    venue::verify(&state, &project.join("journal"))?;
    sensors::verify(&mut state, stage, plan, &project.join("journal"))?;
    if stage == "queries" {
        state.search_plan = plan.map(Path::to_owned);
    }
    if state.exported {
        verify_revision(&state)?;
        let folder = project.join("journal");
        let figure = state.files.get("Fig1.png").map(String::as_str);
        let expected = state
            .files
            .get("paper.tex")
            .context("검증한 TeX 원고가 없습니다.")?;
        if matches!(&action,Action::Local(name) if name=="pdf") {
            ensure!(
                state.current_code,
                "측정 도구가 바뀌었습니다. 원자료 검증이 필요합니다."
            );
            export_pdf(&folder, expected, figure, state.details.get("transactions"))?;
        }
        state.pdf_verified = verified_pdf(&folder, expected, figure)?;
        if state.kind == "sensors" {
            transactions::prepare(&mut state, stage, &folder)?;
        } else if matches!(stage, "prepare" | "author") {
            ensure!(state.pdf_verified, "익명 원고의 PDF부터 확인하세요.");
            let material = state
                .author_material
                .take()
                .context("저자용 문서가 없습니다.")?;
            ensure!(
                material.draft == (stage == "prepare")
                    && (material.draft || material.pending.is_empty()),
                "저자 확인 상태와 출력 단계가 다릅니다."
            );
            export_author(
                &folder,
                &material,
                figure,
                state.files.get("GraphicalAbstract.png").map(String::as_str),
            )?;
            state.author_files_created = !material.draft;
            if material.draft {
                state.notes.push(
                    "preparation 폴더에 저자 확인용 초안을 만들었습니다. 외부 전송 없음".into(),
                );
                state.author_checks = material.pending;
            }
        }
    } else if matches!(&action,Action::Local(name) if name=="pdf") {
        bail!("검토를 마치고 원고와 보충 자료를 먼저 내보내세요.");
    }
    Ok(state)
}

fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn verified_pdf(dir: &Path, expected: &str, figure: Option<&str>) -> Result<bool> {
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
            && hashes.get("Fig1.png").map(String::as_str) == figure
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

fn read_figure(dir: &Path, expected: Option<&str>) -> Result<Option<Vec<u8>>> {
    read_image(dir, "Fig1.png", expected)
}

fn read_image(dir: &Path, name: &str, expected: Option<&str>) -> Result<Option<Vec<u8>>> {
    let Some(digest) = expected else {
        return Ok(None);
    };
    let path = dir.join(name);
    ensure!(
        path.symlink_metadata()?.file_type().is_file(),
        "그림 경로를 확인하세요."
    );
    let bytes = fs::read(path)?;
    ensure!(
        bytes.starts_with(b"\x89PNG\r\n\x1a\n") && hash(&bytes) == digest,
        "표와 대조한 그림이 변경되었습니다."
    );
    Ok(Some(bytes))
}

fn export_pdf(
    dir: &Path,
    expected: &str,
    figure: Option<&str>,
    profile: Option<&serde_json::Value>,
) -> Result<()> {
    let file = dir.join("paper.pdf");
    let receipt = dir.join("pdf.json");
    ensure!(
        !file.try_exists()? && !receipt.try_exists()?,
        "기존 PDF와 확인 기록을 덮어쓰지 않습니다."
    );
    let tex = fs::read(dir.join("paper.tex"))?;
    ensure!(hash(&tex) == expected, "원고가 확인한 뒤 변경됐습니다.");
    let image = read_figure(dir, figure)?;
    let bytes = typeset(&tex, false, image.as_deref())?;
    if let Some(profile) = profile {
        transactions::preflight(&bytes, profile)?;
    }
    ensure!(
        fs::read(dir.join("paper.tex"))? == tex && read_figure(dir, figure)? == image,
        "조판 중 원고 또는 그림이 변경되었습니다."
    );
    let mut hashes = serde_json::json!({"paper.tex":expected,"paper.pdf":hash(&bytes)});
    if let Some(value) = figure {
        hashes["Fig1.png"] = serde_json::Value::String(value.to_owned());
    }
    save_new(&file, &bytes)?;
    save_new(&receipt, &serde_json::to_vec(&hashes)?)?;
    Ok(())
}

fn export_author(
    dir: &Path,
    material: &AuthorMaterial,
    figure: Option<&str>,
    graphic: Option<&str>,
) -> Result<()> {
    let destination = dir.join(if material.draft {
        "preparation"
    } else {
        "submission"
    });
    ensure!(
        !destination.try_exists()?,
        "기존 제출용 폴더를 덮어쓰지 않습니다."
    );
    let image = read_figure(dir, figure)?;
    let paper = typeset(material.paper.as_bytes(), false, image.as_deref())?;
    let cover = typeset(material.cover.as_bytes(), true, None)?;
    let diagram = read_image(dir, "GraphicalAbstract.png", graphic)?;
    let overview = match (&material.graphical, &diagram) {
        (Some(tex), Some(png)) => Some(typeset_named(
            tex.as_bytes(),
            true,
            Some(png),
            "GraphicalAbstract.png",
        )?),
        (None, None) if !material.draft => None,
        _ => bail!("그래픽 초록의 그림과 원본을 확인하세요."),
    };
    ensure!(
        read_figure(dir, figure)? == image
            && read_image(dir, "GraphicalAbstract.png", graphic)? == diagram,
        "조판 중 그림이 바뀌었습니다."
    );
    fs::create_dir(&destination)?;
    if let (Some(src), Some(png), Some(pdf)) = (&material.graphical, diagram, overview) {
        save_new(&destination.join("GraphicalAbstract.tex"), src.as_bytes())?;
        save_new(&destination.join("GraphicalAbstract.png"), &png)?;
        save_new(&destination.join("GraphicalAbstract.pdf"), &pdf)?;
    }
    if let Some(bytes) = image {
        save_new(&destination.join("Fig1.png"), &bytes)?;
    }
    save_new(&destination.join("paper.tex"), material.paper.as_bytes())?;
    save_new(&destination.join("paper.pdf"), &paper)?;
    save_new(&destination.join("cover.tex"), material.cover.as_bytes())?;
    save_new(&destination.join("cover.pdf"), &cover)?;
    if material.draft {
        let mut checklist = String::from(
            "# 저자 확인용 초안\n\n이 폴더 전체를 학술지에 올리지 마세요. 제출 전에는 저자용 원고를 따로 출력하세요.\n\n",
        );
        for item in &material.pending {
            checklist.push_str(&format!("- [ ] {item}\n"));
        }
        checklist.push_str("\n## 원고에 기재한 AI 사용 내역\n\n");
        checklist.push_str(
            material
                .disclosure
                .as_deref()
                .context("AI 사용 문구가 없습니다.")?,
        );
        checklist.push('\n');
        save_new(&destination.join("checklist.md"), checklist.as_bytes())?;
    }
    Ok(())
}

fn typeset(tex: &[u8], cover: bool, figure: Option<&[u8]>) -> Result<Vec<u8>> {
    typeset_named(tex, cover, figure, "Fig1.png")
}

fn typeset_named(
    tex: &[u8],
    one_page: bool,
    figure: Option<&[u8]>,
    image_name: &str,
) -> Result<Vec<u8>> {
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
        if let Some(bytes) = figure {
            save_new(&work.join(image_name), bytes)?;
        }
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
            !one_page || document.page_sizes.len() == 1,
            "커버레터와 그래픽 초록을 각각 한 쪽 이내로 줄여 주세요."
        );
        let bytes = fs::read(pdf)?;
        ensure!(bytes.starts_with(b"%PDF-"), "PDF 형식이 아닙니다.");
        Ok(bytes)
    })();
    for name in ["paper.tex", "paper.log", "paper.pdf", image_name] {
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
        verify_revision(&s)?;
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
            "assessments":s.assessments,"criterion_met":s.criterion_met,"revision":s.revision,
            "baseline":s.details.get("baseline"),"limits":s.details.get("limits"),
            "references":s.references,"codex_requests":s.requests,"followup":s.details.get("followup"),
            "author_checks":s.author_checks, "arithmetic":s.details.get("arithmetic"),
            "sensitivity":s.details.get("experiment"), "claim_links":s.details.get("claim_links"),
            "reuse":s.details.get("reuse"), "publication_ready":s.details.get("publication_ready"),
            "grid_summary":s.details.get("grid_summary"),
            "figure_verified":s.files.contains_key("Fig1.png") && s.pdf_verified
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
    fn fixed_setting_card_checks_strict_reversal_and_denominator() -> Result<()> {
        let mut detail: ValidationDetail = serde_json::from_value(serde_json::json!({
            "parameters":{"pair":["Many","Once"],"threshold":7},
            "tables":[{"title":"Large errors after averaging and at fixed settings",
                "rows":[["New","10","1","3","5","2"]]}]
        }))?;
        let mut sample: PanelResult = serde_json::from_value(serde_json::json!({
            "sample":"New","network":"Plant","role":"external","units":2,"cases":10,"events":10,
            "interval_source":"none","reversal":"met","budget":"unused","interval":"unused"
        }))?;
        assert!(detail.lines(&sample)?[0].contains("3~5"));
        detail.tables[0]["rows"][0][3] = serde_json::json!("2");
        assert!(detail.lines(&sample).is_err());
        sample.reversal = "failed".to_owned();
        assert!(detail.lines(&sample).is_ok());
        sample.events = 9;
        assert!(detail.lines(&sample).is_err());
        Ok(())
    }

    #[test]
    fn scoped_results_check_signs_missing_cells_and_comparator_counts() -> Result<()> {
        let view = ReportView {
            scope: String::new(),
            conclusion: String::new(),
            levels: String::new(),
        };
        let sample: PanelResult = serde_json::from_value(serde_json::json!({
            "sample":"X","network":"Test","role":"external","units":2,"cases":10,"events":8,
            "interval_source":"none","reversal":"met","budget":"unused","interval":"unused"
        }))?;
        let mut groups: Vec<ReportTable> = serde_json::from_value(serde_json::json!([
            {"title":"Decisions","columns":["Sample","A","B","C","F minus R on Shift (-)"],"note":"",
             "rows":[["X","met","unused","unused","failed"]]},
            {"title":"Differences","note":"","columns":[],"rows":[["X","F","R","Shift","-","2","5","0","failed"]]},
            {"title":"Comparisons","note":"","columns":[],"rows":[["X","R","F","8","1","3","5","2","met"],
                  ["X","R","G","8","1","3","5","3","failed"]]}
        ]))?;
        let lines = view.lines(&groups, &sample)?;
        assert!(
            lines[0].contains("불일치")
                && lines[1].ends_with("역전")
                && lines[2].ends_with("역전 없음")
        );
        groups[1].rows[0][7] = "-0.001".into();
        assert!(view.lines(&groups, &sample).is_err());
        groups[1].rows[0][5..].clone_from_slice(&[
            "0".into(),
            "0".into(),
            "NA".into(),
            "untested".into(),
        ]);
        assert!(view.lines(&groups, &sample).is_err());
        groups[0].rows[0][4] = "untested".into();
        assert!(view.lines(&groups, &sample)?[0].contains("판정 보류"));
        groups[2].rows[0][7] = "3".into();
        assert!(view.lines(&groups, &sample).is_err());
        Ok(())
    }

    #[test]
    fn external_validation_requires_distinct_sources_and_explicit_missing_results() -> Result<()> {
        let panel = |role: &str, network: &str| {
            serde_json::json!({
                "sample":role,"network":network,"role":role,"units":2,"cases":6,"events":3,
                "interval_source":"none","reversal":"failed","budget":"untested","interval":"unused"
            })
        };
        let mut result: Validation = serde_json::from_value(serde_json::json!({
            "reversals":0,"prior_work":[],"samples":[panel("development","A"),panel("external","B")]
        }))?;
        result.check()?;
        result.samples[1].network = " a ".into();
        assert!(result.check().is_err());
        result.samples[1].network = "B".into();
        result.samples[1].events = 8;
        assert!(result.check().is_err());
        result.samples[1].events = 1;
        result.samples[1].interval = "met".into();
        assert!(result.check().is_err());
        Ok(())
    }

    #[test]
    fn negative_result_can_pass_review_only_for_the_recorded_text() -> Result<()> {
        let article = "# A negative comparison";
        let digest = hash(article.as_bytes());
        let mut s: State = serde_json::from_value(serde_json::json!({
            "kind":"measurements","article":article,"requests":4,"references":5,
            "records":14,"errors":[],"notes":[],"author_checks":[],
            "revision":true,"baseline_verified":true,"criterion_met":false,
            "article_hash":digest,"reviewed_hash":digest,
            "files":{"paper.md":digest,"S1_File.json":"summary","S2_Code.zip":"program",
                     "S3_Inputs.json":"inputs"},
            "assessments":[{"article":"old","verdict":"major_revision","required":2},
                           {"article":digest,"verdict":"accept","required":0}],
            "review":{"verdict":"accept"},"accepted_as_written":true,"corrections_verified":false
        }))?;
        verify_revision(&s)?;
        s.article.push('!');
        assert!(verify_revision(&s).is_err());
        s.article.pop();
        let spec = s.files.remove("S3_Inputs.json").unwrap();
        assert!(verify_revision(&s).is_err());
        s.files.insert("S3_Inputs.json".into(), spec);
        s.files.remove("S2_Code.zip");
        assert!(verify_revision(&s).is_err());
        Ok(())
    }

    #[test]
    fn assessment_always_needs_an_explicit_request() -> Result<()> {
        for stage in [
            "redraft",
            "scrutinize",
            "amend",
            "referee",
            "rereview",
            "postcheck",
            "evidence-review",
        ] {
            assert!(parse(stage, &[]).is_err());
            assert!(parse(stage, &["--preview".into()]).is_err());
            let request = parse(stage, &["--allow-codex".into(), "0".repeat(64).into()])?;
            assert!(request.arguments()?.2.is_some());
            let short = parse(stage, &["--allow-codex".into(), "123".into()])?;
            assert!(short.arguments().is_err());
        }
        Ok(())
    }

    #[test]
    fn revision_plans_are_local_and_need_a_file() -> Result<()> {
        for stage in [
            "refine",
            "plan-validation",
            "paired-check",
            "baseline",
            "plan-revision",
            "reanalyze",
            "replay-revision",
            "additional-analysis",
        ] {
            assert!(parse(stage, &[]).is_err());
            let action = parse(
                stage,
                &[
                    "--plan".into(),
                    std::env::current_dir()?.join("Cargo.toml").into_os_string(),
                ],
            )?;
            assert_eq!(action.arguments()?.2, None);
            assert!(parse(stage, &["--allow-codex".into(), "a".repeat(64).into()]).is_err());
        }
        Ok(())
    }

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
        assert!(!verified_pdf(&dir, "a", None)?);
        let f = dir.join("paper.pdf");
        save_new(&f, b"%PDF-1.7")?;
        assert!(verified_pdf(&dir, "a", None).is_err());
        let receipt = dir.join("pdf.json");
        let record = serde_json::json!({"paper.tex":"a","paper.pdf":hash(b"%PDF-1.7")});
        save_new(&receipt, &serde_json::to_vec(&record)?)?;
        assert!(verified_pdf(&dir, "a", None)?);
        assert!(verified_pdf(&dir, "b", None).is_err());
        assert!(verified_pdf(&dir, "a", Some("figure")).is_err());
        let png = b"\x89PNG\r\n\x1a\n";
        let image = dir.join("Fig1.png");
        save_new(&image, png)?;
        assert_eq!(
            read_figure(&dir, Some(&hash(png)))?.as_deref(),
            Some(png.as_slice())
        );
        assert!(read_figure(&dir, Some("changed")).is_err());
        fs::remove_file(image)?;
        assert!(save_new(&f, b"changed").is_err());
        fs::write(&f, b"changed")?;
        assert!(verified_pdf(&dir, "a", None).is_err());
        fs::remove_file(f)?;
        fs::remove_file(receipt)?;
        fs::remove_dir(dir)?;
        Ok(())
    }
}
