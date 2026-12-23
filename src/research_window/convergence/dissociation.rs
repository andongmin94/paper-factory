//! A diagnostic on already verified numbers. No rerun of the solver or model.
use super::*;
use crate::research::{Script, checked_output};
use anyhow::ensure;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Closed,
    Free,
    Coulomb,
    Harmonic,
    Unsolved,
}

#[derive(Deserialize)]
struct Channel {
    pair: String,
    kind: Kind,
    energy: Option<f64>,
}

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Status {
    Below,
    UpperOnly,
    Inconclusive,
    Confined,
    Unsolved,
    Unresolved,
}

#[derive(Deserialize)]
struct Calculation {
    status: Status,
    channels: [Channel; 3],
    energy: f64,
    threshold: Option<f64>,
    upper: Option<f64>,
    gap: Option<f64>,
    literature: Option<Literature>,
}

#[derive(Deserialize)]
pub(super) struct Literature {
    pub(super) ion: String,
    checks: std::collections::BTreeMap<String, PublishedValue>,
}

#[derive(Deserialize)]
struct PublishedValue {
    reference: f64,
    absolute_difference: f64,
    within: Option<bool>,
}

impl Literature {
    pub(super) fn rows(
        &self,
    ) -> impl Iterator<Item = (&'static str, String, String, &'static str)> {
        [
            ("energy", "에너지"),
            ("rms_r12", "거리 1–2"),
            ("rms_r13", "거리 1–3"),
            ("rms_r23", "거리 2–3"),
        ]
        .into_iter()
        .map(|(key, name)| {
            let x = &self.checks[key];
            let result = match x.within {
                Some(true) => "이내",
                Some(false) => "초과",
                None => "정밀도 한계",
            };
            (
                name,
                rounded(x.reference, 10),
                rounded(x.absolute_difference, 5),
                result,
            )
        })
    }
}

pub(super) struct Summary {
    pub(super) head: &'static str,
    pub(super) numbers: String,
    pub(super) channels: String,
    pub(super) literature: Option<Literature>,
}

impl Calculation {
    fn summary(
        self,
        energy: f64,
        roundoff: Option<f64>,
        converged: bool,
        unit: &str,
    ) -> Result<Summary> {
        let amount = |v| with_unit(rounded(v, 10), unit);
        if let Some(paper) = &self.literature {
            ensure!(
                matches!(paper.ion.as_str(), "H⁻" | "He" | "Li⁺" | "Be²⁺")
                    && paper.checks.len() == 4
                    && ["energy", "rms_r12", "rms_r13", "rms_r23"]
                        .iter()
                        .all(|key| paper
                            .checks
                            .get(*key)
                            .is_some_and(|c| c.absolute_difference >= 0.)),
                "문헌 대조의 이온 또는 물리량이 맞지 않습니다."
            );
        }
        ensure!(
            self.energy == energy
                && self.upper == roundoff.map(|x| energy + x)
                && self
                    .channels
                    .iter()
                    .map(|c| c.pair.as_str())
                    .eq(["12", "13", "23"]),
            "문턱 계산에 사용한 에너지 또는 입자 쌍이 다릅니다."
        );
        let lowest = self
            .channels
            .iter()
            .filter_map(|c| c.energy)
            .reduce(f64::min);
        let unknown = self
            .channels
            .iter()
            .any(|c| matches!(c.kind, Kind::Unsolved));
        ensure!(
            self.threshold == lowest
                && self.gap == lowest.zip(self.upper).map(|(limit, upper)| limit - upper)
                && match self.status {
                    Status::Confined => lowest.is_none() && !unknown,
                    Status::Unsolved => lowest.is_none() && unknown,
                    Status::Unresolved => lowest.is_some() && !unknown && self.upper.is_none(),
                    _ => lowest.is_some() && !unknown && self.upper.is_some(),
                },
            "가장 낮은 해리 문턱과 대조 결과가 일치하지 않습니다."
        );
        let mut channels = Vec::new();
        for c in self.channels {
            let pair = match c.pair.as_str() {
                "12" => "1–2",
                "13" => "1–3",
                _ => "2–3",
            };
            channels.push(match (c.kind, c.energy) {
                (Kind::Closed, None) => format!("쌍 {pair} 유지 시 분리 불가"),
                (Kind::Unsolved, None) => format!("쌍 {pair} 별도 계산 필요"),
                (Kind::Free, Some(0.)) => format!("쌍 {pair} 단독 결합 없음"),
                (Kind::Coulomb, Some(v)) if v < 0. => format!("쌍 {pair} 쿨롱 {}", amount(v)),
                (Kind::Harmonic, Some(v)) if v > 0. => format!("쌍 {pair} 조화계 {}", amount(v)),
                _ => anyhow::bail!("분리 경로와 에너지가 맞지 않습니다."),
            });
        }
        let mut numbers = String::new();
        if let Some(limit) = self.threshold {
            numbers = format!("최저 문턱 {}", amount(limit));
            if let Some(upper) = self.upper {
                numbers.push_str(&format!(
                    " · 반올림 추정을 더한 3체 에너지 {}",
                    amount(upper)
                ));
            }
        }
        let head = match self.status {
            Status::Below | Status::UpperOnly => {
                let gap = self.gap.context("문턱과의 차이가 없습니다.")?;
                ensure!(
                    converged == (self.status == Status::Below)
                        && gap > 0.
                        && self.upper.is_some_and(|v| v >= energy),
                    "검산한 에너지로 문턱 아래임을 확인할 수 없습니다."
                );
                numbers.push_str(&format!(" · 문턱보다 {} 낮음", amount(gap)));
                if converged {
                    "세 입자가 묶인 상태를 지지하는 수치 결과다. 반올림 오차는 추정값이다."
                } else {
                    "변분 상한은 결합을 지지한다. 에너지의 수렴 기준은 통과하지 못했다. 반올림 오차는 추정값이다."
                }
            }
            Status::Inconclusive => "최저 문턱 아래라는 근거가 부족하다. 결합 여부는 미정이다.",
            Status::Unresolved => {
                "계산 결과가 충돌하거나 반올림 추정을 신뢰하기 어려워 결합 판단을 보류한다."
            }
            Status::Confined => {
                "입자 하나를 멀리 떼어 놓을수록 선형 또는 제곱 항이 커지므로 유한한 해리 문턱이 없다."
            }
            Status::Unsolved => {
                "남은 쌍에 선형 항 또는 혼합 항이 있어 2체 바닥 에너지를 따로 계산해야 한다."
            }
        };
        Ok(Summary {
            head,
            numbers,
            channels: channels.join(" · "),
            literature: self.literature,
        })
    }
}

pub(super) fn after_check(
    tool: &Tool,
    folder: &Path,
    source: &Convergence,
    saved: Option<&Refinement>,
) -> Option<Result<Summary, String>> {
    let Settings::ThreeBody(settings) = &source.input else {
        return None;
    };
    let run = || -> Result<Summary> {
        ensure!(
            tool.dissociation_sha256.is_some(),
            "dissociation.py가 있는 로컬 Think Tank를 다시 선택하세요."
        );
        let q = source
            .quantities
            .iter()
            .find(|q| q.id == "energy")
            .context("에너지 결과 없음")?;
        let (value, roundoff, converged) = if let Some(f) = saved {
            let report = &f.report;
            let e = &report.adopted().quantities["energy"];
            (
                e.value,
                (e.evidence.roundoff <= e.tolerance
                    && !report.disputed.iter().any(|k| k == "energy"))
                .then_some(e.evidence.roundoff),
                e.verdict == Verdict::Converged,
            )
        } else {
            let noise = q
                .error
                .as_ref()
                .and_then(|e| e.upper.as_ref())
                .filter(|v| v.kind == LimitKind::Bound)
                .map(|v| v.value);
            (q.value, noise, q.verdict == Verdict::Converged)
        };
        let samples = source
            .quantities
            .iter()
            .map(|item| {
                let measured = saved.map_or(item.value, |f| {
                    f.report.adopted().quantities[&item.id].value
                });
                (
                    item.id.clone(),
                    serde_json::json!([measured, item.tolerance]),
                )
            })
            .collect::<serde_json::Map<_, _>>();
        let distance = source
            .quantities
            .iter()
            .find(|x| x.id == "rms_r12")
            .context("입자 사이 거리 없음")?;
        let input = serde_json::json!({"problem":settings.problem, "energy":value, "roundoff":roundoff,
            "converged":converged,"units":{"energy":q.unit,"distance":distance.unit},"samples":samples});
        let mut command = tool.script(folder, Script::Dissociation, false)?;
        let reply = checked_output(command.arg("--values").arg(input.to_string()))?;
        let result: Calculation =
            serde_json::from_slice(&reply).context("해리 문턱 결과를 읽지 못했습니다.")?;
        result.summary(value, roundoff, converged, &q.unit)
    };
    Some(run().map_err(|err| format!("{err:#}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn ion() -> Value {
        json!({
            "energy": -0.52, "upper": -0.52, "threshold": -0.5, "gap": -0.5_f64 - (-0.52_f64),
            "status": "upper_only",
            "channels": [
                {"pair": "12", "kind": "free", "energy": 0.0},
                {"pair": "13", "kind": "coulomb", "energy": -0.5},
                {"pair": "23", "kind": "coulomb", "energy": -0.5}
            ]
        })
    }

    fn read(value: Value) -> Result<Summary> {
        serde_json::from_value::<Calculation>(value)?.summary(-0.52, Some(0.), false, "Eh")
    }

    #[test]
    fn upper_bound_is_distinct_from_precision_and_uses_the_lowest_channel() {
        let summary = read(ion()).unwrap();
        assert!(summary.head.contains("수렴 기준은 통과하지 못했다"));
        assert!(summary.numbers.contains("문턱보다 0.02 Eh 낮음"));
        let mut higher = ion();
        higher["threshold"] = json!(0.0);
        higher["gap"] = json!(0.52);
        assert!(read(higher).is_err());
        for (key, value) in [
            ("status", json!("below")),
            ("energy", json!(-0.525)),
            ("gap", json!(0.04)),
            ("literature", json!({"ion":"H⁻", "checks":{}})),
        ] {
            let mut changed = ion();
            changed[key] = value;
            assert!(read(changed).is_err(), "{key}");
        }
        let mut duplicate = ion();
        duplicate["channels"][1]["pair"] = json!("12");
        assert!(read(duplicate).is_err());
    }
}
