//! Show original and follow-up calculations side by side without promoting raw records to drafts.
use super::selection::duration;
use super::*;
use crate::convergence::refinement::{Action as Refine, Gate, Proposal, Report, Stop};

pub(super) fn stop_text(stop: &Stop) -> &'static str {
    match stop {
        Stop::Resolved => "모든 물리량이 검산을 통과했습니다.",
        Stop::Limit => "추가 계산 한도에 도달했습니다. 미해결 항목은 그대로 남깁니다.",
        Stop::Conflict => "계산 결과가 서로 충돌합니다. 해당 항목은 보류합니다.",
        Stop::FreeParticle => {
            "한 입자에 인력이나 가두는 항이 없어 폭 탐색을 멈췄습니다. 해리 문턱 대조를 확인하세요."
        }
        Stop::Missing => "변화량을 확인할 근거가 부족해 중단했습니다.",
        Stop::Exhausted => "다른 시작 폭 후보가 없어 중단했습니다.",
    }
}

fn gate_text(gate: &Gate) -> &'static str {
    match gate {
        Gate::Local => "로컬 계산",
        Gate::Fast => "첫 추가 계산이 8초 미만이라 Codex 생략",
        Gate::Unneeded => "두 번째 검산이 필요 없어 Codex 생략",
        Gate::Single => "비교할 후보가 부족해 Codex 생략",
        Gate::Asked => "Codex 선택 1회",
    }
}

pub(super) fn stage(i: usize) -> String {
    if i == 0 {
        "기존 검산".to_owned()
    } else {
        format!("추가 {i}차")
    }
}

fn label(q: &Quantity) -> &str {
    match q.id.as_str() {
        "rms_r12" => "거리 1–2",
        "rms_r13" => "거리 1–3",
        "rms_r23" => "거리 2–3",
        _ => &q.label,
    }
}

pub(super) fn explanation(p: &Proposal, source: &Convergence) -> String {
    let q = source
        .quantities
        .iter()
        .find(|q| q.id == p.trigger.quantity)
        .unwrap();
    let check = match p.trigger.check.as_str() {
        "density" => "기저 수",
        "longer" => "최대 폭",
        "shorter" => "최소 폭",
        _ => "난수 시드",
    };
    let change = match p.choice.as_str() {
        "balanced" => "관측 거리에 폭 집중",
        "wide" => "관측 거리 양쪽을 넓게 탐색",
        "shorter" => "최소 폭을 절반으로 축소",
        _ => "최대 폭을 두 배로 확대",
    };
    format!(
        "{}의 {} 변경 시 변화량이 허용치의 {}배  ·  {}  ·  추정 오차 {}",
        label(q),
        check,
        rounded(p.trigger.ratio, 3),
        change,
        if p.reduced {
            "감소"
        } else {
            "유지 또는 증가"
        }
    )
}

impl ResearchWindow {
    pub(super) fn refine(
        &mut self,
        model: Model,
        action: Refine,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy.is_some() {
            return;
        }
        let Some(active) = &mut self.active else {
            return;
        };
        let Some(tool) = active.tool.clone() else {
            return;
        };
        let view = &mut active.convergence[model as usize];
        let Some(source) = view.result.clone() else {
            return;
        };
        let previous = view.refinement.clone();
        let folder = active.folder.clone();
        view.refinement_checked = false;
        view.dissociation = None;
        let label = match action {
            Refine::Verify => "저장된 추가 계산과 채택 근거 재검산 중…",
            Refine::Conditional => "추가 검산 중… 조건에 따라 Codex 최대 1회",
            _ => "미해결 물리량 추가 검산 중…",
        };
        self.run_stage(
            label,
            true,
            window,
            cx,
            move || {
                let saved = action.execute(&tool, &folder, &source, previous.as_deref())?;
                let threshold = if action == Refine::Verify {
                    dissociation::after_check(&tool, &folder, &source, Some(&saved))
                } else {
                    None
                };
                anyhow::Ok((saved, threshold))
            },
            move |this, value, _, _, _| {
                let Some(active) = &mut this.active else {
                    return;
                };
                let view = &mut active.convergence[model as usize];
                match value {
                    Ok((saved, threshold)) => {
                        view.refinement = Some(Arc::new(saved));
                        view.refinement_checked = action == Refine::Verify;
                        view.dissociation = threshold;
                    }
                    Err(err) => this.error = Some(format!("{err:#}")),
                }
            },
        );
    }

    pub(super) fn refinement_controls(
        &self,
        view: &ConvergenceStudy,
        source: &Convergence,
        tool: Option<&Tool>,
        cx: &Context<Self>,
    ) -> Div {
        let t = self.tokens;
        let model = view.model;
        let mut panel = div()
            .border_t_1()
            .border_color(t.border)
            .pt_3()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("추가 검산과 원고 작성"),
            );
        if let Some(error) = &view.refinement_error {
            return panel.child(hint(t, error.clone()).text_color(self.palette().error));
        }
        let supported = tool.is_some_and(|v| v.refinement_sha256.is_some());
        let ids = match model {
            Model::TwoBody => [
                "two-once",
                "two-twice",
                "two-conditional",
                "two-follow-check",
                "two-note",
            ],
            Model::ThreeBody => [
                "three-once",
                "three-twice",
                "three-conditional",
                "three-follow-check",
                "three-note",
            ],
        };
        let button = |i: usize, text: &'static str, action| {
            self.button(ids[i], text, ButtonVariant::Outline)
                .disabled(self.busy.is_some() || !supported)
                .on_click(
                    cx.listener(move |this, _, window, cx| this.refine(model, action, window, cx)),
                )
        };
        let saved = view.refinement.is_some();
        let ready = if saved {
            view.refinement_checked
        } else {
            matches!(view.check, Some(Check::Exact | Check::WithinRounding))
        };
        if saved {
            panel = panel
                .child(button(3, "추가 검산 기록 확인", Refine::Verify))
                .child(hint(
                    t,
                    if ready {
                        "수치와 채택 단계가 일치합니다."
                    } else {
                        "저장된 선택으로 다시 계산합니다. 외부 요청은 없습니다."
                    },
                ));
        } else if source.count(Verdict::Converged) == source.quantities.len() {
            panel = panel.child(hint(
                t,
                "모든 물리량이 수렴해 추가 검산이 필요하지 않습니다.",
            ));
        } else if supported {
            panel = panel
                .child(hint(t, "기존 조건을 재현하고 미해결 항목이 있을 때만 폭을 바꿉니다. 결과는 별도 기록에 한 번 저장됩니다."))
                .child(
                    div().flex().flex_wrap().gap_2()
                        .child(button(0, "로컬 1회", Refine::Once))
                        .child(button(1, "로컬 최대 2회", Refine::Twice)),
                )
                .child(hint(t, "첫 추가 계산이 8초 이상 걸리고 다음 후보가 여러 개일 때만 Codex에 입력 수치, 관측 변화와 후보를 보냅니다. 질문과 원고는 제외합니다."))
                .child(button(2, "조건부 Codex 허용 · 최대 1회", Refine::Conditional));
        }
        if !supported && (saved || source.count(Verdict::Converged) != source.quantities.len()) {
            panel = panel.child(hint(
                t,
                "추가 검산에는 refinement.py가 있는 로컬 Think Tank를 선택하세요.",
            ));
        }
        panel
            .child(
                self.button(ids[4], "검산 결과로 원고 열기", ButtonVariant::Outline)
                    .disabled(!ready || self.busy.is_some())
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.open_numerical_draft(model, cx)),
                    ),
            )
            .child(hint(
                t,
                if ready {
                    "새 Markdown 원고에 검산한 값과 한계를 옮깁니다."
                } else if saved {
                    "먼저 추가 검산 기록을 확인하세요."
                } else {
                    "먼저 같은 조건으로 재검산하세요."
                },
            ))
    }

    pub(super) fn refinement_results(
        &self,
        view: &ConvergenceStudy,
        source: &Convergence,
        r: &Report,
        cx: &Context<Self>,
    ) -> Div {
        let t = self.tokens;
        let solves: usize = r.attempts.iter().map(|a| a.cost.solves).sum();
        let elapsed = r
            .attempts
            .iter()
            .fold(r.wait_ns, |s, a| s.saturating_add(a.timing.elapsed_ns));
        let mut card = t
            .panel()
            .p_4()
            .flex_none()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("추가 검산"))
                    .child(hint(
                        t,
                        if view.refinement_checked {
                            "재검산 일치"
                        } else {
                            "저장된 기록 · 확인 전"
                        },
                    ))
                    .child(hint(t, gate_text(&r.gate))),
            )
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.accent)
                    .child(format!(
                        "수렴한 물리량 {}개 → {}개  ·  전체 {}개  ·  {} 채택",
                        source.count(Verdict::Converged),
                        r.count(r.selected),
                        source.quantities.len(),
                        stage(r.selected)
                    )),
            )
            .child(hint(
                t,
                if r.wait_ns == 0 {
                    format!(
                        "기존 조건 재계산 포함 {solves}회  ·  계산 시간 {}",
                        duration(elapsed)
                    )
                } else {
                    format!(
                        "기존 조건 재계산 포함 {solves}회  ·  총 {}  ·  응답 대기 {}",
                        duration(elapsed),
                        duration(r.wait_ns)
                    )
                },
            ))
            .child(stop_text(&r.stop));
        if view.refinement_checked
            && let Some((_, reference)) = view.verified_reference()
        {
            let outside = source
                .quantities
                .iter()
                .filter(|q| {
                    let x = &r.adopted().quantities[&q.id];
                    (x.value - reference[&q.id]).abs() > q.tolerance
                })
                .count();
            let check = if outside == 0 {
                hint(
                    t,
                    "해석값 대조  ·  모든 계산값이 절대 허용치 안에 있습니다.",
                )
            } else {
                hint(
                    t,
                    format!("해석값 대조  ·  {outside}개가 절대 허용치를 초과했습니다."),
                )
                .text_color(self.palette().error)
            };
            card = card.child(check);
        }
        for (i, a) in r.attempts.iter().enumerate() {
            let mut row = div()
                .flex()
                .flex_col()
                .gap_1()
                .pt_2()
                .border_t_1()
                .border_color(t.border)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .flex_wrap()
                        .gap_2()
                        .child(div().rounded_full().size(px(9.)).bg(if i == r.selected {
                            t.accent
                        } else {
                            t.muted
                        }))
                        .child(div().font_weight(FontWeight::MEDIUM).child(stage(i)))
                        .child(hint(
                            t,
                            format!(
                                "폭 {} ~ {}  ·  {}회  ·  {}",
                                rounded(a.bounds.r_min, 5),
                                rounded(a.bounds.r_max, 5),
                                a.cost.solves,
                                duration(a.timing.elapsed_ns)
                            ),
                        )),
                );
            if let Some(p) = &a.proposal {
                row = row.child(hint(t, explanation(p, source)));
                if let (Some(d), Some(observed)) = (&p.decision, &p.observed) {
                    let label = &source
                        .quantities
                        .iter()
                        .find(|q| Some(&q.id) == d.quantity.as_ref())
                        .unwrap()
                        .label;
                    row = row.child(hint(
                        t,
                        format!(
                            "Codex  ·  {label} 예측 {}  ·  관측 {}  ·  {}",
                            d.direction.unwrap().name(),
                            observed.name(),
                            d.reason
                        ),
                    ));
                }
            }
            row = row.child(div().flex().flex_wrap().gap_2().children(
                source.quantities.iter().map(|q| {
                    let v = &a.quantities[&q.id];
                    let value = if r.disputed.contains(&q.id) {
                        "충돌 · 보류"
                    } else {
                        verdict_label(v.verdict)
                    };
                    let accepted = i == r.selected
                        && v.verdict == Verdict::Converged
                        && !r.disputed.contains(&q.id);
                    div()
                        .text_sm()
                        .rounded(t.radius)
                        .bg(if accepted {
                            t.accent.opacity(0.1)
                        } else {
                            t.field
                        })
                        .px_2()
                        .py_1()
                        .child(format!(
                            "{}  {}  {}",
                            q.label,
                            with_unit(rounded(v.value, 7), &q.unit),
                            value
                        ))
                }),
            ));
            card = card.child(row);
        }
        if r.selected > 0 {
            let model = view.model;
            let b = &r.adopted().bounds;
            let range = (b.r_min, b.r_max);
            let id = if model == Model::TwoBody {
                "use-two-refined"
            } else {
                "use-three-refined"
            };
            card = card.child(
                div().flex().child(
                    self.button(id, "채택한 폭으로 새 연구", ButtonVariant::Outline)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.revise_convergence(model, Some(range), window, cx)
                        })),
                ),
            );
        }
        card.child(hint(
            t,
            "이 아래에는 원래 연구의 판정과 근거를 그대로 표시합니다.",
        ))
    }
}

use crate::research_window::notes::{heading, number, prose};

impl ConvergenceStudy {
    fn verified_reference(
        &self,
    ) -> Option<(&Comparison, &std::collections::BTreeMap<String, f64>)> {
        let saved = self
            .comparison
            .as_deref()
            .filter(|_| self.comparison_checked)?;
        Some((saved, saved.reference.as_ref()?))
    }

    pub(super) fn note(&self, folder: &Path, question: &str) -> Result<String> {
        use std::fmt::Write as _;
        let source = self.result.as_ref().context("수렴 결과를 열어 주세요")?;
        source.check_snapshot(folder)?;
        let saved = self.refinement.as_deref();
        anyhow::ensure!(
            self.refinement_error.is_none(),
            "추가 검산 기록을 먼저 확인하세요"
        );
        if let Some(f) = saved {
            anyhow::ensure!(
                self.refinement_checked && f.matches_saved(folder, source)?,
                "추가 검산 기록을 다시 확인하세요."
            );
        } else {
            anyhow::ensure!(
                matches!(self.check, Some(Check::Exact | Check::WithinRounding))
                    && Refinement::open(folder, source)?.is_none(),
                "연구를 새로고침하고 수렴 결과를 재검산하세요."
            );
        }
        let report = saved.map(|f| &f.report);
        let original = source.count(Verdict::Converged);
        let total = source.quantities.len();
        let mut text = format!("{}\n\n## {}\n\n", heading(question), self.model.name());
        if let Some(r) = report {
            write!(
                text,
                "기존 검산에서 기준을 충족한 물리량은 {total}개 중 {original}개였다. {} 결과를 채택했다. ",
                stage(r.selected)
            )
            .unwrap();
            let reason = match r.stop {
                Stop::Resolved => "모든 물리량이 수렴 기준을 충족했다.",
                Stop::Limit => "추가 계산 한도에 도달해 미해결 항목은 보류했다.",
                Stop::Conflict => "서로 충돌한 항목은 최종 수렴 판정에서 제외했다.",
                Stop::FreeParticle => "입자 하나에 인력이나 가두는 항이 없어 추가 계산을 멈췄다.",
                Stop::Missing => "폭을 더 조정할 근거가 부족해 계산을 중단했다.",
                Stop::Exhausted => "다른 시작 폭 후보가 없어 계산을 중단했다.",
            };
            writeln!(text, "{reason}\n").unwrap();
        } else {
            writeln!(
                text,
                "물리량 {total}개 중 {original}개가 설정한 검산 기준을 충족했다.\n"
            )
            .unwrap();
        }
        writeln!(
            text,
            "{}\n",
            prose(&source.input.summary().replace('~', "–"))
        )
        .unwrap();
        if let Some(sym) = &source.symmetry {
            writeln!(text, "교환 대칭 가정  {}\n", prose(&sym.assumption)).unwrap();
        }
        text.push_str("## 물리량별 결과\n\n");
        if report.is_some() {
            text.push_str("| 물리량 | 계산값 | 추정 오차 | 절대 허용치 | 판정 |\n| --- | ---: | ---: | ---: | --- |\n");
        } else {
            text.push_str(
                "| 물리량 | 계산값 | 절대 허용치 | 판정 |\n| --- | ---: | ---: | --- |\n",
            );
        }
        for q in &source.quantities {
            let (value, verdict, estimate) =
                report.map_or((q.value, q.verdict, String::new()), |r| {
                    let x = &r.adopted().quantities[&q.id];
                    (
                        x.value,
                        x.verdict,
                        format!(" {} |", rounded(x.error_estimate, 5)),
                    )
                });
            let verdict_text = if report.is_some_and(|r| r.disputed.contains(&q.id)) {
                "충돌로 보류"
            } else {
                match verdict {
                    Verdict::Converged => "수렴",
                    Verdict::Inconclusive => "유보",
                    Verdict::NotConverged => "미수렴",
                }
            };
            let unit = if q.unit.is_empty() {
                String::new()
            } else {
                format!(" ({})", prose(&q.unit))
            };
            writeln!(
                text,
                "| {}{unit} | {} |{estimate} {} | {verdict_text} |",
                prose(label(q)),
                rounded(value, 10),
                number(q.tolerance)
            )
            .unwrap();
        }
        text.push('\n');
        if self.model == Model::ThreeBody {
            text.push_str("거리는 각 입자 쌍의 제곱평균제곱근 값이다. ");
        }
        text.push_str(
            "계산값은 유효숫자 10자리까지 표시했다. 수렴 여부는 반올림 전 수치로 판정했다.\n",
        );
        let comparison = self.verified_reference();
        let verified = self.comparison.as_ref().filter(|_| self.comparison_checked);
        if let Some(policy) = verified.filter(|c| c.uses_policy()) {
            anyhow::ensure!(
                policy.matches_saved(folder, source)?,
                "학습 비교 기록이 변경되었습니다. 다시 확인하세요."
            );
            text.push_str("\n## 폭 선택 방법 비교\n\n같은 입력과 허용치로 각 방식을 한 번씩 계산했다. 수렴은 독립 정답 확인과 구별하며 경과 시간은 연구자의 작업 시간을 포함하지 않는다.\n\n");
            text.push_str(
                "| 방법 | 수렴 항목 | 계산 횟수 | 경과 시간(ms) |\n| --- | ---: | ---: | ---: |\n",
            );
            for (method, trial, timing) in policy.series() {
                let n = trial
                    .quantities
                    .values()
                    .filter(|v| v.verdict == Verdict::Converged)
                    .count();
                writeln!(
                    text,
                    "| {method} | {n}/{} | {} | {:.3} |",
                    trial.quantities.len(),
                    trial.cost.solves,
                    timing.elapsed_ns as f64 / 1e6
                )
                .unwrap();
            }
            writeln!(
                text,
                "\n모형 SHA-256 `{}`",
                policy.model_sha256.as_deref().unwrap()
            )
            .unwrap();
            if policy.results.contains_key("codex") {
                text.push_str("\nCodex 선택의 시간에는 응답 대기가 포함된다. 재검산에는 저장된 선택을 썼다.\n");
            }
        }
        if let Some((saved, reference)) = comparison {
            anyhow::ensure!(
                saved.matches_saved(folder, source)?,
                "해석값이 담긴 조건 비교 기록이 변경되었습니다. 다시 확인하세요."
            );
            text.push_str("\n## 해석값과 대조\n\n수렴 판정과 별도로 같은 모형의 해석값과 계산값을 비교했다.\n\n");
            text.push_str(
                "| 물리량 | 해석값 | 절대 차이 | 허용치 대조 |\n| --- | ---: | ---: | --- |\n",
            );
            for q in &source.quantities {
                let value = report.map_or(q.value, |r| r.adopted().quantities[&q.id].value);
                let exact = reference[&q.id];
                let difference = (value - exact).abs();
                let check = if difference <= q.tolerance {
                    "이내"
                } else {
                    "**초과**"
                };
                writeln!(
                    text,
                    "| {} | {} | {} | {check} |",
                    prose(label(q)),
                    rounded(exact, 10),
                    rounded(difference, 5)
                )
                .unwrap();
            }
        }
        text.push_str("\n## 판정 근거\n\n");
        if let Some(r) = report {
            for (i, a) in r.attempts.iter().enumerate() {
                writeln!(
                    text,
                    "- **{}**  시작 폭 {}–{}, 계산 {}회, 수렴 {}/{total}, 계산 시간 {}",
                    stage(i),
                    rounded(a.bounds.r_min, 7),
                    rounded(a.bounds.r_max, 7),
                    a.cost.solves,
                    r.count(i),
                    duration(a.timing.elapsed_ns)
                )
                .unwrap();
                if let Some(p) = &a.proposal {
                    writeln!(text, "  - {}", prose(&explanation(p, source))).unwrap();
                }
            }
            if r.gate == Gate::Asked {
                writeln!(text, "\n두 번째 폭 후보는 Codex가 골랐다. 응답 대기 시간은 {}였다. 검산에는 저장된 선택을 사용했다.", duration(r.wait_ns)).unwrap();
            } else {
                writeln!(
                    text,
                    "\n{} · 시간은 실행 당시의 기록이다.",
                    gate_text(&r.gate)
                )
                .unwrap();
            }
        } else {
            writeln!(text, "총 {}회의 계산을 비교했다.\n", source.solves()).unwrap();
            for q in &source.quantities {
                writeln!(
                    text,
                    "- **{}**  {}",
                    prose(label(q)),
                    prose(&q.reason.message)
                )
                .unwrap();
            }
        }
        if let Some(Ok(d)) = &self.dissociation {
            writeln!(text, "\n## 해리 문턱 대조\n\n{}\n", d.head).unwrap();
            if !d.numbers.is_empty() {
                writeln!(text, "{}\n", prose(&d.numbers)).unwrap();
            }
            writeln!(text, "{}\n", prose(&d.channels)).unwrap();
            if let Some(paper) = &d.literature {
                writeln!(text, "## {} 문헌값 대조\n", paper.ion).unwrap();
                text.push_str("핵의 질량을 무한대로 둔 모형을 원자 단위로 대조했다. 거리는 문헌에 실린 거리 제곱의 평균에 제곱근을 취했다. 문헌과의 차이는 계산 조건을 바꿔 얻은 추정 오차와 구분한다.\n\n");
                text.push_str(
                    "| 물리량 | 문헌값 | 절대 차이 | 허용치 대조 |\n| --- | ---: | ---: | --- |\n",
                );
                for (name, reference, diff, check) in paper.rows() {
                    writeln!(text, "| {name} | {reference} | {diff} | {check} |").unwrap();
                }
                text.push_str("\n## 대조 근거\n\n");
                text.push_str("- 에너지와 전자–핵 거리  [A. M. Frolov, arXiv:1509.05940, 표 I·III](https://arxiv.org/pdf/1509.05940#page=15)\n");
                text.push_str("- 전자 사이 거리  [G. W. F. Drake, High Precision Calculations for Helium, 표 11.6](https://users.physics.ox.ac.uk/~palmerc/FQMfiles/DrakeHeliumReview.pdf#page=6)\n");
                text.push_str("- 변분 상한과 해리 문턱  [E. A. G. Armour 외, arXiv:physics/0411204, 식 (2.1)](https://arxiv.org/pdf/physics/0411204#page=7)\n");
            }
        } else if self.model == Model::ThreeBody {
            text.push_str("\n해리 문턱은 대조하지 못했다.\n");
        }
        writeln!(text, "\n## 해석의 한계\n\n{}\n", prose(&source.limitations)).unwrap();
        text.push_str("## 재현 정보\n\n");
        if source.accelerated() {
            text.push_str(
                "행렬 계산에는 3체 가속 모듈을 사용했다. 재검산에는 기록된 빌드가 필요하다.\n\n",
            );
        }
        if matches!(self.dissociation, Some(Ok(_))) {
            let suffix = if saved.is_some() { " --refined" } else { "" };
            let command = if source.accelerated() {
                "three_body_fast.py dissociation"
            } else {
                "dissociation.py"
            };
            writeln!(text,"Think Tank에서 `python scripts/{command} PROJECT{suffix}`를 실행한다. PROJECT에는 연구 폴더 경로를 넣는다.\n").unwrap();
        }
        if self.check == Some(Check::WithinRounding) && report.is_none() {
            text.push_str("다른 계산 환경에서 반올림 범위 내 일치를 확인했다.\n\n");
        }
        writeln!(
            text,
            "- {} · SHA-256 앞 16자리 {}",
            self.model.file(),
            &source.fingerprint()[..16]
        )
        .unwrap();
        if let Some(f) = saved {
            writeln!(
                text,
                "- {} · SHA-256 앞 16자리 {}",
                self.model.refinement_file(),
                &f.fingerprint()[..16]
            )
            .unwrap();
        }
        if let Some(saved) = verified.filter(|c| c.uses_policy() || comparison.is_some()) {
            if saved.uses_policy() {
                let fast = if source.accelerated() { " --fast" } else { "" };
                let bodies = if self.model == Model::TwoBody { 2 } else { 3 };
                writeln!(
                    text,
                    "- `python scripts/basis_policy.py{fast} verify PROJECT --bodies {bodies}`"
                )
                .unwrap();
            }
            writeln!(
                text,
                "- {} · SHA-256 앞 16자리 {}",
                self.model.selection_file(),
                &saved.fingerprint()[..16]
            )
            .unwrap();
        }
        Ok(text)
    }
}

impl ResearchWindow {
    fn open_numerical_draft(&mut self, model: Model, cx: &mut Context<Self>) {
        let Some(active) = &self.active else { return };
        let note = active.convergence[model as usize].note(&active.folder, &active.study.question);
        self.open_checked_draft(note, cx);
    }
}
