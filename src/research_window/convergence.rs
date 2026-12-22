//! Collect the conditions of a two-body convergence study, run it and show the
//! saved judgment. Nothing here changes a verdict.

use std::{path::Path, sync::Arc};

use super::*;
use crate::convergence::{
    Convergence, FIELDS, Job, Limit, LimitKind, Outcome, Quantity, Settings, Verdict, tool_problem,
};

pub(super) type Conditions = [String; FIELDS.len()];

#[derive(Clone, Copy, PartialEq)]
enum Check {
    Matched,
    OtherCode,
}

#[derive(Default)]
pub(super) struct ConvergenceStudy {
    result: Option<Arc<Convergence>>,
    read_error: Option<String>,
    expanded: Option<usize>,
    check: Option<Check>,
}

impl ConvergenceStudy {
    pub(super) fn open(folder: &Path, question: &str) -> Self {
        match Convergence::open(folder, question) {
            Ok(result) => Self {
                result: result.map(Arc::new),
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

    /// A check made with one tool says nothing about another.
    pub(super) fn forget_check(&mut self) {
        self.check = None;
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

/// State the difference only. The file does not say whether the first value had
/// stopped changing.
fn start_text(quantity: &Quantity) -> Option<String> {
    let start = quantity.distant_first_value()?;
    Some(format!(
        "처음 폭 범위의 값과 다름  ·  처음 {} → 보고한 값 {}  ·  차이 {}, 허용치 {}",
        with_unit(rounded(start, 7), &quantity.unit),
        with_unit(rounded(quantity.value, 7), &quantity.unit),
        rounded((start - quantity.value).abs(), 3),
        rounded(quantity.tolerance, 3),
    ))
}

impl ResearchWindow {
    fn start_convergence(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let values: Conditions =
            std::array::from_fn(|i| self.two_body_inputs[i].read(cx).value().to_string());
        match Settings::parse(&values) {
            Ok(settings) => self.convergence_job(Job::Run(settings), window, cx),
            Err(error) => {
                self.error = Some(format!("{error:#}"));
                cx.notify();
            }
        }
    }

    fn convergence_job(&mut self, job: Job, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        let Some(active) = &mut self.active else {
            return;
        };
        let Some(tool) = active.tool.clone() else {
            return;
        };
        let folder = active.folder.clone();
        let question = active.study.question.clone();
        let previous = active.convergence.result.clone();
        active.convergence.forget_check();
        let label = match job {
            Job::Run(_) => "2체 수렴 검증 중…",
            Job::Verify => "2체 수렴 결과 재검산 중…",
        };
        // One calculation with a fixed limit and no next step, so there is
        // nothing to pause. Closing still waits for the file.
        self.run_stage(
            label,
            true,
            window,
            cx,
            move || {
                let result = job.execute(&tool, &folder, &question, previous.as_deref());
                // Show a file that was saved even if the response was not usable.
                let saved = result
                    .is_err()
                    .then(|| ConvergenceStudy::open(&folder, &question));
                (result, saved)
            },
            |this, (result, saved), _, _, _| {
                let Some(active) = &mut this.active else {
                    return;
                };
                match result {
                    Ok(Outcome::Saved(result)) => {
                        active.convergence = ConvergenceStudy {
                            result: Some(Arc::from(result)),
                            ..Default::default()
                        }
                    }
                    Ok(Outcome::Verified) => active.convergence.check = Some(Check::Matched),
                    Ok(Outcome::OtherCode) => active.convergence.check = Some(Check::OtherCode),
                    Err(error) => {
                        if let Some(saved) = saved {
                            active.convergence = saved;
                        }
                        this.error = Some(format!("{error:#}"));
                    }
                }
            },
        );
    }

    /// Start another study from these conditions. The saved one stays as it is.
    fn revise_convergence(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(active) = &self.active else { return };
        let Some(result) = &active.convergence.result else {
            return;
        };
        self.carried = Some(result.input.values());
        self.new_tool = active.tool.clone();
        let (question, hypothesis) = (
            active.study.question.clone(),
            active.study.hypothesis.clone(),
        );
        for (input, value) in [
            (&self.question, question),
            (&self.hypothesis, hypothesis),
            (&self.destination, String::new()),
        ] {
            input.update(cx, |input, cx| input.set_value(value, window, cx));
        }
        self.creating = true;
        self.error = None;
        self.destination.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    /// Leaving the new study form also drops what it copied.
    pub(super) fn drop_carried(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.carried.take().is_some() {
            for input in [&self.question, &self.hypothesis, &self.destination] {
                input.update(cx, |input, cx| input.set_value("", window, cx));
            }
        }
    }

    pub(super) fn convergence_form(&self, window: &Window, cx: &Context<Self>) -> Div {
        let t = self.tokens;
        let problem = tool_problem(self.tool());
        // The tool comes first here. Without it none of the inputs can be used.
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(self.tool_choice(cx))
            .children(problem.map(|text| {
                hint(t, text).text_color(if self.tool().is_some() {
                    self.palette().error
                } else {
                    t.accent
                })
            }))
            .child(hint(
                t,
                "ħ = 1인 단위계의 값을 직접 입력하세요. 단위 이름은 표시만 하며 변환하지 않습니다.",
            ))
            .children((0..FIELDS.len()).step_by(2).map(|row| {
                div().flex().gap_2().children((row..row + 2).map(|i| {
                    let (id, label, _) = FIELDS[i];
                    div().flex_1().min_w_0().child(t.field(
                        id,
                        label,
                        &self.two_body_inputs[i],
                        window,
                        cx,
                    ))
                }))
            }))
            .child(
                self.button(
                    "begin-two-body",
                    "2체 수렴 검증 시작",
                    ButtonVariant::Primary,
                )
                .disabled(self.busy.is_some() || problem.is_some())
                .on_click(cx.listener(|this, _, window, cx| this.start_convergence(window, cx))),
            )
    }

    pub(super) fn convergence_controls(&self, active: &OpenStudy, cx: &Context<Self>) -> Div {
        let t = self.tokens;
        let view = &active.convergence;
        let mut panel = t.panel().flex_none().p_4().flex().flex_col().gap_3().child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child("2체 수렴 검증"),
        );
        if view.result.is_some() {
            let problem = tool_problem(active.tool.as_ref());
            panel = panel
                .child(
                    self.button("verify-two-body", "같은 조건으로 재검산", ButtonVariant::Outline)
                        .disabled(self.busy.is_some() || problem.is_some())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.convergence_job(Job::Verify, window, cx)
                        })),
                )
                .children(view.check.map(|check| match check {
                    Check::Matched => hint(t, "재검산 일치. 같은 코드와 조건으로 같은 결과가 나왔다는 뜻이며, 물리적으로 옳다는 증명은 아닙니다.").text_color(t.accent),
                    Check::OtherCode => hint(t, "재검산하지 않았습니다. 저장할 때와 다른 버전의 계산 코드가 선택되어 있습니다. 저장된 값이 틀렸다는 뜻은 아닙니다. 확인하려면 저장할 때 쓴 Think Tank를 다시 선택하세요."),
                }))
                .children(problem.map(|text| hint(t, text)))
                .child(
                    self.button("revise-two-body", "조건을 바꿔 새 연구", ButtonVariant::Outline)
                        .on_click(
                            cx.listener(|this, _, window, cx| this.revise_convergence(window, cx)),
                        ),
                )
                .child(hint(
                    t,
                    "저장된 결과는 덮어쓰지 않습니다. 새 연구에 현재 조건을 옮겨 고칠 수 있습니다.",
                ));
        } else {
            panel = panel.child("수렴 결과 확인 필요").child(hint(
                t,
                "convergence.json을 확인한 뒤 새로고침하세요. 이 파일은 덮어쓰지 않습니다. 다시 계산하려면 새 연구를 만드세요.",
            ));
        }
        // The numerical panel below shows the tool when it is present.
        panel.when(!active.auto.has_record(), |panel| {
            panel.child(
                div()
                    .pt_3()
                    .border_t_1()
                    .border_color(t.border)
                    .child(self.tool_choice(cx)),
            )
        })
    }

    pub(super) fn convergence_guide(&self) -> Div {
        let t = self.tokens;
        t.panel()
            .p_4()
            .flex_none()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("2체 양자계의 에너지와 반지름 수렴 검증"),
            )
            .child("V(r) = a/r + b·r + c·r² 퍼텐셜의 S파 상태를 가우스 기저로 계산합니다. 기저 수와 폭 범위를 바꿔 에너지와 제곱평균제곱근 반지름을 따로 판정합니다. 외부 AI나 네트워크로 보내는 내용은 없습니다.")
            .child(div().mt_2().font_weight(FontWeight::SEMIBOLD).child("단위"))
            .child("ħ = 1을 씁니다. 질량, 계수, 폭, 허용치를 같은 단위계로 맞추세요. 예를 들어 질량과 에너지가 GeV이면 길이는 GeV⁻¹, 1/r 계수는 단위 없음, r 계수는 GeV², r² 계수는 GeV³입니다.")
            .child(div().mt_2().font_weight(FontWeight::SEMIBOLD).child("조건 정하기"))
            .child("최소 폭은 예상 크기보다 충분히 작게, 최대 폭은 크게 정하세요. 필요하면 계산 중 범위를 넓히거나 좁힙니다. 허용치는 결과를 보기 전에 정하세요. 준위 0은 바닥상태입니다.")
            .child(hint(t, "결과는 convergence.json에 한 번 저장하며 덮어쓰지 않습니다. 스핀, 높은 부분파, 상대론적 운동, 3체는 다루지 않습니다."))
    }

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
                "추정 오차는 참값이 그 안에 있음을 보장하지 않습니다.",
            ))
            .child(hint(t, format!("입력  ·  {}", result.input.summary())));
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
                    .child(hint(
                        t,
                        "처음 값은 기저를 끝까지 늘리기 전의 값일 수 있습니다.",
                    ))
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
