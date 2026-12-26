//! Research window and CLI share the same local checks and opt-in stages.
//! Think Tank owns all calculations, draft content, integrity checks and consent binding.
use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context as _, Result, bail, ensure};
use serde::{Deserialize, Serialize};

use crate::{
    agent::Engine,
    compile,
    research::{Script, Tool, checked_output},
};

#[derive(Debug, Deserialize, Serialize)]
pub struct Transition {
    pub before: u8,
    pub after: u8,
    pub n: [u64; 2],
    pub held: f64,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Source {
    pub label: String,
    pub rows: u64,
    pub users: u64,
    pub c: f64,
    pub changed: [u64; 2],
    pub cap: f64,
    pub leading: Option<Transition>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Review {
    pub verdict: String,
    pub assessment: String,
    pub evidence: String,
    pub revisions: String,
    pub concern: Option<String>,
    pub adverse: Option<String>,
    pub experiment: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Diagnostic {
    pub label: String,
    pub rows: u64,
    pub units: u64,
    pub unit: String,
    pub estimate: f64,
    pub quality: String,
    pub interval: Option<[f64; 2]>,
    pub bootstrap: Option<[f64; 2]>,
    pub valid: usize,
    pub draws: usize,
    pub history: Option<History>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct HistoryPlan {
    pub boundaries: [String; 3],
    pub lookback_days: u64,
    pub context: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct GroupComparison {
    pub groups: [u64; 2],
    pub changes: [u64; 2],
    pub new: [u64; 2],
    pub buyers: [u64; 2],
    pub at_risk: [u64; 2],
    pub estimate: Option<f64>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Period {
    pub minutes: u64,
    pub affected: u64,
    #[serde(flatten)]
    pub result: GroupComparison,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Linkage {
    pub before: u8,
    pub after: u8,
    pub n: u64,
    pub same: u64,
    pub known: u64,
    pub intervening: u64,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct History {
    pub migration: [[u64; 2]; 2],
    pub periods: Vec<Period>,
    pub linkage: Vec<Linkage>,
    pub restarted: GroupComparison,
    pub screened: GroupComparison,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Prior {
    pub id: String,
    pub title: String,
    pub url: String,
    pub scope: Option<String>,
    #[serde(default)]
    pub signals: Vec<String>,
    #[serde(default)]
    pub pages: usize,
    #[serde(default)]
    pub locations: Vec<usize>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Prediction {
    pub stage: String,
    pub label: String,
    pub ko: String,
    pub days: Vec<u32>,
    pub met: Option<bool>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Audit {
    pub design: String,
    pub registered: Option<String>,
    pub prediction: Option<String>,
    #[serde(default)]
    pub replication: Vec<String>,
    #[serde(default)]
    pub linkage: Vec<String>,
    pub validation_mode: Option<String>,
    #[serde(default)]
    pub predictions: Vec<Prediction>,
    pub checks: Vec<Diagnostic>,
    pub queries: Vec<String>,
    pub records: usize,
    pub prior: Vec<Prior>,
    pub followup: Option<String>,
    pub adapter_current: Option<bool>,
    pub population: Option<String>,
    pub unit_note: Option<String>,
    pub history: Option<HistoryPlan>,
    #[serde(default)]
    pub uncovered: Vec<Vec<String>>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Study {
    #[serde(default, skip_serializing)]
    pub typeset: Option<String>,
    pub audit: Option<Audit>,
    pub first_review: Option<Review>,
    pub manuscript: Option<String>,
    pub article: String,
    pub authored: bool,
    pub sources: Vec<Source>,
    pub review: Option<Review>,
    pub next_stage: Option<String>,
    pub token: Option<String>,
}

pub enum Action {
    Prepare(PathBuf),
    Run,
    Verify,
    Influence,
    Counts(PathBuf),
    Register(PathBuf),
    Linkage(PathBuf),
    Validate(PathBuf),
    PoolKeys(PathBuf),
    Evidence(PathBuf),
    CheckTexts(PathBuf),
    Correct(PathBuf),
    Search(String),
    Revise(String),
    Reassess(String),
    Author(String),
    Review(String),
    Pdf(Option<PathBuf>),
}

pub fn execute(tool: &Tool, project: &Path, action: Action, general: bool) -> Result<Study> {
    let agent = matches!(
        action,
        Action::Author(_) | Action::Review(_) | Action::Revise(_) | Action::Reassess(_)
    )
    .then_some(Engine::Codex);
    let tool = tool.clone().with_agent(agent);
    let run = |stage: &str, consent: Option<&str>, plan: Option<&Path>| {
        let mut cmd = tool.script(
            project,
            if general {
                Script::Study
            } else {
                Script::Events
            },
            false,
        )?;
        cmd.arg(stage).arg(project);
        if let Some(file) = plan {
            ensure!(
                file.is_absolute() && file.is_file(),
                "연구 계획 JSON의 전체 경로를 확인하세요."
            );
            cmd.arg("--plan").arg(file);
        }
        if let Some(token) = consent {
            ensure!(
                token.len() == 64 && token.bytes().all(|b| b.is_ascii_hexdigit()),
                "입력 확인값이 잘못되었습니다."
            );
            cmd.arg(if stage == "search" {
                "--allow-search"
            } else {
                "--allow-codex"
            })
            .arg(token);
        }
        checked_output(&mut cmd)
    };
    let bytes = match &action {
        Action::Prepare(plan) => {
            run("prepare", None, Some(plan))?;
            run("run", None, None)?
        }
        Action::Run => run("run", None, None)?,
        Action::Influence => run("influence", None, None)?,
        Action::Counts(plan) => run("counts", None, Some(plan))?,
        Action::Register(plan) => run("register", None, Some(plan))?,
        Action::Linkage(plan) => run("linkage", None, Some(plan))?,
        Action::Validate(plan) => run("validate", None, Some(plan))?,
        Action::PoolKeys(plan) => run("pool-keys", None, Some(plan))?,
        Action::Evidence(plan) => run("evidence", None, Some(plan))?,
        Action::CheckTexts(plan) => run("check-texts", None, Some(plan))?,
        Action::Correct(plan) => run("correct", None, Some(plan))?,
        Action::Verify | Action::Pdf(_) => run("verify", None, None)?,
        Action::Search(token) => run("search", Some(token), None)?,
        Action::Revise(token) => run("revise", Some(token), None)?,
        Action::Reassess(token) => run("reassess", Some(token), None)?,
        Action::Author(token) => run("author", Some(token), None)?,
        Action::Review(token) => run("review", Some(token), None)?,
    };
    let study: Study =
        serde_json::from_slice(&bytes).context("이벤트 연구 결과를 읽지 못했습니다")?;
    ensure!(
        !study.article.trim().is_empty()
            && if general {
                study.audit.as_ref().is_some_and(|a| !a.checks.is_empty())
                    && matches!(
                        study.manuscript.as_deref(),
                        None | Some("draft.md" | "paper.md")
                    )
            } else {
                !study.sources.is_empty()
            },
        "결과 또는 원고가 비어 있습니다."
    );
    if let Action::Pdf(path) = action {
        let pandoc = match path {
            Some(file) => file,
            None => {
                let python = crate::toolchain::research_python(&tool.root, project, false)?;
                crate::toolchain::bundled_pandoc(&python).context(
                    "Think Tank 가상환경의 Pandoc을 확인하거나 명령행에서 --pandoc으로 지정하세요.",
                )?
            }
        };
        export(&study, project, &pandoc)?;
    }
    Ok(study)
}

impl Study {
    fn manuscript_path(&self, project: &Path) -> PathBuf {
        match self.manuscript.as_deref() {
            Some("paper.md") => project.join("study/paper.md"),
            Some("draft.md") => project.join("study/draft.md"),
            _ => project.join("events/paper.md"),
        }
    }

    pub fn pdf_path(&self, project: &Path) -> PathBuf {
        self.manuscript_path(project).with_extension("pdf")
    }
}

fn export(study: &Study, project: &Path, pandoc: &Path) -> Result<PathBuf> {
    let file = study.manuscript_path(project);
    ensure!(
        study.authored && fs::read_to_string(&file)? == study.article,
        "검증한 원고와 저장한 원고가 다릅니다."
    );
    ensure!(
        !file.with_extension("pdf").try_exists()?,
        "기존 PDF는 덮어쓰지 않습니다."
    );
    ensure!(
        pandoc.is_absolute()
            && pandoc.is_file()
            && !pandoc.canonicalize()?.starts_with(project.canonicalize()?),
        "연구 폴더 밖의 신뢰하는 Pandoc 실행 파일을 지정하세요."
    );
    let engine = compile::find_engine().context("Tectonic이 필요합니다.")?;
    // Reserve room before long tables so the repeated header has some data.
    let outcome = compile::compile_markdown_with(
        pandoc,
        &engine,
        &file,
        study.typeset.as_deref(),
        &[
            "--shift-heading-level-by=-1",
            "--variable=fontsize:11pt",
            r"--variable=header-includes:\AddToHook{cmd/section/before}{\par\ifdim\dimexpr\pagegoal-\pagetotal\relax<24\baselineskip\newpage\fi}",
            r"--variable=header-includes:\AddToHook{cmd/subsection/before}{\par\ifdim\dimexpr\pagegoal-\pagetotal\relax<20\baselineskip\newpage\fi}",
            r"--variable=header-includes:\AddToHook{env/longtable/before}{\par\ifdim\dimexpr\pagegoal-\pagetotal\relax<14\baselineskip\newpage\fi}",
        ],
    )?;
    let pdf = outcome.pdf.context(outcome.log.clone())?;
    if let Some(problem) = compile::missing_glyphs(&outcome.log) {
        bail!("{problem}");
    }
    Ok(pdf)
}

pub fn cli(args: Vec<OsString>, general: bool) -> Result<()> {
    let [stage, project, root, extra @ ..] = args.as_slice() else {
        bail!(
            "--study <prepare|run|linkage|register|validate|pool-keys|verify|search|evidence|check-texts|author|review|influence|revise|correct|reassess|counts|pdf> PROJECT THINK_TANK [option value]"
        );
    };
    let project = Path::new(project);
    let tool = Tool::select(root.into())?;
    let action = match (stage.to_str(), extra) {
        (Some("prepare"), [flag, path]) if flag == "--plan" => Action::Prepare(path.into()),
        (Some("linkage"), [flag, path]) if general && flag == "--plan" => {
            Action::Linkage(path.into())
        }
        (Some("register"), [flag, path]) if general && flag == "--plan" => {
            Action::Register(path.into())
        }
        (Some("validate"), [flag, path]) if general && flag == "--plan" => {
            Action::Validate(path.into())
        }
        (Some("pool-keys"), [flag, path]) if general && flag == "--plan" => {
            Action::PoolKeys(path.into())
        }
        (Some("evidence"), [flag, path]) if general && flag == "--plan" => {
            Action::Evidence(path.into())
        }
        (Some("check-texts"), [flag, path]) if general && flag == "--plan" => {
            Action::CheckTexts(path.into())
        }
        (Some("correct"), [flag, path]) if general && flag == "--plan" => {
            Action::Correct(path.into())
        }
        (Some("run"), []) => Action::Run,
        (Some("verify"), []) => Action::Verify,
        (Some("influence"), []) if general => Action::Influence,
        (Some("counts"), [flag, path]) if general && flag == "--plan" => {
            Action::Counts(path.into())
        }
        (Some("search"), [flag, token]) if general && flag == "--allow-search" => {
            Action::Search(token.to_string_lossy().into_owned())
        }
        (Some("revise"), [flag, token]) if general && flag == "--allow-codex" => {
            Action::Revise(token.to_string_lossy().into_owned())
        }
        (Some("reassess"), [flag, token]) if general && flag == "--allow-codex" => {
            Action::Reassess(token.to_string_lossy().into_owned())
        }
        (Some("author"), [flag, token]) if flag == "--allow-codex" => {
            Action::Author(token.to_string_lossy().into_owned())
        }
        (Some("review"), [flag, token]) if flag == "--allow-codex" => {
            Action::Review(token.to_string_lossy().into_owned())
        }
        (Some("pdf"), []) => Action::Pdf(None),
        (Some("pdf"), [flag, path]) if flag == "--pandoc" => Action::Pdf(Some(path.into())),
        _ => {
            bail!(
                "준비는 --plan, 집필·심사는 --allow-codex와 확인값이 필요합니다. PDF에는 --pandoc을 지정할 수 있습니다."
            )
        }
    };
    let result = execute(&tool, project, action, general)?;
    if stage == "pdf" {
        println!("{}", result.pdf_path(project).display());
    } else if stage == "counts" {
        println!("{}", project.join("study/counts.md").display());
    } else {
        println!("{}", serde_json::to_string(&result)?);
    }
    Ok(())
}
