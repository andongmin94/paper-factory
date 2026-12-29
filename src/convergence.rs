//! Run, read and verify a two-body or three-body convergence judgment. Think Tank
//! decides every verdict. This module refuses records that would display a
//! misleading one.

pub mod queue;
pub mod refinement;
pub mod selection;
pub mod three_body;

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    path::Path,
};

use anyhow::{Context as _, Result, bail, ensure};
use serde::Deserialize;
use sha2::{Digest as _, Sha256};

use crate::research::{Script, Study, Tool, Unconfirmed, checked_output};

/// The note Think Tank gives the last value found before widening the basis range.
const FIRST_RANGE: &str = "처음 폭 범위에서 얻은 값";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Model {
    TwoBody,
    ThreeBody,
}

impl Model {
    pub const ALL: [Self; 2] = [Self::TwoBody, Self::ThreeBody];

    pub fn name(self) -> &'static str {
        match self {
            Self::TwoBody => "2체 수렴 검증",
            Self::ThreeBody => "3체 수렴 검증",
        }
    }

    pub fn file(self) -> &'static str {
        match self {
            Self::TwoBody => "convergence.json",
            Self::ThreeBody => "three-body-convergence.json",
        }
    }

    fn script(self) -> Script {
        match self {
            Self::TwoBody => Script::TwoBody,
            Self::ThreeBody => Script::ThreeBody,
        }
    }

    fn has_script(self, tool: &Tool) -> bool {
        match self {
            Self::TwoBody => tool.convergence_sha256.is_some(),
            Self::ThreeBody => tool.three_body_sha256.is_some(),
        }
    }

    /// What the user must do before a run or a verification, if anything.
    pub fn tool_problem(self, tool: Option<&Tool>) -> Option<String> {
        let script = match self {
            Self::TwoBody => "scripts/convergence.py",
            Self::ThreeBody => "scripts/three_body_convergence.py",
        };
        let Some(tool) = tool else {
            return Some(format!(
                "먼저 '폴더 선택'을 눌러 로컬 Think Tank를 고르세요. {script}가 있는 최신판이 필요합니다."
            ));
        };
        if self.has_script(tool) {
            return None;
        }
        let other = if self == Self::ThreeBody && Self::TwoBody.has_script(tool) {
            " 2체 수렴 검증은 지금 선택한 폴더로 계속 쓸 수 있습니다."
        } else {
            ""
        };
        Some(format!(
            "선택할 때 Think Tank에 {script}가 없었습니다. 연구 창은 이 폴더를 자동으로 업데이트하지 않습니다. Think Tank 최신판을 받은 뒤 '변경'에서 다시 선택하세요.{other}"
        ))
    }
}

/// Text inputs and the names used in messages about them.
struct Inputs<'a, const N: usize> {
    values: &'a [String; N],
    names: [&'static str; N],
}

impl<const N: usize> Inputs<'_, N> {
    fn number(&self, i: usize, default: Option<f64>) -> Result<f64> {
        let text = self.values[i].trim();
        let value = match default {
            Some(value) if text.is_empty() => value,
            _ => text
                .parse()
                .with_context(|| format!("{}에 숫자를 입력하세요", self.names[i]))?,
        };
        ensure!(
            value.is_finite(),
            "{}에 유한한 수를 입력하세요",
            self.names[i]
        );
        Ok(value)
    }

    fn positive(&self, i: usize) -> Result<f64> {
        let value = self.number(i, None)?;
        ensure!(value > 0., "{}에 0보다 큰 수를 입력하세요", self.names[i]);
        Ok(value)
    }

    fn integer(&self, i: usize, default: u32, range: std::ops::RangeInclusive<u32>) -> Result<u32> {
        let text = self.values[i].trim();
        if text.is_empty() {
            Some(default)
        } else {
            text.parse().ok()
        }
        .filter(|value| range.contains(value))
        .with_context(|| {
            format!(
                "{}에 {}~{} 사이의 정수를 입력하세요",
                self.names[i],
                range.start(),
                range.end()
            )
        })
    }

    fn unit(&self, i: usize) -> Result<String> {
        let text = self.values[i].trim();
        ensure!(
            text.chars().count() <= 32 && !text.chars().any(char::is_control),
            "{}를 한 줄, 32자 이내로 입력하세요",
            self.names[i]
        );
        Ok(text.to_owned())
    }
}

/// Element ID, label and placeholder. The order is shared by the form,
/// `TwoBody::parse` and `TwoBody::values`.
pub const FIELDS: [(&str, &str, &str); 12] = [
    ("two-body-mu", "환산질량 μ", "필수 · 양수"),
    ("two-body-level", "준위 (0~3)", "비우면 0"),
    ("two-body-inverse", "1/r 계수", "비우면 0"),
    ("two-body-linear", "r 계수", "비우면 0"),
    ("two-body-square", "r² 계수", "비우면 0"),
    ("two-body-basis", "최대 기저 (6~40)", "비우면 24"),
    ("two-body-min", "최소 폭", "필수"),
    ("two-body-max", "최대 폭", "필수"),
    ("two-body-energy-tol", "에너지 허용치", "필수"),
    ("two-body-radius-tol", "반지름 허용치", "필수"),
    ("two-body-energy-unit", "에너지 단위", "선택"),
    ("two-body-length-unit", "길이 단위", "선택"),
];

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Problem {
    mu: f64,
    inverse: f64,
    linear: f64,
    square: f64,
    level: u32,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
struct PerQuantity<T> {
    energy: T,
    rms_radius: T,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
struct Basis {
    max_basis: u32,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct TwoBody {
    problem: Problem,
    r_min: f64,
    r_max: f64,
    tolerance: PerQuantity<f64>,
    units: PerQuantity<String>,
    settings: Basis,
}

fn potential(inverse: f64, linear: f64, square: f64) -> String {
    let mut terms = String::new();
    for (coefficient, power) in [(inverse, "/r"), (linear, "r"), (square, "r²")] {
        if coefficient == 0. {
            continue;
        }
        if terms.is_empty() {
            terms = format!("{coefficient:?}{power}");
        } else {
            terms.push_str(if coefficient < 0. { " - " } else { " + " });
            terms.push_str(&format!("{:?}{power}", coefficient.abs()));
        }
    }
    if terms.is_empty() {
        "0".to_owned()
    } else {
        terms
    }
}

impl TwoBody {
    pub fn parse(values: &[String; FIELDS.len()]) -> Result<Self> {
        let input = Inputs {
            values,
            names: FIELDS.map(|f| f.1),
        };
        let result = Self {
            problem: Problem {
                mu: input.positive(0)?,
                level: input.integer(1, 0, 0..=3)?,
                inverse: input.number(2, Some(0.))?,
                linear: input.number(3, Some(0.))?,
                square: input.number(4, Some(0.))?,
            },
            settings: Basis {
                max_basis: input.integer(5, 24, 6..=40)?,
            },
            r_min: input.positive(6)?,
            r_max: input.positive(7)?,
            tolerance: PerQuantity {
                energy: input.positive(8)?,
                rms_radius: input.positive(9)?,
            },
            units: PerQuantity {
                energy: input.unit(10)?,
                rms_radius: input.unit(11)?,
            },
        };
        let p = &result.problem;
        ensure!(
            p.linear >= 0. && p.square >= 0.,
            "r 계수와 r² 계수에는 0 이상의 수를 입력하세요"
        );
        ensure!(
            p.inverse < 0. || p.linear > 0. || p.square > 0.,
            "속박 상태가 있도록 1/r 계수를 음수로 하거나 r 또는 r² 계수를 양수로 입력하세요"
        );
        ensure!(
            result.r_min < result.r_max,
            "최소 폭은 최대 폭보다 작아야 합니다"
        );
        Ok(result)
    }

    pub fn values(&self) -> [String; FIELDS.len()] {
        let p = &self.problem;
        let number = |value: f64| format!("{value:?}");
        [
            number(p.mu),
            p.level.to_string(),
            number(p.inverse),
            number(p.linear),
            number(p.square),
            self.settings.max_basis.to_string(),
            number(self.r_min),
            number(self.r_max),
            number(self.tolerance.energy),
            number(self.tolerance.rms_radius),
            self.units.energy.clone(),
            self.units.rms_radius.clone(),
        ]
    }

    /// Keep each value attached. Python 3.11 reads a detached -5e-1 as an option.
    fn arguments(&self) -> Vec<String> {
        const OPTIONS: [&str; FIELDS.len()] = [
            "mu",
            "level",
            "inverse",
            "linear",
            "square",
            "max-basis",
            "r-min",
            "r-max",
            "energy-tol",
            "radius-tol",
            "energy-unit",
            "length-unit",
        ];
        OPTIONS
            .iter()
            .zip(self.values())
            .map(|(name, value)| format!("--{name}={value}"))
            .collect()
    }

    pub fn summary(&self) -> String {
        let p = &self.problem;
        format!(
            "μ = {:?}  ·  V(r) = {}  ·  준위 {}  ·  처음 폭 {:?}~{:?}  ·  최대 기저 {}",
            p.mu,
            potential(p.inverse, p.linear, p.square),
            p.level,
            self.r_min,
            self.r_max,
            self.settings.max_basis
        )
    }
}

/// The conditions of one run, as saved under `input`.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum Settings {
    TwoBody(TwoBody),
    ThreeBody(three_body::Settings),
}

impl Settings {
    /// Import data, never a saved verdict, command, model approval or symmetry confirmation.
    pub fn read_inputs(model: Model, path: &Path) -> Result<Vec<String>> {
        let meta = path.symlink_metadata()?;
        ensure!(
            meta.is_file() && meta.len() <= 4 * 1024 * 1024,
            "4 MiB 이하의 조건 JSON 파일을 선택하세요"
        );
        let mut raw: serde_json::Value = serde_json::from_slice(&fs::read(path)?)?;
        if let Some(input) = raw.get_mut("input") {
            raw = input.take();
        }
        let settings: Self = serde_json::from_value(raw)
            .context("질량, 계수, 폭, 허용치, 단위와 기저 설정을 확인하세요")?;
        ensure!(
            settings.model() == model,
            "선택한 체수와 입력 조건이 다릅니다"
        );
        match settings {
            Self::TwoBody(s) => Ok(TwoBody::parse(&s.values())?.values().to_vec()),
            Self::ThreeBody(s) => {
                // Validate the numbers here. The form always requires a fresh symmetry decision.
                Ok(three_body::Settings::parse(&s.values(), Some(&s.problem))?
                    .values()
                    .to_vec())
            }
        }
    }

    pub fn model(&self) -> Model {
        match self {
            Self::TwoBody(_) => Model::TwoBody,
            Self::ThreeBody(_) => Model::ThreeBody,
        }
    }

    pub fn values(&self) -> Vec<String> {
        match self {
            Self::TwoBody(s) => s.values().to_vec(),
            Self::ThreeBody(s) => s.values().to_vec(),
        }
    }

    fn arguments(&self) -> Vec<String> {
        match self {
            Self::TwoBody(s) => s.arguments(),
            Self::ThreeBody(s) => s.arguments(),
        }
    }

    pub fn summary(&self) -> String {
        match self {
            Self::TwoBody(s) => s.summary(),
            Self::ThreeBody(s) => s.summary(),
        }
    }
}

/// Declared in the order a researcher needs to look at them.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Inconclusive,
    NotConverged,
    Converged,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum LimitKind {
    Bound,
    Estimate,
}

#[derive(Deserialize)]
pub struct Limit {
    pub value: f64,
    pub kind: LimitKind,
}

#[derive(Deserialize)]
pub struct ErrorRange {
    pub lower: Option<Limit>,
    pub upper: Option<Limit>,
    pub method: String,
}

#[derive(Deserialize)]
pub struct Reason {
    code: String,
    pub message: String,
}

#[derive(Deserialize)]
pub struct Evidence {
    pub calculation: String,
    pub value: f64,
    pub note: String,
}

#[derive(Deserialize)]
pub struct Quantity {
    pub id: String,
    pub label: String,
    pub unit: String,
    pub value: f64,
    pub error: Option<ErrorRange>,
    pub tolerance: f64,
    pub verdict: Verdict,
    pub reason: Reason,
    pub next_step: String,
    pub evidence: Vec<Evidence>,
}

impl Quantity {
    /// The value from the first width range when it differs from the reported
    /// one by more than the tolerance. The basis may have been small, so this
    /// does not claim that the first value had looked converged.
    pub fn distant_first_value(&self) -> Option<f64> {
        self.evidence
            .iter()
            .find(|e| e.note == FIRST_RANGE)
            .map(|e| e.value)
            .filter(|value| (value - self.value).abs() > self.tolerance)
    }
}

#[derive(Deserialize)]
struct Cost {
    solves: u64,
}

#[derive(Deserialize)]
pub struct Calculation {
    id: String,
    pub label: String,
    cost: Cost,
}

#[derive(Deserialize)]
struct Budget {
    solves: u64,
}

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Status {
    Completed,
    BudgetExhausted,
}

/// The exchange symmetry that a three-body calculation assumed.
#[derive(Deserialize)]
pub struct Symmetry {
    identical_particles: Vec<u8>,
    confirmed_by_user: bool,
    pub assumption: String,
}

#[derive(Deserialize)]
struct Environment {
    python: String,
    platform: String,
    machine: String,
}

#[derive(Deserialize)]
pub struct Convergence {
    /// Only the three-body file names its format.
    format: Option<String>,
    schema_version: u32,
    question: String,
    status: Status,
    pub limitations: String,
    pub quantities: Vec<Quantity>,
    calculations: Vec<Calculation>,
    budget: Budget,
    pub input: Settings,
    pub code_sha256: BTreeMap<String, String>,
    python: Option<String>,
    environment: Option<Environment>,
    pub symmetry: Option<Symmetry>,
    #[serde(skip)]
    revision: [u8; 32],
}

pub enum Job {
    Run(Box<Settings>),
    Verify(Model),
}

/// The answer of a verification that did not fail.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Check {
    Exact,
    /// Another environment, and only the last digits differ.
    WithinRounding,
    /// Another environment took another path. This says nothing about the file.
    Unconfirmed,
    /// The scripts differ from the ones that saved the result, so a new
    /// calculation would say nothing about the saved values.
    OtherCode,
}

pub enum Outcome {
    Saved(Box<Convergence>),
    Checked(Check),
}

impl Job {
    pub fn model(&self) -> Model {
        match self {
            Self::Run(settings) => settings.model(),
            Self::Verify(model) => *model,
        }
    }

    pub fn execute(
        self,
        tool: &Tool,
        folder: &Path,
        question: &str,
        previous: Option<&Convergence>,
    ) -> Result<Outcome> {
        let model = self.model();
        let file = model.file();
        if let Some(problem) = model.tool_problem(Some(tool)) {
            bail!(problem);
        }
        ensure!(
            Study::open(folder)?.question == question,
            "질문이 변경되었습니다. 연구를 새로고침하세요"
        );
        let call = |command: &mut std::process::Command| -> Result<serde_json::Value> {
            serde_json::from_slice(&checked_output(command)?)
                .context("수렴 검증 응답을 읽지 못했습니다. 새로고침하세요")
        };
        match self {
            Self::Run(settings) => {
                let path = folder.join(file);
                ensure!(
                    !path.is_symlink() && !path.try_exists()?,
                    "이미 {file}이 있어 덮어쓰지 않습니다. 새로고침해 기존 결과를 확인하세요. 조건을 바꾸려면 새 연구를 만드세요"
                );
                let fast = model == Model::ThreeBody && tool.fast_three_body_sha256.is_some();
                let mut command = tool.script_with_kernel(folder, model.script(), true, fast)?;
                call(command.arg("run").arg(folder).args(settings.arguments()))?;
                let result = Convergence::open(model, folder, question)?
                    .with_context(|| format!("{file}이 저장되지 않았습니다"))?;
                ensure!(
                    result.input == *settings && result.accelerated() == fast,
                    "저장된 조건이 입력과 다릅니다. 새로고침하여 기록을 확인하세요"
                );
                Ok(Outcome::Saved(Box::new(result)))
            }
            Self::Verify(_) => {
                let previous = previous.context("재검산할 수렴 결과가 없습니다")?;
                let unchanged = || -> Result<()> {
                    let current = Convergence::open(model, folder, question)?;
                    ensure!(
                        current.is_some_and(|c| c.revision == previous.revision),
                        "{file}이 변경되었습니다. 새로고침하고 확인하세요"
                    );
                    Ok(())
                };
                unchanged()?;
                if !tool.has_convergence_code(model.script(), &previous.code_sha256)? {
                    return Ok(Outcome::Checked(Check::OtherCode));
                }
                let mut command =
                    tool.script_with_kernel(folder, model.script(), false, previous.accelerated())?;
                let check = match call(command.arg("verify").arg(folder)) {
                    Ok(response) => {
                        ensure!(response["verified"] == true, "재검산이 완료되지 않았습니다");
                        match (model, response["comparison"].as_str()) {
                            // The two-body script accepts identical values only.
                            (Model::TwoBody, None) | (_, Some("exact")) => Check::Exact,
                            (_, Some("within_rounding")) => Check::WithinRounding,
                            _ => bail!("재검산 응답에 비교 방법이 없습니다"),
                        }
                    }
                    Err(error) if error.is::<Unconfirmed>() => Check::Unconfirmed,
                    Err(error) => return Err(error),
                };
                unchanged()?;
                Ok(Outcome::Checked(check))
            }
        }
    }
}

impl Convergence {
    pub fn accelerated(&self) -> bool {
        self.input.model() == Model::ThreeBody
            && self.code_sha256.contains_key("three_body_fast.py")
    }

    fn follow_up(
        &self,
        tool: &Tool,
        folder: &Path,
        script: Script,
        verify: bool,
    ) -> Result<std::process::Command> {
        let fast = self.accelerated();
        let mut command = tool.script_with_kernel(folder, script, !verify, fast)?;
        command
            .arg(if verify { "verify" } else { "run" })
            .arg(folder);
        if !fast || script == Script::BasisPolicy {
            command
                .arg("--bodies")
                .arg(self.input.model().bodies().to_string());
        }
        command.arg("--source-sha256").arg(self.fingerprint());
        Ok(command)
    }

    pub fn open(model: Model, folder: &Path, question: &str) -> Result<Option<Self>> {
        let file = model.file();
        let path = folder.join(file);
        if !path.is_symlink() && !path.try_exists()? {
            return Ok(None);
        }
        ensure!(
            path.is_file() && !path.is_symlink(),
            "{file}은 일반 파일이어야 합니다"
        );
        Self::parse(model, &fs::read(path)?, question)
            .with_context(|| format!("{file}을 확인하세요"))
            .map(Some)
    }

    fn parse(model: Model, data: &[u8], question: &str) -> Result<Self> {
        let mut result: Self = serde_json::from_slice(data)?;
        ensure!(
            result.schema_version == 1,
            "지원하지 않는 수렴 결과 형식입니다 (버전 {})",
            result.schema_version
        );
        ensure!(
            result.question == question,
            "다른 연구 질문의 수렴 결과입니다"
        );
        result.check_model(model)?;
        let mut calculations = HashSet::new();
        for c in &result.calculations {
            ensure!(
                !c.id.is_empty() && calculations.insert(c.id.as_str()),
                "계산 ID가 비어 있거나 중복됩니다"
            );
        }
        let mut ids = HashSet::new();
        for q in &result.quantities {
            ensure!(
                !q.id.is_empty() && !q.label.trim().is_empty() && ids.insert(q.id.as_str()),
                "물리량의 이름을 확인하세요. ID가 비어 있거나 중복될 수 있습니다"
            );
            q.check(&calculations)
                .with_context(|| format!("{} 항목이 올바르지 않습니다", q.label))?;
        }
        ensure!(!result.quantities.is_empty(), "판정한 물리량이 없습니다");
        ensure!(
            (result.status == Status::Completed)
                == result
                    .quantities
                    .iter()
                    .all(|q| q.verdict == Verdict::Converged),
            "전체 상태와 물리량별 판정이 일치하지 않습니다"
        );
        result.quantities.sort_by_key(|q| q.verdict);
        result.revision = Sha256::digest(data).into();
        Ok(result)
    }

    /// The parts that only one of the two formats has.
    fn check_model(&self, model: Model) -> Result<()> {
        ensure!(self.input.model() == model, "입력 조건의 형식을 확인하세요");
        let Settings::ThreeBody(input) = &self.input else {
            ensure!(
                self.format.is_none() && self.python.is_some(),
                "2체 수렴 결과의 형식을 확인하세요"
            );
            return Ok(());
        };
        ensure!(
            self.format.as_deref() == Some("think-tank.three-body-convergence")
                && self.environment.is_some(),
            "3체 수렴 결과의 형식을 확인하세요"
        );
        let mut ids: Vec<_> = self.quantities.iter().map(|q| q.id.as_str()).collect();
        ids.sort_unstable();
        ensure!(
            ids == ["energy", "rms_r12", "rms_r13", "rms_r23"],
            "에너지와 세 거리의 판정이 모두 있어야 합니다"
        );
        // The assumption is shown as saved, so it must fit the saved input.
        let identical = input.problem.identical();
        ensure!(
            input.spatially_symmetric == (identical.len() == 3)
                && self.symmetry.as_ref().is_some_and(|s| {
                    s.identical_particles == identical
                        && s.confirmed_by_user == input.spatially_symmetric
                        && !s.assumption.trim().is_empty()
                }),
            "교환 대칭 기록이 입력 조건과 다릅니다"
        );
        Ok(())
    }

    /// Where the result was calculated.
    pub fn environment(&self) -> String {
        match &self.environment {
            Some(e) => format!("Python {}  ·  {}  ·  {}", e.python, e.platform, e.machine),
            None => format!("Python {}", self.python.as_deref().unwrap_or_default()),
        }
    }

    pub fn count(&self, verdict: Verdict) -> usize {
        self.quantities
            .iter()
            .filter(|q| q.verdict == verdict)
            .count()
    }

    pub fn calculation(&self, id: &str) -> Option<&Calculation> {
        self.calculations.iter().find(|c| c.id == id)
    }

    /// Quantities share calculations, so the total counts each one once.
    pub fn solves(&self) -> u64 {
        self.calculations
            .iter()
            .fold(0, |sum, c| sum.saturating_add(c.cost.solves))
    }

    pub fn solves_for(&self, quantity: &Quantity) -> u64 {
        let costs: HashMap<_, _> = quantity
            .evidence
            .iter()
            .filter_map(|e| self.calculation(&e.calculation))
            .map(|c| (&c.id, c.cost.solves))
            .collect();
        costs.values().fold(0, |sum, n| sum.saturating_add(*n))
    }

    pub fn budget(&self) -> u64 {
        self.budget.solves
    }
}

impl Quantity {
    fn check(&self, calculations: &HashSet<&str>) -> Result<()> {
        ensure!(
            self.value.is_finite() && self.tolerance.is_finite() && self.tolerance > 0.,
            "값과 허용치를 확인하세요"
        );
        ensure!(
            !self.reason.code.trim().is_empty() && !self.reason.message.trim().is_empty(),
            "판정 이유가 비어 있습니다"
        );
        ensure!(
            self.verdict == Verdict::Converged || !self.next_step.trim().is_empty(),
            "다음 계산이 비어 있습니다"
        );
        ensure!(
            self.verdict != Verdict::Converged || self.error.is_some(),
            "수렴 판정에 오차 범위가 없습니다"
        );
        if let Some(error) = &self.error {
            ensure!(
                (error.lower.is_some() || error.upper.is_some())
                    && [&error.lower, &error.upper]
                        .into_iter()
                        .flatten()
                        .all(|limit| limit.value.is_finite() && limit.value >= 0.),
                "오차 범위를 확인하세요"
            );
            // The variational principle limits the energy from above only.
            ensure!(
                error
                    .lower
                    .as_ref()
                    .is_none_or(|l| l.kind == LimitKind::Estimate)
                    && (self.id == "energy"
                        || error
                            .upper
                            .as_ref()
                            .is_none_or(|l| l.kind == LimitKind::Estimate)),
                "변분 상한은 에너지의 위쪽 오차에만 쓸 수 있습니다"
            );
        }
        ensure!(
            !self.evidence.is_empty()
                && self
                    .evidence
                    .iter()
                    .all(|e| e.value.is_finite() && calculations.contains(e.calculation.as_str())),
            "근거 계산을 찾을 수 없습니다"
        );
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::research::{Action, tests::test_folder};
    use serde_json::{Value, json};

    const FILE: &str = "convergence.json";

    /// Synthetic values in the published format, not a calculation result.
    pub(crate) fn sample() -> Value {
        let estimate = json!({"value": 0.002, "kind": "estimate"});
        json!({
            "schema_version": 1, "question": "질문", "status": "budget_exhausted",
            "limitations": "추정 오차는 보장이 아니다.",
            "quantities": [
                {"id": "energy", "label": "에너지", "unit": "Eh", "value": -0.5,
                 "error": {"lower": estimate, "upper": {"value": 1e-12, "kind": "bound"}, "method": "방법"},
                 "tolerance": 0.01, "verdict": "converged",
                 "reason": {"code": "stable", "message": "안정"}, "next_step": "",
                 "evidence": [
                    {"calculation": "c1", "value": -0.4, "note": FIRST_RANGE},
                    {"calculation": "c2", "value": -0.5, "note": "보고한 값"}]},
                {"id": "mean", "label": "평균 반지름", "unit": "a0", "value": 1.5, "error": null,
                 "tolerance": 0.01, "verdict": "not_converged",
                 "reason": {"code": "changed", "message": "바뀜"}, "next_step": "폭 확대",
                 "evidence": [{"calculation": "c2", "value": 1.5, "note": "보고한 값"}]},
                {"id": "rms_radius", "label": "반지름", "unit": "a0", "value": 1.7, "error": null,
                 "tolerance": 0.01, "verdict": "inconclusive",
                 "reason": {"code": "budget", "message": "검사를 마치지 못함"}, "next_step": "한도 확대",
                 "evidence": [
                    {"calculation": "c1", "value": 1.705, "note": FIRST_RANGE},
                    {"calculation": "c2", "value": 1.7, "note": "보고한 값"},
                    {"calculation": "c2", "value": 1.7, "note": "같은 계산"}]}
            ],
            "calculations": [
                {"id": "c1", "label": "기저 4개", "conditions": [], "cost": {"solves": 1}},
                {"id": "c2", "label": "기저 6개", "conditions": [], "cost": {"solves": 2}},
                {"id": "c3", "label": "기저 8개", "conditions": [], "cost": {"solves": 4}}
            ],
            "budget": {"solves": 60, "max_basis": 24},
            "input": {
                "problem": {"mu": 1.0, "inverse": -1.0, "linear": 0.0, "square": 0.0, "level": 0},
                "r_min": 0.5, "r_max": 5.0, "tolerance": {"energy": 0.01, "rms_radius": 0.01},
                "units": {"energy": "Eh", "rms_radius": "a0"}, "settings": {"max_basis": 24}},
            "code_sha256": {"convergence.py": "0123456789abcdef"}, "python": "3.15.3"
        })
    }

    fn parse(value: &Value) -> Result<Convergence> {
        Convergence::parse(Model::TwoBody, value.to_string().as_bytes(), "질문")
    }

    #[test]
    fn orders_open_questions_first_and_counts_shared_calculations_once() {
        let result = parse(&sample()).unwrap();
        let verdicts: Vec<_> = result.quantities.iter().map(|q| q.verdict).collect();
        assert_eq!(
            verdicts,
            [
                Verdict::Inconclusive,
                Verdict::NotConverged,
                Verdict::Converged
            ]
        );
        assert!(result.quantities[0].error.is_none());
        assert_eq!((result.solves(), result.budget()), (7, 60));
        assert_eq!(result.solves_for(&result.quantities[0]), 3);
        assert_eq!(result.solves_for(&result.quantities[2]), 3);
        // Only a difference above the tolerance is reported.
        assert_eq!(result.quantities[0].distant_first_value(), None);
        assert_eq!(result.quantities[2].distant_first_value(), Some(-0.4));
    }

    #[test]
    fn rejects_records_that_would_mislead() {
        for (path, value) in [
            ("/schema_version", json!(2)),
            ("/question", json!("다른 질문")),
            ("/status", json!("completed")),
            ("/status", json!("running")),
            ("/quantities", json!([])),
            ("/quantities/1/id", json!("energy")),
            ("/quantities/0/verdict", json!("probably")),
            ("/quantities/0/error", json!(null)),
            ("/quantities/0/tolerance", json!(0)),
            ("/quantities/0/error/lower/value", json!(-0.1)),
            ("/quantities/0/error/lower/kind", json!("bound")),
            ("/quantities/0/error/lower/kind", json!("certain")),
            ("/quantities/0/evidence/0/calculation", json!("c9")),
            ("/quantities/0/evidence", json!([])),
            ("/quantities/2/reason/message", json!(" ")),
            ("/quantities/2/next_step", json!("")),
            ("/quantities/2/value", json!(null)),
            (
                "/quantities/2/error",
                json!({"lower": null, "upper": {"value": 0.1, "kind": "bound"}, "method": "m"}),
            ),
            (
                "/quantities/2/error",
                json!({"lower": null, "upper": null, "method": "m"}),
            ),
            ("/calculations/1/id", json!("c1")),
        ] {
            let mut data = sample();
            *data.pointer_mut(path).unwrap() = value.clone();
            assert!(parse(&data).is_err(), "{path} accepted {value}");
        }
        let nan = sample().to_string().replace("-0.4", "NaN");
        assert!(Convergence::parse(Model::TwoBody, nan.as_bytes(), "질문").is_err());
    }

    #[test]
    fn an_absent_file_is_not_an_error() {
        let dir = test_folder("convergence");
        assert!(
            Convergence::open(Model::TwoBody, &dir, "질문")
                .unwrap()
                .is_none()
        );
        fs::write(dir.join(FILE), sample().to_string()).unwrap();
        assert!(
            Convergence::open(Model::TwoBody, &dir, "질문")
                .unwrap()
                .is_some()
        );
        fs::write(dir.join(FILE), "{").unwrap();
        assert!(Convergence::open(Model::TwoBody, &dir, "질문").is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    fn conditions() -> [String; FIELDS.len()] {
        [
            "0.7", "", "-0.5", "0.2", "", "", "0.5", "5", "1e-4", "1e-3", "GeV", "GeV⁻¹",
        ]
        .map(str::to_owned)
    }

    #[test]
    fn conditions_are_checked_and_negative_values_stay_attached() {
        let settings = TwoBody::parse(&conditions()).unwrap();
        let args = settings.arguments();
        assert_eq!(
            args,
            [
                "--mu=0.7",
                "--level=0",
                "--inverse=-0.5",
                "--linear=0.2",
                "--square=0.0",
                "--max-basis=24",
                "--r-min=0.5",
                "--r-max=5.0",
                "--energy-tol=0.0001",
                "--radius-tol=0.001",
                "--energy-unit=GeV",
                "--length-unit=GeV⁻¹"
            ]
        );
        assert_eq!(TwoBody::parse(&settings.values()).unwrap(), settings);
        // Nothing physical is filled in for the user.
        assert!(TwoBody::parse(&Default::default()).is_err());
        for (field, value) in [
            (0, ""),
            (0, "0"),
            (0, "NaN"),
            (1, "4"),
            (1, "-1"),
            (2, "inf"),
            (3, "-0.1"),
            (4, "-1"),
            (5, "5"),
            (5, "41"),
            (6, "0"),
            (6, "5"),
            (7, "0.1"),
            (7, ""),
            (8, "0"),
            (8, ""),
            (9, "-1"),
            (9, "x"),
            (10, "G\neV"),
        ] {
            let mut input = conditions();
            input[field] = value.into();
            assert!(
                TwoBody::parse(&input).is_err(),
                "{} accepted {value:?}",
                FIELDS[field].0
            );
        }
        let mut unbound = conditions();
        unbound[2] = "0.5".into();
        unbound[3] = String::new();
        assert!(TwoBody::parse(&unbound).is_err());
    }

    #[test]
    fn refuses_to_overwrite_or_run_without_the_script() -> Result<()> {
        let dir = test_folder("convergence-job");
        let (root, folder) = (dir.join("tool"), dir.join("study"));
        fs::create_dir_all(root.join("scripts"))?;
        fs::create_dir(&folder)?;
        fs::write(
            folder.join("research.json"),
            r#"{"schema_version":1,"question":"질문","hypothesis":"","status":"ready","runs":[]}"#,
        )?;
        fs::write(root.join("scripts/research.py"), "")?;
        let start = || {
            Job::Run(Box::new(Settings::TwoBody(
                TwoBody::parse(&conditions()).unwrap(),
            )))
        };
        let fails = |tool: &Tool, job: Job, previous: Option<&Convergence>, text: &str| {
            let error = format!(
                "{:#}",
                job.execute(tool, &folder, "질문", previous)
                    .err()
                    .expect("refused")
            );
            assert!(error.contains(text), "{error}");
        };
        let old = Tool::select(root.clone())?;
        const MISSING_SCRIPT: &str = "scripts/convergence.py가 없었습니다";
        let two = |tool| Model::TwoBody.tool_problem(tool);
        let three = |tool| Model::ThreeBody.tool_problem(tool);
        assert!(two(None).unwrap().starts_with("먼저 '폴더 선택'"));
        assert!(two(Some(&old)).unwrap().contains(MISSING_SCRIPT));
        assert!(!three(Some(&old)).unwrap().contains("계속 쓸 수"));
        fails(&old, start(), None, MISSING_SCRIPT);
        fs::write(root.join("scripts/convergence.py"), "")?;
        fs::write(root.join("scripts/_two_body.py"), "")?;
        let tool = Tool::select(root.clone())?;
        assert_eq!(two(Some(&tool)), None);
        // An older Think Tank locks the three-body study only.
        assert!(three(Some(&tool)).unwrap().contains("계속 쓸 수"));
        fails(&tool, Job::Verify(Model::TwoBody), None, "재검산할");
        // Damaged records are kept too.
        for data in ["{".to_owned(), sample().to_string()] {
            fs::write(folder.join(FILE), &data)?;
            fails(&tool, start(), None, "덮어쓰지 않습니다");
            assert_eq!(fs::read_to_string(folder.join(FILE))?, data);
        }
        let saved = Convergence::open(Model::TwoBody, &folder, "질문")?.unwrap();
        fails(
            &old,
            Job::Verify(Model::TwoBody),
            Some(&saved),
            MISSING_SCRIPT,
        );
        // Another version cannot confirm or refute the saved values.
        assert!(matches!(
            Job::Verify(Model::TwoBody).execute(&tool, &folder, "질문", Some(&saved))?,
            Outcome::Checked(Check::OtherCode)
        ));
        let mut changed = sample();
        changed["limitations"] = json!("수정됨");
        fs::write(folder.join(FILE), changed.to_string())?;
        fails(&tool, Job::Verify(Model::TwoBody), Some(&saved), "새로고침");
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    /// Run, reopen and verify with the real scripts of the selected checkout.
    /// CONVERGENCE_OUTPUT keeps the studies for a look at the window.
    #[test]
    #[ignore = "requires THINK_TANK_ROOT with scripts/convergence.py"]
    fn local_convergence() -> Result<()> {
        let root = std::path::PathBuf::from(std::env::var_os("THINK_TANK_ROOT").unwrap());
        let tool = Tool::select(root)?;
        let keep = std::env::var_os("CONVERGENCE_OUTPUT").map(std::path::PathBuf::from);
        let dir = keep.clone().unwrap_or_else(|| test_folder("two-body"));
        let question = "쿨롱 바닥상태의 에너지와 반지름은 수렴했나?";
        for (name, max, basis, verdicts) in [
            ("수렴", "5", "", [Verdict::Converged; 2]),
            ("미수렴", "2", "8", [Verdict::NotConverged; 2]),
            (
                "유보",
                "2",
                "10",
                [Verdict::Inconclusive, Verdict::NotConverged],
            ),
        ] {
            let folder = dir.join(name);
            tool.execute(
                &folder,
                Action::Init {
                    question: question.into(),
                    hypothesis: String::new(),
                },
            )?;
            let settings = Settings::TwoBody(TwoBody::parse(
                &[
                    "1", "", "-1", "", "", basis, "0.5", max, "1e-4", "1e-3", "Eh", "a₀",
                ]
                .map(str::to_owned),
            )?);
            let run = |job: Job, previous: Option<&Convergence>| {
                job.execute(&tool, &folder, question, previous)
            };
            let Outcome::Saved(result) = run(Job::Run(settings.clone().into()), None)? else {
                panic!("a new run saves a result");
            };
            let data = fs::read(folder.join(FILE))?;
            let found: Vec<_> = result.quantities.iter().map(|q| q.verdict).collect();
            println!(
                "{name} · {found:?} · {} / {}회",
                result.solves(),
                result.budget()
            );
            assert_eq!(found, verdicts);
            assert_eq!(result.input, settings);
            assert!(run(Job::Run(settings.into()), Some(&result)).is_err());
            let saved =
                Convergence::open(Model::TwoBody, &folder, question)?.context("missing result")?;
            assert!(matches!(
                run(Job::Verify(Model::TwoBody), Some(&saved))?,
                Outcome::Checked(Check::Exact)
            ));
            assert_eq!(fs::read(folder.join(FILE))?, data);
            if name == "수렴" {
                assert!(
                    result
                        .quantities
                        .iter()
                        .all(|q| q.distant_first_value().is_some())
                );
                continue;
            }
            // An edited value is reported as a mismatch, never as verified.
            let mut edited: Value = serde_json::from_slice(&data)?;
            edited["quantities"][0]["value"] =
                json!(edited["quantities"][0]["value"].as_f64().unwrap() + 1e-9);
            fs::write(folder.join(FILE), edited.to_string())?;
            let edited =
                Convergence::open(Model::TwoBody, &folder, question)?.context("missing result")?;
            assert!(run(Job::Verify(Model::TwoBody), Some(&edited)).is_err());
            fs::write(folder.join(FILE), data)?;
        }
        if keep.is_none() {
            fs::remove_dir_all(dir)?;
        }
        Ok(())
    }

    /// Synthetic values in the published three-body format.
    pub(crate) fn three_body_sample() -> Value {
        let quantity = |id: &str, label: &str, value: f64, verdict: &str| {
            let done = verdict == "converged";
            let limit = json!({"value": 0.002, "kind": "estimate"});
            json!({"id": id, "label": label, "unit": "", "value": value,
                "error": done.then(|| json!({"lower": limit, "upper": limit, "method": "방법"})),
                "tolerance": 0.01, "verdict": verdict,
                "reason": {"code": "code", "message": "이유"},
                "next_step": if done { "" } else { "다음" },
                "evidence": [{"calculation": "c1", "value": value, "note": "보고한 값"}]})
        };
        let term = |inverse: f64| json!({"inverse": inverse, "linear": 0.0, "square": 0.0});
        json!({
            "format": "think-tank.three-body-convergence", "schema_version": 1, "question": "질문",
            "status": "budget_exhausted", "limitations": "묶인 상태라는 뜻은 아니다.",
            "symmetry": {"identical_particles": [1, 2], "confirmed_by_user": false,
                "assumption": "둘을 바꿔도 그대로인 상태라고 가정했다."},
            "quantities": [
                quantity("energy", "에너지", -0.33, "converged"),
                quantity("rms_r12", "거리 1–2", 2.6, "converged"),
                quantity("rms_r13", "거리 1–3", 207.3, "not_converged"),
                quantity("rms_r23", "거리 2–3", 207.3, "not_converged")],
            "calculations": [{"id": "c1", "label": "기저 30개", "conditions": [], "extends": null,
                "values": {}, "roundoff": {}, "rejected": 0, "selection": "0", "cost": {"solves": 1}}],
            "budget": {"solves": 40, "max_basis": 120},
            "cost": {"solves": 1, "largest_basis": 30, "matrix_elements": 100},
            "input": {
                "problem": {"masses": [1.0, 1.0, null],
                    "potentials": {"12": term(1.0), "13": term(-2.0), "23": term(-2.0)}},
                "spatially_symmetric": false, "r_min": 0.05, "r_max": 10.0,
                "tolerance": {"energy": 0.01, "distance": 0.01},
                "units": {"energy": "", "distance": ""},
                "settings": {"start": 10, "max_basis": 120, "seed": 1, "method": "strict"}},
            "code_sha256": {"three_body_convergence.py": "0123456789abcdef"},
            "environment": {"python": "3.15.3", "platform": "Windows-11", "machine": "AMD64"}
        })
    }

    #[test]
    fn a_three_body_record_must_fit_its_input_and_symmetry() {
        let parse =
            |model, value: &Value| Convergence::parse(model, value.to_string().as_bytes(), "질문");
        let result = parse(Model::ThreeBody, &three_body_sample()).unwrap();
        assert_eq!(result.count(Verdict::Converged), 2);
        assert_eq!(
            result.environment(),
            "Python 3.15.3  ·  Windows-11  ·  AMD64"
        );
        assert!(parse(Model::TwoBody, &three_body_sample()).is_err());
        assert!(parse(Model::ThreeBody, &sample()).is_err());
        for (path, value) in [
            ("/format", json!("other")),
            ("/schema_version", json!(2)),
            ("/environment", json!(null)),
            ("/symmetry", json!(null)),
            ("/symmetry/identical_particles", json!([])),
            ("/symmetry/confirmed_by_user", json!(true)),
            ("/symmetry/assumption", json!(" ")),
            ("/input/spatially_symmetric", json!(true)),
            ("/input/problem/masses/1", json!(2.0)),
            ("/quantities/2/id", json!("rms_radius")),
            ("/status", json!("completed")),
        ] {
            let mut data = three_body_sample();
            *data.pointer_mut(path).unwrap() = value.clone();
            assert!(
                parse(Model::ThreeBody, &data).is_err(),
                "{path} accepted {value}"
            );
        }
    }

    /// Run, reopen and verify with the real three-body script.
    #[test]
    #[ignore = "requires THINK_TANK_ROOT with scripts/three_body_convergence.py"]
    fn local_convergence_three_body() -> Result<()> {
        use Verdict::{Converged as Yes, NotConverged as No};
        let root = std::path::PathBuf::from(std::env::var_os("THINK_TANK_ROOT").unwrap());
        let tool = Tool::select(root)?;
        let keep = std::env::var_os("CONVERGENCE_OUTPUT").map(std::path::PathBuf::from);
        let dir = keep.clone().unwrap_or_else(|| test_folder("three-body"));
        let question = "세 입자 바닥상태의 에너지와 거리는 수렴했나?";
        let helium = "1 1 무한대 1 - - -2 - - -2 - - 0.05 10 4e-3 1e-2 Eh a₀ - -";
        // Particle 3 is free. The pair 1–2 stays bound.
        let unbound = "1 2 1 -1 - - - - - - - - 0.1 20 5e-2 1e-1 - - - -";
        let same = "1 1 1 - 1 - - 1 - - 1 - 0.1 5 1e-2 1e-2 - - - 7";
        let cases = [
            ("3체 헬륨", helium.to_owned(), [Yes; 4]),
            (
                "3체 미수렴",
                helium.replace("4e-3 1e-2 Eh a₀ - -", "1e-6 1e-6 Eh a₀ 30 -"),
                [No; 4],
            ),
            ("3체 비속박", unbound.to_owned(), [Yes, Yes, No, No]),
            ("3체 같은 입자", same.to_owned(), [Yes; 4]),
        ];
        // Independent studies, so they can run at the same time.
        std::thread::scope(|scope| -> Result<()> {
            let runs: Vec<_> = cases
                .iter()
                .map(|(name, conditions, verdicts)| {
                    let (tool, folder) = (&tool, dir.join(name));
                    scope.spawn(move || -> Result<()> {
                        tool.execute(
                            &folder,
                            Action::Init {
                                question: question.into(),
                                hypothesis: String::new(),
                            },
                        )?;
                        let values: Vec<_> = conditions
                            .split(' ')
                            .map(|v| if v == "-" { "" } else { v }.to_owned())
                            .collect();
                        let values = values.try_into().expect("twenty conditions");
                        let problem = three_body::Problem::parse(&values)?;
                        if problem.identical().len() == 3 {
                            assert!(three_body::Settings::parse(&values, None).is_err());
                        }
                        let settings = Settings::ThreeBody(three_body::Settings::parse(
                            &values,
                            Some(&problem),
                        )?);
                        let run = |job: Job, previous: Option<&Convergence>| {
                            job.execute(tool, &folder, question, previous)
                        };
                        let open = || -> Result<Convergence> {
                            Convergence::open(Model::ThreeBody, &folder, question)?
                                .context("missing result")
                        };
                        let start = std::time::Instant::now();
                        let Outcome::Saved(result) = run(Job::Run(settings.clone().into()), None)?
                        else {
                            panic!("a new run saves a result");
                        };
                        println!("{name} · {:.1?}", start.elapsed());
                        assert_eq!(result.accelerated(), tool.fast_three_body_sha256.is_some());
                        for (id, verdict) in ["energy", "rms_r12", "rms_r13", "rms_r23"]
                            .iter()
                            .zip(verdicts)
                        {
                            let q = result.quantities.iter().find(|q| q.id == *id).unwrap();
                            assert_eq!(q.verdict, *verdict, "{name} {id} {}", q.value);
                        }
                        let path = folder.join(Model::ThreeBody.file());
                        let data = fs::read(&path)?;
                        assert!(run(Job::Run(settings.into()), None).is_err());
                        let check = |previous: &Convergence| {
                            run(Job::Verify(Model::ThreeBody), Some(previous))
                        };
                        let exact = check(&open()?)?;
                        assert!(matches!(exact, Outcome::Checked(Check::Exact)));
                        assert_eq!(fs::read(&path)?, data);
                        if *name != "3체 같은 입자" {
                            return Ok(());
                        }
                        // Pretend that another computer saved the file.
                        let mut other: Value = serde_json::from_slice(&data)?;
                        other["environment"]["machine"] = json!("other");
                        for (path, value, expected) in [
                            (
                                "/environment/machine",
                                json!("other"),
                                Check::WithinRounding,
                            ),
                            ("/calculations/3/selection", json!("0"), Check::Unconfirmed),
                        ] {
                            *other.pointer_mut(path).unwrap() = value;
                            fs::write(folder.join(Model::ThreeBody.file()), other.to_string())?;
                            let Outcome::Checked(found) = check(&open()?)? else {
                                panic!("a verification saves nothing");
                            };
                            assert_eq!(found, expected);
                        }
                        // An edited value stays an error, not an open question.
                        let mut edited: Value = serde_json::from_slice(&data)?;
                        let value = &mut edited["quantities"][0]["value"];
                        *value = json!(value.as_f64().unwrap() + 1e-9);
                        fs::write(&path, edited.to_string())?;
                        let error = check(&open()?).err().context("edited value accepted")?;
                        assert!(!error.is::<Unconfirmed>());
                        fs::write(&path, data)?;
                        Ok(())
                    })
                })
                .collect();
            runs.into_iter().try_for_each(|run| run.join().unwrap())
        })?;
        if keep.is_none() {
            fs::remove_dir_all(dir)?;
        }
        Ok(())
    }
}
