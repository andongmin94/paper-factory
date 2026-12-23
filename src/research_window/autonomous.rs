use std::{path::Path, sync::Arc};

use super::*;
use crate::{
    autonomy::{Checkpoint, Job, Settings, Status, Step},
    research::Script,
};

#[derive(Default)]
pub(super) struct AutoStudy {
    checkpoint: Option<Arc<Checkpoint>>,
    read_error: Option<String>,
    pub(super) selected: usize,
    pub(super) comparison: Option<usize>,
    trend: Option<Trend>,
    pub(super) show_report: bool,
    pub(super) verified: bool,
}

impl AutoStudy {
    pub(super) fn open(folder: &Path, question: &str) -> Self {
        match Checkpoint::open(folder, question) {
            Ok(Some(state)) => Self::loaded(state),
            Ok(None) => Self::default(),
            Err(error) => Self {
                read_error: Some(format!("{error:#}")),
                ..Self::default()
            },
        }
    }

    pub(super) fn has_record(&self) -> bool {
        self.checkpoint.is_some() || self.read_error.is_some()
    }

    pub(super) fn state(&self) -> Option<&Checkpoint> {
        self.checkpoint.as_deref()
    }

    fn loaded(state: Checkpoint) -> Self {
        let last = state.steps.len().checked_sub(1);
        let mut view = Self {
            checkpoint: Some(Arc::new(state)),
            ..Self::default()
        };
        if let Some(i) = last {
            view.select(i, false);
        }
        view
    }

    pub(super) fn select(&mut self, index: usize, compare: bool) {
        let Some(state) = &self.checkpoint else {
            return;
        };
        self.show_report = false;
        if compare {
            self.comparison =
                (Some(index) != self.comparison && index != self.selected).then_some(index);
        } else {
            if self.comparison == Some(index) {
                self.comparison = Some(self.selected);
            }
            self.selected = index;
        }
        if self.comparison.is_none()
            && matches!(state.mode, Mode::Mixing | Mode::Integral)
            && let Some(sequence) = Trend::sequence(&state.steps)
        {
            self.trend = Some(sequence);
            return;
        }
        let points = &state.steps[self.selected].points;
        let other = self.comparison.map(|i| state.steps[i].points.as_slice());
        self.trend = (!points.is_empty() && other.is_none_or(|p| !p.is_empty()))
            .then(|| Trend::from_points(points, other));
    }
}

impl ResearchWindow {
    fn step_input(&self) -> &Entity<InputState> {
        if self.mode == Mode::Codex {
            &self.codex_steps
        } else {
            &self.max_steps
        }
    }

    fn start_auto(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let options = Settings::new(
            self.mode,
            self.agent,
            self.csv.clone(),
            &self.step_input().read(cx).value(),
            &self.tolerance.read(cx).value(),
        );
        match options {
            Ok(settings) => self.auto_job(Job::Start(settings), window, cx),
            Err(error) => {
                self.error = Some(format!("{error:#}"));
                cx.notify();
            }
        }
    }

    // One background process at a time. Only the live window can schedule
    // another step, after seeing the saved checkpoint and any pause request.
    fn auto_job(&mut self, job: Job, window: &mut Window, cx: &mut Context<Self>) {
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
        let previous = active.auto.checkpoint.clone();
        active.auto.verified = false;
        let verify = matches!(job, Job::Verify);
        let allow = job.allowed();
        let label = match job {
            Job::Start(_) => match allow {
                Some(Engine::Codex) => "Codex 준비 및 실험 설계 중…",
                Some(Engine::Claude) => "Claude Code 준비 및 실험 설계 중…",
                None => "가설과 실험 설계 중…",
            },
            Job::Step { .. } => match allow {
                Some(Engine::Codex) => "실험과 Codex 후속 판단 중…",
                Some(Engine::Claude) => "실험과 Claude Code 후속 판단 중…",
                None => "실험과 후속 판단 중…",
            },
            Job::Verify => "실험과 결론 재검산 중…",
        };
        self.run_stage(
            label,
            verify,
            window,
            cx,
            move || {
                let result = job
                    .execute(
                        &tool.with_agent(allow),
                        &folder,
                        &question,
                        previous.as_deref(),
                    )
                    .map(AutoStudy::loaded);
                // A failed model call may have used a reserved request.
                let saved = (allow.is_some() && result.is_err())
                    .then(|| AutoStudy::open(&folder, &question));
                (result, saved)
            },
            move |this, (result, saved), advancing, window, cx| match result {
                Ok(view) => {
                    let advance = advancing && view.state().is_some_and(Checkpoint::running);
                    if let Some(active) = &mut this.active {
                        if verify {
                            active.auto.checkpoint = view.checkpoint;
                            active.auto.verified = true;
                        } else {
                            active.auto = view;
                        }
                    }
                    if advance {
                        this.auto_job(Job::Step { allow }, window, cx);
                    }
                }
                Err(error) => {
                    if let (Some(active), Some(saved)) = (&mut this.active, saved) {
                        active.auto = saved;
                    }
                    this.error = Some(format!("{error:#}"));
                }
            },
        );
    }

    pub(super) fn pause_button(&self, cx: &Context<Self>) -> Button {
        let enabled = self.execution == Some(Execution::Advancing);
        self.button(
            "pause",
            if enabled {
                "일시정지"
            } else {
                "저장 후 정지 중…"
            },
            ButtonVariant::Outline,
        )
        .disabled(!enabled)
        .on_click(cx.listener(|this, _, _, cx| {
            if this.execution == Some(Execution::Advancing) {
                this.execution = Some(Execution::Pausing);
                this.busy = Some("저장 후 일시정지…");
                cx.notify();
            }
        }))
    }

    fn mode_button(&self, id: &'static str, mode: Mode, cx: &Context<Self>) -> Button {
        let chosen = self.mode == mode && self.model.is_none();
        self.button(id, mode_label(mode), ButtonVariant::Outline)
            .current(chosen)
            .flex_1()
            .when(chosen, |b| {
                b.bg(self.palette().highlight)
                    .border_color(self.tokens.accent)
                    .text_color(self.tokens.accent)
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.mode != mode || this.model.is_some() {
                    this.mode = mode;
                    this.model = None;
                    this.csv = None;
                    this.error = None;
                    cx.notify();
                }
            }))
    }

    fn model_button(&self, id: &'static str, model: Model, cx: &Context<Self>) -> Button {
        let chosen = self.model == Some(model);
        self.button(id, model.name(), ButtonVariant::Outline)
            .current(chosen)
            .flex_1()
            .when(chosen, |b| {
                b.bg(self.palette().highlight)
                    .border_color(self.tokens.accent)
                    .text_color(self.tokens.accent)
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.model = Some(model);
                this.mode = Mode::Auto;
                this.csv = None;
                this.error = None;
                cx.notify();
            }))
    }

    pub(super) fn auto_controls(
        &self,
        active: &OpenStudy,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let t = self.tokens;
        let view = &active.auto;
        // The agent of an AI study, or none for local calculation only.
        let agent = match view.state() {
            Some(state) => state.agent(),
            None => (self.mode == Mode::Codex).then_some(self.agent),
        };
        let codex = agent.is_some();
        let name = agent.unwrap_or_default().name();
        let outdated = agent.is_some_and(|agent| {
            self.tool()
                .is_some_and(|tool| tool.check_agent(agent, Script::Codex).is_err())
        });
        let missing_codex = codex && self.tool().is_none_or(|tool| tool.codex_sha256.is_none());
        let disabled = self.busy.is_some()
            || missing_codex
            || outdated
            || self.tool().is_none_or(|tool| tool.auto_sha256.is_none());
        let advancing = matches!(
            self.execution,
            Some(Execution::Advancing | Execution::Pausing | Execution::Closing)
        );
        let mut panel = t.panel().flex_none().p_4().flex().flex_col().gap_3();
        if let Some(state) = view.state() {
            let status = match state.status {
                Status::Running if advancing => "진행 중",
                Status::Running => "일시정지",
                Status::Completed => "완료",
                Status::Inconclusive => "판단 유보",
                Status::BudgetExhausted => "실험 한도 도달",
            };
            let count = state.steps.len();
            panel = panel
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(status))
                        .child(
                            div()
                                .text_color(t.accent)
                                .child(format!("{count} / {}회", state.limit())),
                        ),
                )
                .child(
                    div().w_full().rounded_full().h(px(6.)).bg(t.field).child(
                        div()
                            .h_full()
                            .rounded_full()
                            .bg(t.accent)
                            .w(gpui::relative(count as f32 / state.limit() as f32)),
                    ),
                )
                .child(hint(
                    t,
                    format!(
                        "{}  ·  절대 허용치 {:e}",
                        mode_label(state.mode),
                        state.atol
                    ),
                ));
            if codex {
                if let Some(used) = state.codex_requests {
                    panel = panel.child(hint(t, format!("{name} 요청 예산 사용  ·  {used} / 4회")));
                }
                if state.running() && !advancing {
                    panel = panel.child(agent_notice(t, name));
                }
            }
            if state.running() {
                panel = if advancing {
                    panel.child(self.pause_button(cx)).child(hint(
                        t,
                        "현재 실험을 저장한 뒤 멈춥니다. 창을 닫아도 다시 이어갈 수 있습니다.",
                    ))
                } else {
                    panel
                        .child(
                            self.button(
                                "resume",
                                if codex {
                                    format!("{name} 사용 허용 및 재개")
                                } else {
                                    "자율 연구 재개".into()
                                },
                                ButtonVariant::Primary,
                            )
                            .disabled(disabled)
                            .on_click(cx.listener(
                                move |this, _, window, cx| {
                                    this.auto_job(Job::Step { allow: agent }, window, cx)
                                },
                            )),
                        )
                        .child(hint(t, "저장된 계획과 조건으로 다음 실험부터 계속합니다."))
                };
            } else {
                if state.report.is_some() {
                    panel = panel.child(
                        self.button(
                            "toggle-report",
                            if view.show_report {
                                "실험 결과로 돌아가기"
                            } else {
                                "최종 보고서 읽기"
                            },
                            ButtonVariant::Primary,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(active) = &mut this.active {
                                active.auto.show_report = !active.auto.show_report;
                                cx.notify();
                            }
                        })),
                    );
                } else {
                    panel = panel.child(
                        hint(
                            t,
                            "research-report.md가 없습니다. 연구 폴더를 확인한 뒤 새로고침하세요.",
                        )
                        .text_color(self.palette().error),
                    );
                }
            }
            if !advancing && (!state.running() || !state.steps.is_empty()) {
                panel = panel
                    .child(
                        self.button("verify-auto", if codex {"오프라인 재검산"} else {"실험과 결론 재검산"}, ButtonVariant::Outline)
                            .disabled(disabled)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.auto_job(Job::Verify, window, cx)
                            })),
                    )
                    .when(codex, |p| p.child(hint(t, format!("저장된 모델 판단으로 로컬 실험을 다시 계산합니다. {name} 요청은 사용하지 않습니다."))))
                    .when(view.verified, |p| {
                        p.child(hint(t, "재검산 일치").text_color(t.accent))
                            .when(!state.running() && state.report.is_some(),|p|p.child(
                                self.button("auto-draft","검산 결과로 원고 열기",ButtonVariant::Outline)
                                    .on_click(cx.listener(|this,_,_,cx|this.edit_auto(cx)))))
                    });
            }
        } else if view.read_error.is_some() {
            panel = panel.child("자율 연구 기록 확인 필요").child(hint(
                t,
                "파일을 확인한 뒤 새로고침하세요. 수동 분석 기록은 별도로 볼 수 있습니다.",
            ));
        } else {
            panel = panel
                .child(div().font_weight(FontWeight::SEMIBOLD).child("실험 방식"))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(self.mode_button("auto-mode", Mode::Auto, cx))
                        .child(self.mode_button("mixing-mode", Mode::Mixing, cx)),
                )
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(self.mode_button("integral-mode", Mode::Integral, cx))
                        .child(self.mode_button("csv-mode", Mode::Csv, cx)),
                )
                .child(
                    div()
                        .flex()
                        .child(self.mode_button("codex-mode", Mode::Codex, cx)),
                )
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(self.model_button("two-body-mode", Model::TwoBody, cx))
                        .child(self.model_button("three-body-mode", Model::ThreeBody, cx)),
                );
            if let Some(model) = self.model {
                return panel.child(self.convergence_form(model, window, cx));
            }
            panel = panel
                .when(codex, |p| {
                    p.child(self.agent_choice(cx)).child(agent_notice(t, name))
                })
                .when(self.mode == Mode::Csv, |p| {
                    p.child(self.picker(
                        "auto-input",
                        "CSV 파일 선택",
                        Pick::AutoCsv,
                        ButtonVariant::Outline,
                        cx,
                    ))
                    .children(
                        self.csv
                            .as_ref()
                            .map(|path| path_label("auto-csv", path.display().to_string(), t)),
                    )
                })
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(div().flex_1().min_w_0().child(t.field(
                            "max-steps",
                            if codex {
                                "실험 한도 (1~3)"
                            } else {
                                "실험 한도 (1~64)"
                            },
                            self.step_input(),
                            window,
                            cx,
                        )))
                        .child(div().flex_1().min_w_0().child(t.field(
                            "auto-atol",
                            "절대 허용치",
                            &self.tolerance,
                            window,
                            cx,
                        ))),
                );
            panel = if advancing {
                panel.child(self.pause_button(cx))
            } else {
                panel.child(
                    self.button(
                        "begin",
                        if codex {
                            format!("{name} 사용 허용 및 시작")
                        } else {
                            "자율 연구 시작".into()
                        },
                        ButtonVariant::Primary,
                    )
                    .disabled(disabled || (self.mode == Mode::Csv && self.csv.is_none()))
                    .on_click(cx.listener(|this, _, window, cx| this.start_auto(window, cx))),
                )
            };
        }
        if outdated {
            panel = panel.child(hint(t, NEEDS_UPDATE).text_color(self.palette().error));
        }
        if missing_codex {
            panel = panel.child(
                hint(
                    t,
                    "scripts/_codex_study.py와 _quadrature.py가 있는 로컬 Think Tank를 선택하세요.",
                )
                .text_color(self.palette().error),
            );
        }
        panel.child(
            div()
                .pt_3()
                .border_t_1()
                .border_color(t.border)
                .child(self.tool_choice(cx)),
        )
    }
}

fn agent_notice(t: Tokens, name: &str) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .p_2()
        .rounded(t.radius)
        .bg(t.canvas)
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .child(format!("로그인한 {name}로 전송")),
        )
        .child(hint(
            t,
            format!("시작·재개 시 {name} CLI가 없으면 앱 전용 폴더에 설치합니다. 로그인은 직접 진행하세요."),
        ))
        .child(hint(
            t,
            "연구 질문과 이번 설계·계산 요약을 보냅니다. 원고, CSV, 개인 파일은 제외합니다.",
        ))
        .child(hint(
            t,
            "계정 사용량 차감 · 계획 1회와 검토 최대 3회. 유료 API로 전환하지 않습니다.",
        ))
}

/// Think Tank escapes model prose in Markdown. GPUI displays plain text.
/// Question blocks and local measurements are already plain strings.
fn report_prose(value: &str, mode: Mode) -> String {
    if mode != Mode::Codex {
        return value.to_owned();
    }
    value
        .replace(r"\*", "*")
        .replace(r"\_", "_")
        .replace(r"\[", "[")
        .replace(r"\]", "]")
        .replace(r"\\", r"\")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

#[test]
fn codex_math_is_displayed_as_plain_text_once() {
    let encoded = r"x\*\*3+x-1 \[0,1\] · x\_0 &lt; 1 &amp; a\\b &amp;lt;";
    assert_eq!(
        report_prose(encoded, Mode::Codex),
        r"x**3+x-1 [0,1] · x_0 < 1 & a\b &lt;"
    );
    assert_eq!(report_prose(encoded, Mode::Integral), encoded);
}

fn mode_label(mode: Mode) -> &'static str {
    match mode {
        Mode::Auto => "자동 판별",
        Mode::Mixing => "두 준위 혼합각",
        Mode::Integral => "수치 적분",
        Mode::Csv => "CSV 분석",
        Mode::Codex => "AI 자율 연구",
    }
}

impl ResearchWindow {
    pub(super) fn auto_results(&self, active: &OpenStudy, cx: &Context<Self>) -> Div {
        let t = self.tokens;
        let view = &active.auto;
        let panel = || t.panel().p_4().flex_none().flex().flex_col().gap_2();
        let mut content = div().flex().flex_col().gap_3().flex_none();
        if view.show_report
            && let Some(state) = view.state()
            && let Some(report) = &state.report
        {
            return content.child(
                panel()
                    .child(path_label(
                        "report-path",
                        active
                            .folder
                            .join("research-report.md")
                            .display()
                            .to_string(),
                        t,
                    ))
                    .children(report.lines().enumerate().filter_map(|(i, line)| {
                        let line = line.trim_end();
                        if line.is_empty() || matches!(line, "~~~sh" | "~~~") {
                            return None;
                        }
                        let row = if let Some(text) = line.strip_prefix("    ") {
                            div().child(text.to_owned())
                        } else if let Some(status) =
                            line.strip_prefix("**").and_then(|s| s.strip_suffix("**"))
                        {
                            div()
                                .text_color(t.accent)
                                .font_weight(FontWeight::MEDIUM)
                                .child(status.to_owned())
                        } else if let Some(title) = line.strip_prefix("# ") {
                            div()
                                .text_xl()
                                .font_weight(FontWeight::BOLD)
                                .child(title.to_owned())
                        } else if let Some(title) = line.strip_prefix("## ") {
                            div()
                                .mt_3()
                                .text_lg()
                                .text_color(t.accent)
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(title.to_owned())
                        } else if let Some(title) = line.strip_prefix("### ") {
                            div()
                                .mt_2()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(report_prose(title, state.mode))
                        } else {
                            let text = line
                                .trim_start_matches("- ")
                                .strip_prefix("**")
                                .and_then(|v| v.split_once("** "))
                                .map(|(label, value)| {
                                    format!("{label}  ·  {}", report_prose(value, state.mode))
                                })
                                .unwrap_or_else(|| report_prose(line, state.mode));
                            div().child(text)
                        };
                        Some(row.id(("report-line", i)).flex_none().overflow_x_scroll())
                    })),
            );
        }
        content = content.child(self.study_header(active)).children(
            active
                .convergence
                .iter()
                .filter_map(|study| self.convergence_results(study, cx)),
        );
        if let Some(error) = &view.read_error {
            return content.child(
                panel()
                    .text_color(self.palette().error)
                    .child(error.clone()),
            );
        }
        let Some(state) = view.state() else {
            if active.has_convergence() {
                return content;
            }
            if let Some(model) = self.model {
                return content.child(self.convergence_guide(model));
            }
            let name = self.agent.name();
            let (title, detail): (_, SharedString) = match self.mode {
                Mode::Auto => (
                    "질문으로 실험 설계",
                    "두 준위 혼합각이나 정적분 질문을 자동으로 판별합니다. 다른 주제의 관측값은 왼쪽에서 CSV 분석을 선택하세요.".into(),
                ),
                Mode::Mixing => (
                    "두 준위 합성 모형",
                    "격자 오차와 적분 상한 편향을 분리하고 다음 계산 조건을 정합니다. 실제 입자 측정이나 논문 재현에는 해당하지 않습니다.".into(),
                ),
                Mode::Integral => (
                    "수식과 구간으로 적분",
                    "연구 질문에 수식과 적분 구간을 함께 적으세요. 예) integrate sin(x) from 0 to pi".into(),
                ),
                Mode::Codex => (
                    "AI 설계와 로컬 수치 실험",
                    format!("로그인한 {name}가 실험을 설계합니다. Think Tank가 로컬에서 계산하면 {name}가 증거를 검토해 후속 실험 또는 종료를 결정합니다. 최대 3개 실험에 모델 요청을 총 4회까지 사용합니다. 질문에 개인정보나 비공개 자료를 넣지 마세요.").into(),
                ),
                Mode::Csv => (
                    "기존 관측값으로 모형 비교",
                    "UTF-8 CSV에 size,value를 적고 서로 다른 크기의 관측값을 4개 이상 준비하세요. 마지막 두 관측값으로 예측을 검사합니다. 새 측정값은 만들지 않습니다.".into(),
                ),
            };
            return content.child(panel().gap_3()
                .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                .child(detail)
                .child(div().mt_2().font_weight(FontWeight::SEMIBOLD).child("시작 후 진행 방식"))
                .child("가설과 경쟁 가설을 세우고, 관측 결과에 따라 다음 실험을 선택합니다. 종료 조건이나 횟수 한도에 도달하면 결론과 한계를 보고서에 저장합니다.")
                .child(hint(t, if self.mode == Mode::Codex {
                    "기본값은 최대 3회와 절대 허용치 1e-5입니다. 각 요청을 보낼 때 로그인한 계정의 사용량을 씁니다."
                } else {
                    "기본값은 16회와 절대 허용치 1e-5입니다. 시작한 뒤 조건을 바꾸려면 새 연구 폴더를 사용하세요."
                })));
        };
        if !state.running() {
            content = content.child(
                panel()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.accent)
                            .child("결론"),
                    )
                    .child(state.conclusion.clone())
                    .when(!state.limitations.is_empty(), |p| {
                        p.child(hint(t, format!("해석의 한계  ·  {}", state.limitations)))
                    }),
            );
        }
        if let Some(step) = state.steps.get(view.selected) {
            content = content.child(
                div()
                    .flex()
                    .flex_none()
                    .gap_3()
                    .child(self.step_card(step, true, state))
                    .children(
                        view.comparison
                            .map(|i| self.step_card(&state.steps[i], false, state)),
                    ),
            );
        }
        content = content.child(
            panel().children(
                [
                    ("가설", &state.hypothesis),
                    ("경쟁 가설", &state.alternative),
                    ("실험 설계", &state.plan),
                    ("종료 조건", &state.stop_when),
                ]
                .into_iter()
                .map(|(label, value)| {
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            div()
                                .w(px(72.))
                                .flex_none()
                                .text_color(t.muted)
                                .child(label),
                        )
                        .child(div().flex_1().min_w_0().child(value.clone()))
                }),
            ),
        );
        if let Some(trend) = &view.trend {
            content = content.child(trend.render(t, view.selected, view.comparison));
        }
        content
    }

    fn step_card(&self, step: &Step, primary: bool, state: &Checkpoint) -> Div {
        let t = self.tokens;
        let color = if primary { t.accent } else { t.chart[0] };
        let decision = if !state.running() && step.index == state.steps.len() {
            "종료 판단"
        } else {
            "다음 실험"
        };
        t.panel()
            .flex_1()
            .min_w_0()
            .p_4()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(color)
                    .child(format!("실험 #{}  ·  {}", step.index, step.action)),
            )
            .when(state.mode == Mode::Codex, |p| {
                p.child(hint(t, "로컬 계산 결과"))
            })
            .child(step.observation.clone())
            .child(hint(t, format!("판단 근거  ·  {}", step.reason)))
            .child(div().mt_1().font_weight(FontWeight::MEDIUM).child(decision))
            .child(step.next_step.clone())
    }
}
