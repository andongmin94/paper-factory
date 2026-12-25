//! Think Tank owns research records, computation and replay. The only file
//! the app creates in the scholar track is an explicit training pause request.
pub mod ddp;
pub mod workload;

use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context as _, Result, ensure};
use serde::Deserialize;
use sha2::{Digest as _, Sha256};

use crate::{
    agent::{Engine, recorded},
    autonomy::Status,
    research::{Script, Study, Tool, checked_output},
};

const RECORD: &str = "scholar.json";

#[derive(Deserialize, PartialEq)]
pub struct Step {
    pub index: usize,
    pub stage: String,
    pub summary: String,
    pub key: Option<String>,
    #[serde(default)]
    pub response: serde_json::Value,
}

#[derive(Deserialize)]
pub struct Source {
    pub id: String,
    pub title: String,
    pub url: String,
    pub year: Option<i32>,
    #[serde(default)]
    pub authors: Vec<String>,
    #[serde(default)]
    pub venue: String,
    #[serde(default)]
    pub provider: String,
    #[serde(rename = "abstract")]
    pub abstract_text: String,
}

#[derive(Deserialize)]
struct TrainingOptions {
    hours: u8,
    gpu_memory_percent: u8,
    gpu_ids: Vec<u8>,
}

/// Keep the authorized device order intact across every step, including replay.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(try_from = "TrainingOptions")]
pub struct TrainingBudget {
    pub hours: u8,
    pub gpu_memory_percent: u8,
    ids: [u8; 32],
    count: u8,
}

impl TryFrom<TrainingOptions> for TrainingBudget {
    type Error = anyhow::Error;

    fn try_from(options: TrainingOptions) -> Result<Self> {
        let TrainingOptions {
            hours,
            gpu_memory_percent,
            gpu_ids,
        } = options;
        ensure!(
            (1..=168).contains(&hours),
            "구현당 시간은 1~168 사이의 정수로 입력하세요."
        );
        ensure!(
            (1..=100).contains(&gpu_memory_percent),
            "GPU별 메모리 비율은 1~100 사이의 정수로 입력하세요."
        );
        ensure!(
            (1..=32).contains(&gpu_ids.len()),
            "GPU는 1~32개까지 선택하세요."
        );
        let mut ids = [0; 32];
        for (index, &id) in gpu_ids.iter().enumerate() {
            ensure!(
                id <= 31 && !ids[..index].contains(&id),
                "GPU 번호는 0~31 사이에서 중복 없이 입력하세요."
            );
            ids[index] = id;
        }
        Ok(Self {
            hours,
            gpu_memory_percent,
            ids,
            count: gpu_ids.len() as u8,
        })
    }
}

impl TrainingBudget {
    pub fn parse(hours: &str, percent: &str, ids: &str) -> Result<Self> {
        let percent = percent.trim();
        let ids = ids.trim();
        TrainingOptions {
            hours: hours
                .trim()
                .parse()
                .context("구현당 시간은 1~168 사이의 정수로 입력하세요.")?,
            gpu_memory_percent: if percent.is_empty() {
                85
            } else {
                percent
                    .parse()
                    .context("GPU별 메모리 비율은 1~100 사이의 정수로 입력하세요.")?
            },
            gpu_ids: if ids.is_empty() {
                vec![0]
            } else {
                ids.split(',')
                    .map(|id| id.trim().parse())
                    .collect::<Result<_, _>>()
                    .context("GPU 번호는 쉼표로 구분하세요. 예) 0,1")?
            },
        }
        .try_into()
    }

    pub fn gpu_ids(&self) -> &[u8] {
        &self.ids[..usize::from(self.count)]
    }

    pub fn device_list(&self) -> String {
        self.gpu_ids()
            .iter()
            .map(u8::to_string)
            .collect::<Vec<_>>()
            .join(",")
    }
}

#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Device {
    Cpu,
    Cuda,
    Ddp,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PythonExperiment {
    Cpu,
    Cuda,
    LongCuda(TrainingBudget),
    Ddp(ddp::Config),
}

impl PythonExperiment {
    pub fn local(self) -> bool {
        matches!(self, Self::Ddp(config) if config.workload.local())
    }

    pub fn device(self) -> &'static str {
        match self {
            Self::Cpu => "cpu",
            Self::Cuda | Self::LongCuda(_) => "cuda",
            Self::Ddp(_) => "ddp",
        }
    }
}

/// The window must grant this scope on each start or resume. A saved record
/// describes the required scope, never permission to run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Scope {
    Legacy,
    FullText,
    WithData,
    Large {
        paper_limit: usize,
        allow_data: bool,
        python: Option<PythonExperiment>,
    },
}

impl Scope {
    pub fn paper_limit(self) -> Option<usize> {
        match self {
            Self::Large { paper_limit, .. } => Some(paper_limit),
            _ => None,
        }
    }

    pub fn python(self) -> Option<PythonExperiment> {
        match self {
            Self::Large { python, .. } => python,
            _ => None,
        }
    }

    pub fn allows_data(self) -> bool {
        matches!(
            self,
            Self::WithData
                | Self::Large {
                    allow_data: true,
                    ..
                }
        )
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct ReviewSources {
    pub body_mode: Option<String>,
    pub examined: Option<usize>,
    pub texts: Vec<FullText>,
    pub links: Vec<Citation>,
    pub candidates: Vec<Candidate>,
    pub notes: Vec<String>,
}

impl ReviewSources {
    pub fn complete_bodies(&self) -> bool {
        self.body_mode.as_deref() == Some("complete")
    }
}

#[derive(Deserialize)]
pub struct FullText {
    pub source_id: String,
    pub url: String,
    pub license: String,
    pub format: String,
    pub sections: Vec<Section>,
    pub sha256: String,
    pub download_sha256: Option<String>,
    pub retrieved_at: Option<String>,
}

#[derive(Deserialize)]
pub struct Section {
    pub heading: String,
    pub text: String,
}

#[derive(Deserialize)]
pub struct Citation {
    pub citing: String,
    pub cited: String,
    pub via: String,
}

#[derive(Deserialize)]
pub struct Candidate {
    pub source_id: String,
    pub reason: String,
}

#[derive(Deserialize)]
pub struct Dataset {
    pub title: String,
    pub provider: String,
    pub url: String,
    pub download_url: String,
    #[serde(default)]
    pub download_sha256: String,
    #[serde(default)]
    pub authors: Vec<String>,
    #[serde(default)]
    pub variables: Vec<serde_json::Map<String, serde_json::Value>>,
    #[serde(default)]
    pub missing_values: serde_json::Map<String, serde_json::Value>,
    #[serde(default)]
    pub matched_query: String,
    pub doi: String,
    pub license: String,
    pub columns: Vec<String>,
    pub row_count: usize,
    pub storage: Option<String>,
    pub byte_count: Option<u64>,
    pub metadata_sha256: Option<String>,
    #[serde(default)]
    pub column_types: std::collections::BTreeMap<String, String>,
    pub sha256: String,
    pub rows: Vec<serde_json::Value>,
    pub description: String,
    pub retrieved_at: String,
}

#[derive(Deserialize)]
pub struct Record {
    schema_version: u32,
    allow_data: Option<bool>,
    paper_limit: Option<usize>,
    python_experiment: Option<Device>,
    #[serde(rename = "python")]
    pub host_python: Option<String>,
    experiment_python: Option<String>,
    pub ddp_config: Option<ddp::Recorded>,
    training_budget: Option<TrainingBudget>,
    #[serde(default)]
    pub review_sources: ReviewSources,
    pub dataset: Option<Dataset>,
    question: String,
    #[serde(default, deserialize_with = "recorded")]
    pub agent: Engine,
    pub status: Status,
    pub phase: String,
    next: Option<String>,
    pub codex_requests: usize,
    pub max_requests: usize,
    pub search_requests: Option<usize>,
    pub steps: Vec<Step>,
    pub sources: Vec<Source>,
    pub conclusion: String,
}

impl Record {
    pub fn scope(&self) -> Scope {
        if self.schema_version == 1 {
            Scope::Legacy
        } else if self.schema_version == 3 {
            Scope::Large {
                paper_limit: self.paper_limit.unwrap_or_default(),
                allow_data: self.allow_data == Some(true),
                python: match self.python_experiment {
                    Some(Device::Cpu) => Some(PythonExperiment::Cpu),
                    Some(Device::Cuda) => Some(
                        self.training_budget
                            .map_or(PythonExperiment::Cuda, PythonExperiment::LongCuda),
                    ),
                    Some(Device::Ddp) => self
                        .ddp_config
                        .as_ref()
                        .map(|saved| PythonExperiment::Ddp(saved.config)),
                    None => None,
                },
            }
        } else if self.allow_data == Some(true) {
            Scope::WithData
        } else {
            Scope::FullText
        }
    }

    /// Display only. Think Tank validates and selects the worker for replay.
    pub fn worker_python(&self) -> Option<&str> {
        self.python_experiment?;
        self.experiment_python
            .as_deref()
            .or_else(|| self.latest("check")["runtime"]["python"].as_str())
    }

    pub fn code_files(&self) -> [&'static str; 2] {
        if self.ddp_config.is_some() {
            ["experiment.json", "replicate.json"]
        } else if self.schema_version == 3
            && self.dataset.is_some()
            && self.python_experiment.is_none()
        {
            ["experiment.sql", "replicate.sql"]
        } else {
            ["experiment.py", "replicate.py"]
        }
    }

    pub fn reading_note(&self, id: &str) -> Option<&serde_json::Value> {
        self.steps
            .iter()
            .filter(|step| step.key.as_deref() == Some("read"))
            .filter_map(|step| step.response["notes"].as_array())
            .flatten()
            .find(|note| note["source_id"] == id)
    }

    pub fn read_count(&self) -> usize {
        self.review_sources
            .texts
            .iter()
            .filter(|body| self.reading_note(&body.source_id).is_some())
            .count()
    }

    /// Count papers, not references. These are saved reading decisions, not a fresh verification.
    pub fn reading_breakdown(&self) -> String {
        let (mut quoted, mut omitted, mut rejected) = (0, 0, 0);
        for body in &self.review_sources.texts {
            let Some(note) = self.reading_note(&body.source_id) else {
                continue;
            };
            if note["rejected_quote"].is_string() {
                rejected += 1;
            } else if note["quote"].as_str().is_some_and(|q| !q.trim().is_empty()) {
                quoted += 1;
            } else {
                omitted += 1;
            }
        }
        format!(
            "읽기 기록 중 발췌 {quoted}편  ·  직접 인용 없음 {omitted}편  ·  본문 불일치로 제외 {rejected}편"
        )
    }

    pub fn cited_bodies(&self) -> usize {
        let Some(items) = self.latest("design")["evidence"].as_array() else {
            return 0;
        };
        self.review_sources
            .texts
            .iter()
            .filter(|body| {
                items
                    .iter()
                    .any(|item| item["field"] == "full_text" && item["source_id"] == body.source_id)
            })
            .count()
    }

    pub fn source(&self, id: &str) -> Option<&Source> {
        self.sources.iter().find(|source| source.id == id)
    }

    /// Locate the quoted passage only in the cited work's stored body.
    pub fn passage(&self, id: &str, quote: &str) -> Option<(usize, usize, std::ops::Range<usize>)> {
        let quote = quote.trim();
        if quote.is_empty() || self.source(id).is_none() {
            return None;
        }
        self.review_sources
            .texts
            .iter()
            .enumerate()
            .find_map(|(i, text)| {
                if text.source_id != id {
                    return None;
                }
                text.sections.iter().enumerate().find_map(|(j, section)| {
                    let start = section.text.find(quote)?;
                    Some((i, j, start..start + quote.len()))
                })
            })
    }

    pub fn latest(&self, key: &str) -> &serde_json::Value {
        self.steps
            .iter()
            .rev()
            .find(|step| step.key.as_deref() == Some(key))
            .map_or(&serde_json::Value::Null, |step| &step.response)
    }
}

pub struct Snapshot {
    pub record: Record,
    pub experiment: Option<String>,
    pub replicate: Option<String>,
    pub results: Option<String>,
    pub paper: Option<String>,
    pub references: Option<String>,
    revision: [u8; 32],
}

fn local_file(folder: &Path, name: &str) -> Result<Option<PathBuf>> {
    let path = folder.join(name);
    let metadata = match path.symlink_metadata() {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        other => other?,
    };
    let expected = folder
        .canonicalize()?
        .join(name.replace('/', std::path::MAIN_SEPARATOR_STR));
    ensure!(
        metadata.is_file() && path.canonicalize()? == expected,
        "{name}은 연구 폴더 안의 일반 파일이어야 합니다"
    );
    Ok(Some(expected))
}

const TRAINING_ID: &str = "scholar/.training/identity";

pub fn training_ready(folder: &Path) -> Result<bool> {
    Ok(local_file(folder, TRAINING_ID)?.is_some())
}

pub fn request_training_pause(folder: &Path) -> Result<()> {
    let identity = local_file(folder, TRAINING_ID)?.context("활성 학습 폴더가 없습니다")?;
    fs::File::create_new(identity.with_file_name("pause.request"))
        .context("학습 일시정지 요청을 만들지 못했습니다. 기존 파일은 변경하지 않습니다")?;
    Ok(())
}

fn read_local(folder: &Path, name: &str, hash: &mut Sha256) -> Result<Option<String>> {
    let Some(path) = local_file(folder, name)? else {
        return Ok(None);
    };
    let text = fs::read_to_string(path).with_context(|| format!("{name}을 읽지 못했습니다"))?;
    hash.update(name);
    hash.update(Sha256::digest(text.as_bytes()));
    Ok(Some(text))
}

impl Snapshot {
    pub fn open(folder: &Path, question: &str) -> Result<Option<Self>> {
        let mut hash = Sha256::new();
        let Some(json) = read_local(folder, RECORD, &mut hash)? else {
            return Ok(None);
        };
        let record: Record =
            serde_json::from_str(&json).context("scholar.json 형식을 확인하세요")?;
        ensure!(
            matches!(record.schema_version, 1..=3) && record.question == question,
            "scholar.json의 버전 또는 연구 질문이 일치하지 않습니다"
        );
        ensure!(
            record.schema_version == 1 || record.allow_data.is_some(),
            "scholar.json에 공개 데이터 사용 여부가 없습니다"
        );
        ensure!(
            record.dataset.is_none() || record.scope().allows_data(),
            "공개 데이터 설정과 저장된 데이터셋이 일치하지 않습니다"
        );
        ensure!(
            record.schema_version == 3 || record.python_experiment.is_none(),
            "Python 실험과 DDP 학습은 대규모 연구(v3)에서만 사용할 수 있습니다"
        );
        ensure!(
            (record.python_experiment == Some(Device::Ddp)) == record.ddp_config.is_some(),
            "DDP 실험 방식과 저장된 분산 학습 구성이 일치하지 않습니다"
        );
        ensure!(
            record.training_budget.is_none() || record.python_experiment == Some(Device::Cuda),
            "장시간 학습 설정은 대규모 CUDA 연구에서만 사용할 수 있습니다"
        );
        ensure!(
            !record.scope().allows_data()
                || !record.scope().python().is_some_and(PythonExperiment::local),
            "로컬 DDP 학습과 공개 CSV 요청은 함께 사용할 수 없습니다."
        );
        let valid_budget = if let Some(limit) = record.scope().paper_limit() {
            if let Some(device) = record.scope().python() {
                for step in record
                    .steps
                    .iter()
                    .filter(|s| s.key.as_deref() == Some("check"))
                {
                    let runtime = &step.response["runtime"];
                    ensure!(
                        step.response["passed"] != true || runtime["device"] == device.device(),
                        "Python 실험에 선택한 장치와 성공한 계산의 실행 장치가 다릅니다"
                    );
                    let used: Option<TrainingBudget> =
                        serde_json::from_value(runtime["training_budget"].clone())
                            .context("학습 실행 기록의 시간·메모리·GPU 번호를 확인하세요")?;
                    ensure!(
                        used == record.training_budget,
                        "요청한 장시간 학습 설정과 실행 기록이 다릅니다"
                    );
                    if let Some(config) = &record.ddp_config {
                        config.check_runtime(runtime, step.response["passed"] == true)?;
                    }
                    if let Some(budget) = used {
                        ensure!(
                            runtime["gpus"].as_array().is_some_and(|names| names.len()
                                == budget.gpu_ids().len()
                                && names
                                    .iter()
                                    .all(|name| name.as_str().is_some_and(|s| !s.is_empty()))
                                && names[0] == runtime["gpu"]),
                            "선택한 GPU와 실행 기록의 장치 목록이 다릅니다"
                        );
                    }
                }
            }
            let review = &record.review_sources;
            ensure!(
                (1..=50).contains(&limit)
                    && review.texts.len() <= limit
                    && (review.texts.is_empty() || review.body_mode.as_deref() == Some("batched")),
                "대규모 연구의 본문 수와 읽기 방식을 확인하세요. 편수 상한은 1~50편입니다"
            );
            if let Some(data) = &record.dataset {
                ensure!(
                    data.storage.as_deref() == Some("csv")
                        && data.byte_count.is_some_and(|n| n <= 2 * 1024 * 1024 * 1024)
                        && data.columns.len() <= 256
                        && data.rows.len() <= data.row_count.min(5),
                    "대규모 연구의 CSV 정보와 미리보기 범위를 확인하세요"
                );
            }
            record.max_requests == limit + 10
        } else {
            (1..=10).contains(&record.max_requests)
        };
        ensure!(
            valid_budget
                && record.codex_requests <= record.max_requests
                && record.search_requests.is_none_or(|n| n <= 2),
            "scholar.json의 {} 또는 검색 요청 예산을 확인하세요",
            record.agent.name()
        );
        ensure!(
            record
                .steps
                .iter()
                .enumerate()
                .all(|(i, s)| s.index == i + 1),
            "scholar.json의 단계 순서가 잘못되었습니다"
        );
        // Only Think Tank reads and verifies dataset.csv. A v3 snapshot contains
        // the CSV hashes and at most five preview rows, even during offline replay.
        let [experiment, replicate] = record.code_files();
        let mut artifact = |name: &str| read_local(folder, &format!("scholar/{name}"), &mut hash);
        Ok(Some(Self {
            record,
            experiment: artifact(experiment)?,
            replicate: artifact(replicate)?,
            results: artifact("results.json")?,
            paper: artifact("paper.md")?,
            references: artifact("references.bib")?,
            revision: hash.finalize().into(),
        }))
    }

    pub fn running(&self) -> bool {
        self.record.status == Status::Running
    }

    pub fn editable_paper(&self, verified: bool) -> Option<&str> {
        if verified && self.record.status == Status::Completed {
            self.paper.as_deref().filter(|text| !text.trim().is_empty())
        } else {
            None
        }
    }
}

/// Start and Step belong to a sequence explicitly authorized in the window.
/// Offline replay never grants model or search permission. Re-running generated
/// Python is a separate user action, including immediately after completion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Job {
    Start(Engine, Scope),
    Step(Engine, Scope),
    Verify,
    VerifyPython(PythonExperiment),
}

#[derive(Deserialize)]
struct Reply {
    status: Status,
    step_count: usize,
    verified: Option<bool>,
}

impl Job {
    pub fn is_search_step(self, previous: Option<&Snapshot>) -> bool {
        matches!(self, Self::Step(..))
            && previous.is_some_and(|saved| {
                saved.running() && saved.record.next.as_deref() == Some("search")
            })
    }

    pub fn is_training_step(self, previous: Option<&Snapshot>) -> bool {
        let (Self::Step(_, scope), Some(saved)) = (self, previous) else {
            return false;
        };
        matches!(
            scope.python(),
            Some(PythonExperiment::LongCuda(_) | PythonExperiment::Ddp(_))
        ) && saved.running()
            && saved.record.scope() == scope
            && saved.record.next.as_deref() == Some("check")
    }

    /// The agent this user-initiated sequence may use.
    pub fn allowed(self) -> Option<Engine> {
        match self {
            Self::Start(agent, _) | Self::Step(agent, _) => Some(agent),
            Self::Verify | Self::VerifyPython(_) => None,
        }
    }

    pub fn is_verify(self) -> bool {
        matches!(self, Self::Verify | Self::VerifyPython(_))
    }

    pub fn python(self) -> Option<PythonExperiment> {
        match self {
            Self::Start(_, scope) | Self::Step(_, scope) => scope.python(),
            Self::Verify => None,
            Self::VerifyPython(device) => Some(device),
        }
    }

    pub fn next(self, status: Status) -> Option<Self> {
        match self {
            Self::Verify | Self::VerifyPython(_) => None,
            Self::Start(agent, scope) | Self::Step(agent, scope) => match status {
                Status::Running => Some(Self::Step(agent, scope)),
                Status::Completed if scope.python().is_none() => Some(Self::Verify),
                _ => None,
            },
        }
    }

    fn configure(
        self,
        command: &mut Command,
        folder: &Path,
        network: Option<ddp::Network>,
        inputs: &workload::Inputs,
    ) -> Result<()> {
        ensure!(
            network.is_none() || matches!(self.python(), Some(PythonExperiment::Ddp(_))),
            "DDP 외의 실행에는 서버 주소를 사용할 수 없습니다."
        );
        ensure!(
            self.python().is_some_and(PythonExperiment::local)
                || inputs.ready(workload::Workload::Mlp),
            "로컬 DDP 학습 외에는 모델·데이터 파일과 모듈 실행 동의를 사용할 수 없습니다."
        );
        let action = match self {
            Self::Start(..) => "start",
            Self::Step(..) => "step",
            Self::Verify | Self::VerifyPython(_) => "verify",
        };
        command.arg(action).arg(folder);
        if let Self::Start(agent, scope) | Self::Step(agent, scope) = self {
            command.args([agent.consent(), "--allow-search"]);
            if scope != Scope::Legacy {
                command.arg("--allow-full-text");
            }
            if scope.allows_data() {
                ensure!(
                    !self.python().is_some_and(PythonExperiment::local),
                    "로컬 DDP 학습에는 공개 CSV를 사용할 수 없습니다."
                );
                command.arg("--allow-data");
            }
            if let Some(paper_limit) = scope.paper_limit() {
                ensure!(
                    (1..=50).contains(&paper_limit),
                    "본문 수는 1~50편으로 선택하세요"
                );
                command.arg("--paper-limit").arg(paper_limit.to_string());
            }
        }
        if let Some(device) = self.python() {
            command.args(["--python-experiment", device.device()]);
            if let PythonExperiment::LongCuda(budget) = device {
                command
                    .arg("--training-hours")
                    .arg(budget.hours.to_string())
                    .arg("--gpu-memory-percent")
                    .arg(budget.gpu_memory_percent.to_string())
                    .arg("--gpu-ids")
                    .arg(budget.device_list());
            } else if let PythonExperiment::Ddp(config) = device {
                command.args(config.args(network)?);
                inputs.configure(command, folder, config.workload)?;
            }
        }
        Ok(())
    }

    pub fn execute(
        self,
        tool: &Tool,
        folder: &Path,
        question: &str,
        previous: Option<&Snapshot>,
        network: Option<ddp::Network>,
        inputs: &workload::Inputs,
    ) -> Result<Snapshot> {
        match self {
            Self::Start(_, scope) => {
                ensure!(previous.is_none(), "이미 논문 연구 기록이 있습니다");
                ensure!(
                    scope != Scope::Legacy,
                    "새 논문 연구에는 전문 조사 동의가 필요합니다"
                );
            }
            Self::Step(agent, scope) => ensure!(
                previous.is_some_and(|s| s.running()
                    && s.record.scope() == scope
                    && s.record.agent == agent),
                "저장된 논문 연구와 재개 동의 범위 또는 AI가 다릅니다. 새로고침하세요"
            ),
            Self::Verify | Self::VerifyPython(_) => {
                let saved = previous
                    .filter(|s| !s.running())
                    .context("종료한 논문 연구만 재검산할 수 있습니다")?;
                ensure!(
                    saved.record.scope().python() == self.python(),
                    "저장된 Python 장치·학습 설정과 재검산 동의가 다릅니다. 같은 설정으로 재실행을 허용하세요"
                );
            }
        }
        if let Some(agent) = self
            .allowed()
            .or_else(|| previous.map(|saved| saved.record.agent))
        {
            tool.check_agent(agent, Script::Scholar)?;
        }
        if matches!(self, Self::Start(_, Scope::Large { .. }))
            || previous.is_some_and(|s| s.record.scope().paper_limit().is_some())
        {
            ensure!(
                tool.root.join("scripts/_scholar_large.py").is_file(),
                "대규모 연구에는 scripts/_scholar_large.py가 필요합니다. 이 모듈이 있는 로컬 Think Tank를 확인하고 변경으로 다시 선택하세요"
            );
        }
        if let Some(PythonExperiment::Ddp(config)) = self.python() {
            tool.check_ddp()?;
            if config.workload.local() {
                ensure!(
                    tool.root.join("scripts/_scholar_workload.py").is_file()
                        && tool.root.join("scripts/_scholar_finetune.py").is_file(),
                    "로컬 모델을 지원하는 Think Tank의 _scholar_workload.py와 LLM용 _scholar_finetune.py를 확인하고 도구를 다시 선택하세요."
                );
            }
        }
        if self.python().is_some() {
            for module in ["scripts/_scholar_python.py", "scripts/_scholar_sandbox.py"] {
                ensure!(
                    tool.root.join(module).is_file(),
                    "실험 실행에 필요한 {module}이 없습니다. 모듈이 있는 로컬 Think Tank를 확인하고 변경으로 다시 선택하세요"
                );
            }
        }
        if matches!(
            self.python(),
            Some(PythonExperiment::LongCuda(_) | PythonExperiment::Ddp(_))
        ) {
            ensure!(
                tool.root.join("scripts/_scholar_training.py").is_file(),
                "장시간 CUDA와 DDP 학습에는 scripts/_scholar_training.py가 필요합니다. 이 모듈이 있는 로컬 Think Tank를 확인하고 변경으로 다시 선택하세요"
            );
        }
        ensure!(
            Study::open(folder)?.question == question,
            "질문이 바뀌었습니다. 새로고침하세요"
        );
        ensure!(
            Snapshot::open(folder, question)?.map(|s| s.revision) == previous.map(|s| s.revision),
            "논문 연구 기록 또는 산출물이 바뀌었습니다. 새로고침한 뒤 확인하세요"
        );
        let mut command = tool.script(folder, Script::Scholar, matches!(self, Self::Start(..)))?;
        self.configure(&mut command, folder, network, inputs)?;
        if let Self::Start(_, scope) = self
            && let Some(device) = scope.python()
        {
            let (cuda, llm) = match device {
                PythonExperiment::Ddp(config) => (
                    config.cuda.is_some(),
                    matches!(config.workload, workload::Workload::CausalLm(_)),
                ),
                _ => (device.device() == "cuda", false),
            };
            tool.prepare_training(folder, cuda, llm)?;
        }
        let output = checked_output(&mut command).map_err(|error| {
            if network.is_some() || self.python().is_some_and(PythonExperiment::local) {
                let mut message = inputs.redact(error.to_string());
                if let Some(network) = network {
                    message = network.redact(&message);
                }
                return anyhow::anyhow!(message);
            }
            if !tool.root.join("scripts/_scholar_reading.py").is_file()
                && (matches!(self, Self::Start(..)) || previous.is_some_and(|s| s.record.scope() != Scope::Legacy))
            {
                error.context("전문 조사와 공개 데이터를 지원하는 로컬 Think Tank를 확인하고 변경으로 다시 선택하세요")
            } else {
                error
            }
        })?;
        let reply: Reply =
            serde_json::from_slice(&output).context("논문 연구 응답을 읽지 못했습니다")?;
        let saved =
            Snapshot::open(folder, question)?.context("scholar.json이 저장되지 않았습니다")?;
        let record = &saved.record;
        if let Self::Start(agent, scope) | Self::Step(agent, scope) = self {
            ensure!(
                scope == record.scope() && agent == record.agent,
                "논문 연구 버전, AI, 편수, 데이터, 장치 또는 학습 설정이 허용 범위와 다릅니다. 도구와 기록을 확인하세요"
            );
        }
        ensure!(
            reply.status == record.status && reply.step_count == record.steps.len(),
            "응답과 저장된 논문 연구 상태가 다릅니다. 새로고침하세요"
        );
        match self {
            Self::Verify | Self::VerifyPython(_) => ensure!(
                reply.verified == Some(true) && saved.revision == previous.unwrap().revision,
                "검산에 실패했거나 기록이 변경되었습니다. 원본을 확인하세요"
            ),
            Self::Step(..) => {
                let before = &previous.unwrap().record;
                ensure!(
                    record.ddp_config == before.ddp_config
                        && record.max_requests == before.max_requests
                        && record.codex_requests >= before.codex_requests
                        && record.steps.starts_with(&before.steps)
                        && (record.steps.len() == before.steps.len() + 1
                            || (!saved.running() && record.steps.len() == before.steps.len())),
                    "실험이 한 단계씩 저장되지 않았습니다. 자동 실행을 멈췄습니다"
                );
            }
            Self::Start(..) => {}
        }
        Ok(saved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::research::tests::test_folder;
    use serde_json::json;
    #[test]
    fn training_pause_only_creates_an_empty_request_next_to_a_regular_identity() -> Result<()> {
        let dir = test_folder("training-pause");
        let work = dir.join("scholar/.training");
        let marker = work.join("identity");
        let request = work.join("pause.request");
        assert!(!training_ready(&dir)?);
        assert!(request_training_pause(&dir).is_err());
        assert!(!work.exists());
        fs::create_dir_all(&marker)?;
        assert!(request_training_pause(&dir).is_err());
        assert!(!request.exists());
        fs::remove_dir(&marker)?;
        fs::write(&marker, "a".repeat(64))?;
        assert!(training_ready(&dir)?);
        request_training_pause(&dir)?;
        assert_eq!(request.symlink_metadata()?.len(), 0);
        assert!(request.symlink_metadata()?.is_file());
        fs::write(&request, "keep")?;
        assert!(request_training_pause(&dir).is_err());
        assert_eq!(fs::read_to_string(&request)?, "keep");
        assert_eq!(fs::read_to_string(&marker)?, "a".repeat(64));
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn training_limits_apply_to_user_input_and_saved_budgets() -> Result<()> {
        let default = TrainingBudget::parse("1", "", "")?;
        assert_eq!(default.gpu_memory_percent, 85);
        assert_eq!(default.gpu_ids(), [0]);
        let max = TrainingBudget::parse("168", "100", "31, 0, 1")?;
        assert_eq!(max.device_list(), "31,0,1");
        assert_eq!(
            max,
            serde_json::from_value::<TrainingBudget>(json!({
                "hours":168,"gpu_memory_percent":100,"gpu_ids":[31,0,1]
            }))?
        );
        for invalid in ["", "0", "169", "-1", "1.5"] {
            assert!(TrainingBudget::parse(invalid, "85", "0").is_err());
        }
        for invalid in ["0", "101", "50%", "2.5"] {
            assert!(TrainingBudget::parse("24", invalid, "0").is_err());
        }
        for invalid in ["1,1", "32", "-1", "0,", "0,,1", "0 --allow-data"] {
            assert!(TrainingBudget::parse("24", "85", invalid).is_err());
        }
        for ids in [json!([]), json!([2, 2]), json!([32]), json!([true])] {
            assert!(
                serde_json::from_value::<TrainingBudget>(json!({
                    "hours":1,"gpu_memory_percent":1,"gpu_ids":ids
                }))
                .is_err()
            );
        }
        Ok(())
    }

    #[test]
    fn only_an_approved_sequence_can_advance() -> Result<()> {
        let folder = Path::new("한글 연구");
        let check = |job: Job, expected: &[&str]| -> Result<()> {
            let mut command = Command::new("unused");
            job.configure(&mut command, folder, None, &Default::default())?;
            assert_eq!(command.get_args().collect::<Vec<_>>(), expected);
            Ok(())
        };
        for (scope, options) in [
            (Scope::FullText, vec!["--allow-full-text"]),
            (Scope::WithData, vec!["--allow-full-text", "--allow-data"]),
            (
                Scope::Large {
                    paper_limit: 1,
                    allow_data: false,
                    python: None,
                },
                vec!["--allow-full-text", "--paper-limit", "1"],
            ),
            (
                Scope::Large {
                    paper_limit: 50,
                    allow_data: true,
                    python: None,
                },
                vec!["--allow-full-text", "--allow-data", "--paper-limit", "50"],
            ),
        ] {
            for (job, verb) in [
                (Job::Start(Engine::Codex, scope), "start"),
                (Job::Step(Engine::Codex, scope), "step"),
            ] {
                let mut expected = vec![verb, "한글 연구", "--allow-codex", "--allow-search"];
                expected.extend_from_slice(&options);
                check(job, &expected)?;
                assert_eq!(
                    job.next(Status::Running),
                    Some(Job::Step(Engine::Codex, scope))
                );
                assert_eq!(job.next(Status::Completed), Some(Job::Verify));
                assert_eq!(job.next(Status::Inconclusive), None);
                assert_eq!(job.next(Status::BudgetExhausted), None);
            }
        }
        for (device, name) in [
            (PythonExperiment::Cpu, "cpu"),
            (PythonExperiment::Cuda, "cuda"),
            (
                PythonExperiment::LongCuda(TrainingBudget::parse("24", "90", "1,0")?),
                "cuda",
            ),
        ] {
            let mut python_args = vec!["--python-experiment", name];
            if matches!(device, PythonExperiment::LongCuda(_)) {
                python_args.extend([
                    "--training-hours",
                    "24",
                    "--gpu-memory-percent",
                    "90",
                    "--gpu-ids",
                    "1,0",
                ]);
            }
            for allow_data in [false, true] {
                let scope = Scope::Large {
                    paper_limit: 10,
                    allow_data,
                    python: Some(device),
                };
                for (job, verb) in [
                    (Job::Start(Engine::Codex, scope), "start"),
                    (Job::Step(Engine::Codex, scope), "step"),
                ] {
                    let mut expected = vec![
                        verb,
                        "한글 연구",
                        "--allow-codex",
                        "--allow-search",
                        "--allow-full-text",
                    ];
                    if allow_data {
                        expected.push("--allow-data");
                    }
                    expected.extend(["--paper-limit", "10"]);
                    expected.extend_from_slice(&python_args);
                    check(job, &expected)?;
                    assert_eq!(
                        job.next(Status::Running),
                        Some(Job::Step(Engine::Codex, scope))
                    );
                    assert_eq!(job.next(Status::Completed), None);
                }
            }
            let verify = Job::VerifyPython(device);
            let mut expected = vec!["verify", "한글 연구"];
            expected.extend(python_args);
            check(verify, &expected)?;
            assert_eq!(verify.next(Status::Completed), None);
            assert_eq!(verify.next(Status::Running), None);
        }
        check(
            Job::Step(Engine::Codex, Scope::Legacy),
            &["step", "한글 연구", "--allow-codex", "--allow-search"],
        )?;
        for paper_limit in [0, 51] {
            let scope = Scope::Large {
                paper_limit,
                allow_data: false,
                python: None,
            };
            assert!(
                Job::Start(Engine::Codex, scope)
                    .configure(
                        &mut Command::new("unused"),
                        folder,
                        None,
                        &Default::default()
                    )
                    .is_err()
            );
        }
        // The other agent replaces the consent and nothing else.
        for (job, verb) in [
            (Job::Start(Engine::Claude, Scope::WithData), "start"),
            (Job::Step(Engine::Claude, Scope::WithData), "step"),
        ] {
            let options = ["--allow-search", "--allow-full-text", "--allow-data"];
            check(
                job,
                &[&[verb, "한글 연구", "--allow-claude"], &options[..]].concat(),
            )?;
            let next = Job::Step(Engine::Claude, Scope::WithData);
            assert_eq!(job.next(Status::Running), Some(next));
            assert_eq!(job.allowed(), Some(Engine::Claude));
        }
        assert_eq!(Job::Verify.allowed(), None);
        check(Job::Verify, &["verify", "한글 연구"])?;
        assert_eq!(Job::Verify.next(Status::Completed), None);
        assert_eq!(Job::Verify.next(Status::Running), None);
        Ok(())
    }

    #[test]
    fn open_is_read_only_and_ignores_injected_paths_and_permission() -> Result<()> {
        let folder = test_folder("read-scholar");
        let path = folder.join(RECORD);
        let mut data = json!({
            "schema_version":1,"question":"q","status":"running","phase":"조사",
            "codex_requests":1,"max_requests":10,"conclusion":"",
            "steps":[{"index":1,"stage":"검색어","summary":"abc"}],
            "sources":[{"id":"S1","title":"t","url":"https://example.org","year":null,"abstract":""}],
            "allow_codex":true,"allow_search":true,"verified":true,"tool":"wrong.py","paper":"secret"
        });
        let read = |data: &serde_json::Value| -> Result<Snapshot> {
            fs::write(&path, data.to_string())?;
            Snapshot::open(&folder, "q")?.context("missing scholar.json")
        };
        let saved = read(&data)?;
        assert!(saved.running() && saved.paper.is_none());
        assert_eq!(saved.record.scope(), Scope::Legacy);
        assert_eq!(saved.record.sources[0].year, None);
        assert_eq!(saved.record.agent, Engine::Codex);
        let mut named = data.clone();
        named["agent"] = json!("claude");
        assert_eq!(read(&named)?.record.agent, Engine::Claude);
        for unknown in [
            json!("codex"),
            json!("Claude"),
            json!(null),
            json!(["claude"]),
        ] {
            named["agent"] = unknown;
            assert!(read(&named).is_err());
        }
        assert!(saved.editable_paper(true).is_none());
        assert!(Snapshot::open(&folder, "other").is_err());
        assert!(!folder.join("scholar").exists());
        for version in [1, 2] {
            let mut invalid = data.clone();
            invalid["schema_version"] = json!(version);
            invalid["allow_data"] = json!(false);
            invalid["python_experiment"] = json!("cpu");
            assert!(read(&invalid).is_err());
        }
        data["max_requests"] = json!(11);
        assert!(read(&data).is_err());
        data["max_requests"] = json!(10);
        data["steps"][0]["index"] = json!(2);
        assert!(read(&data).is_err());
        fs::remove_dir_all(folder)?;
        Ok(())
    }

    #[test]
    fn deep_record_reads_the_cited_body_and_public_data_as_text() -> Result<()> {
        let dir = test_folder("deep-scholar");
        let mut data = json!({
            "schema_version":2,"question":"q","status":"running","phase":"설계",
            "codex_requests":1,"max_requests":10,"search_requests":2,"conclusion":"","steps":[],
            "sources":[
                {"id":"S1","title":"First","url":"https://example.org/1","year":2010,"abstract":""},
                {"id":"S2","title":"Later","url":"https://example.org/2","year":2020,"abstract":"a result"}
            ],
            "review_sources":{}, "dataset":null,
            "allow_full_text":true,"allow_codex":true,"allow_search":true
        });
        let read = |data: &serde_json::Value| -> Result<Snapshot> {
            fs::write(dir.join(RECORD), serde_json::to_vec(data)?)?;
            Snapshot::open(&dir, "q")?.context("missing scholar.json")
        };
        assert!(read(&data).is_err());
        data["allow_data"] = json!(false);
        assert_eq!(read(&data)?.record.scope(), Scope::FullText);
        data["review_sources"] = json!({
            "texts":[{"source_id":"S1","format":"JATS","license":"CC BY","sha256":"raw",
                "url":"file:///ignore", "sections":[{"heading":"Intro","text":"a prior study"},
                {"heading":"Results","text":"관측 결과는 a result in the sample."}]}],
            "links":[{"citing":"S2","cited":"S1","via":"reference"}],
            "candidates":[{"source_id":"S1","reason":"cited by S2"}],
            "notes":["partial"], "unknown":"ignored"
        });
        data["dataset"] = json!({
            "provider":"test","title":"test sample","columns":["x","y","z"],"row_count":1,
            "rows":[{"x":10.25,"y":null,"z":"open a file"}],"url":"https://example.org/data",
            "download_url":"file:///ignore","doi":"","license":"CC0","sha256":"normalized",
            "download_sha256":"bytes","description":"fixture", "retrieved_at":"2026",
            "missing_values":{"y":1},"authors":["Example"],"variables":[{"name":"x"}],"matched_query":"data"
        });
        assert!(read(&data).is_err());
        data["allow_data"] = json!(true);
        let record = read(&data)?.record;
        assert_eq!(record.scope(), Scope::WithData);
        let (body, section, range) = record.passage("S1", "결과는 a result").unwrap();
        assert_eq!((body, section), (0, 1));
        assert_eq!(
            &record.review_sources.texts[body].sections[section].text[range],
            "결과는 a result"
        );
        assert_eq!(record.passage("S2", "a result"), None);
        assert_eq!(record.passage("S1", "  "), None);
        assert_eq!(record.passage("S1", "fabricated"), None);
        let link = &record.review_sources.links[0];
        assert_eq!((&*link.citing, &*link.cited), ("S2", "S1"));
        let table = record.dataset.unwrap();
        assert_eq!(table.rows[0]["x"], 10.25);
        assert!(table.rows[0]["y"].is_null());
        assert_eq!(table.rows[0]["z"], "open a file");
        assert_ne!(table.sha256, table.download_sha256);
        assert_eq!(fs::read_dir(&dir)?.count(), 1);
        data["search_requests"] = json!(3);
        assert!(read(&data).is_err());
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn large_study_links_batches_and_uses_only_the_saved_preview() -> Result<()> {
        let dir = test_folder("large-scholar");
        let folder = dir.join("scholar");
        fs::create_dir(&folder)?;
        // Neither a CSV nor an old Python implementation is an input to the GUI.
        fs::write(folder.join("dataset.csv"), [0xff])?;
        fs::write(folder.join("experiment.py"), [0xff])?;
        fs::write(
            folder.join("experiment.sql"),
            "SELECT count(*) FROM observations",
        )?;
        fs::write(
            folder.join("replicate.sql"),
            "SELECT sum(1) FROM observations",
        )?;
        let mut data = json!({
            "schema_version":3,"question":"q","status":"running","phase":"설계",
            "allow_data":true,"paper_limit":50,"codex_requests":3,"max_requests":60,"conclusion":"",
            "sources":[
                {"id":"S1","title":"First","url":"","abstract":""},
                {"id":"S2","title":"Second","url":"","abstract":""}
            ],
            "review_sources":{"body_mode":"batched","texts":[
                {"source_id":"S1","format":"JATS XML","license":"CC BY","sha256":"a","url":"",
                 "sections":[{"heading":"결과","text":"측정한 결과는 같은 범위 안에 있었다."}]},
                {"source_id":"S2","format":"HTML","license":"CC0","sha256":"b","url":"",
                 "sections":[{"heading":"Other","text":"related work"}]}
            ]},
            "steps":[
                {"index":1,"key":"read","stage":"읽기","summary":"first",
                 "response":{"notes":[{"source_id":"S1","summary":"비교 결과","quote":"결과는 같은 범위 안에"}]}},
                {"index":2,"key":"read","stage":"읽기","summary":"second",
                 "response":{"notes":[{"source_id":"S2","summary":"직접 근거가 없음","quote":""}]}}
            ],
            "dataset":{"title":"fixture","provider":"test","url":"","download_url":"","doi":"",
                "license":"CC0","columns":["x"],"storage":"csv","column_types":{"x":"INTEGER"},
                "row_count":50_000_000,"rows":vec![json!({"x":1}); 5],"byte_count":2_147_483_648_u64,
                "sha256":"rows","download_sha256":"original","metadata_sha256":"metadata",
                "description":"sample","retrieved_at":"2026"}
        });
        let read = |data: &serde_json::Value| -> Result<Snapshot> {
            fs::write(dir.join(RECORD), serde_json::to_vec(data)?)?;
            Snapshot::open(&dir, "q")?.context("missing scholar.json")
        };
        let saved = read(&data)?;
        let record = &saved.record;
        assert_eq!(
            record.scope(),
            Scope::Large {
                paper_limit: 50,
                allow_data: true,
                python: None,
            }
        );
        assert_eq!(record.read_count(), 2);
        assert_eq!(
            record.reading_breakdown(),
            "읽기 기록 중 발췌 1편  ·  직접 인용 없음 1편  ·  본문 불일치로 제외 0편"
        );
        assert_eq!(record.cited_bodies(), 0);
        let mut search = data.clone();
        search["next"] = json!("search");
        search["steps"][1]["response"]["notes"][0]["rejected_quote"] = json!("wrong section");
        let searching = read(&search)?;
        let step = Job::Step(Engine::Codex, record.scope());
        assert!(step.is_search_step(Some(&searching)));
        assert!(!step.is_search_step(Some(&saved)));
        assert!(!Job::Verify.is_search_step(Some(&searching)));
        assert_eq!(
            searching.record.reading_breakdown(),
            "읽기 기록 중 발췌 1편  ·  직접 인용 없음 0편  ·  본문 불일치로 제외 1편"
        );
        search["steps"][1]["key"] = json!("design");
        search["steps"][1]["response"] = json!({"evidence": [
            {"field":"full_text","source_id":"S1"}, {"field":"full_text","source_id":"S1"},
            {"field":"abstract","source_id":"S2"}, {"field":"full_text","source_id":"unknown"}
        ]});
        let design = read(&search)?;
        assert_eq!(design.record.cited_bodies(), 1);
        assert_eq!(design.record.read_count(), 1);
        assert_eq!(record.reading_note("S2").unwrap()["quote"], "");
        let quote = record.reading_note("S1").unwrap()["quote"]
            .as_str()
            .unwrap();
        assert_eq!(
            record.passage("S1", quote).unwrap().2.start,
            "측정한 ".len()
        );
        assert!(record.passage("S2", quote).is_none());
        let dataset = record.dataset.as_ref().unwrap();
        assert_eq!(dataset.rows.len(), 5);
        assert_eq!(dataset.column_types["x"], "INTEGER");
        assert!(saved.experiment.unwrap().contains("count(*)"));
        assert!(saved.replicate.unwrap().contains("sum(1)"));
        for (key, value) in [
            ("paper_limit", json!(51)),
            ("paper_limit", json!(0)),
            ("paper_limit", json!(null)),
            ("max_requests", json!(59)),
            ("codex_requests", json!(61)),
            ("allow_data", json!(false)),
        ] {
            let mut changed = data.clone();
            changed[key] = value;
            assert!(read(&changed).is_err());
        }
        fs::write(
            folder.join("experiment.py"),
            "raise RuntimeError('view only')",
        )?;
        fs::write(folder.join("replicate.py"), "# independent implementation")?;
        fs::write(folder.join("model.safetensors"), [0xff])?;
        let mut training = data.clone();
        training["python_experiment"] = json!("cuda");
        training["python"] = json!("3.15.3");
        training["experiment_python"] = json!("3.12.16");
        let initial = read(&training)?.record;
        assert_eq!(initial.host_python.as_deref(), Some("3.15.3"));
        assert_eq!(initial.worker_python(), Some("3.12.16"));
        training
            .as_object_mut()
            .unwrap()
            .remove("experiment_python");
        training["steps"].as_array_mut().unwrap().push(json!({
            "index":3, "key":"check", "stage":"학습", "summary":"test",
            "response":{"passed":true,"runtime":{"device":"cuda","python":"3.12.16"}}
        }));
        let snapshot = read(&training)?;
        assert_eq!(snapshot.record.worker_python(), Some("3.12.16"));
        assert_eq!(
            snapshot.record.scope().python(),
            Some(PythonExperiment::Cuda)
        );
        assert_eq!(
            snapshot.record.code_files(),
            ["experiment.py", "replicate.py"]
        );
        assert!(snapshot.experiment.unwrap().contains("view only"));
        assert!(snapshot.replicate.unwrap().contains("independent"));
        let mut extended = training.clone();
        let budget = json!({"hours":24, "gpu_memory_percent":85, "gpu_ids":[1,0]});
        extended["training_budget"] = budget.clone();
        assert!(read(&extended).is_err());
        extended["steps"][2]["response"]["runtime"] = json!({
            "device":"cuda", "gpu":"A", "gpus":["A","B"], "training_budget":budget
        });
        assert_eq!(
            read(&extended)?.record.scope().python(),
            Some(PythonExperiment::LongCuda(TrainingBudget::parse(
                "24", "85", "1,0"
            )?))
        );
        extended["steps"][2]["response"]["runtime"]["gpus"] = json!(["A"]);
        assert!(read(&extended).is_err());
        extended["steps"][2]["response"]["runtime"]["gpus"] = json!(["A", "B"]);
        extended["training_budget"]["gpu_ids"] = json!([0, 1]);
        assert!(read(&extended).is_err());
        extended["steps"].as_array_mut().unwrap().pop();
        for device in [json!("cpu"), json!(null)] {
            extended["python_experiment"] = device;
            assert!(read(&extended).is_err());
        }
        training["python_experiment"] = json!("cpu");
        assert!(read(&training).is_err());
        training["python_experiment"] = json!("other");
        assert!(read(&training).is_err());
        data["dataset"]["rows"] = json!(vec![json!({"x":1}); 6]);
        assert!(read(&data).is_err());
        data["dataset"] = json!(null);
        fs::remove_file(folder.join("experiment.py"))?;
        assert_eq!(
            read(&data)?.record.code_files(),
            ["experiment.py", "replicate.py"]
        );
        data["paper_limit"] = json!(1);
        data["max_requests"] = json!(11);
        assert!(read(&data).is_err());
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn a_study_continues_only_with_its_own_agent_and_a_tool_that_knows_it() -> Result<()> {
        let dir = test_folder("agent-scholar");
        let folder = dir.join("study");
        fs::create_dir(&folder)?;
        fs::write(
            folder.join("research.json"),
            r#"{"schema_version":1,"question":"q","hypothesis":"","status":"ready","runs":[]}"#,
        )?;
        let root = dir.join("tool");
        fs::create_dir_all(root.join("scripts"))?;
        for name in ["research.py", "scholar.py"] {
            fs::write(root.join("scripts").join(name), "--allow-codex")?;
        }
        let tool = Tool::select(root)?;
        let run = |job: Job, saved: Option<&Snapshot>| {
            job.execute(&tool, &folder, "q", saved, None, &Default::default())
                .err()
                .unwrap()
                .to_string()
        };
        let scope = Scope::FullText;
        let start = run(Job::Start(Engine::Claude, scope), None);
        assert_eq!(start, crate::research::NEEDS_UPDATE);
        assert!(!folder.join(RECORD).exists());
        for (agent, other) in [
            (Engine::Codex, Engine::Claude),
            (Engine::Claude, Engine::Codex),
        ] {
            let mut data = json!({
                "schema_version":2,"allow_data":false,"question":"q","status":"running",
                "phase":"search","steps":[],"sources":[],"codex_requests":0,
                "max_requests":10,"conclusion":""
            });
            if agent == Engine::Claude {
                data["agent"] = json!("claude");
            }
            fs::write(folder.join(RECORD), data.to_string())?;
            let saved = Snapshot::open(&folder, "q")?.unwrap();
            let error = run(Job::Step(other, scope), Some(&saved));
            assert!(error.contains("새로고침"), "{error}");
            if agent == Engine::Claude {
                let error = run(Job::Step(agent, scope), Some(&saved));
                assert_eq!(error, crate::research::NEEDS_UPDATE);
            }
            assert_eq!(fs::read_to_string(folder.join(RECORD))?, data.to_string());
        }
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    /// No model, network or installed Think Tank is used by this double.
    #[test]
    #[ignore = "local Python 3.11+ required"]
    fn local_research_scholar_double() -> Result<()> {
        let dir = test_folder("scholar-double");
        let project = dir.join("이전 연구");
        let root = dir.join("tool");
        fs::create_dir_all(root.join("scripts"))?;
        fs::create_dir(&project)?;
        let manual =
            r#"{"schema_version":1,"question":"q","hypothesis":"","status":"ready","runs":[]}"#;
        fs::write(project.join("research.json"), manual)?;
        fs::write(project.join("autonomy.json"), "keep")?;
        fs::write(project.join("paper.md"), "user manuscript")?;
        fs::write(
            project.join("scholar.py"),
            "raise RuntimeError('project code')",
        )?;
        fs::write(root.join("scripts/research.py"), "")?;
        fs::write(root.join("scripts/_scholar_large.py"), "")?;
        fs::write(root.join("scripts/_scholar_reading.py"), "")?;
        fs::write(root.join("scripts/_scholar_python.py"), "")?;
        fs::write(root.join("scripts/_scholar_sandbox.py"), "")?;
        fs::write(root.join("scripts/_scholar_training.py"), "")?;
        fs::write(root.join("scripts/_scholar_ddp.py"), "")?;
        fs::write(root.join("scripts/_scholar_workload.py"), "")?;
        fs::write(root.join("scripts/_scholar_finetune.py"), "")?;
        let module = dir.join("신뢰 모듈.py");
        let model = dir.join("로컬 LLM");
        let data = dir.join("학습 문서.jsonl");
        fs::write(
            &module,
            "raise RuntimeError('never import the test module')",
        )?;
        let blocked = workload::Inputs {
            source: Some(project.join("scholar.py")),
            data: None,
            trust_module: true,
        };
        assert!(
            blocked
                .configure(
                    &mut Command::new("unused"),
                    &project,
                    workload::Workload::Module { data: false }
                )
                .is_err()
        );
        fs::create_dir(&model)?;
        fs::write(model.join("config.json"), "mock model")?;
        fs::write(&data, "mock corpus")?;
        fs::write(
            root.join("scripts/ddp_train.py"),
            "raise RuntimeError('never run the trainer directly')",
        )?;
        fs::write(
            root.join("scripts/scholar.py"),
            r#"
import hashlib, json, pathlib, sys
op, folder, *flags = sys.argv[1:]
root = pathlib.Path(folder)
path = root / "scholar.json"
out = root / "scholar"
if op == "start":
    assert not path.exists()
    s = dict(schema_version=2, allow_data="--allow-data" in flags, review_sources={}, dataset=None,
             question="q", status="running", phase="search", steps=[],
             sources=[], codex_requests=0, max_requests=10, conclusion="")
    if "--paper-limit" in flags:
        count = int(flags[flags.index("--paper-limit")+1])
        s.update(schema_version=3, paper_limit=count, max_requests=10+count)
        if "--python-experiment" in flags:
            s["python_experiment"] = flags[flags.index("--python-experiment")+1]
            if s["python_experiment"] == "cuda" and (root / "no-gpu").exists():
                sys.exit(json.dumps({"error":"unavailable test GPU"}))
            if s["python_experiment"] == "ddp":
                nodes = int(flags[flags.index("--ddp-nodes")+1])
                s["ddp_config"] = dict(device="cpu",backend="gloo",nodes=nodes,workers=2,hours=1,gpu_ids=[],gpu_memory_percent=0)
            elif "--training-hours" in flags:
                s["training_budget"] = dict(hours=24, gpu_memory_percent=85, gpu_ids=[1,0])
else:
    s = json.loads(path.read_text())
if op == "start" and "--allow-claude" in flags:
    s["agent"] = "claude"
expected = ["--allow-" + s.get("agent", "codex"), "--allow-search"]
if s["schema_version"] >= 2:
    expected += ["--allow-full-text"]
    if s["allow_data"]:
        expected += ["--allow-data"]
    if s["schema_version"] == 3:
        expected += ["--paper-limit", str(s["paper_limit"])]
if op == "verify":
    expected = []
if device := s.get("python_experiment"):
    expected += ["--python-experiment", device]
if budget := s.get("training_budget"):
    expected += ["--training-hours","24","--gpu-memory-percent","85","--gpu-ids","1,0"]
if config := s.get("ddp_config"):
    expected += ["--ddp-device","cpu","--ddp-backend","gloo","--ddp-nodes",str(config["nodes"]),"--ddp-workers","2","--training-hours","1"]
    if config["nodes"] > 1:
        expected += ["--master-addr","10.0.0.1","--master-port","29500","--allow-ddp-network"]
    if "--ddp-module" in flags or "--ddp-model" in flags:
        assert not s["allow_data"]
        def digest(path):
            return hashlib.sha256(path.read_bytes()).hexdigest()
        data = root.parent / "학습 문서.jsonl" if "--ddp-data" in flags else None
        if "--ddp-module" in flags:
            module = root.parent / "신뢰 모듈.py"
            expected += ["--ddp-module", str(module), "--trust-ddp-module"]
            work = dict(kind="module", module_sha256=digest(module), data_sha256=digest(data) if data else None)
        else:
            model = root.parent / "로컬 LLM"
            method = flags[flags.index("--ddp-finetune")+1]
            expected += ["--ddp-model",str(model),"--ddp-finetune",method]
            work = dict(kind="causal_lm", finetune=method, model_sha256=digest(model/"config.json"),
                        data_sha256=digest(data), data_format="jsonl")
        if data:
            expected += ["--ddp-data",str(data)]
        if op == "start":
            config["workload"] = work
        elif config["workload"] != work:
            sys.exit(json.dumps({"error":"mismatched inputs " + str(data)}))
if budget or config:
    if op == "step" and (root / "timeout").exists():
        sys.exit(json.dumps({"error":"test timeout"}))
    signal = out / ".training" / "pause.request"
    if op == "step" and signal.exists():
        assert signal.read_bytes() == b""
        signal.unlink()
        sys.exit(json.dumps({"error":"학습을 일시정지했습니다."}))
assert flags == expected, flags
if op == "step":
    i = len(s["steps"]) + 1
    s["steps"].append(dict(index=i, key="query", response={"queries":["term"]}, stage="query", summary="term"))
    s["codex_requests"] += 1
    if i == 1 and config and config.get("workload"):
        s["steps"][-1].update(key="design", response=dict(kind="local", metrics=[dict(key="loss")]))
    s["next"] = "check" if i == 1 else None
    if i == 2:
        out.mkdir(exist_ok=True)
        for name in ("experiment.py", "replicate.py"):
            (out / name).write_text("raise RuntimeError('never execute this text')")
        if device:
            runtime = {"device":device}
            if budget:
                runtime.update(training_budget=budget, gpu="A", gpus=["A","B"])
            if config:
                runtime.update(ddp_config=config, world_size=config["nodes"]*2, gpu="",gpus=[])
                for name,method in [("experiment","direct"),("replicate","aggregate")]:
                    (out / (name+".json")).write_text(json.dumps({"evaluation":method}))
            s["steps"][-1].update(key="check", response=dict(passed=True, runtime=runtime))
            if config and config.get("workload"):
                s["steps"][-1]["response"].update(values={role: {"loss":0.25} for role in ["experiment", "replicate"]})
        (out / "results.json").write_text("{}")
        (out / "paper.md").write_text("draft")
        (out / "references.bib").write_text("refs")
        s.update(status="completed", phase="done", conclusion="ok")
if op != "verify":
    path.write_text(json.dumps(s))
else:
    assert (out / "paper.md").read_text() == "draft"
print(json.dumps(dict(file="ignored", status=s["status"], step_count=len(s["steps"]), verified=op=="verify")))
"#,
        )?;
        let tool = Tool::select(root)?;
        let call = |job: Job, old: Option<&Snapshot>| {
            job.execute(&tool, &project, "q", old, None, &Default::default())
        };
        let start = Job::Start(Engine::Codex, Scope::WithData);
        let step = Job::Step(Engine::Codex, Scope::WithData);
        let planned = call(start, None)?;
        assert!(call(Job::Step(Engine::Codex, Scope::FullText), Some(&planned)).is_err());
        let first = call(step, Some(&planned))?;
        assert_eq!(first.record.latest("query")["queries"][0], "term");
        assert!(call(start, None).is_err());
        assert!(call(step, Some(&planned)).is_err());
        let resumed = Snapshot::open(&project, "q")?.unwrap();
        let done = call(step, Some(&resumed))?;
        assert!(done.editable_paper(false).is_none());
        assert!(
            done.experiment
                .as_deref()
                .unwrap()
                .contains("never execute")
        );
        let verified = call(Job::Verify, Some(&done))?;
        assert_eq!(verified.editable_paper(true), Some("draft"));
        assert_eq!(verified.record.codex_requests, 2);
        assert!(call(step, Some(&verified)).is_err());
        fs::write(project.join("scholar/paper.md"), "tampered")?;
        assert!(call(Job::Verify, Some(&done)).is_err());
        assert_eq!(fs::read_to_string(project.join("research.json"))?, manual);
        assert_eq!(fs::read_to_string(project.join("autonomy.json"))?, "keep");
        assert_eq!(
            fs::read_to_string(project.join("paper.md"))?,
            "user manuscript"
        );
        let long = PythonExperiment::LongCuda(TrainingBudget::parse("24", "85", "1,0")?);
        let reordered = PythonExperiment::LongCuda(TrainingBudget::parse("24", "85", "0,1")?);
        let distributed = |nodes| {
            ddp::Config::parse(ddp::Kind::Cpu, nodes, "2", "1", "", "").map(PythonExperiment::Ddp)
        };
        use workload::{Finetune, Inputs, Workload};
        let local = |workload| -> Result<Scope> {
            let mut config = ddp::Config::parse(ddp::Kind::Cpu, "2", "2", "1", "", "")?;
            config.workload = workload;
            Ok(Scope::Large {
                paper_limit: 1,
                allow_data: false,
                python: Some(PythonExperiment::Ddp(config)),
            })
        };
        for (i, scope) in [
            Scope::Legacy,
            Scope::FullText,
            Scope::Large {
                paper_limit: 10,
                allow_data: false,
                python: None,
            },
            Scope::Large {
                paper_limit: 30,
                allow_data: true,
                python: None,
            },
            Scope::Large {
                paper_limit: 1,
                allow_data: false,
                python: Some(PythonExperiment::Cpu),
            },
            Scope::Large {
                paper_limit: 10,
                allow_data: true,
                python: Some(PythonExperiment::Cuda),
            },
            Scope::Large {
                paper_limit: 10,
                allow_data: false,
                python: Some(long),
            },
            Scope::Large {
                paper_limit: 1,
                allow_data: false,
                python: Some(distributed("1")?),
            },
            Scope::Large {
                paper_limit: 10,
                allow_data: true,
                python: Some(distributed("2")?),
            },
            local(Workload::Module { data: false })?,
            local(Workload::Module { data: true })?,
            local(Workload::CausalLm(Finetune::Lora))?,
            local(Workload::CausalLm(Finetune::Full))?,
        ]
        .into_iter()
        .enumerate()
        {
            let agent = if scope != Scope::Legacy && i % 2 == 0 {
                Engine::Claude
            } else {
                Engine::Codex
            };
            let folder = dir.join(format!("연구 {i}"));
            fs::create_dir(&folder)?;
            fs::write(folder.join("research.json"), manual)?;
            let inputs = match scope.python() {
                Some(PythonExperiment::Ddp(config)) => match config.workload {
                    Workload::Mlp => Inputs::default(),
                    Workload::Module { data: required } => Inputs {
                        source: Some(module.clone()),
                        data: required.then(|| data.clone()),
                        trust_module: true,
                    },
                    Workload::CausalLm(_) => Inputs {
                        source: Some(model.clone()),
                        data: Some(data.clone()),
                        trust_module: false,
                    },
                },
                _ => Inputs::default(),
            };
            let network = matches!(scope.python(), Some(PythonExperiment::Ddp(c)) if c.nodes > 1)
                .then(|| ddp::Network::parse("10.0.0.1", "29500"))
                .transpose()?;
            let run = |job: Job, saved: Option<&Snapshot>| {
                job.execute(&tool, &folder, "q", saved, network, &inputs)
            };
            if scope == Scope::Legacy {
                fs::write(folder.join(RECORD),json!({
                    "schema_version":1,"question":"q","status":"running","phase":"search",
                    "steps":[],"sources":[],"codex_requests":0,"max_requests":10,"conclusion":"",
                    "allow_data":true,"allow_search":true
                }).to_string())?;
            } else {
                if matches!(
                    scope.python(),
                    Some(PythonExperiment::Cuda | PythonExperiment::LongCuda(_))
                ) {
                    fs::write(folder.join("no-gpu"), "")?;
                    let error = run(Job::Start(agent, scope), None)
                        .err()
                        .context("expected missing GPU error")?;
                    assert!(error.to_string().contains("unavailable test GPU"));
                    assert!(!folder.join(RECORD).exists());
                    fs::remove_file(folder.join("no-gpu"))?;
                }
                run(Job::Start(agent, scope), None)?;
            }
            let prev = Snapshot::open(&folder, "q")?.unwrap();
            assert!(run(Job::Step(agent, Scope::WithData), Some(&prev)).is_err());
            if let Scope::Large {
                paper_limit,
                allow_data,
                python,
            } = scope
            {
                for other in [
                    None,
                    Some(PythonExperiment::Cpu),
                    Some(PythonExperiment::Cuda),
                    Some(reordered),
                ] {
                    if other != python {
                        let changed = Scope::Large {
                            paper_limit,
                            allow_data,
                            python: other,
                        };
                        assert!(run(Job::Step(agent, changed), Some(&prev)).is_err());
                    }
                }
                for changed in [
                    Scope::Large {
                        paper_limit: paper_limit + 1,
                        allow_data,
                        python,
                    },
                    Scope::Large {
                        paper_limit,
                        allow_data: !allow_data,
                        python,
                    },
                ] {
                    assert!(run(Job::Step(agent, changed), Some(&prev)).is_err());
                }
            }
            assert!(!Job::Step(agent, scope).is_training_step(Some(&prev)));
            let progress = run(Job::Step(agent, scope), Some(&prev))?;
            assert_eq!(
                Job::Step(agent, scope).is_training_step(Some(&progress)),
                scope.python() == Some(long) || progress.record.ddp_config.is_some()
            );
            assert!(!Job::VerifyPython(long).is_training_step(Some(&progress)));
            if scope.python() == Some(long) || progress.record.ddp_config.is_some() {
                fs::write(folder.join("timeout"), "")?;
                let error = run(Job::Step(agent, scope), Some(&progress))
                    .err()
                    .context("expected timeout")?;
                assert!(error.to_string().contains("test timeout"));
                fs::remove_file(folder.join("timeout"))?;
                let identity = folder.join(TRAINING_ID);
                fs::create_dir_all(identity.parent().unwrap())?;
                fs::write(&identity, "b".repeat(64))?;
                request_training_pause(&folder)?;
                let error = run(Job::Step(agent, scope), Some(&progress))
                    .err()
                    .context("expected pause")?;
                assert!(error.to_string().contains("학습을 일시정지했습니다"));
                assert_eq!(
                    Snapshot::open(&folder, "q")?.unwrap().revision,
                    progress.revision
                );
            }
            let saved = Snapshot::open(&folder, "q")?.unwrap();
            assert_eq!((saved.record.agent, saved.record.scope()), (agent, scope));
            let done = run(Job::Step(agent, scope), Some(&saved))?;
            let reopened = Snapshot::open(&folder, "q")?.unwrap();
            assert_eq!(reopened.revision, done.revision);
            assert!(!Job::Step(agent, scope).is_training_step(Some(&reopened)));
            let verify = scope.python().map_or(Job::Verify, Job::VerifyPython);
            for job in [
                Job::Verify,
                Job::VerifyPython(PythonExperiment::Cpu),
                Job::VerifyPython(PythonExperiment::Cuda),
                Job::VerifyPython(reordered),
            ] {
                if job != verify {
                    let err = run(job, Some(&reopened))
                        .err()
                        .context("expected consent error")?;
                    assert!(err.to_string().contains("재검산 동의"));
                }
            }
            if reopened.record.ddp_config.is_some() {
                assert!(reopened.experiment.as_deref().unwrap().contains("direct"));
                assert!(reopened.replicate.as_deref().unwrap().contains("aggregate"));
                if network.is_some() {
                    assert!(
                        verify
                            .execute(
                                &tool,
                                &folder,
                                "q",
                                Some(&reopened),
                                None,
                                &Default::default()
                            )
                            .is_err()
                    );
                    let text = fs::read_to_string(folder.join(RECORD))?;
                    assert!(!text.contains("10.0.0.1") && !text.contains("29500"));
                }
            }
            if inputs.source.is_some() {
                assert!(
                    verify
                        .execute(
                            &tool,
                            &folder,
                            "q",
                            Some(&reopened),
                            network,
                            &Inputs::default()
                        )
                        .is_err()
                );
                let text = fs::read_to_string(folder.join(RECORD))?;
                assert!(!text.contains("LLM") && !text.contains(".jsonl") && !text.contains(".py"));
                assert_eq!(
                    reopened.record.latest("check")["values"]["experiment"]["loss"],
                    0.25
                );
                if inputs.data.is_some() {
                    fs::write(&data, "changed")?;
                    let error = run(verify, Some(&reopened))
                        .err()
                        .context("expected hash failure")?;
                    let message = error.to_string();
                    assert!(message.contains("mismatched inputs") && !message.contains(".jsonl"));
                    fs::write(&data, "mock corpus")?;
                }
            }
            let verified = run(verify, Some(&reopened))?;
            assert_eq!(verified.record.scope(), scope);
            assert_eq!(verified.editable_paper(true), Some("draft"));
        }
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    #[ignore = "requires THINK_TANK_ROOT and a completed RESEARCH_PROJECT"]
    fn replay_scholar_study() -> Result<()> {
        replay_study(Job::Verify, None, &Default::default())
    }

    #[test]
    #[ignore = "explicit opt-in to rerun Python or DDP via RESEARCH_PYTHON_EXPERIMENT"]
    fn replay_python_study() -> Result<()> {
        let hours = std::env::var("RESEARCH_TRAINING_HOURS").ok();
        let memory = std::env::var("RESEARCH_GPU_MEMORY_PERCENT").ok();
        let ids = std::env::var("RESEARCH_GPU_IDS").ok();
        let device = match std::env::var("RESEARCH_PYTHON_EXPERIMENT").as_deref() {
            Ok("ddp") => {
                let (mut config, network) = ddp::replay_settings()?;
                let (workload, inputs) = workload::replay_inputs()?;
                config.workload = workload;
                return replay_study(
                    Job::VerifyPython(PythonExperiment::Ddp(config)),
                    network,
                    &inputs,
                );
            }
            Ok("cuda") if hours.is_some() => PythonExperiment::LongCuda(TrainingBudget::parse(
                hours.as_deref().unwrap(),
                memory.as_deref().unwrap_or(""),
                ids.as_deref().unwrap_or(""),
            )?),
            _ if hours.is_some() || memory.is_some() || ids.is_some() => anyhow::bail!(
                "Extended training requires RESEARCH_PYTHON_EXPERIMENT=cuda and RESEARCH_TRAINING_HOURS"
            ),
            Ok("cpu") => PythonExperiment::Cpu,
            Ok("cuda") => PythonExperiment::Cuda,
            _ => anyhow::bail!("RESEARCH_PYTHON_EXPERIMENT must explicitly be cpu, cuda or ddp"),
        };
        replay_study(Job::VerifyPython(device), None, &Default::default())
    }

    fn replay_study(
        job: Job,
        network: Option<ddp::Network>,
        inputs: &workload::Inputs,
    ) -> Result<()> {
        let tool = Tool::select(
            std::env::var_os("THINK_TANK_ROOT")
                .context("THINK_TANK_ROOT")?
                .into(),
        )?;
        let folder =
            PathBuf::from(std::env::var_os("RESEARCH_PROJECT").context("RESEARCH_PROJECT")?);
        let question = Study::open(&folder)?.question;
        let saved = Snapshot::open(&folder, &question)?.context("missing scholar.json")?;
        let verified = job.execute(&tool, &folder, &question, Some(&saved), network, inputs)?;
        assert_eq!(verified.record.status, Status::Completed);
        assert_eq!(saved.revision, verified.revision);
        assert!(verified.editable_paper(true).is_some());
        assert!(verified.references.is_some() && verified.results.is_some());
        assert!(verified.experiment.is_some() && verified.replicate.is_some());
        let record = &verified.record;
        let design = record.latest("design");
        if let Some(evidence) = design["evidence"].as_array() {
            for item in evidence.iter().filter(|e| e["field"] == "full_text") {
                let id = item["source_id"].as_str().context("source_id")?;
                let quote = item["quote"].as_str().context("quote")?;
                assert!(record.passage(id, quote).is_some());
            }
        }
        if record.schema_version == 3 {
            assert_eq!(record.read_count(), record.review_sources.texts.len());
            for body in &record.review_sources.texts {
                let note = record.reading_note(&body.source_id).context("read note")?;
                let quote = note["quote"].as_str().context("quote")?;
                if !quote.is_empty() {
                    let (i, j, range) =
                        record.passage(&body.source_id, quote).context("passage")?;
                    let section = &record.review_sources.texts[i].sections[j];
                    assert_eq!(note["section"], j + 1);
                    assert_eq!(
                        note["offset"],
                        section.text[..range.start].chars().count() + 1
                    );
                }
            }
        }
        let results: serde_json::Value =
            serde_json::from_str(verified.results.as_deref().unwrap())?;
        if let Some(device) = job.python() {
            let check = record.latest("check");
            if let PythonExperiment::Ddp(config) = device {
                assert_eq!(record.code_files(), ["experiment.json", "replicate.json"]);
                record
                    .ddp_config
                    .as_ref()
                    .context("DDP config")?
                    .check_runtime(&check["runtime"], true)?;
                if config.workload.local() {
                    assert_eq!(design["kind"], "local");
                    assert_eq!(design["metrics"][0]["key"], "loss");
                    for role in ["experiment", "replicate"] {
                        assert!(check["values"][role]["loss"].is_number());
                        let training = &check["training"][role];
                        let total = training["parameters"].as_u64().context("parameters")?;
                        let trainable = training["trainable_parameters"]
                            .as_u64()
                            .context("trainable")?;
                        assert!((1..=total).contains(&trainable));
                    }
                }
                assert_eq!(results["ddp_config"], check["runtime"]["ddp_config"]);
                for text in [&verified.experiment, &verified.replicate] {
                    assert!(
                        serde_json::from_str::<serde_json::Value>(text.as_deref().unwrap())?
                            .is_object()
                    );
                }
            } else {
                assert_eq!(record.code_files(), ["experiment.py", "replicate.py"]);
            }
            assert_eq!(results["python_experiment"], device.device());
            assert_eq!(
                results["attempts"].as_array().and_then(|a| a.last()),
                Some(check)
            );
            assert_eq!(check["passed"], true);
            assert_eq!(check["runtime"]["device"], device.device());
            if let PythonExperiment::LongCuda(budget) = device {
                assert_eq!(
                    results["training_budget"],
                    check["runtime"]["training_budget"]
                );
                assert_eq!(
                    check["runtime"]["gpus"].as_array().unwrap().len(),
                    budget.gpu_ids().len()
                );
            }
            if device != PythonExperiment::Cpu {
                if !matches!(device, PythonExperiment::Ddp(_)) {
                    assert!(
                        check["runtime"]["gpu"]
                            .as_str()
                            .is_some_and(|s| !s.is_empty())
                    );
                }
                assert_eq!(check["model_sha256"].as_str().map(str::len), Some(64));
                for role in ["experiment", "replicate"] {
                    assert!(
                        check["training"][role]["steps"]
                            .as_u64()
                            .is_some_and(|n| n > 0)
                    );
                    assert!(
                        check["training"][role]["parameters"]
                            .as_u64()
                            .is_some_and(|n| n > 0)
                    );
                }
            }
        }
        if design["kind"] == "dataset" {
            let table = record.dataset.as_ref().context("dataset")?;
            assert_eq!(results["dataset_sha256"], table.sha256);
            if record.schema_version == 3 {
                if job.python().is_none() {
                    assert_eq!(record.code_files(), ["experiment.sql", "replicate.sql"]);
                }
                assert!(table.rows.len() <= table.row_count.min(5));
                assert_eq!(results["row_count"], table.row_count);
                assert_eq!(results["download_sha256"], table.download_sha256);
            } else {
                assert_eq!(table.row_count, table.rows.len());
            }
        }
        Ok(())
    }
}
