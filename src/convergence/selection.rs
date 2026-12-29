//! Read a separate comparison without changing the study's original judgments.
//! A model response is data. Only an explicit Codex action enables an external request.
use std::{collections::BTreeMap, fs, path::Path};

use anyhow::{Context as _, Result, ensure};
use serde::Deserialize;
use sha2::{Digest as _, Sha256};

use super::{Convergence, Model, Reason, Verdict};
use crate::{
    agent::Engine,
    research::{Script, Tool, checked_output},
};

impl Model {
    pub fn selection_file(self) -> &'static str {
        match self {
            Self::TwoBody => "two-body-selection.json",
            Self::ThreeBody => "three-body-selection.json",
        }
    }

    pub(super) fn bodies(self) -> u8 {
        match self {
            Self::TwoBody => 2,
            Self::ThreeBody => 3,
        }
    }
}

#[derive(Clone, PartialEq)]
pub enum Action {
    Local,
    Codex,
    Policy(std::path::PathBuf),
    Verify,
}

#[derive(Deserialize)]
pub struct Timing {
    pub cpu_ns: u64,
    pub elapsed_ns: u64,
    pub wait_ns: u64,
    #[serde(default)]
    pub usage: BTreeMap<String, u64>,
}

#[derive(Deserialize)]
pub struct Outcome {
    pub value: f64,
    pub tolerance: f64,
    pub verdict: Verdict,
    pub reason: Reason,
    pub error_estimate: f64,
    evidence: Evidence,
}

#[derive(Deserialize)]
struct Evidence {
    calculation: usize,
}

#[derive(Deserialize)]
pub struct Cost {
    pub matrix_elements: u64,
    pub solves: usize,
}

#[derive(Deserialize, PartialEq)]
pub struct Point {
    index: usize,
    pub size: u32,
    pub r_min: f64,
    pub r_max: f64,
    pub energy: f64,
    rms_radius: Option<f64>,
    rms_r12: Option<f64>,
    rms_r13: Option<f64>,
    rms_r23: Option<f64>,
}

impl Point {
    pub fn value(&self, id: &str) -> Option<f64> {
        match id {
            "energy" => Some(self.energy),
            "rms_radius" => self.rms_radius,
            "rms_r12" => self.rms_r12,
            "rms_r13" => self.rms_r13,
            "rms_r23" => self.rms_r23,
            _ => None,
        }
    }
}

#[derive(Deserialize)]
pub struct Bounds {
    pub r_min: f64,
    pub r_max: f64,
}

#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Higher,
    Lower,
    Within,
}

impl Direction {
    pub fn name(self) -> &'static str {
        match self {
            Self::Higher => "증가",
            Self::Lower => "감소",
            Self::Within => "허용치 이내",
        }
    }
}

#[derive(Deserialize)]
pub struct Decision {
    pub choice: String,
    #[serde(default)]
    scores: BTreeMap<String, f64>,
    pub reason: String,
    pub quantity: Option<String>,
    pub direction: Option<Direction>,
}

#[derive(Deserialize)]
pub struct Observation {
    pub direction: Direction,
    pub delta: f64,
}

#[derive(Deserialize)]
pub struct Trial {
    pub quantities: BTreeMap<String, Outcome>,
    pub cost: Cost,
    pub calculations: Vec<Point>,
    pub decision: Option<Decision>,
    pub observed: Option<Observation>,
    #[serde(default)]
    pub choices: BTreeMap<String, Bounds>,
}

#[derive(Deserialize)]
pub struct Comparison {
    format: String,
    model: Option<PolicyInfo>,
    pub model_sha256: Option<String>,
    schema_version: u32,
    bodies: u8,
    source_sha256: String,
    pub reference: Option<BTreeMap<String, f64>>,
    pub results: BTreeMap<String, Trial>,
    pub timing: BTreeMap<String, Timing>,
    #[serde(skip)]
    revision: [u8; 32],
}

#[derive(Deserialize)]
struct PolicyInfo {
    fixed: String,
    examples: usize,
}

impl Comparison {
    pub fn uses_policy(&self) -> bool {
        self.format == "think-tank.basis-policy"
    }

    pub fn policy_summary(&self) -> Option<String> {
        let model = self.model.as_ref()?;
        let fixed = &self.results["fixed"];
        let learned = &self.results["learned"];
        let converged = |trial: &Trial| {
            trial
                .quantities
                .values()
                .filter(|q| q.verdict == Verdict::Converged)
                .count()
        };
        let elapsed = |key: &str| self.timing[key].elapsed_ns as f64 / 1e6;
        let choice = |t: &Trial| t.decision.as_ref().map(|d| d.choice.clone());
        let same = if choice(fixed) == choice(learned) {
            "같은 폭 선택"
        } else {
            "다른 폭 선택"
        };
        Some(format!(
            "학습 {}건 · {same} · 단일 전략 → 학습 선택  |  수렴 {} → {}개  ·  계산 {:.1} → {:.1} ms",
            model.examples,
            converged(fixed),
            converged(learned),
            elapsed("fixed"),
            elapsed("learned")
        ))
    }

    pub fn fingerprint(&self) -> String {
        hex(&self.revision)
    }

    pub fn matches_saved(&self, folder: &Path, source: &Convergence) -> Result<bool> {
        Ok(Self::open(folder, source)?.is_some_and(|c| c.revision == self.revision))
    }

    pub fn series(&self) -> impl Iterator<Item = (&'static str, &Trial, &Timing)> {
        [
            ("baseline", "기존 검산"),
            ("rule", "고정 규칙"),
            ("fixed", "단일 전략"),
            ("learned", "학습 선택"),
            ("codex", "Codex"),
        ]
        .into_iter()
        .filter_map(|(key, label)| Some((label, self.results.get(key)?, self.timing.get(key)?)))
    }

    pub fn open(folder: &Path, original: &Convergence) -> Result<Option<Self>> {
        let model = original.input.model();
        let path = folder.join(model.selection_file());
        if !path.is_symlink() && !path.try_exists()? {
            return Ok(None);
        }
        ensure!(
            path.is_file() && !path.is_symlink(),
            "조건 비교 기록은 일반 파일이어야 합니다"
        );
        let raw = fs::read(path)?;
        let mut report: Self =
            serde_json::from_slice(&raw).context("조건 비교 기록을 읽지 못했습니다")?;
        report.validate(original)?;
        report.revision = Sha256::digest(raw).into();
        Ok(Some(report))
    }

    fn validate(&self, source: &Convergence) -> Result<()> {
        ensure!(
            (self.format == "think-tank.basis-selection" || self.uses_policy())
                && self.schema_version == 1
                && self.bodies == source.input.model().bodies()
                && self.source_sha256 == hex(&source.revision),
            "다른 수렴 결과의 조건 비교 기록입니다"
        );
        let results = &self.results;
        ensure!(
            ["fixed", "learned"]
                .iter()
                .all(|k| results.contains_key(*k) == self.uses_policy())
                && self.model.is_some() == self.uses_policy()
                && self.model_sha256.is_some() == self.uses_policy(),
            "단일 전략과 학습 모형을 함께 대조해야 합니다"
        );
        if let Some(model) = &self.model {
            let hash = self.model_sha256.as_deref().unwrap_or_default();
            ensure!(
                model.examples > 0
                    && hash.len() == 64
                    && hash.bytes().all(|b| b.is_ascii_hexdigit())
                    && results["fixed"]
                        .decision
                        .as_ref()
                        .is_some_and(|d| d.choice == model.fixed),
                "모형 또는 단일 전략을 확인하세요"
            );
        }
        ensure!(
            results.contains_key("baseline")
                && results.contains_key("rule")
                && self.series().count() == results.len()
                && self.timing.len() == results.len(),
            "비교 방식별 측정값과 시간 기록이 맞지 않습니다"
        );
        let baseline = &results["baseline"];
        ensure!(
            baseline.cost.solves as u64 == source.solves(),
            "기준 계산 횟수가 다릅니다"
        );
        if let Some(values) = &self.reference {
            ensure!(
                values.len() == source.quantities.len()
                    && source.quantities.iter().all(|q| values.contains_key(&q.id)),
                "해석해의 물리량이 맞지 않습니다"
            );
        }
        for (key, trial) in results {
            let time = self.timing.get(key).context("비교 시간 누락")?;
            let points = &trial.calculations;
            ensure!(
                trial.cost.solves == points.len()
                    && points.len() >= 2
                    && trial.cost.solves as u64 <= source.budget()
                    && trial.cost.matrix_elements > 0
                    && time.wait_ns <= time.elapsed_ns
                    && (key == "codex" || time.wait_ns == 0)
                    && points.iter().enumerate().all(|(i, p)| p.index == i + 1
                        && p.size > 0
                        && p.r_min > 0.
                        && p.r_min < p.r_max)
                    && points.get(..2) == baseline.calculations.get(..2),
                "예비 계산, 소요 시간 또는 계산량을 확인하세요"
            );
            ensure!(
                trial.quantities.len() == source.quantities.len(),
                "물리량의 수가 다릅니다"
            );
            for q in &source.quantities {
                let item = trial
                    .quantities
                    .get(&q.id)
                    .context("비교할 물리량이 없습니다")?;
                let value = item
                    .evidence
                    .calculation
                    .checked_sub(1)
                    .and_then(|i| points.get(i))
                    .and_then(|p| p.value(&q.id));
                ensure!(
                    item.tolerance == q.tolerance
                        && value == Some(item.value)
                        && !item.reason.code.trim().is_empty()
                        && !item.reason.message.trim().is_empty()
                        && item.error_estimate >= 0.
                        && (item.verdict != Verdict::Converged
                            || item.error_estimate <= item.tolerance)
                        && (key != "baseline"
                            || (item.verdict == q.verdict && item.value == q.value)),
                    "물리량의 판정이나 근거 계산이 맞지 않습니다"
                );
            }
            if key == "baseline" {
                ensure!(
                    trial.decision.is_none() && trial.observed.is_none(),
                    "기준 계산에 선택 기록이 있습니다"
                );
                continue;
            }
            let d = trial
                .decision
                .as_ref()
                .context("계산 선택 사유가 없습니다")?;
            let range = trial
                .choices
                .get(&d.choice)
                .context("후보에 없는 계산 선택입니다")?;
            ensure!(
                range.r_min > 0.
                    && range.r_min < range.r_max
                    && points
                        .iter()
                        .any(|p| { p.r_min == range.r_min && p.r_max == range.r_max })
                    && !d.reason.trim().is_empty()
                    && d.reason.chars().count() <= 240
                    && !d.reason.chars().any(char::is_control),
                "선택한 폭과 이유를 확인하세요"
            );
            if key == "learned" {
                let score = d.scores.get(&d.choice).context("선택 점수가 없습니다")?;
                ensure!(
                    d.scores.len() == 5
                        && d.scores.keys().eq(trial.choices.keys())
                        && d.scores.values().all(|v| v.is_finite() && v <= score),
                    "다섯 후보의 예측 점수와 선택이 다릅니다"
                );
            }
            if key == "codex" {
                let name = d.quantity.as_deref().context("예측한 물리량이 없습니다")?;
                let item = trial
                    .quantities
                    .get(name)
                    .context("알 수 없는 물리량입니다")?;
                let delta = item.value - points[1].value(name).context("예비 계산값이 없습니다")?;
                let measured = if delta.abs() <= item.tolerance {
                    Direction::Within
                } else if delta < 0. {
                    Direction::Lower
                } else {
                    Direction::Higher
                };
                ensure!(
                    d.direction.is_some()
                        && trial
                            .observed
                            .as_ref()
                            .is_some_and(|o| o.delta == delta && o.direction == measured),
                    "예측과 비교할 실제 변화량이 맞지 않습니다"
                );
            }
        }
        Ok(())
    }
}

pub(super) fn hex(hash: &[u8; 32]) -> String {
    hash.iter().map(|b| format!("{b:02x}")).collect()
}

impl Action {
    pub fn execute(
        self,
        tool: &Tool,
        folder: &Path,
        source: &Convergence,
        previous: Option<&Comparison>,
    ) -> Result<Comparison> {
        source.check_snapshot(folder)?;
        let current = Comparison::open(folder, source)?;
        let verify = self == Self::Verify;
        ensure!(
            verify == previous.is_some()
                && current.as_ref().map(|c| c.revision) == previous.map(|c| c.revision),
            "조건 비교 기록이 변경되었습니다. 새로고침하세요"
        );
        let codex = self == Self::Codex;
        let authorized = tool.clone().with_agent(codex.then_some(Engine::Codex));
        let policy =
            matches!(&self, Self::Policy(_)) || previous.is_some_and(Comparison::uses_policy);
        let script = if policy {
            Script::BasisPolicy
        } else {
            Script::BasisSelection
        };
        let mut command = source.follow_up(&authorized, folder, script, verify)?;
        if let Self::Policy(path) = &self {
            command.arg("--model").arg(path);
        }
        if codex {
            command.arg("--allow-codex");
        }
        let reply: serde_json::Value = serde_json::from_slice(&checked_output(&mut command)?)?;
        source.check_snapshot(folder)?;
        let saved = Comparison::open(folder, source)?.context("조건 비교 기록이 없습니다")?;
        ensure!(
            reply["verified"] == verify
                && saved.uses_policy() == policy
                && reply["requests"] == u8::from(codex)
                && previous.map_or_else(
                    || saved.results.contains_key("codex") == codex,
                    |c| saved.revision == c.revision
                ),
            "조건 비교 응답이 저장된 기록과 다릅니다"
        );
        Ok(saved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        convergence::tests::sample,
        research::{Study, tests::test_folder},
    };
    use serde_json::json;

    #[test]
    fn a_comparison_is_tied_to_its_source_pilot_and_evidence() -> Result<()> {
        let folder = test_folder("selection-check");
        let mut saved = sample();
        saved["quantities"].as_array_mut().unwrap().remove(1);
        for row in saved["calculations"].as_array_mut().unwrap() {
            row["cost"]["solves"] = json!(1);
        }
        let source = Convergence::parse(Model::TwoBody, saved.to_string().as_bytes(), "질문")?;
        let base = json!({
            "cost": {"solves": 3, "matrix_elements": 67},
            "calculations": [
                {"index":1,"size":4,"r_min":0.5,"r_max":5.0,"energy":-0.4,"rms_radius":1.705},
                {"index":2,"size":6,"r_min":0.5,"r_max":5.0,"energy":-0.5,"rms_radius":1.7},
                {"index":3,"size":8,"r_min":0.5,"r_max":5.0,"energy":-0.5,"rms_radius":1.7}
            ],
            "quantities": {
                "energy":{"value":-0.5,"error_estimate":0.002,"tolerance":0.01,"verdict":"converged",
                          "reason":{"code":"stable","message":"범위 안이다."},"evidence":{"calculation":2}},
                "rms_radius":{"value":1.7,"error_estimate":0.05,"tolerance":0.01,"verdict":"inconclusive",
                              "reason":{"code":"margin","message":"오차가 크다."},"evidence":{"calculation":2}}
            }
        });
        let mut rule = base.clone();
        rule["choices"] = json!({"keep":{"r_min":0.5,"r_max":5.0}});
        rule["decision"] = json!({"choice":"keep", "reason":"범위를 유지한다."});
        let mut codex = rule.clone();
        codex["decision"]["quantity"] = json!("energy");
        codex["decision"]["direction"] = json!("lower");
        codex["observed"] = json!({"direction":"within","delta":0.0});
        let timing = json!({"elapsed_ns":1000,"cpu_ns":500,"wait_ns":0});
        let report = json!({"format":"think-tank.basis-selection","schema_version":1,"bodies":2,
            "source_sha256":hex(&source.revision),
            "results":{"baseline":base, "rule":rule, "codex":codex},
            "timing":{"baseline":timing,"rule":timing,"codex":timing}});
        let load = |value: &serde_json::Value| {
            fs::write(
                folder.join(Model::TwoBody.selection_file()),
                value.to_string(),
            )?;
            Comparison::open(&folder, &source)
        };
        let found = load(&report)?.unwrap();
        assert_eq!(found.series().count(), 3);
        assert!(found.reference.is_none());
        for (pointer, value) in [
            ("/source_sha256", json!("different")),
            ("/results/rule/calculations/0/energy", json!(8)),
            ("/results/baseline/cost/solves", json!(0)),
            ("/results/rule/decision/choice", json!("unlisted")),
            ("/results/rule/choices/keep/r_max", json!(25.0)),
            (
                "/results/rule/quantities/rms_radius/reason/message",
                json!(""),
            ),
            ("/results/codex/observed/direction", json!("lower")),
            (
                "/results/rule/quantities/energy/evidence/calculation",
                json!(0),
            ),
            ("/timing/codex/wait_ns", json!(1001)),
        ] {
            let mut changed = report.clone();
            *changed.pointer_mut(pointer).unwrap() = value;
            assert!(load(&changed).is_err(), "{pointer}");
        }
        fs::remove_dir_all(folder)?;
        Ok(())
    }

    #[test]
    #[ignore = "requires BASIS_CASES with studies generated by the Think Tank selection benchmark"]
    fn local_selection_records() -> Result<()> {
        let root =
            std::path::PathBuf::from(std::env::var_os("BASIS_CASES").context("BASIS_CASES")?);
        let mut n = 0;
        for entry in fs::read_dir(root)? {
            let folder = entry?.path();
            if !folder.is_dir() {
                continue;
            }
            let study = Study::open(&folder)?;
            for model in Model::ALL {
                if let Some(source) = Convergence::open(model, &folder, &study.question)? {
                    let comparison =
                        Comparison::open(&folder, &source)?.context("missing comparison")?;
                    ensure!(comparison.series().count() >= 2);
                    n += 1;
                }
            }
        }
        println!("{n} saved comparisons opened");
        ensure!(n > 0);
        Ok(())
    }
}
