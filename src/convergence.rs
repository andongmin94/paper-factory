//! Read a saved two-body convergence judgment. Think Tank decides every verdict.
//! This module only refuses records that would display a misleading one.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    path::Path,
};

use anyhow::{Context as _, Result, ensure};
use serde::Deserialize;

const FILE: &str = "convergence.json";
/// The note Think Tank gives the last value found before widening the basis range.
const FIRST_RANGE: &str = "처음 폭 범위에서 얻은 값";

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
    id: String,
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
    /// The value from the first width range when it misses the reported one by
    /// more than the tolerance. More functions alone would have hidden this.
    pub fn misleading_start(&self) -> Option<f64> {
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

#[derive(Deserialize)]
pub struct Convergence {
    schema_version: u32,
    question: String,
    status: Status,
    pub limitations: String,
    pub quantities: Vec<Quantity>,
    calculations: Vec<Calculation>,
    budget: Budget,
    pub code_sha256: BTreeMap<String, String>,
    pub python: String,
}

impl Convergence {
    pub fn open(folder: &Path, question: &str) -> Result<Option<Self>> {
        let path = folder.join(FILE);
        if !path.is_symlink() && !path.try_exists()? {
            return Ok(None);
        }
        ensure!(
            path.is_file() && !path.is_symlink(),
            "convergence.json은 일반 파일이어야 합니다"
        );
        Self::parse(&fs::read(path)?, question)
            .context("convergence.json을 확인하세요")
            .map(Some)
    }

    fn parse(data: &[u8], question: &str) -> Result<Self> {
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
        Ok(result)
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
    use crate::research::{Action, Tool, tests::test_folder};
    use serde_json::{Value, json};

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
            "budget": {"solves": 60, "max_basis": 24}, "input": {},
            "code_sha256": {"convergence.py": "0123456789abcdef"}, "python": "3.15.3"
        })
    }

    fn parse(value: &Value) -> Result<Convergence> {
        Convergence::parse(value.to_string().as_bytes(), "질문")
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
        // Only a difference above the tolerance is a misleading start.
        assert_eq!(result.quantities[0].misleading_start(), None);
        assert_eq!(result.quantities[2].misleading_start(), Some(-0.4));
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
        assert!(Convergence::parse(nan.as_bytes(), "질문").is_err());
    }

    #[test]
    fn an_absent_file_is_not_an_error() {
        let dir = test_folder("convergence");
        assert!(Convergence::open(&dir, "질문").unwrap().is_none());
        fs::write(dir.join(FILE), sample().to_string()).unwrap();
        assert!(Convergence::open(&dir, "질문").unwrap().is_some());
        fs::write(dir.join(FILE), "{").unwrap();
        assert!(Convergence::open(&dir, "질문").is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    /// Calculate real files with the selected checkout, then read them.
    /// CONVERGENCE_OUTPUT keeps the studies for a look at the window.
    #[test]
    #[ignore = "requires THINK_TANK_ROOT with scripts/convergence.py"]
    fn local_convergence() -> Result<()> {
        let root = std::path::PathBuf::from(std::env::var_os("THINK_TANK_ROOT").unwrap());
        let tool = Tool::select(root.clone())?;
        let keep = std::env::var_os("CONVERGENCE_OUTPUT").map(std::path::PathBuf::from);
        let dir = keep.clone().unwrap_or_else(|| test_folder("two-body"));
        let question = "쿨롱 바닥상태의 에너지와 반지름은 수렴했나?";
        for (name, max, basis, radius_tol, verdicts) in [
            ("수렴", "5", "24", "1e-3", [Verdict::Converged; 2]),
            ("미수렴", "2", "8", "1e-3", [Verdict::NotConverged; 2]),
            (
                "유보",
                "2",
                "10",
                "1e-3",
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
            let python = crate::toolchain::research_python(&root, &folder, false)?;
            let mut command = std::process::Command::new(python);
            command
                .args(["-E", "-s", "-S", "-B", "-X", "utf8"])
                .arg(root.join("scripts/convergence.py"))
                .arg("run")
                .arg(&folder)
                .args(["--mu", "1", "--inverse", "-1", "--r-min", "0.5"])
                .args(["--r-max", max, "--max-basis", basis])
                .args(["--energy-tol", "1e-4", "--radius-tol", radius_tol])
                .args(["--energy-unit", "Eh", "--length-unit", "a0"]);
            crate::research::checked_output(&mut command)?;
            let result = Convergence::open(&folder, question)?.context("missing result")?;
            let found: Vec<_> = result.quantities.iter().map(|q| q.verdict).collect();
            println!(
                "{name} · {found:?} · {} / {}회",
                result.solves(),
                result.budget()
            );
            assert_eq!(found, verdicts);
            if name == "수렴" {
                assert!(
                    result
                        .quantities
                        .iter()
                        .all(|q| q.misleading_start().is_some())
                );
            }
        }
        if keep.is_none() {
            fs::remove_dir_all(dir)?;
        }
        Ok(())
    }
}
