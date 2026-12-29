//! Paper Factory reads the study. Only the explicitly selected local Think Tank
//! script creates it or appends runs. No executable paths come from research.json.

use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context as _, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use crate::{agent::Engine, thinktank, toolchain};

#[derive(Deserialize)]
pub struct Study {
    #[serde(skip)]
    pub revision: [u8; 32],
    schema_version: u32,
    pub question: String,
    pub hypothesis: String,
    pub alternative: Option<String>,
    pub plan: Option<String>,
    pub stop_when: Option<String>,
    status: Status,
    pub runs: Vec<Run>,
}

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Status {
    Ready,
    Completed,
}

#[derive(Deserialize)]
pub struct Run {
    pub id: String,
    pub kind: Kind,
    pub points: Vec<Point>,
    pub conclusion: String,
    pub next_step: String,
    // Optional provenance recorded by Think Tank. Display only.
    pub code_sha256: Option<String>,
    pub input: Option<InputFile>,
    pub conditions: Option<Conditions>,
    pub python: Option<String>,
}

#[derive(Deserialize)]
pub struct InputFile {
    pub path: PathBuf,
    pub sha256: String,
}

#[derive(Deserialize)]
pub struct Conditions {
    pub atol: Option<f64>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Demo,
    Csv,
}

#[derive(Deserialize, PartialEq)]
pub struct Point {
    pub size: u64,
    pub value: f64,
}

impl Study {
    pub fn open(folder: &Path) -> Result<Self> {
        let path = folder.join("research.json");
        let data =
            fs::read(&path).with_context(|| format!("{}을 읽지 못했습니다", path.display()))?;
        Self::parse(&data).context("research.json을 확인하세요")
    }

    fn parse(data: &[u8]) -> Result<Self> {
        let mut study: Self = serde_json::from_slice(data)?;
        study.revision = Sha256::digest(data).into();
        ensure!(
            study.schema_version == 1,
            "지원하지 않는 연구 형식입니다 (버전 {})",
            study.schema_version
        );
        ensure!(
            !study.question.trim().is_empty(),
            "연구 질문이 비어 있습니다"
        );
        ensure!(
            (study.status == Status::Ready) == study.runs.is_empty(),
            "연구 상태와 실행 기록이 일치하지 않습니다"
        );
        let mut ids = HashSet::new();
        for run in &study.runs {
            ensure!(
                !run.id.trim().is_empty() && ids.insert(&run.id),
                "실행 ID가 비어 있거나 중복됩니다"
            );
            ensure!(
                !run.conclusion.trim().is_empty() && !run.next_step.trim().is_empty(),
                "결론 또는 다음 실험이 비어 있습니다"
            );
            ensure!(
                !run.points.is_empty()
                    && run.points.iter().all(|p| p.size > 0 && p.value.is_finite()),
                "{}의 수치 데이터가 올바르지 않습니다",
                run.id
            );
        }
        Ok(study)
    }
}

pub enum Action {
    Init {
        question: String,
        hypothesis: String,
    },
    Run {
        source: Source,
        atol: String,
    },
    Verify {
        id: String,
        source: Option<PathBuf>,
    },
}

pub enum Source {
    Demo,
    Csv(PathBuf),
}

/// The user's choice lives outside the study, keyed by its local directory.
/// A different checkout or edited script requires a new explicit choice.
#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
pub struct Tool {
    pub root: PathBuf,
    pub sha256: String,
    #[serde(default)]
    pub auto_sha256: Option<String>,
    #[serde(default)]
    pub codex_sha256: Option<String>,
    #[serde(default)]
    pub scholar_sha256: Option<String>,
    #[serde(default)]
    pub events_sha256: Option<String>,
    #[serde(default)]
    pub study_sha256: Option<String>,
    #[serde(default)]
    pub journal_sha256: Option<String>,
    #[serde(default)]
    pub convergence_sha256: Option<String>,
    #[serde(default)]
    pub three_body_sha256: Option<String>,
    #[serde(default)]
    pub fast_three_body_sha256: Option<String>,
    #[serde(default)]
    pub selection_sha256: Option<String>,
    #[serde(default)]
    pub policy_sha256: Option<String>,
    #[serde(default)]
    pub queue_sha256: Option<String>,
    #[serde(default)]
    pub refinement_sha256: Option<String>,
    #[serde(default)]
    pub revision_sha256: Option<String>,
    #[serde(default)]
    pub dissociation_sha256: Option<String>,
    #[serde(default)]
    ddp_train_sha256: Option<String>,
    #[serde(default)]
    bootstrap_sha256: Option<String>,
    /// Whether scholar.py and autoresearch.py can use Claude Code.
    #[serde(skip)]
    claude: [bool; 2],
    // Set on a background job's copy only. Never restore consent from disk.
    #[serde(skip)]
    allowed: Option<Engine>,
}

const SCRIPT: &str = "scripts/research.py";
const AUTO: &str = "scripts/autoresearch.py";
const CODEX: &str = "scripts/_codex_study.py";
const SCHOLAR: &str = "scripts/scholar.py";
const EVENTS: &str = "scripts/events.py";
const STUDY: &str = "scripts/study.py";
const JOURNAL: &str = "scripts/journal.py";
const JOURNAL_MODULES: &[&str] = &[
    JOURNAL,
    "scripts/journal_analysis.py",
    "scripts/journal_validation.py",
    "scripts/journal_reporting.py",
    "scripts/journal_venue.py",
    "scripts/journal_target.py",
    "scripts/journal_submission.py",
    "scripts/lookup_orcid.py",
    "scripts/journal_refine.py",
    "scripts/journal_trials.py",
    "scripts/retained_series.py",
    "scripts/retained_gaps.py",
    "scripts/retained_rank.py",
    "scripts/sensor_metrics.py",
    "scripts/journal_sensors.py",
    "scripts/journal_transactions.py",
    "scripts/transactions_text.py",
    "scripts/journal_round.py",
    "scripts/journal_revision.py",
    "scripts/journal_after.py",
    "scripts/journal_remeasure.py",
    "scripts/journal_compare.py",
    "scripts/journal_package.py",
    "scripts/journal_portable.py",
    "scripts/journal_robustness.py",
    "scripts/journal_post.py",
    "scripts/journal_counterexamples.py",
    "scripts/journal_alternative_ranks.py",
    "scripts/journal_fixed_entry.py",
    "scripts/journal_yield.py",
    "scripts/journal_nested_risk.py",
    "scripts/journal_challenge.py",
    "scripts/journal_claims.py",
    "scripts/journal_figures.py",
    "scripts/journal_scorers.py",
    "scripts/journal_downside.py",
    "scripts/journal_repeats.py",
    "scripts/journal_repeated_cost.py",
    "scripts/journal_reference.py",
    "scripts/journal_dilation.py",
    "scripts/journal_coupled_errors.py",
    "scripts/journal_opportunity.py",
    "scripts/journal_opportunity_report.py",
    "scripts/journal_coupled.py",
    "scripts/journal_modes.py",
    "scripts/journal_regret.py",
    "scripts/journal_tradeoffs.py",
    "scripts/journal_budget.py",
    "scripts/journal_curve.py",
    "scripts/journal_choice.py",
    "scripts/journal_gaps.py",
    "scripts/journal_fragility.py",
    "scripts/journal_variants.py",
    "scripts/journal_details.py",
    "scripts/journal_entry.py",
    "scripts/journal_export.py",
    "scripts/journal_followup.py",
    "scripts/journal_author.py",
    "scripts/journal_frontier.py",
    "scripts/journal_linkage.py",
    "scripts/journal_measurements.py",
    "scripts/journal_oscillators.py",
    "scripts/journal_repetition.py",
    "scripts/journal_reproduce.py",
    "scripts/journal_raw_events.py",
    "scripts/journal_selection.py",
    "scripts/journal_response.py",
    "scripts/journal_sensitivity.py",
    "scripts/journal_shape.py",
    "scripts/journal_sources.py",
    "scripts/journal_thresholds.py",
    "scripts/journal_transfer.py",
    "scripts/journal_values.py",
    "scripts/journal_verify.py",
    "scripts/journal_writing.py",
    "scripts/_two_body.py",
    "scripts/_three_body.py",
];
/// The command and the solver whose hashes a convergence result records.
const TWO_BODY: [&str; 2] = ["scripts/convergence.py", "scripts/_two_body.py"];
const THREE_BODY: [&str; 2] = [
    "scripts/three_body_convergence.py",
    "scripts/_three_body.py",
];
const FAST_THREE: [&str; 3] = [
    "scripts/three_body_fast.py",
    "scripts/_tt3.c",
    if cfg!(windows) {
        "scripts/_tt3.pyd"
    } else {
        "scripts/_tt3.so"
    },
];
const SELECTION: &str = "scripts/basis_selection.py";
const POLICY: &str = "scripts/basis_policy.py";
const QUEUE: &str = "scripts/basis_queue.py";
const REFINEMENT: &str = "scripts/refinement.py";
const REVISION: &str = "scripts/revision_check.py";
const DISSOCIATION: &str = "scripts/dissociation.py";
const DDP_TRAIN: &str = "scripts/ddp_train.py";
const BOOTSTRAP: &str = "scripts/bootstrap.py";
const GIT_RUNTIME: &str = "scripts/_git_runtime.py";
const AGENT_CLI: &str = "scripts/_agent_cli.py";
pub const NEEDS_UPDATE: &str = "선택한 Think Tank에서는 Claude Code로 연구할 수 없습니다. Think Tank를 최신 버전으로 업데이트한 뒤 변경을 눌러 다시 선택하세요.";

#[derive(Clone, Copy, PartialEq)]
pub enum Script {
    Manual,
    Events,
    Study,
    Journal,
    Auto,
    Codex,
    Scholar,
    TwoBody,
    ThreeBody,
    BasisSelection,
    BasisPolicy,
    BasisQueue,
    Refinement,
    Revision,
    Dissociation,
}

fn digest(root: &Path, name: &str) -> Result<String> {
    let script = root.join(name);
    ensure!(script.is_file(), "선택한 폴더에 {name}가 없습니다");
    ensure!(
        script.canonicalize()?.starts_with(root.canonicalize()?),
        "Think Tank 밖의 스크립트는 실행할 수 없습니다"
    );
    Ok(format!("{:x}", Sha256::digest(fs::read(script)?)))
}

// Read the option without running the script. Both hashes cover these files.
fn takes_claude(root: &Path) -> [bool; 2] {
    let option = Engine::Claude.consent();
    [SCHOLAR, AUTO]
        .map(|name| fs::read_to_string(root.join(name)).is_ok_and(|s| s.contains(option)))
}

// Installation has separate consent and is never part of replay.
fn bootstrap_digest(root: &Path) -> Result<Option<String>> {
    if !root.join(BOOTSTRAP).try_exists()? {
        return Ok(None);
    }
    let mut hash = Sha256::new();
    for name in [
        BOOTSTRAP,
        GIT_RUNTIME,
        AGENT_CLI,
        "scripts/setup_experiments.py",
        "requirements.txt",
        "requirements-llm.txt",
    ] {
        let path = root.join(name);
        toolchain::uv::check_path(&path)?;
        if path.try_exists()? {
            ensure!(
                path.canonicalize()? == root.canonicalize()?.join(name),
                "설치 파일의 연결 경로를 확인하세요. {name}"
            );
            hash.update(name);
            hash.update(digest(root, name)?);
        }
    }
    Ok(Some(format!("{:x}", hash.finalize())))
}

// Every local module that the convergence command imports.
fn convergence_digest(root: &Path, [script, solver]: [&str; 2]) -> Result<Option<String>> {
    if !root.join(script).is_file() || !root.join(solver).is_file() {
        return Ok(None);
    }
    let mut hash = Sha256::new();
    for name in [
        script,
        solver,
        AUTO,
        SCRIPT,
        "scripts/_research_models.py",
        "scripts/_publication_files.py",
    ] {
        if root.join(name).try_exists()? {
            hash.update(name);
            hash.update(digest(root, name)?);
        }
    }
    Ok(Some(format!("{:x}", hash.finalize())))
}

// The optional binary is built separately. Never load one added or replaced after selection.
fn fast_three_digest(root: &Path) -> Result<Option<String>> {
    let mut hash = Sha256::new();
    for name in FAST_THREE {
        if !root.join(name).is_file() {
            return Ok(None);
        }
        hash.update(name);
        hash.update(digest(root, name)?);
    }
    Ok(Some(format!("{:x}", hash.finalize())))
}

// The optional comparison imports both solvers. Adding it must not invalidate
// previously pinned, local-only studies.
fn selection_digest(root: &Path) -> Result<Option<String>> {
    let mut hash = Sha256::new();
    for name in [
        SELECTION,
        "scripts/_basis_selection.py",
        "scripts/_experiment_choice.py",
        AGENT_CLI,
        AUTO,
        SCRIPT,
        "scripts/_research_models.py",
        "scripts/_publication_files.py",
    ]
    .into_iter()
    .chain(TWO_BODY)
    .chain(THREE_BODY)
    {
        if !root.join(name).is_file() {
            return Ok(None);
        }
        hash.update(name);
        hash.update(digest(root, name)?);
    }
    Ok(Some(format!("{:x}", hash.finalize())))
}

fn refinement_digest(root: &Path, selection: Option<&str>) -> Result<Option<String>> {
    extension_digest(root, selection, [REFINEMENT, "scripts/_refinement.py"])
}

fn policy_digest(root: &Path, selection: Option<&str>) -> Result<Option<String>> {
    extension_digest(root, selection, [POLICY, "scripts/_basis_policy.py"])
}

fn queue_digest(root: &Path, selection: Option<&str>) -> Result<Option<String>> {
    extension_digest(
        root,
        selection,
        [
            QUEUE,
            "scripts/_basis_budget.py",
            "scripts/_basis_retry.py",
            "scripts/_basis_policy.py",
            "scripts/_refinement.py",
        ],
    )
}

fn extension_digest<const N: usize>(
    root: &Path,
    selection: Option<&str>,
    modules: [&str; N],
) -> Result<Option<String>> {
    let Some(base) = selection else {
        return Ok(None);
    };
    let mut hash = Sha256::new();
    hash.update(base);
    for name in modules {
        if !root.join(name).is_file() {
            return Ok(None);
        }
        hash.update(digest(root, name)?);
    }
    Ok(Some(format!("{:x}", hash.finalize())))
}

fn journal_digest(root: &Path, study: Option<&str>) -> Result<Option<String>> {
    let Some(shared) = study else { return Ok(None) };
    let mut hash = Sha256::new();
    hash.update(shared);
    for &name in JOURNAL_MODULES {
        if !root.join(name).is_file() {
            return Ok(None);
        }
        hash.update(name);
        hash.update(digest(root, name)?);
    }
    Ok(Some(format!("{:x}", hash.finalize())))
}

fn study_digest(root: &Path) -> Result<Option<String>> {
    let Some(shared) = events_digest(root)? else {
        return Ok(None);
    };
    let mut hash = Sha256::new();
    hash.update(shared);
    for name in [
        STUDY,
        "scripts/study_prepare.py",
        "scripts/_study_units.py",
        "scripts/_study_events.py",
        "scripts/_study_history.py",
        "scripts/study_counts.py",
        "scripts/study_replication.py",
        "scripts/study_revision.py",
        "scripts/study_linkage.py",
        "scripts/study_holdout.py",
        "scripts/study_opportunities.py",
        "scripts/study_fulltext.py",
        "scripts/_study_stats.py",
        "scripts/_study_paper.py",
        "scripts/study_literature.py",
        "scripts/_scholar_sources.py",
    ] {
        if !root.join(name).is_file() {
            return Ok(None);
        }
        hash.update(name);
        hash.update(digest(root, name)?);
    }
    Ok(Some(format!("{:x}", hash.finalize())))
}

fn events_digest(root: &Path) -> Result<Option<String>> {
    let mut hash = Sha256::new();
    for name in [
        EVENTS,
        "scripts/event_prepare.py",
        "scripts/_event_analysis.py",
        "scripts/_event_paper.py",
        "scripts/_scholar_model.py",
        "scripts/_publication_files.py",
        "scripts/_research_models.py",
        "scripts/_quadrature.py",
        SCRIPT,
        AUTO,
        CODEX,
        AGENT_CLI,
    ] {
        if !root.join(name).is_file() {
            return Ok(None);
        }
        hash.update(name);
        hash.update(digest(root, name)?);
    }
    Ok(Some(format!("{:x}", hash.finalize())))
}

// Keep the numerical runner's pinned inputs independent from the paper track.
fn scholar_digest(root: &Path) -> Result<Option<String>> {
    if !root.join(SCHOLAR).is_file() {
        return Ok(None);
    }
    let mut names = vec![SCHOLAR.to_owned(), SCRIPT.to_owned()];
    for name in [
        AUTO,
        "scripts/_research_models.py",
        "scripts/_publication_files.py",
        CODEX,
        AGENT_CLI,
        "scripts/_quadrature.py",
    ] {
        if root.join(name).try_exists()? {
            names.push(name.to_owned());
        }
    }
    for entry in fs::read_dir(root.join("scripts"))? {
        let file = entry?.file_name();
        if let Some(name) = file.to_str()
            && name.starts_with("_scholar_")
            && name.ends_with(".py")
        {
            names.push(format!("scripts/{name}"));
        }
    }
    names.sort();
    let mut hash = Sha256::new();
    for name in names {
        hash.update(name.as_bytes());
        hash.update(digest(root, &name)?);
    }
    Ok(Some(format!("{:x}", hash.finalize())))
}

/// A calculation that could neither confirm nor refute the saved result.
#[derive(Debug)]
pub struct Unconfirmed(String);

impl std::fmt::Display for Unconfirmed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Unconfirmed {}

pub fn checked_output(command: &mut Command) -> Result<Vec<u8>> {
    let output = command
        .output()
        .context("Think Tank를 실행하지 못했습니다")?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = serde_json::from_str::<serde_json::Value>(&stderr).ok();
        if output.status.code() == Some(3)
            && let Some(message) = detail.as_ref().and_then(|v| v["unconfirmed"].as_str())
        {
            return Err(Unconfirmed(message.to_owned()).into());
        }
        let message = detail
            .as_ref()
            .and_then(|v| v["error"].as_str())
            .unwrap_or(stderr.trim());
        bail!("Think Tank 실행 실패 ({}). {message}", output.status);
    }
    Ok(output.stdout)
}

impl Tool {
    pub fn select(root: PathBuf) -> Result<Self> {
        ensure!(
            root.is_absolute(),
            "Think Tank 폴더의 전체 경로를 선택하세요"
        );
        let sha256 = digest(&root, SCRIPT)?;
        let auto_sha256 = if root.join(AUTO).is_file() {
            let mut hash = Sha256::new();
            for name in [
                AUTO,
                "scripts/_research_models.py",
                "scripts/_publication_files.py",
                "scripts/mixing_angle.py",
                "scripts/_quadrature.py",
            ] {
                if root.join(name).try_exists()? {
                    hash.update(name);
                    hash.update(digest(&root, name)?);
                }
            }
            Some(format!("{:x}", hash.finalize()))
        } else {
            None
        };
        let codex_sha256 =
            if root.join(CODEX).is_file() && root.join("scripts/_quadrature.py").is_file() {
                let mut pin = digest(&root, CODEX)?;
                if root.join(AGENT_CLI).try_exists()? {
                    pin = format!("{:x}", Sha256::digest(pin + &digest(&root, AGENT_CLI)?));
                }
                Some(pin)
            } else {
                None
            };
        let selection_sha256 = selection_digest(&root)?;
        let study_sha256 = study_digest(&root)?;
        Ok(Self {
            scholar_sha256: scholar_digest(&root)?,
            events_sha256: events_digest(&root)?,
            journal_sha256: journal_digest(&root, study_sha256.as_deref())?,
            study_sha256,
            convergence_sha256: convergence_digest(&root, TWO_BODY)?,
            three_body_sha256: convergence_digest(&root, THREE_BODY)?,
            fast_three_body_sha256: fast_three_digest(&root)?,
            refinement_sha256: refinement_digest(&root, selection_sha256.as_deref())?,
            policy_sha256: policy_digest(&root, selection_sha256.as_deref())?,
            queue_sha256: queue_digest(&root, selection_sha256.as_deref())?,
            revision_sha256: root
                .join(REVISION)
                .is_file()
                .then(|| digest(&root, REVISION))
                .transpose()?,
            dissociation_sha256: root
                .join(DISSOCIATION)
                .is_file()
                .then(|| digest(&root, DISSOCIATION))
                .transpose()?,
            selection_sha256,
            bootstrap_sha256: bootstrap_digest(&root)?,
            claude: takes_claude(&root),
            ddp_train_sha256: root
                .join(DDP_TRAIN)
                .is_file()
                .then(|| digest(&root, DDP_TRAIN))
                .transpose()?,
            root,
            sha256,
            auto_sha256,
            codex_sha256,
            allowed: None,
        })
    }

    /// Compare a saved result with the two scripts that calculated it.
    pub fn has_convergence_code(
        &self,
        script: Script,
        saved: &BTreeMap<String, String>,
    ) -> Result<bool> {
        let mut current = BTreeMap::new();
        for script in if script == Script::ThreeBody {
            THREE_BODY
        } else {
            TWO_BODY
        } {
            let name = script.trim_start_matches("scripts/").to_owned();
            current.insert(name, digest(&self.root, script)?);
        }
        if script == Script::ThreeBody && saved.contains_key("three_body_fast.py") {
            if self.fast_three_body_sha256.is_none()
                || self.fast_three_body_sha256 != fast_three_digest(&self.root)?
            {
                return Ok(false);
            }
            for name in FAST_THREE {
                current.insert(
                    name.trim_start_matches("scripts/").to_owned(),
                    digest(&self.root, name)?,
                );
            }
        }
        Ok(*saved == current)
    }

    // _scholar_ddp.py is already included in the scholar helper digest.
    pub fn check_ddp(&self) -> Result<()> {
        ensure!(
            self.root.join("scripts/_scholar_ddp.py").is_file()
                && self.root.join(DDP_TRAIN).is_file()
                && self.ddp_train_sha256.as_ref() == Some(&digest(&self.root, DDP_TRAIN)?),
            "DDP 학습 도구가 없거나 변경되었습니다. scripts/_scholar_ddp.py와 scripts/ddp_train.py를 확인하고 로컬 Think Tank를 다시 선택하세요."
        );
        Ok(())
    }

    pub fn prepare_training(
        &self,
        project: &Path,
        cuda: bool,
        llm: bool,
    ) -> Result<Option<PathBuf>> {
        ensure!(
            self.bootstrap_sha256 == bootstrap_digest(&self.root)?,
            "실험 설치 도구나 요구 패키지가 변경되었습니다. 내용을 확인하고 Think Tank를 다시 선택하세요."
        );
        if self.bootstrap_sha256.is_some() {
            let path = std::env::var_os("PATH").unwrap_or_default();
            let project = project.canonicalize()?;
            let uv = toolchain::uv::Uv::ensure(&self.root, &path, Some(&project))?;
            return uv.training(&project, cuda, llm).map(Some);
        }
        Ok(None)
    }

    pub(crate) fn settings_path(project: &Path) -> Result<PathBuf> {
        let path = project.canonicalize()?;
        let key = Sha256::digest(path.as_os_str().as_encoded_bytes());
        Ok(thinktank::data_dir()
            .context("앱 데이터 폴더를 찾지 못했습니다")?
            .join("research")
            .join(format!("{key:x}.json")))
    }

    pub fn saved(project: &Path) -> Option<Self> {
        let data = fs::read(Self::settings_path(project).ok()?).ok()?;
        let mut tool: Self = serde_json::from_slice(&data).ok()?;
        tool.claude = takes_claude(&tool.root);
        Some(tool)
    }

    pub fn save(&self, project: &Path) -> Result<()> {
        let path = Self::settings_path(project)?;
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, serde_json::to_vec(self)?)?;
        Ok(())
    }

    fn checked_script(&self, project: &Path, script: Script) -> Result<PathBuf> {
        ensure!(
            project.is_absolute() && self.root.is_absolute(),
            "연구와 도구 폴더의 전체 경로를 입력하세요"
        );
        ensure!(
            self.sha256 == digest(&self.root, SCRIPT)?,
            "research.py가 변경되었습니다. 내용을 확인한 뒤 Think Tank를 다시 선택하세요"
        );
        let script = if script == Script::Journal {
            ensure!(
                self.journal_sha256.is_some()
                    && self.journal_sha256
                        == journal_digest(&self.root, study_digest(&self.root)?.as_deref())?,
                "학술지 원고 도구가 없거나 변경됐습니다. 로컬 Think Tank를 확인하고 다시 선택하세요."
            );
            self.root.join(JOURNAL)
        } else if script == Script::Study {
            ensure!(
                self.study_sha256.is_some() && self.study_sha256 == study_digest(&self.root)?,
                "연구 검증 모듈이 없거나 변경되었습니다. 도구를 확인하고 다시 선택하세요."
            );
            self.root.join(STUDY)
        } else if script == Script::Events {
            ensure!(
                self.events_sha256.is_some() && self.events_sha256 == events_digest(&self.root)?,
                "이벤트 연구 모듈이 없거나 변경되었습니다. 로컬 Think Tank를 확인한 뒤 다시 선택하세요."
            );
            self.root.join(EVENTS)
        } else if script == Script::Scholar {
            ensure!(
                self.scholar_sha256.is_some() && self.scholar_sha256 == scholar_digest(&self.root)?,
                "논문 연구 도구가 없거나 변경되었습니다. scripts/scholar.py와 모듈을 확인한 뒤 로컬 Think Tank를 다시 선택하세요"
            );
            self.root.join(SCHOLAR)
        } else if script == Script::Dissociation {
            ensure!(
                self.dissociation_sha256.as_deref() == Some(&digest(&self.root, DISSOCIATION)?),
                "해리 문턱 도구가 없거나 변경되었습니다. 로컬 Think Tank를 다시 선택하세요."
            );
            self.root.join(DISSOCIATION)
        } else if script == Script::Revision {
            ensure!(
                self.revision_sha256.as_deref() == Some(&digest(&self.root, REVISION)?),
                "원고 대조 도구가 없거나 변경되었습니다. 로컬 Think Tank를 다시 선택하세요."
            );
            self.root.join(REVISION)
        } else if script == Script::Refinement {
            ensure!(
                self.refinement_sha256.is_some()
                    && self.refinement_sha256
                        == refinement_digest(&self.root, selection_digest(&self.root)?.as_deref())?,
                "추가 검산 도구가 없거나 변경되었습니다. 로컬 Think Tank 폴더를 확인한 뒤 다시 선택하세요"
            );
            self.root.join(REFINEMENT)
        } else if script == Script::BasisQueue {
            ensure!(
                self.queue_sha256.is_some()
                    && self.queue_sha256
                        == queue_digest(&self.root, selection_digest(&self.root)?.as_deref())?,
                "묶음 검산 도구가 없거나 변경되었습니다. 확인한 Think Tank 폴더를 다시 선택하세요."
            );
            self.root.join(QUEUE)
        } else if script == Script::BasisPolicy {
            ensure!(
                self.policy_sha256.is_some()
                    && self.policy_sha256
                        == policy_digest(&self.root, selection_digest(&self.root)?.as_deref())?,
                "학습 비교 도구가 없거나 변경되었습니다. 확인한 Think Tank 폴더를 다시 선택하세요."
            );
            self.root.join(POLICY)
        } else if script == Script::BasisSelection {
            ensure!(
                self.selection_sha256.is_some()
                    && self.selection_sha256 == selection_digest(&self.root)?,
                "조건 비교 도구가 없거나 변경되었습니다. 로컬 Think Tank 폴더를 확인한 뒤 다시 선택하세요"
            );
            self.root.join(SELECTION)
        } else if script == Script::TwoBody {
            ensure!(
                self.convergence_sha256.is_some()
                    && self.convergence_sha256 == convergence_digest(&self.root, TWO_BODY)?,
                "2체 수렴 검증 도구가 없거나 변경되었습니다. scripts/convergence.py와 모듈을 확인한 뒤 로컬 Think Tank를 다시 선택하세요"
            );
            self.root.join(TWO_BODY[0])
        } else if script == Script::ThreeBody {
            ensure!(
                self.three_body_sha256.is_some()
                    && self.three_body_sha256 == convergence_digest(&self.root, THREE_BODY)?,
                "3체 수렴 검증 도구가 없거나 변경되었습니다. scripts/three_body_convergence.py와 모듈을 확인한 뒤 로컬 Think Tank를 다시 선택하세요"
            );
            self.root.join(THREE_BODY[0])
        } else if script != Script::Manual {
            let selected = Self::select(self.root.clone())?;
            ensure!(
                self.auto_sha256.is_some() && self.auto_sha256 == selected.auto_sha256,
                "자율 연구 도구가 없거나 변경되었습니다. scripts/autoresearch.py와 모듈을 확인하고 Think Tank를 다시 선택하세요"
            );
            if script == Script::Codex {
                ensure!(
                    self.codex_sha256.is_some() && self.codex_sha256 == selected.codex_sha256,
                    "AI 자율 연구 모듈이 없거나 변경되었습니다. scripts/_codex_study.py를 확인하고 Think Tank를 다시 선택하세요"
                );
            }
            self.root.join(AUTO)
        } else {
            self.root.join(SCRIPT)
        };
        if project.exists() {
            ensure!(
                !script.canonicalize()?.starts_with(project.canonicalize()?)
                    && !project
                        .canonicalize()?
                        .starts_with(self.root.join("scripts").canonicalize()?),
                "연구 폴더 밖의 Think Tank를 선택하세요"
            );
        }
        Ok(script)
    }

    pub fn with_agent(mut self, allowed: Option<Engine>) -> Self {
        self.allowed = allowed;
        self
    }

    /// An earlier Think Tank knows only Codex. Never use Codex in its place.
    pub fn check_agent(&self, agent: Engine, script: Script) -> Result<()> {
        let [scholar, auto] = self.claude;
        ensure!(
            agent == Engine::Codex
                || if script == Script::Scholar {
                    scholar
                } else {
                    auto
                },
            NEEDS_UPDATE
        );
        Ok(())
    }

    /// Whether at least one kind of study can use the agent.
    pub fn supports(&self, agent: Engine) -> bool {
        agent == Engine::Codex || self.claude.contains(&true)
    }

    pub fn script(&self, project: &Path, script: Script, install: bool) -> Result<Command> {
        self.script_with_kernel(project, script, install, false)
    }

    pub(crate) fn script_with_kernel(
        &self,
        project: &Path,
        script: Script,
        install: bool,
        fast: bool,
    ) -> Result<Command> {
        let file = self.checked_script(project, script)?;
        let (file, subcommand) = if fast {
            ensure!(
                self.fast_three_body_sha256.is_some()
                    && self.fast_three_body_sha256 == fast_three_digest(&self.root)?,
                "3체 가속 모듈이 없거나 변경되었습니다. 계산 당시의 모듈과 로컬 Think Tank를 확인하세요."
            );
            if matches!(script, Script::BasisPolicy | Script::BasisQueue) {
                (file, Some("--fast"))
            } else {
                let command = match script {
                    Script::ThreeBody => "convergence",
                    Script::BasisSelection => "selection",
                    Script::Refinement => "refinement",
                    _ => anyhow::bail!("이 작업에는 3체 가속 모듈을 사용할 수 없습니다."),
                };
                (self.root.join(FAST_THREE[0]), Some(command))
            }
        } else {
            (file, None)
        };
        let python = toolchain::research_python(&self.root, project, install)?;
        let mut command = self.command(&python, &file);
        if let Some(name) = subcommand {
            command.arg(name);
        }
        if let Some(agent) = self.allowed
            && matches!(
                script,
                Script::Codex
                    | Script::Scholar
                    | Script::BasisSelection
                    | Script::Events
                    | Script::Study
                    | Script::Journal
            )
        {
            let path = crate::agent::path_for(agent, project, &self.root)?;
            toolchain::cli::account_only(&mut command);
            command
                .env("PATH", path)
                .env("NoDefaultCurrentDirectoryInExePath", "1");
        }
        Ok(command)
    }

    fn command(&self, python: &Path, script: &Path) -> Command {
        // Allow sibling imports from the trusted scripts directory. Ignore
        // PYTHONPATH and site hooks, and never run in the study directory.
        let mut command = toolchain::no_window(Command::new(python));
        command
            .current_dir(&self.root)
            .args(["-E", "-s", "-S", "-B", "-X", "utf8"])
            .arg(script);
        command
    }

    fn configure(command: &mut Command, project: &Path, action: &Action) -> Result<()> {
        match action {
            Action::Init {
                question,
                hypothesis,
            } => {
                ensure!(!question.trim().is_empty(), "연구 질문을 입력하세요");
                command
                    .arg("init")
                    .arg(project)
                    .arg(format!("--question={question}"));
                if !hypothesis.is_empty() {
                    command.arg(format!("--hypothesis={hypothesis}"));
                }
            }
            Action::Run { source, atol } => {
                command.arg("run").arg(project);
                match source {
                    Source::Demo => {
                        command.arg("--demo");
                    }
                    Source::Csv(input) => {
                        ensure!(
                            input.is_absolute() && input.is_file(),
                            "분석할 CSV 파일을 선택하세요"
                        );
                        command.arg("--input").arg(input);
                    }
                }
                if !atol.is_empty() {
                    command.arg(format!("--atol={atol}"));
                }
            }
            Action::Verify { id, source } => {
                command
                    .arg("verify")
                    .arg(project)
                    .arg(format!("--run-id={id}"));
                if let Some(path) = source {
                    ensure!(
                        path.is_absolute() && path.is_file(),
                        "대조할 원본 CSV를 선택하세요"
                    );
                    command.arg("--input").arg(path);
                }
            }
        }
        Ok(())
    }

    pub fn execute(&self, project: &Path, action: Action) -> Result<Study> {
        let mut command = self.script(
            project,
            Script::Manual,
            !matches!(action, Action::Verify { .. }),
        )?;
        Self::configure(&mut command, project, &action)?;
        let previous = if matches!(action, Action::Run { .. }) {
            Some(Study::open(project)?)
        } else {
            None
        };
        let verifying = matches!(action, Action::Verify { .. })
            .then(|| Study::open(project).map(|study| study.revision))
            .transpose()?;
        let stdout = checked_output(&mut command)?;

        // A successful exit alone is not a result. Verify the new on-disk run.
        let study = Study::open(project)?;
        if let Some(previous) = previous {
            let kind = if matches!(
                action,
                Action::Run {
                    source: Source::Demo,
                    ..
                }
            ) {
                Kind::Demo
            } else {
                Kind::Csv
            };
            ensure!(
                study.runs.len() == previous.runs.len() + 1
                    && previous
                        .runs
                        .iter()
                        .zip(&study.runs)
                        .all(|(a, b)| a.id == b.id)
                    && study.runs.last().is_some_and(|run| run.kind == kind),
                "research.json에 해당 실행이 추가되지 않았습니다. 연구를 다시 열어 확인하세요"
            );
        } else if let Action::Verify { id, source } = action {
            let result: serde_json::Value = serde_json::from_slice(&stdout)?;
            ensure!(
                result["verified"] == true
                    && result["id"] == id
                    && Some(study.revision) == verifying
                    && study
                        .runs
                        .iter()
                        .any(|run| run.id == id && (source.is_none() || run.kind == Kind::Csv))
                    && (source.is_none() || result["csv_file_checked"] == true),
                "검증 결과와 실행 기록 또는 원본 CSV 확인 범위가 일치하지 않습니다"
            );
        } else {
            ensure!(study.runs.is_empty(), "새 연구에 기존 실행 기록이 있습니다");
        }
        Ok(study)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_the_minimum_contract_and_rejects_invalid_history() {
        let mut json = json!({
            "schema_version": 1, "question": "어떻게 변할까?", "hypothesis": "",
            "status": "ready", "runs": [], "tool": "scripts/untrusted.py"
        });
        let parse = |v: &serde_json::Value| Study::parse(v.to_string().as_bytes());
        assert!(parse(&json).unwrap().runs.is_empty());
        json["status"] = json!("completed");
        assert!(parse(&json).is_err());
        let run = json!({"id": "1", "kind": "csv", "points": [{"size": 4, "value": 0.12345678901234566}],
            "conclusion": "기록한 결론", "next_step": "다음 조건"});
        json["runs"] = json!([run]);
        let study = parse(&json).unwrap();
        assert_eq!(study.runs[0].points[0].value, 0.12345678901234566);
        assert_eq!(study.runs[0].conclusion, "기록한 결론");
        json["schema_version"] = json!(2);
        assert!(parse(&json).is_err());
        json["schema_version"] = json!(1);
        json["runs"] = json!([run, run]);
        assert!(parse(&json).is_err());
        json["runs"] = json!([run]);
        json["runs"][0]["points"][0]["size"] = json!(0);
        assert!(parse(&json).is_err());
    }

    pub(crate) fn test_folder(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "paper-factory-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        root
    }

    #[test]
    fn event_studies_pin_the_reducer_and_shared_model_transport() -> Result<()> {
        let dir = test_folder("events");
        let root = dir.join("tool");
        let study = dir.join("study");
        fs::create_dir_all(root.join("scripts"))?;
        fs::create_dir(&study)?;
        fs::write(root.join(SCRIPT), "research")?;
        let old = Tool::select(root.clone())?;
        for script in [
            EVENTS,
            "scripts/event_prepare.py",
            "scripts/_event_analysis.py",
            "scripts/_event_paper.py",
            "scripts/_scholar_model.py",
            "scripts/_publication_files.py",
            "scripts/_research_models.py",
            "scripts/_quadrature.py",
            AUTO,
            CODEX,
            AGENT_CLI,
        ] {
            fs::write(root.join(script), "trusted")?;
        }
        assert!(old.checked_script(&study, Script::Events).is_err());
        let current = Tool::select(root.clone())?;
        assert_eq!(
            current.checked_script(&study, Script::Events)?,
            root.join(EVENTS)
        );
        for name in ["scripts/event_prepare.py", "scripts/_scholar_model.py"] {
            fs::write(root.join(name), "changed")?;
            assert!(current.checked_script(&study, Script::Events).is_err());
            fs::write(root.join(name), "trusted")?;
        }
        for name in [
            STUDY,
            "scripts/study_prepare.py",
            "scripts/_study_units.py",
            "scripts/_study_events.py",
            "scripts/_study_history.py",
            "scripts/study_counts.py",
            "scripts/study_replication.py",
            "scripts/study_revision.py",
            "scripts/study_linkage.py",
            "scripts/study_holdout.py",
            "scripts/study_opportunities.py",
            "scripts/study_fulltext.py",
            "scripts/_study_stats.py",
            "scripts/_study_paper.py",
            "scripts/study_literature.py",
            "scripts/_scholar_sources.py",
        ] {
            fs::write(root.join(name), "trusted")?;
        }
        assert!(current.checked_script(&study, Script::Study).is_err());
        let pinned = Tool::select(root.clone())?;
        assert_eq!(
            pinned.checked_script(&study, Script::Study)?,
            root.join(STUDY)
        );
        for &name in JOURNAL_MODULES {
            fs::write(root.join(name), "trusted")?;
        }
        assert!(pinned.checked_script(&study, Script::Journal).is_err());
        let journal = Tool::select(root.clone())?;
        assert_eq!(
            journal.checked_script(&study, Script::Journal)?,
            root.join(JOURNAL)
        );
        for name in [
            "scripts/journal_verify.py",
            "scripts/journal_revision.py",
            "scripts/journal_package.py",
            "scripts/journal_curve.py",
            "scripts/journal_fragility.py",
            "scripts/journal_variants.py",
            "scripts/journal_reproduce.py",
            "scripts/journal_raw_events.py",
            "scripts/_two_body.py",
            "scripts/_scholar_model.py",
        ] {
            fs::write(root.join(name), "modified")?;
            assert!(journal.checked_script(&study, Script::Journal).is_err());
            fs::write(root.join(name), "trusted")?;
        }
        for name in [
            "scripts/_study_stats.py",
            "scripts/_study_history.py",
            "scripts/study_counts.py",
            "scripts/study_replication.py",
            "scripts/study_revision.py",
            "scripts/study_linkage.py",
            "scripts/study_holdout.py",
            "scripts/study_opportunities.py",
            "scripts/study_fulltext.py",
        ] {
            fs::write(root.join(name), "changed")?;
            assert!(pinned.checked_script(&study, Script::Study).is_err());
            fs::write(root.join(name), "trusted")?;
        }
        assert!(pinned.checked_script(&study, Script::Events).is_ok());
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn rejects_changed_or_unselected_diagnostic_scripts() -> Result<()> {
        let dir = test_folder("draft-check");
        let root = dir.join("tool");
        let study = dir.join("study");
        fs::create_dir_all(root.join("scripts"))?;
        fs::create_dir(&study)?;
        fs::write(root.join(SCRIPT), "research")?;
        let old = Tool::select(root.clone())?;
        for (file, script) in [
            (REVISION, Script::Revision),
            (DISSOCIATION, Script::Dissociation),
        ] {
            fs::write(root.join(file), "first")?;
            assert!(old.checked_script(&study, script).is_err());
            let current = Tool::select(root.clone())?;
            assert_eq!(current.checked_script(&study, script)?, root.join(file));
            fs::write(root.join(file), "changed")?;
            assert!(current.checked_script(&study, script).is_err());
        }
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn requires_a_separate_unchanged_script_and_passes_only_arguments() {
        let dir = test_folder("trust");
        let root = dir.join("로컬 Think Tank");
        let folder = dir.join("실험 1");
        fs::create_dir_all(root.join("scripts")).unwrap();
        fs::create_dir(&folder).unwrap();
        assert!(Tool::select(root.clone()).is_err());
        fs::write(root.join(SCRIPT), "# trusted").unwrap();
        let tool = Tool::select(root.clone()).unwrap();
        let manual = |tool: &Tool, folder: &Path, action: &Action| -> Result<Command> {
            let script = tool.checked_script(folder, Script::Manual)?;
            let mut command = tool.command(Path::new("python"), &script);
            Tool::configure(&mut command, folder, action)?;
            Ok(command)
        };
        let demo = Action::Run {
            source: Source::Demo,
            atol: String::new(),
        };
        assert!(manual(&tool, &dir, &demo).is_err());
        let package = root.join("scripts/json");
        fs::create_dir(&package).unwrap();
        assert!(manual(&tool, &package, &demo).is_err());
        let command = manual(&tool, &folder, &demo).unwrap();
        assert_eq!(command.get_current_dir(), Some(root.as_path()));
        assert_eq!(command.get_args().last().unwrap(), "--demo");
        assert!(!command.get_args().any(|arg| arg == "--input"));
        let csv = folder.join("한글 & 공백.csv");
        fs::write(&csv, "").unwrap();
        let command = manual(
            &tool,
            &folder,
            &Action::Run {
                source: Source::Csv(csv.clone()),
                atol: String::new(),
            },
        )
        .unwrap();
        assert_eq!(command.get_args().last().unwrap(), csv.as_os_str());
        assert!(!command.get_args().any(|arg| arg == "--demo"));
        assert!(tool.checked_script(&folder, Script::Auto).is_err());
        fs::write(root.join(AUTO), "# selected").unwrap();
        fs::write(root.join("scripts/_quadrature.py"), "# integrator").unwrap();
        let pinned = Tool::select(root.clone()).unwrap();
        assert!(pinned.checked_script(&folder, Script::Auto).is_ok());
        fs::write(root.join("scripts/_quadrature.py"), "# changed").unwrap();
        assert!(pinned.checked_script(&folder, Script::Auto).is_err());
        let pinned = Tool::select(root.clone()).unwrap();
        assert!(pinned.checked_script(&folder, Script::Codex).is_err());
        fs::write(root.join(CODEX), "# optional").unwrap();
        assert!(pinned.checked_script(&folder, Script::Auto).is_ok());
        let codex = Tool::select(root.clone()).unwrap();
        assert!(codex.checked_script(&folder, Script::Codex).is_ok());
        fs::write(root.join(CODEX), "# changed").unwrap();
        assert!(codex.checked_script(&folder, Script::Codex).is_err());
        let before = Tool::select(root.clone()).unwrap();
        fs::write(root.join(AGENT_CLI), "# install").unwrap();
        assert!(before.checked_script(&folder, Script::Codex).is_err());
        let old = Tool::select(root.clone()).unwrap();
        assert!(!old.supports(Engine::Claude) && old.supports(Engine::Codex));
        fs::write(root.join(AUTO), "'--allow-claude'").unwrap();
        let new = Tool::select(root.clone()).unwrap();
        assert!(new.supports(Engine::Claude));
        assert!(new.check_agent(Engine::Claude, Script::Codex).is_ok());
        for script in [Script::Codex, Script::Scholar] {
            assert!(new.check_agent(Engine::Codex, script).is_ok());
            assert!(old.check_agent(Engine::Codex, script).is_ok());
            let error = old.check_agent(Engine::Claude, script).unwrap_err();
            assert_eq!(error.to_string(), NEEDS_UPDATE);
        }
        assert!(new.check_agent(Engine::Claude, Script::Scholar).is_err());
        // The settings of a study neither record nor need this ability.
        for tool in [&old, &new] {
            let settings = serde_json::to_value(tool).unwrap();
            assert!(settings.get("claude").is_none());
            assert!(settings.get("allowed").is_none());
        }
        let approved = Tool::select(root.clone())
            .unwrap()
            .with_agent(Some(Engine::Claude));
        let saved = serde_json::to_string(&approved).unwrap();
        assert!(!saved.contains("allow") && !saved.contains("laude"));
        let restored = serde_json::from_str::<Tool>(&saved).unwrap();
        assert_eq!(restored.allowed, None);
        fs::write(root.join(AGENT_CLI), "# changed").unwrap();
        assert!(approved.script(&folder, Script::Codex, false).is_err());
        assert!(approved.checked_script(&folder, Script::Auto).is_ok());
        assert_eq!(approved.with_agent(None).allowed, None);
        fs::write(root.join(AUTO), "# changed").unwrap();
        assert!(pinned.checked_script(&folder, Script::Auto).is_err());
        assert!(manual(&pinned, &folder, &demo).is_ok());
        fs::write(root.join(SCRIPT), "# updated").unwrap();
        assert!(manual(&tool, &folder, &demo).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_comparison_pins_both_solvers_and_the_model_adapter() -> Result<()> {
        let root = test_folder("selection-pin");
        let project = root.join("study");
        fs::create_dir(root.join("scripts"))?;
        fs::create_dir(&project)?;
        for name in [
            AUTO,
            SCRIPT,
            AGENT_CLI,
            "scripts/_research_models.py",
            "scripts/_publication_files.py",
            "scripts/_basis_selection.py",
            "scripts/_experiment_choice.py",
        ]
        .into_iter()
        .chain(TWO_BODY)
        .chain(THREE_BODY)
        {
            fs::write(root.join(name), "x")?;
        }
        let old = Tool::select(root.clone())?;
        fs::write(root.join(SELECTION), "compare")?;
        assert!(
            old.checked_script(&project, Script::BasisSelection)
                .is_err()
        );
        assert!(old.checked_script(&project, Script::TwoBody).is_ok());
        let comparison_only = Tool::select(root.clone())?;
        fs::write(root.join(POLICY), "offline comparison")?;
        fs::write(root.join("scripts/_basis_policy.py"), "predict")?;
        assert!(
            comparison_only
                .checked_script(&project, Script::BasisPolicy)
                .is_err()
        );
        let trained = Tool::select(root.clone())?;
        assert!(
            trained
                .checked_script(&project, Script::BasisPolicy)
                .is_ok()
        );
        fs::write(root.join("scripts/_basis_policy.py"), "changed")?;
        assert!(
            trained
                .checked_script(&project, Script::BasisPolicy)
                .is_err()
        );
        assert!(
            trained
                .checked_script(&project, Script::BasisSelection)
                .is_ok()
        );
        fs::write(root.join(REFINEMENT), "run")?;
        fs::write(root.join("scripts/_refinement.py"), "plan")?;
        assert!(
            comparison_only
                .checked_script(&project, Script::Refinement)
                .is_err()
        );
        assert!(
            comparison_only
                .checked_script(&project, Script::BasisSelection)
                .is_ok()
        );
        for name in [REFINEMENT, "scripts/_refinement.py"] {
            let tool = Tool::select(root.clone())?;
            assert!(tool.checked_script(&project, Script::Refinement).is_ok());
            fs::write(root.join(name), "modified")?;
            assert!(tool.checked_script(&project, Script::Refinement).is_err());
            assert!(
                tool.checked_script(&project, Script::BasisSelection)
                    .is_ok()
            );
        }
        for name in [
            AGENT_CLI,
            "scripts/_experiment_choice.py",
            TWO_BODY[1],
            THREE_BODY[1],
        ] {
            let tool = Tool::select(root.clone())?;
            assert!(
                tool.checked_script(&project, Script::BasisSelection)
                    .is_ok()
            );
            fs::write(root.join(name), "changed")?;
            assert!(
                tool.checked_script(&project, Script::BasisSelection)
                    .is_err()
            );
            assert!(tool.checked_script(&project, Script::Refinement).is_err());
        }
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn native_columns_must_be_selected_and_match_the_recorded_build() -> Result<()> {
        let root = test_folder("three-build");
        fs::create_dir(root.join("scripts"))?;
        for file in [
            SCRIPT,
            THREE_BODY[0],
            THREE_BODY[1],
            FAST_THREE[0],
            FAST_THREE[1],
        ] {
            fs::write(root.join(file), file)?;
        }
        let plain = Tool::select(root.clone())?;
        assert!(plain.fast_three_body_sha256.is_none());
        let mut record = BTreeMap::new();
        let mut add = |files: &[&str]| -> Result<()> {
            for file in files {
                record.insert(
                    file.trim_start_matches("scripts/").to_string(),
                    digest(&root, file)?,
                );
            }
            Ok(())
        };
        add(&THREE_BODY)?;
        fs::write(root.join(FAST_THREE[2]), "compiled")?;
        add(&FAST_THREE)?;
        let selected = Tool::select(root.clone())?;
        let standard = record
            .iter()
            .filter(|(k, _)| THREE_BODY.iter().any(|s| s.ends_with(k.as_str())))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        assert!(selected.has_convergence_code(Script::ThreeBody, &standard)?);
        assert!(selected.has_convergence_code(Script::ThreeBody, &record)?);
        assert!(!plain.has_convergence_code(Script::ThreeBody, &record)?);
        for file in FAST_THREE {
            let path = root.join(file);
            let data = fs::read(&path)?;
            fs::write(&path, "changed")?;
            assert!(!selected.has_convergence_code(Script::ThreeBody, &record)?);
            assert!(!Tool::select(root.clone())?.has_convergence_code(Script::ThreeBody, &record)?);
            assert!(selected.has_convergence_code(Script::ThreeBody, &standard)?);
            fs::write(path, data)?;
        }
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn convergence_pins_are_optional_and_cover_their_imports() -> Result<()> {
        let root = test_folder("convergence-pin");
        let scripts = root.join("scripts");
        let project = root.join("study");
        fs::create_dir(&scripts)?;
        fs::create_dir(&project)?;
        for name in ["research.py", "autoresearch.py", "_research_models.py"] {
            fs::write(scripts.join(name), "x")?;
        }
        let pin = |tool: &Tool, script| match script {
            Script::ThreeBody => tool.three_body_sha256.clone(),
            _ => tool.convergence_sha256.clone(),
        };
        // The second script is added while the first one is already in use.
        for (script, [command, solver]) in
            [(Script::TwoBody, TWO_BODY), (Script::ThreeBody, THREE_BODY)]
        {
            let check = |tool: &Tool| tool.checked_script(&project, script);
            let old = Tool::select(root.clone())?;
            assert!(pin(&old, script).is_none() && check(&old).is_err());
            fs::write(root.join(command), "judge")?;
            assert!(pin(&Tool::select(root.clone())?, script).is_none());
            fs::write(root.join(solver), "solve")?;
            fs::write(scripts.join("_publication_files.py"), "x")?;
            assert!(check(&old).is_err());
            let selected = Tool::select(root.clone())?;
            assert_eq!(check(&selected)?, root.join(command));
            let name = |path: &str| path.trim_start_matches("scripts/").to_owned();
            let mut saved = BTreeMap::from([
                (name(command), digest(&root, command)?),
                (name(solver), digest(&root, solver)?),
            ]);
            assert!(selected.has_convergence_code(script, &saved)?);
            saved.insert(name(solver), "0".into());
            assert!(!selected.has_convergence_code(script, &saved)?);
            for (i, path) in [
                command,
                solver,
                AUTO,
                SCRIPT,
                "scripts/_research_models.py",
                "scripts/_publication_files.py",
            ]
            .into_iter()
            .enumerate()
            {
                let pinned = Tool::select(root.clone())?;
                fs::write(root.join(path), format!("changed {command} {i}"))?;
                assert!(check(&pinned).is_err(), "{path}");
            }
        }
        // A change to one solver does not lock the other study.
        let pinned = Tool::select(root.clone())?;
        fs::write(root.join(THREE_BODY[1]), "other")?;
        assert!(pinned.checked_script(&project, Script::ThreeBody).is_err());
        assert!(pinned.checked_script(&project, Script::TwoBody).is_ok());
        // A choice saved before the three-body study existed still loads.
        let mut saved = serde_json::to_value(&pinned)?;
        saved.as_object_mut().unwrap().remove("three_body_sha256");
        let loaded: Tool = serde_json::from_value(saved)?;
        assert_eq!(loaded.three_body_sha256, None);
        assert_eq!(loaded.convergence_sha256, pinned.convergence_sha256);
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn scholar_pin_is_separate_and_covers_helpers_and_dependencies() -> Result<()> {
        let root = test_folder("scholar-pin");
        let scripts = root.join("scripts");
        fs::create_dir(&scripts)?;
        let project = root.join("study");
        fs::create_dir(&project)?;
        fs::write(root.join(SCRIPT), "manual")?;
        fs::write(root.join(AUTO), "numeric")?;
        fs::write(scripts.join("_publication_files.py"), "dependency")?;
        let old = Tool::select(root.clone())?;
        fs::write(root.join(SCHOLAR), "paper")?;
        fs::write(scripts.join("_scholar_runtime.py"), "runtime")?;
        let command = |tool: &Tool| tool.checked_script(&project, Script::Scholar);
        assert!(command(&old).is_err());
        let selected = Tool::select(root.clone())?;
        assert_eq!(old.auto_sha256, selected.auto_sha256);
        assert_eq!(command(&selected)?, root.join(SCHOLAR));
        assert!(selected.checked_script(&root, Script::Scholar).is_err());
        for name in [
            "_agent_cli.py",
            "_scholar_sources.py",
            "_scholar_reading.py",
            "_scholar_data.py",
            "_scholar_large.py",
            "_scholar_python.py",
            "_scholar_sandbox.py",
            "_scholar_training.py",
            "_scholar_ddp.py",
            "_scholar_workload.py",
            "_scholar_finetune.py",
            "_scholar_public.py",
            "_scholar_runtime.py",
            "scholar.py",
            "_publication_files.py",
            "autoresearch.py",
        ] {
            let pinned = Tool::select(root.clone())?;
            fs::write(scripts.join(name), "changed")?;
            assert!(command(&pinned).is_err());
        }
        let pinned = Tool::select(root.clone())?;
        assert!(pinned.check_ddp().is_err());
        fs::write(root.join(DDP_TRAIN), "worker")?;
        assert!(pinned.check_ddp().is_err());
        let ddp = Tool::select(root.clone())?;
        ddp.check_ddp()?;
        fs::write(root.join(DDP_TRAIN), "edited")?;
        assert!(ddp.check_ddp().is_err());
        fs::write(scripts.join("setup_experiments.py"), "manual setup")?;
        assert!(command(&pinned).is_ok());
        fs::remove_file(scripts.join("_scholar_sources.py"))?;
        assert!(command(&pinned).is_err());
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn setup_changes_require_a_new_choice_but_do_not_block_replay() -> Result<()> {
        let root = test_folder("bootstrap-pin");
        fs::create_dir(root.join("scripts"))?;
        let project = root.join("study");
        fs::create_dir(&project)?;
        fs::write(root.join(SCRIPT), "# manual")?;
        fs::write(root.join(SCHOLAR), "# scholar")?;
        for file in [
            BOOTSTRAP,
            GIT_RUNTIME,
            "scripts/setup_experiments.py",
            "requirements.txt",
            "requirements-llm.txt",
        ] {
            let tool = Tool::select(root.clone())?;
            fs::write(root.join(file), "# new")?;
            assert!(tool.prepare_training(&project, false, false).is_err());
            assert!(tool.checked_script(&project, Script::Scholar).is_ok());
        }
        let pinned = Tool::select(root.clone())?;
        fs::write(root.join(GIT_RUNTIME), "# changed")?;
        assert!(pinned.prepare_training(&project, false, false).is_err());
        assert!(pinned.checked_script(&project, Script::Manual).is_ok());
        assert!(pinned.checked_script(&project, Script::Scholar).is_ok());
        let pinned = Tool::select(root.clone())?;
        fs::write(root.join(AGENT_CLI), "# cli install")?;
        assert!(pinned.prepare_training(&project, false, false).is_err());
        assert!(pinned.checked_script(&project, Script::Scholar).is_err());
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn installers_cannot_follow_external_links() -> Result<()> {
        let dir = test_folder("bootstrap-link");
        let root = dir.join("tool");
        fs::create_dir_all(root.join("scripts"))?;
        fs::write(root.join(BOOTSTRAP), "# prepare")?;
        fs::write(root.join(SCRIPT), "# manual")?;
        let outside = dir.join("other.py");
        fs::write(&outside, "# outside")?;
        for script in [GIT_RUNTIME, AGENT_CLI] {
            let alias = root.join(script);
            #[cfg(unix)]
            std::os::unix::fs::symlink(&outside, &alias)?;
            #[cfg(windows)]
            if let Err(err) = std::os::windows::fs::symlink_file(&outside, &alias) {
                if err.raw_os_error() != Some(1314) {
                    return Err(err.into());
                }
                eprintln!("Windows did not grant the symbolic link privilege.");
                fs::remove_dir_all(dir)?;
                return Ok(());
            }
            assert!(Tool::select(root.clone()).is_err());
            fs::remove_file(&alias)?;
        }
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    #[ignore = "installs CPU PyTorch and LLM packages under a trusted THINK_TANK_ROOT, no model requests"]
    fn bootstrap_cpu_llm() -> Result<()> {
        let tool = Tool::select(
            std::env::var_os("THINK_TANK_ROOT")
                .context("THINK_TANK_ROOT")?
                .into(),
        )?;
        let folder = test_folder("cpu-llm");
        tool.checked_script(&folder, Script::Scholar)?;
        tool.check_ddp()?;
        let python = tool
            .prepare_training(&folder, false, true)?
            .context("scripts/bootstrap.py is required")?;
        println!("CPU + LLM environment: {}", python.display());
        fs::remove_dir(folder)?;
        Ok(())
    }

    /// Set THINK_TANK_ROOT to an explicitly trusted local checkout.
    #[test]
    #[ignore]
    fn local_research_cli() {
        let tool = Tool::select(std::env::var_os("THINK_TANK_ROOT").unwrap().into()).unwrap();
        let dir = test_folder("research");
        let project = dir.join("수렴 실험");
        let init = || Action::Init {
            question: "--격자 & 정밀도?".into(),
            hypothesis: "오차가 감소한다".into(),
        };
        let ready = tool.execute(&project, init()).unwrap();
        assert_eq!(ready.question, "--격자 & 정밀도?");
        assert_eq!(ready.hypothesis, "오차가 감소한다");
        assert!(tool.execute(&project, init()).is_err());
        fs::create_dir(project.join("scripts")).unwrap();
        for file in [SCRIPT, "_publication_files.py", "json.py"] {
            fs::write(
                project.join(file),
                "raise RuntimeError('untrusted project code')",
            )
            .unwrap();
        }
        let demo = tool
            .execute(
                &project,
                Action::Run {
                    source: Source::Demo,
                    atol: String::new(),
                },
            )
            .unwrap();
        assert_eq!(demo.runs[0].kind, Kind::Demo);
        assert_eq!(demo.runs[0].code_sha256.as_ref(), Some(&tool.sha256));

        let file = dir.join("입력 자료.csv");
        fs::write(&file, "size,value\n8,0.332\n2,0.32\n4,0.33\n").unwrap();
        let csv = || Action::Run {
            source: Source::Csv(file.clone()),
            atol: "1e-3".into(),
        };
        let results = tool.execute(&project, csv()).unwrap();
        assert_eq!(results.runs.len(), 2);
        assert_eq!(results.runs[1].kind, Kind::Csv);
        assert_eq!(results.runs[1].points[0].size, 2);
        assert_eq!(
            results.runs[1].conditions.as_ref().unwrap().atol,
            Some(1e-3)
        );
        let state = project.join("research.json");
        let before = fs::read(&state).unwrap();
        let compare_csv = || Action::Verify {
            id: results.runs[1].id.clone(),
            source: Some(file.clone()),
        };
        tool.execute(&project, compare_csv()).unwrap();
        fs::write(&file, "size,value\n8,0.332\n2,0.32\n4,0.34\n").unwrap();
        assert!(tool.execute(&project, compare_csv()).is_err());
        fs::write(file.as_path(), "size,value\n1,NaN\n").unwrap();
        let error = tool.execute(&project, csv()).err().unwrap();
        assert!(error.to_string().contains("CSV"), "{error}");
        for run in &results.runs {
            tool.execute(
                &project,
                Action::Verify {
                    id: run.id.clone(),
                    source: None,
                },
            )
            .unwrap();
        }
        assert_eq!(fs::read(state).unwrap(), before);
        println!(
            "{} · {} demo points · {} CSV points · {} runs verified",
            tool.sha256,
            results.runs[0].points.len(),
            results.runs[1].points.len(),
            results.runs.len()
        );
        fs::remove_dir_all(dir).unwrap();
    }
}
