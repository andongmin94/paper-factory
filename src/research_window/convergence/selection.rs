//! Comparison starts only after a saved study. The regular verification and
//! the offline replay of a range decision are separate actions.
use super::*;
use crate::convergence::selection::{Action as Compare, Timing, Trial};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Metric {
    Elements,
    Elapsed,
    Error,
}

pub(super) fn duration(ns: u64) -> String {
    if ns < 1_000_000_000 {
        format!("{:.1} ms", ns as f64 / 1e6)
    } else {
        format!("{:.2}초", ns as f64 / 1e9)
    }
}

impl Metric {
    fn value(self, trial: &Trial, timing: &Timing, report: &Comparison) -> (f64, String) {
        match self {
            Self::Elements => (
                trial.cost.matrix_elements as f64,
                format!("{}개", trial.cost.matrix_elements),
            ),
            Self::Elapsed => (timing.elapsed_ns as f64, duration(timing.elapsed_ns)),
            Self::Error => {
                let max_error = report
                    .reference
                    .iter()
                    .flat_map(|values| values.iter())
                    .map(|(name, value)| {
                        let q = &trial.quantities[name];
                        (q.value - value).abs() / q.tolerance
                    })
                    .fold(0., f64::max);
                (max_error, format!("{}배", rounded(max_error, 3)))
            }
        }
    }
}

impl ResearchWindow {
    pub(in crate::research_window) fn compare_ranges(
        &mut self,
        model: Model,
        action: Compare,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy.is_some() {
            return;
        }
        let Some(active) = self.active.as_mut() else {
            return;
        };
        let Some(tool) = active.tool.clone() else {
            return;
        };
        let view = &mut active.convergence[model as usize];
        let Some(source) = view.result.clone() else {
            return;
        };
        let folder = active.folder.clone();
        let previous = view.comparison.clone();
        view.comparison_checked = false;
        let verifying = action == Compare::Verify;
        let label = match action {
            Compare::Local => "예비 계산과 고정 규칙 비교 중…",
            Compare::Policy(_) => "단일 전략과 학습 모형을 로컬에서 비교 중…",
            Compare::Codex => "예비 계산과 Codex 선택 비교 중…",
            Compare::Verify => "저장된 폭 선택으로 재검산 중…",
        };
        self.run_stage(
            label,
            true,
            window,
            cx,
            move || action.execute(&tool, &folder, &source, previous.as_deref()),
            move |this, result, _, _, _| {
                let Some(active) = &mut this.active else {
                    return;
                };
                let view = &mut active.convergence[model as usize];
                match result {
                    Ok(report) => {
                        view.comparison = Some(Arc::new(report));
                        view.comparison_checked = verifying;
                        view.trace = None;
                    }
                    Err(error) => this.error = Some(format!("{error:#}")),
                }
            },
        );
    }

    pub(super) fn selection_controls(
        &self,
        view: &ConvergenceStudy,
        tool: Option<&Tool>,
        cx: &Context<Self>,
    ) -> Div {
        let t = self.tokens;
        let model = view.model;
        let panel = div()
            .border_t_1()
            .border_color(t.border)
            .pt_3()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("다음 계산 비교"),
            );
        if let Some(error) = &view.comparison_error {
            return panel.child(hint(t, error.clone()).text_color(self.palette().error));
        }
        if tool.is_none_or(|tool| tool.selection_sha256.is_none()) {
            return panel.child(hint(
                t,
                if view.comparison.is_some() {
                    "비교 기록을 열었습니다. 재검산하려면 계산 당시 버전의 Think Tank 폴더를 선택하세요."
                } else {
                    "비교를 실행하려면 basis_selection.py가 있는 Think Tank 폴더를 선택하세요."
                },
            ));
        }
        let button = |id, text: &'static str, action: Compare| {
            self.button(id, text, ButtonVariant::Outline)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.compare_ranges(model, action.clone(), window, cx)
                }))
        };
        let ids = match model {
            Model::TwoBody => ["two-local", "two-codex", "two-replay"],
            Model::ThreeBody => ["three-local", "three-codex", "three-replay"],
        };
        if let Some(comparison) = &view.comparison {
            if comparison.uses_policy() && tool.is_none_or(|v| v.policy_sha256.is_none()) {
                return panel.child(hint(
                    t,
                    "모형 비교를 재현하려면 basis_policy.py가 포함된 도구를 다시 선택하세요.",
                ));
            }
            let tip = if comparison.uses_policy() {
                "저장한 모형과 수치로 검산한 뒤 원고에 단일 전략과 학습 선택을 함께 표시합니다. 외부 요청은 없습니다."
            } else if comparison.reference.is_none() {
                "저장된 선택으로 수치만 다시 계산합니다. 외부 요청이 없습니다."
            } else if view.comparison_checked {
                "원고를 열 때 해석값과 계산값의 차이도 표시합니다."
            } else {
                "재검산하면 해석값과 계산값의 차이를 원고에 넣을 수 있습니다. 외부 요청은 없습니다."
            };
            return panel
                .child(button(ids[2], "조건 비교 재검산", Compare::Verify))
                .child(hint(t, tip));
        }
        panel.child(hint(t, "예비 계산 두 번으로 다음 기저 폭을 정합니다. 한 연구에 한 번만 별도 저장합니다."))
            .child(button(ids[0], "고정 규칙으로 비교", Compare::Local))
            .when(tool.is_some_and(|v| v.policy_sha256.is_some()), |panel| {
                let id = if model == Model::TwoBody {"two-policy"} else {"three-policy"};
                panel.child(hint(t, "모형 JSON을 선택하면 기존 검산·규칙·단일 전략·학습 선택을 계산합니다. 모형은 기록에 함께 저장되며 외부 전송은 없습니다."))
                    .child(self.picker(id, "로컬 모형으로 비교", Pick::WidthPolicy(model), ButtonVariant::Outline, cx))
            })
            .child(hint(t, "Codex를 추가하면 로그인된 계정으로 입력 수치, 예비 계산값과 후보를 한 번 보냅니다. 질문과 원고는 보내지 않습니다."))
            .child(button(ids[1], "Codex 1회 전송 후 비교", Compare::Codex))
    }

    pub(super) fn selection_results(
        &self,
        view: &ConvergenceStudy,
        original: &Convergence,
        report: &Comparison,
        cx: &Context<Self>,
    ) -> Div {
        let t = self.tokens;
        let model = view.model;
        let metric = view.metric;
        let selectors = [
            (Metric::Elements, "selection-elements", "행렬 원소"),
            (Metric::Elapsed, "selection-time", "전체 시간"),
            (Metric::Error, "selection-error", "최대 오차"),
        ];
        let tabs = div().flex().flex_wrap().gap_1().children(
            selectors
                .into_iter()
                .filter(|(metric, _, _)| *metric != Metric::Error || report.reference.is_some())
                .map(|(item, id, name)| {
                    self.button(
                        id,
                        name,
                        if item == metric {
                            ButtonVariant::Secondary
                        } else {
                            ButtonVariant::Ghost
                        },
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(active) = &mut this.active {
                            active.convergence[model as usize].metric = item;
                            cx.notify();
                        }
                    }))
                }),
        );
        let max = report
            .series()
            .map(|(_, trial, time)| metric.value(trial, time, report).0)
            .fold(0., f64::max);
        let description = match metric {
            Metric::Elements => {
                "예비 계산을 포함한 행렬 원소 수입니다. 같은 물리 문제 안에서만 비교하세요."
            }
            Metric::Elapsed => {
                "계산과 모델 대기를 합친 경과 시간입니다. 방법별로 한 번 측정했습니다."
            }
            Metric::Error => {
                "물리량별 절대 오차를 각 허용치로 나눈 최댓값입니다. 1배 이하면 모두 허용치 이내입니다."
            }
        };
        let pilot = &report.results["rule"].calculations[..2];
        let chart = div()
            .id(("selection-chart", model as usize))
            .flex()
            .flex_col()
            .gap_2()
            .child(tabs)
            .child(hint(t, description))
            .children(report.series().enumerate().map(|(i, (name, trial, time))| {
                let (value, text) = metric.value(trial, time, report);
                let width = if max > 0. { (value / max) as f32 } else { 0. };
                let color = [t.muted, t.accent, t.chart[0], t.chart[1], t.ink][i];
                let count = trial
                    .quantities
                    .values()
                    .filter(|q| q.verdict == Verdict::Converged)
                    .count();
                div()
                    .flex()
                    .gap_3()
                    .items_center()
                    .child(div().w(px(75.)).flex_none().child(name))
                    .child(
                        hint(t, format!("수렴 {count}/{}", trial.quantities.len()))
                            .w(px(64.))
                            .flex_none(),
                    )
                    .child(
                        div().flex_1().h(px(8.)).rounded_full().bg(t.field).child(
                            div()
                                .w(gpui::relative(width))
                                .h_full()
                                .rounded_full()
                                .bg(color),
                        ),
                    )
                    .child(
                        div()
                            .w(px(96.))
                            .flex_none()
                            .text_sm()
                            .text_right()
                            .child(text),
                    )
            }));
        t.panel().flex_none().flex().flex_col().p_4().gap_3()
            .child(div().flex().flex_wrap().gap_2().items_center()
                .child(div().font_weight(FontWeight::SEMIBOLD).child("다음 계산 비교"))
                .child(hint(t,if view.comparison_checked {"수치 재검산 일치"} else {"저장된 기록 · 재검산 전"})))
            .child(hint(t, format!("공통 예비 계산  ·  기저 {} → {}개   /   에너지 {} → {}",
                pilot[0].size, pilot[1].size, rounded(pilot[0].energy, 7), rounded(pilot[1].energy, 7))))
            .child(chart)
            .children(report.policy_summary().map(|s| hint(t, s)))
            .when(report.uses_policy(), |panel| panel.child(hint(t, "한 입력에서 수렴한 개수입니다. 정답 수와 사람의 작업 시간은 이 비교로 알 수 없습니다.")))
            .child(hint(t, if report.reference.is_some() {
                "오차는 계산 후 해석해와 비교한 값입니다. 오차가 작아도 조건을 바꿀 때 값이 흔들리면 미수렴입니다."
            } else {
                "해석해가 없어 수렴한 값의 추정 오차만 표시합니다. 정확도는 별도 확인이 필요합니다."
            }))
            .child(div().id(("selection-trials", model as usize)).flex().flex_col().gap_3()
                .children(report.series().enumerate().map(|(i, series)| {
                    self.trial_details(view, original, report, i, series, cx)
                })))
            .child(hint(t,"아래의 원래 판정은 바뀌지 않습니다. 재검산은 저장된 선택을 쓰며 시간과 응답 문구는 당시 기록입니다."))
    }

    fn trial_details(
        &self,
        view: &ConvergenceStudy,
        original: &Convergence,
        report: &Comparison,
        index: usize,
        (label, trial, timing): (&str, &Trial, &Timing),
        cx: &Context<Self>,
    ) -> Div {
        let t = self.tokens;
        let model = view.model;
        let expanded = view.trace == Some(index);
        let color = [t.muted, t.accent, t.chart[0], t.chart[1], t.ink][index];
        let names = [
            "trace-baseline",
            "trace-rule",
            "trace-third",
            "trace-fourth",
            "trace-fifth",
        ];
        let action = if expanded {
            "과정 닫기"
        } else {
            "과정 보기"
        };
        let mut card = div()
            .border_t_1()
            .border_color(t.border)
            .pt_3()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(div().rounded_full().size(px(9.)).bg(color))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(label.to_owned()),
                    )
                    .child(hint(
                        t,
                        format!(
                            "{}회  ·  CPU {}  ·  전체 {}",
                            trial.cost.solves,
                            duration(timing.cpu_ns),
                            duration(timing.elapsed_ns)
                        ),
                    ))
                    .child(
                        self.button(names[index], action, ButtonVariant::Ghost)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(active) = &mut this.active {
                                    active.convergence[model as usize].trace =
                                        (!expanded).then_some(index);
                                    cx.notify();
                                }
                            })),
                    ),
            );
        if let Some(d) = &trial.decision {
            let interval = &trial.choices[&d.choice];
            card = card.child(div().text_sm().child(format!(
                "선택한 폭 {}~{}  ·  {}",
                rounded(interval.r_min, 4),
                rounded(interval.r_max, 4),
                d.reason
            )));
            if d.choice != "keep" {
                let range = (interval.r_min, interval.r_max);
                let id = [
                    "reuse-base",
                    "reuse-rule",
                    "reuse-third",
                    "reuse-fourth",
                    "reuse-fifth",
                ][index];
                card = card.child(
                    div().flex().child(
                        self.button(id, "이 폭으로 새 연구", ButtonVariant::Outline)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.revise_convergence(model, Some(range), window, cx)
                            })),
                    ),
                );
            }
            if let (Some(id), Some(expected), Some(actual)) =
                (&d.quantity, d.direction, &trial.observed)
                && let Some(q) = original.quantities.iter().find(|q| q.id == *id)
            {
                card = card.child(hint(
                    t,
                    format!(
                        "두 번째 예비 계산 대비 {}  ·  예측 {}  /  측정 {}  (변화량 {})",
                        q.label,
                        expected.name(),
                        actual.direction.name(),
                        with_unit(rounded(actual.delta, 4), &q.unit)
                    ),
                ));
                let mut usage = format!("Codex 대기 {}", duration(timing.wait_ns));
                if let (Some(input), Some(output)) = (
                    timing.usage.get("input_tokens"),
                    timing.usage.get("output_tokens"),
                ) {
                    usage.push_str(&format!("  ·  입력 {input} / 출력 {output} 토큰"));
                }
                card = card.child(hint(t, usage));
            }
        }
        card.children(original.quantities.iter().map(|q| {
            let item = &trial.quantities[&q.id];
            let error = if let Some(reference) = &report.reference {
                format!(
                    "오차는 허용치의 {}배",
                    rounded((item.value - reference[&q.id]).abs() / q.tolerance, 3)
                )
            } else if item.verdict == Verdict::Converged {
                format!(
                    "추정 오차 {}",
                    with_unit(rounded(item.error_estimate, 3), &q.unit)
                )
            } else {
                "오차 미정".to_string()
            };
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .text_sm()
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .child(verdict_label(item.verdict)),
                )
                .child(format!(
                    "{}  {}",
                    q.label,
                    with_unit(rounded(item.value, 7), &q.unit)
                ))
                .child(hint(t, error))
                .when(expanded, |line| {
                    line.child(hint(t, item.reason.message.clone()).w_full())
                })
        }))
        .when(expanded, |card| {
            card.child(
                div()
                    .bg(t.field)
                    .rounded(t.radius)
                    .p_3()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(hint(t, "계산 순서  ·  기저 수  ·  폭 범위  ·  에너지"))
                    .children(trial.calculations.iter().enumerate().map(|(i, point)| {
                        let phase = if i < 2 { "예비" } else { "계산" };
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .text_xs()
                            .child(
                                div()
                                    .text_color(t.muted)
                                    .child(format!("{phase} {:02}", i + 1)),
                            )
                            .child(format!(
                                "{}개  ·  {}~{}  ·  {}",
                                point.size,
                                rounded(point.r_min, 4),
                                rounded(point.r_max, 4),
                                rounded(point.energy, 8)
                            ))
                    })),
            )
        })
    }
}
