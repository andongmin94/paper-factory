//! Show a saved convergence judgment. Nothing here calculates or changes a verdict.

use std::path::Path;

use super::*;
use crate::convergence::{Convergence, Limit, LimitKind, Quantity, Verdict};

#[derive(Default)]
pub(super) struct ConvergenceStudy {
    result: Option<Convergence>,
    read_error: Option<String>,
    expanded: Option<usize>,
}

impl ConvergenceStudy {
    pub(super) fn open(folder: &Path, question: &str) -> Self {
        match Convergence::open(folder, question) {
            Ok(result) => Self {
                result,
                ..Self::default()
            },
            Err(error) => Self {
                read_error: Some(format!("{error:#}")),
                ..Self::default()
            },
        }
    }

    pub(super) fn has_record(&self) -> bool {
        self.result.is_some() || self.read_error.is_some()
    }
}

fn verdict_label(verdict: Verdict) -> &'static str {
    match verdict {
        Verdict::Inconclusive => "?  유보",
        Verdict::NotConverged => "×  미수렴",
        Verdict::Converged => "✓  수렴",
    }
}

/// Round for reading. The exact value stays in convergence.json.
fn rounded(value: f64, digits: usize) -> String {
    let text = format!("{value:.*e}", digits - 1);
    if value == 0. || (1e-4..1e10).contains(&value.abs()) {
        text.parse::<f64>().unwrap_or(value).to_string()
    } else {
        text
    }
}

fn with_unit(value: String, unit: &str) -> String {
    format!("{value} {unit}").trim_end().to_owned()
}

fn limit(limit: Option<&Limit>) -> String {
    match limit {
        None => "미정".into(),
        Some(l) => format!(
            "{} ({})",
            rounded(l.value, 3),
            match l.kind {
                LimitKind::Bound => "변분 상한, 반올림은 추정",
                LimitKind::Estimate => "추정",
            }
        ),
    }
}

fn error_text(quantity: &Quantity) -> String {
    match &quantity.error {
        None => "오차 범위 미정".into(),
        Some(error) => format!(
            "오차  아래쪽 {}  ·  위쪽 {}",
            limit(error.lower.as_ref()),
            limit(error.upper.as_ref())
        ),
    }
}

/// A plateau in the first width range that a wider check moved.
fn start_text(quantity: &Quantity) -> Option<String> {
    let start = quantity.misleading_start()?;
    Some(format!(
        "처음 폭 범위의 값과 다름  ·  처음 {} → 보고한 값 {}  ·  차이 {}, 허용치 {}",
        with_unit(rounded(start, 7), &quantity.unit),
        with_unit(rounded(quantity.value, 7), &quantity.unit),
        rounded((start - quantity.value).abs(), 3),
        rounded(quantity.tolerance, 3),
    ))
}

impl ResearchWindow {
    pub(super) fn convergence_results(
        &self,
        view: &ConvergenceStudy,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let t = self.tokens;
        let panel = || t.panel().p_4().flex_none().flex().flex_col().gap_2();
        let title = || {
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child("2체 수렴 검증")
        };
        if let Some(error) = &view.read_error {
            return Some(
                panel()
                    .child(title())
                    .child(div().text_color(self.palette().error).child(error.clone())),
            );
        }
        let result = view.result.as_ref()?;
        let counts = [
            ("유보", Verdict::Inconclusive),
            ("미수렴", Verdict::NotConverged),
            ("수렴", Verdict::Converged),
        ]
        .map(|(label, verdict)| format!("{label} {}", result.count(verdict)))
        .join("  ·  ");
        let sources: Vec<_> = result
            .code_sha256
            .iter()
            .map(|(name, hash)| format!("{name} {}", short(hash)))
            .collect();
        let summary = panel()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_3()
                    .child(title())
                    .child(div().font_weight(FontWeight::MEDIUM).child(counts))
                    .child(hint(
                        t,
                        format!("전체 계산 {} / {}회", result.solves(), result.budget()),
                    )),
            )
            .child(hint(
                t,
                "저장된 결과입니다. 앱은 다시 계산하지 않습니다. 추정 오차는 참값이 그 안에 있음을 보장하지 않습니다.",
            ));
        Some(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap_3()
                .child(summary)
                .children(
                    result
                        .quantities
                        .iter()
                        .enumerate()
                        .map(|(i, q)| self.quantity_card(result, i, q, view.expanded, cx)),
                )
                .child(
                    panel()
                        .child(hint(t, format!("해석의 한계  ·  {}", result.limitations)))
                        .child(hint(
                            t,
                            format!("Python {}  ·  {}", result.python, sources.join("  ·  ")),
                        )),
                ),
        )
    }

    fn quantity_card(
        &self,
        result: &Convergence,
        index: usize,
        q: &Quantity,
        expanded: Option<usize>,
        cx: &Context<Self>,
    ) -> Div {
        let t = self.tokens;
        let color = match q.verdict {
            Verdict::Inconclusive => t.ink,
            Verdict::NotConverged => self.palette().error,
            Verdict::Converged => t.accent,
        };
        let open = expanded == Some(index);
        let action = if open {
            "근거 닫기"
        } else {
            "근거 보기"
        };
        let value = with_unit(rounded(q.value, 10), &q.unit);
        t.panel()
            .p_4()
            .flex_none()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .flex_none()
                            .px_2()
                            .py_1()
                            .rounded(t.radius)
                            .bg(color.opacity(0.1))
                            .text_color(color)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(verdict_label(q.verdict)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(q.label.clone()),
                    )
                    .child(
                        ButtonVariant::Outline
                            .apply(Button::new(("convergence-evidence", index)), self.palette())
                            .accessibility_label(format!("{} {action}", q.label))
                            .flex_none()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(active) = &mut this.active {
                                    let expanded = &mut active.convergence.expanded;
                                    *expanded = (*expanded != Some(index)).then_some(index);
                                    cx.notify();
                                }
                            }))
                            .child(action),
                    ),
            )
            .child(div().text_lg().font_weight(FontWeight::MEDIUM).child(
                if q.verdict == Verdict::Converged {
                    value
                } else {
                    format!("참고값 {value}")
                },
            ))
            .child(hint(t, error_text(q)))
            .children(start_text(q).map(|text| {
                div()
                    .p_2()
                    .rounded(t.radius)
                    .border_1()
                    .border_color(self.palette().error)
                    .font_weight(FontWeight::MEDIUM)
                    .child(text)
            }))
            .child(format!("이유  ·  {}", q.reason.message))
            .when(!q.next_step.is_empty(), |card| {
                card.child(format!("다음  ·  {}", q.next_step))
            })
            .child(hint(
                t,
                format!(
                    "허용치 {}  ·  근거 계산 {}회",
                    with_unit(rounded(q.tolerance, 3), &q.unit),
                    result.solves_for(q)
                ),
            ))
            .when(open, |card| {
                card.children(q.evidence.iter().map(|e| {
                    let condition = result
                        .calculation(&e.calculation)
                        .map_or("", |c| c.label.as_str());
                    div()
                        .pt_2()
                        .border_t_1()
                        .border_color(t.border)
                        .flex()
                        .gap_3()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(e.note.clone())
                                .child(hint(t, format!("{}  ·  {condition}", e.calculation))),
                        )
                        .child(
                            div()
                                .flex_none()
                                .child(with_unit(rounded(e.value, 10), &q.unit)),
                        )
                }))
                .children(
                    q.error
                        .as_ref()
                        .map(|e| hint(t, format!("오차를 구한 방법  ·  {}", e.method))),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{convergence::tests::sample, research::tests::test_folder};
    use std::fs;

    #[test]
    fn separates_estimates_from_the_variational_bound() {
        let dir = test_folder("convergence-text");
        fs::write(dir.join("convergence.json"), sample().to_string()).unwrap();
        let result = Convergence::open(&dir, "질문").unwrap().unwrap();
        let [open, _, energy] = &result.quantities[..] else {
            panic!("three quantities");
        };
        assert_eq!(error_text(open), "오차 범위 미정");
        assert_eq!(start_text(open), None);
        assert_eq!(
            error_text(energy),
            "오차  아래쪽 0.002 (추정)  ·  위쪽 1.00e-12 (변분 상한, 반올림은 추정)"
        );
        assert_eq!(
            start_text(energy).unwrap(),
            "처음 폭 범위의 값과 다름  ·  처음 -0.4 Eh → 보고한 값 -0.5 Eh  ·  차이 0.1, 허용치 0.01"
        );
        assert_eq!(limit(None), "미정");
        assert_eq!(rounded(-0.49998031036811114, 10), "-0.4999803104");
        assert_eq!(rounded(4.0271921327645545e-05, 3), "4.03e-5");
        assert_eq!(rounded(0., 3), "0");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_damaged_result_leaves_the_numerical_study_readable() {
        let dir = test_folder("convergence-damaged");
        fs::write(
            dir.join("research.json"),
            r#"{"schema_version":1,"question":"질문","hypothesis":"","status":"ready","runs":[]}"#,
        )
        .unwrap();
        fs::write(
            dir.join("autonomy.json"),
            r#"{"schema_version":1,"mode":"integral","status":"running","question":"질문",
                "hypothesis":"","alternative":"","plan":"","stop_when":"","max_steps":4,
                "atol":1e-5,"steps":[],"conclusion":"","limitations":""}"#,
        )
        .unwrap();
        let open = || OpenStudy::new(dir.clone(), Study::open(&dir).unwrap(), None, None);
        assert!(!open().convergence.has_record());
        fs::write(dir.join("convergence.json"), "{").unwrap();
        let study = open();
        assert!(study.convergence.read_error.is_some());
        assert!(study.auto.state().is_some());
        fs::remove_dir_all(dir).unwrap();
    }
}
