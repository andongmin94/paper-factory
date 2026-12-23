//! Read a bounded follow-up study. Think Tank owns the calculations and verdicts.
use anyhow::{Context as _, Result, ensure};
use serde::Deserialize;
use sha2::{Digest as _, Sha256};
use std::{collections::BTreeMap, fs, path::Path};

use super::{
    Convergence, Model, Verdict,
    selection::{Bounds, Cost, Decision, Direction, Timing, hex},
};
use crate::research::{Script, Study, Tool, checked_output};

impl Model {
    pub fn refinement_file(self) -> &'static str {
        match self {
            Self::TwoBody => "two-body-refinement.json",
            Self::ThreeBody => "three-body-refinement.json",
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Action {
    Once,
    Twice,
    Conditional,
    Verify,
}

#[derive(Deserialize)]
pub struct Evidence {
    pub roundoff: f64,
}

#[derive(Deserialize)]
pub struct Measurement {
    pub value: f64,
    pub tolerance: f64,
    pub error_estimate: f64,
    pub verdict: Verdict,
    pub evidence: Evidence,
}

#[derive(Deserialize)]
pub struct Trigger {
    pub quantity: String,
    pub check: String,
    pub ratio: f64,
}

#[derive(Deserialize)]
pub struct Proposal {
    pub choice: String,
    pub trigger: Trigger,
    pub reduced: bool,
    pub decision: Option<Decision>,
    pub observed: Option<Direction>,
}

#[derive(Deserialize)]
pub struct Attempt {
    pub bounds: Bounds,
    pub cost: Cost,
    pub timing: Timing,
    pub proposal: Option<Proposal>,
    pub quantities: BTreeMap<String, Measurement>,
}

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Stop {
    Resolved,
    Limit,
    Conflict,
    FreeParticle,
    Missing,
    Exhausted,
}

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Gate {
    Local,
    Unneeded,
    Fast,
    Single,
    Asked,
}

#[derive(Deserialize)]
pub struct Report {
    rounds: usize,
    allow_codex: bool,
    pub attempts: Vec<Attempt>,
    pub selected: usize,
    pub disputed: Vec<String>,
    pub stop: Stop,
    pub gate: Gate,
    pub wait_ns: u64,
}

#[derive(Deserialize)]
pub struct Refinement {
    format: String,
    schema_version: u32,
    bodies: u8,
    source_sha256: String,
    pub report: Report,
    #[serde(skip)]
    revision: [u8; 32],
}

impl Report {
    pub fn adopted(&self) -> &Attempt {
        &self.attempts[self.selected]
    }

    pub fn count(&self, index: usize) -> usize {
        self.attempts[index]
            .quantities
            .iter()
            .filter(|(name, q)| q.verdict == Verdict::Converged && !self.disputed.contains(name))
            .count()
    }

    fn validate(&self, source: &Convergence) -> Result<()> {
        ensure!(
            (1..=2).contains(&self.rounds)
                && (1..=self.rounds + 1).contains(&self.attempts.len())
                && self.selected < self.attempts.len(),
            "추가 계산 횟수나 채택한 단계가 올바르지 않습니다"
        );
        let model = source.input.model();
        ensure!(
            self.disputed
                .iter()
                .all(|k| source.quantities.iter().any(|q| &q.id == k))
                && (self.stop == Stop::Conflict) == !self.disputed.is_empty()
                && (self.stop != Stop::FreeParticle || model == Model::ThreeBody)
                && (self.stop != Stop::Limit || self.attempts.len() == self.rounds + 1),
            "추가 검산의 중단 사유를 확인하세요"
        );
        let asked = self.gate == Gate::Asked;
        ensure!(
            self.allow_codex == (self.gate != Gate::Local)
                && (!self.allow_codex || self.rounds == 2)
                && (asked || self.wait_ns == 0)
                && (!asked
                    || (self.attempts.len() == 3
                        && self.attempts[1].timing.elapsed_ns >= 8_000_000_000)),
            "Codex 사용 조건과 응답 시간이 맞지 않습니다"
        );
        for (i, attempt) in self.attempts.iter().enumerate() {
            let bounds = &attempt.bounds;
            ensure!(
                bounds.r_min > 0.
                    && bounds.r_max > bounds.r_min
                    && !self.attempts[..i]
                        .iter()
                        .any(|old| old.bounds.r_min == bounds.r_min
                            && old.bounds.r_max == bounds.r_max)
                    && attempt.cost.solves > 0
                    && attempt.cost.solves as u64 <= source.budget()
                    && attempt.cost.matrix_elements > 0
                    && attempt.timing.wait_ns == 0
                    && attempt.quantities.len() == source.quantities.len()
                    && (i > 0) == attempt.proposal.is_some(),
                "검산 단계의 시작 폭, 계산량 또는 물리량 수가 올바르지 않습니다"
            );
            for q in &source.quantities {
                let x = attempt
                    .quantities
                    .get(&q.id)
                    .context("검산할 물리량이 없습니다")?;
                ensure!(
                    x.tolerance == q.tolerance
                        && x.evidence.roundoff >= 0.
                        && x.error_estimate >= x.evidence.roundoff
                        && (x.verdict != Verdict::Converged || x.error_estimate <= x.tolerance)
                        && (i != 0
                            || (x.value == q.value
                                && x.verdict == q.verdict
                                && attempt.cost.solves as u64 == source.solves())),
                    "기존 결과와 기준값, 허용치 또는 수렴 판정이 맞지 않습니다"
                );
            }
            if let Some(p) = &attempt.proposal {
                let prev = &self.attempts[i - 1].quantities;
                let target = prev
                    .get(&p.trigger.quantity)
                    .context("추가 계산 대상이 잘못되었습니다")?;
                ensure!(
                    target.verdict != Verdict::Converged
                        && p.trigger.ratio >= 0.
                        && matches!(
                            p.trigger.check.as_str(),
                            "shorter" | "longer" | "density" | "seed"
                        )
                        && matches!(
                            p.choice.as_str(),
                            "shorter" | "longer" | "balanced" | "wide"
                        )
                        && p.reduced
                            == (attempt.quantities[&p.trigger.quantity].error_estimate
                                < target.error_estimate)
                        && (asked && i == 2) == p.decision.is_some()
                        && p.observed.is_some() == p.decision.is_some(),
                    "폭을 선택한 이유와 검산 결과가 맞지 않습니다"
                );
                if let Some(d) = &p.decision {
                    ensure!(
                        d.choice == p.choice
                            && !d.reason.trim().is_empty()
                            && d.direction.is_some()
                            && d.quantity
                                .as_ref()
                                .is_some_and(|key| prev.contains_key(key)),
                        "Codex가 고른 폭 또는 예측 항목이 올바르지 않습니다"
                    );
                }
            }
        }
        ensure!(
            self.stop != Stop::Resolved || self.count(self.selected) == source.quantities.len(),
            "미해결 항목이 남았는데 완료로 표시됐습니다"
        );
        Ok(())
    }
}

impl Refinement {
    pub fn open(folder: &Path, source: &Convergence) -> Result<Option<Self>> {
        let model = source.input.model();
        let path = folder.join(model.refinement_file());
        if !path.is_symlink() && !path.try_exists()? {
            return Ok(None);
        }
        ensure!(
            !path.is_symlink() && path.is_file(),
            "추가 검산 기록은 일반 파일이어야 합니다"
        );
        let bytes = fs::read(path)?;
        let mut saved: Self =
            serde_json::from_slice(&bytes).context("추가 검산 기록을 읽지 못했습니다")?;
        ensure!(
            saved.format == "think-tank.refinement"
                && saved.schema_version == 1
                && saved.bodies == model.bodies()
                && saved.source_sha256 == hex(&source.revision),
            "다른 수렴 결과의 추가 검산 기록입니다"
        );
        saved.report.validate(source)?;
        saved.revision = Sha256::digest(&bytes).into();
        Ok(Some(saved))
    }

    pub fn fingerprint(&self) -> String {
        hex(&self.revision)
    }

    pub fn matches_saved(&self, folder: &Path, source: &Convergence) -> Result<bool> {
        Ok(Self::open(folder, source)?.is_some_and(|v| v.revision == self.revision))
    }
}

impl Convergence {
    pub fn fingerprint(&self) -> String {
        hex(&self.revision)
    }

    pub fn check_snapshot(&self, folder: &Path) -> Result<()> {
        ensure!(
            Study::open(folder)?.question == self.question
                && Self::open(self.input.model(), folder, &self.question)?
                    .is_some_and(|now| now.revision == self.revision),
            "원래 연구가 변경되었습니다. 새로고침하세요"
        );
        Ok(())
    }
}

impl Action {
    pub fn execute(
        self,
        tool: &Tool,
        folder: &Path,
        source: &Convergence,
        previous: Option<&Refinement>,
    ) -> Result<Refinement> {
        source.check_snapshot(folder)?;
        let current = Refinement::open(folder, source)?;
        let verify = self == Self::Verify;
        ensure!(
            verify == previous.is_some()
                && current.as_ref().map(|f| f.revision) == previous.map(|f| f.revision),
            "추가 검산 기록이 변경되었습니다. 새로고침하세요"
        );
        let model = source.input.model();
        let mut command = tool.script(folder, Script::Refinement, !verify)?;
        command
            .arg(if verify { "verify" } else { "run" })
            .arg(folder)
            .arg("--bodies")
            .arg(model.bodies().to_string())
            .arg("--source-sha256")
            .arg(source.fingerprint());
        if self == Self::Once {
            command.args(["--rounds", "1"]);
        }
        if self == Self::Conditional {
            // Do not prepare a CLI when the local checks may already be sufficient.
            crate::toolchain::cli::account_only(&mut command);
            command
                .env("NoDefaultCurrentDirectoryInExePath", "1")
                .arg("--allow-codex");
        }
        let reply: serde_json::Value = serde_json::from_slice(&checked_output(&mut command)?)?;
        source.check_snapshot(folder)?;
        let saved = Refinement::open(folder, source)?.context("추가 검산 기록이 없습니다")?;
        let r = &saved.report;
        ensure!(
            reply["verified"] == verify
                && reply["selected"] == r.selected
                && reply["additional"] == r.attempts.len() - 1
                && reply["requests"] == u8::from(!verify && r.gate == Gate::Asked)
                && previous.map_or_else(
                    || r.allow_codex == (self == Self::Conditional)
                        && r.rounds == if self == Self::Once { 1 } else { 2 },
                    |f| f.revision == saved.revision
                ),
            "추가 검산 응답과 저장된 기록이 다릅니다"
        );
        Ok(saved)
    }
}
