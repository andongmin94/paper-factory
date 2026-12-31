//! Collect the conditions of a two-body or three-body convergence study, run it
//! and show the saved judgment. Nothing here changes a verdict.

mod dissociation;
mod refinement;
mod selection;

use std::{path::Path, sync::Arc};

use super::*;
use crate::convergence::{
    Check, Convergence, Job, Limit, LimitKind, Outcome, Quantity, Settings, TwoBody, Verdict,
    queue::Order, refinement::Refinement, selection::Comparison,
};

/// The text of every input, in the order of the model's fields.
pub(super) type Conditions = (Model, Vec<String>);

pub(super) struct ConvergenceStudy {
    model: Model,
    result: Option<Arc<Convergence>>,
    read_error: Option<String>,
    expanded: Option<usize>,
    check: Option<Check>,
    comparison: Option<Arc<Comparison>>,
    comparison_error: Option<String>,
    comparison_checked: bool,
    metric: selection::Metric,
    trace: Option<usize>,
    refinement: Option<Arc<Refinement>>,
    refinement_error: Option<String>,
    refinement_checked: bool,
    dissociation: Option<Result<dissociation::Summary, String>>,
}

impl ConvergenceStudy {
    pub(super) fn open(model: Model, folder: &Path, question: &str) -> Self {
        let mut study = Self {
            model,
            result: None,
            read_error: None,
            expanded: None,
            check: None,
            comparison: None,
            comparison_error: None,
            comparison_checked: false,
            metric: selection::Metric::Elements,
            trace: None,
            refinement: None,
            refinement_error: None,
            refinement_checked: false,
            dissociation: None,
        };
        match Convergence::open(model, folder, question) {
            Ok(result) => study.result = result.map(Arc::new),
            Err(error) => study.read_error = Some(format!("{error:#}")),
        }
        if let Some(source) = &study.result {
            match Refinement::open(folder, source) {
                Ok(result) => study.refinement = result.map(Arc::new),
                Err(error) => study.refinement_error = Some(format!("{error:#}")),
            }
            match Comparison::open(folder, source) {
                Ok(result) => study.comparison = result.map(Arc::new),
                Err(error) => study.comparison_error = Some(format!("{error:#}")),
            }
        }
        study
    }

    pub(super) fn has_record(&self) -> bool {
        self.result.is_some() || self.read_error.is_some()
    }

    pub(super) fn forget_check(&mut self) {
        self.check = None;
        self.comparison_checked = false;
        self.refinement_checked = false;
        self.dissociation = None;
    }
}

fn verdict_label(verdict: Verdict) -> &'static str {
    match verdict {
        Verdict::Inconclusive => "?  유보",
        Verdict::NotConverged => "×  미수렴",
        Verdict::Converged => "✓  수렴",
    }
}

/// Round for reading. The exact value stays in the saved file.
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

/// What a verification found. Only a failed one is shown as an error.
fn check_text(model: Model, check: Check, environment: &str) -> String {
    match check {
        Check::Exact => "재검산 일치. 같은 코드와 조건으로 같은 결과가 나왔다는 뜻이며, 물리적으로 옳다는 증명은 아닙니다.".into(),
        Check::WithinRounding => format!(
            "반올림 범위에서 일치. 저장할 때와 계산 환경이 달라 일부 값의 끝자리는 다를 수 있지만 판정과 조건은 같습니다. 물리적으로 옳다는 증명은 아닙니다. 저장한 환경은 {environment}입니다."
        ),
        Check::Unconfirmed => format!(
            "확인하지 못했습니다. 계산 환경이 달라 반올림 차이로 다른 계산 경로를 따랐습니다. 저장된 결과가 틀렸다는 뜻은 아니며, 맞는지도 알 수 없습니다. 저장한 환경에서 다시 재검산하세요. 저장한 환경은 {environment}입니다."
        ),
        Check::OtherCode => {
            let text = "재검산하지 않았습니다. 저장할 때와 다른 버전의 계산 코드가 선택되어 있습니다. 저장된 값이 틀렸다는 뜻은 아닙니다. 확인하려면 저장할 때 쓴 Think Tank를 다시 선택하세요.";
            match model {
                Model::TwoBody => text.into(),
                Model::ThreeBody => format!("{text} 저장한 환경은 {environment}입니다."),
            }
        }
    }
}

impl ResearchWindow {
    fn inputs(&self, model: Model) -> &[Entity<InputState>] {
        match model {
            Model::TwoBody => &self.two_body_inputs,
            Model::ThreeBody => &self.three_body_inputs,
        }
    }

    fn empty_conditions(&self, model: Model, cx: &App) -> bool {
        self.inputs(model)
            .iter()
            .all(|field| field.read(cx).value().trim().is_empty())
    }

    pub(super) fn load_conditions(
        &mut self,
        model: Model,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.empty_conditions(model, cx) {
            self.error = Some("직접 입력한 조건을 보존했습니다. 빈 양식에서 불러오세요.".into());
            return;
        }
        match Settings::read_inputs(model, path) {
            Ok(values) => {
                self.error = None;
                if model == Model::ThreeBody {
                    self.symmetric = None;
                }
                for (field, value) in self.inputs(model).iter().zip(values) {
                    field.update(cx, |field, cx| field.set_value(value, window, cx));
                }
            }
            Err(e) => self.error = Some(format!("{e:#}")),
        }
        cx.notify();
    }

    /// Clear both forms and fill the one that the conditions belong to.
    pub(super) fn set_conditions(
        &mut self,
        conditions: Option<Conditions>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.model = conditions.as_ref().map(|(model, _)| *model);
        self.symmetric = None;
        if self.model.is_some() {
            self.track = Track::Auto;
        }
        for model in Model::ALL {
            let values = conditions.as_ref().filter(|(m, _)| *m == model);
            for (i, input) in self.inputs(model).iter().enumerate() {
                let value = values.map(|(_, v)| v[i].clone()).unwrap_or_default();
                input.update(cx, |input, cx| input.set_value(value, window, cx));
            }
        }
    }

    fn three_body_values(&self, cx: &App) -> [String; three_body::FIELDS.len()] {
        std::array::from_fn(|i| self.three_body_inputs[i].read(cx).value().to_string())
    }

    /// The entered problem when all three particles are the same.
    fn identical_problem(&self, cx: &App) -> Option<three_body::Problem> {
        three_body::Problem::parse(&self.three_body_values(cx))
            .ok()
            .filter(|problem| problem.identical().len() == 3)
    }

    /// Only one particle can stay at rest, so choosing one releases another.
    fn toggle_infinite(&mut self, particle: usize, window: &mut Window, cx: &mut Context<Self>) {
        for (i, input) in self.three_body_inputs[..3].iter().enumerate() {
            let infinite = three_body::is_infinite(&input.read(cx).value());
            let text = if i == particle && !infinite {
                three_body::INFINITE
            } else if infinite {
                ""
            } else {
                continue;
            };
            input.update(cx, |input, cx| input.set_value(text, window, cx));
        }
        self.error = None;
        cx.notify();
    }

    fn start_convergence(&mut self, model: Model, window: &mut Window, cx: &mut Context<Self>) {
        let settings = match model {
            Model::TwoBody => TwoBody::parse(&std::array::from_fn(|i| {
                self.two_body_inputs[i].read(cx).value().to_string()
            }))
            .map(Settings::TwoBody),
            Model::ThreeBody => {
                three_body::Settings::parse(&self.three_body_values(cx), self.symmetric.as_ref())
                    .map(Settings::ThreeBody)
            }
        };
        match settings {
            Ok(settings) => self.convergence_job(Job::Run(settings.into()), window, cx),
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
        let model = job.model();
        let view = &mut active.convergence[model as usize];
        let previous = view.result.clone();
        let original_only = view.refinement.is_none() && view.refinement_error.is_none();
        view.forget_check();
        let label = match (&job, model) {
            (Job::Run(_), Model::TwoBody) => "2체 수렴 검증 중…",
            (Job::Verify(_), Model::TwoBody) => "2체 수렴 결과 재검산 중…",
            (Job::Run(_), Model::ThreeBody) => "3체 수렴 검증 중… 1분쯤 걸릴 수 있습니다",
            (Job::Verify(_), Model::ThreeBody) => "3체 수렴 결과 재검산 중… 1분쯤 걸릴 수 있습니다",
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
                let threshold = match (&result, previous.as_deref()) {
                    (Ok(Outcome::Checked(Check::Exact | Check::WithinRounding)), Some(source))
                        if original_only =>
                    {
                        dissociation::after_check(&tool, &folder, source, None)
                    }
                    _ => None,
                };
                // Show a file that was saved even if the response was not usable.
                let saved = result
                    .is_err()
                    .then(|| ConvergenceStudy::open(model, &folder, &question));
                (result, saved, threshold)
            },
            move |this, (result, saved, threshold), _, _, _| {
                let Some(active) = &mut this.active else {
                    return;
                };
                let view = &mut active.convergence[model as usize];
                match result {
                    Ok(Outcome::Saved(result)) => {
                        view.result = Some(Arc::from(result));
                        view.expanded = None;
                    }
                    Ok(Outcome::Checked(check)) => {
                        view.check = Some(check);
                        view.dissociation = threshold;
                    }
                    Err(error) => {
                        if let Some(saved) = saved {
                            *view = saved;
                        }
                        this.error = Some(format!("{error:#}"));
                    }
                }
            },
        );
    }

    /// Start another study from these conditions. The saved one stays as it is.
    fn revise_convergence(
        &mut self,
        model: Model,
        range: Option<(f64, f64)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(active) = &self.active else { return };
        let Some(result) = &active.convergence[model as usize].result else {
            return;
        };
        let mut values = result.input.values();
        if let Some((min, max)) = range {
            let start = match model {
                Model::TwoBody => 6,
                Model::ThreeBody => three_body::FIRST_SHARED,
            };
            values[start] = min.to_string();
            values[start + 1] = max.to_string();
        }
        self.carried = Some((model, values));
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

    pub(super) fn carried_text(&self) -> Option<String> {
        self.carried.as_ref().map(|(model, _)| format!(
            "{} 조건을 이어받습니다. 빈 폴더를 정해 연구를 만든 뒤 조건을 고치고 시작하세요. 기존 연구는 바뀌지 않습니다.",
            model.name()
        ))
    }

    /// Leaving the new study form also drops what it copied.
    pub(super) fn drop_carried(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.carried.take().is_some() {
            for input in [&self.question, &self.hypothesis, &self.destination] {
                input.update(cx, |input, cx| input.set_value("", window, cx));
            }
        }
    }

    pub(super) fn convergence_form(
        &self,
        model: Model,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let t = self.tokens;
        let problem = model.tool_problem(self.tool());
        let locked = self.busy.is_some() || problem.is_some();
        let (id, label) = match model {
            Model::TwoBody => ("begin-two-body", "2체 수렴 검증 시작"),
            Model::ThreeBody => ("begin-three-body", "3체 수렴 검증 시작"),
        };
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
                "ħ = 1인 값만 사용하세요. 빈 양식에는 JSON의 조건만 불러올 수 있습니다. 단위는 변환하지 않습니다. 확인 후 시작하세요.",
            ))
            .child(self.picker("read-convergence-input", "조건 JSON 불러오기", Pick::Conditions(model),
                ButtonVariant::Outline, cx).disabled(locked || !self.empty_conditions(model, cx)))
            .child(self.queue_controls(model, window, cx))
            .map(|form| match model {
                Model::TwoBody => {
                    let fields: Vec<_> = FIELDS
                        .iter()
                        .zip(&self.two_body_inputs)
                        .map(|((id, label, _), input)| (*id, *label, input))
                        .collect();
                    form.children(fields.chunks(2).map(|row| self.field_row(row, window, cx)))
                }
                Model::ThreeBody => self.three_body_fields(form, window, cx),
            })
            .child(
                self.button(id, label, ButtonVariant::Primary)
                    .disabled(locked)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.start_convergence(model, window, cx)
                    })),
            )
    }

    fn queue_controls(&self, model: Model, window: &Window, cx: &Context<Self>) -> Div {
        let available = self.tool().is_some_and(|t| t.queue_sha256.is_some());
        let off = self.busy.is_some() || !available;
        let t = self.tokens;
        div().flex().flex_col().gap_2().p_3().rounded(t.radius)
            .border_1().border_color(t.border)
            .child(div().font_weight(FontWeight::SEMIBOLD).child("여러 조건을 한 표로 검산"))
            .child(hint(t, if available {
                "선택한 폴더의 model.json과 inputs 안의 조건 JSON만 씁니다. 실행 후 한 번 더 재현해 새 원고를 엽니다. 입력 중인 양식과 기존 원고는 유지합니다."
            } else {
                "묶음 검산에는 basis_queue.py가 있는 로컬 Think Tank를 선택하세요."
            }))
            .child(hint(t, "시간은 묶음 전체의 추가 검산에만 적용합니다. 한도를 넘긴 계산은 끝까지 비용에 포함하고 새 값을 채택하지 않습니다."))
            .child(self.field_row(&[("queue-budget", "추가 검산 예산(초)", &self.queue_seconds)], window, cx))
            .child(hint(t, "새 묶음의 추가 검산 순서"))
            .child(div().id("queue-order").role(Role::RadioGroup).aria_label("추가 검산 순서")
                .flex().flex_wrap().gap_1().children([
                    ("queue-rate", "회귀순", Order::Rate),
                    ("queue-change", "변화량순", Order::Change),
                    ("queue-input", "입력순", Order::Input),
                ].map(|(id, label, order)| {
                    let selected = self.queue_order == order;
                    self.button(id, label, ButtonVariant::Outline)
                        .current(selected).disabled(off)
                        .when(selected, |b| b.bg(self.palette().highlight).border_color(t.accent).text_color(t.accent))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.queue_order = order;
                            cx.notify();
                        }))
                })))
            .child(hint(t, match self.queue_order {
                Order::Rate => "초당 더 맞힐 것으로 예측한 물리량 수가 많은 순서입니다.",
                Order::Change => "보류한 값이 허용 오차에 비해 크게 변한 순서입니다.",
                Order::Input => "검산 후보를 입력 파일 이름순으로 처리합니다.",
            }))
            .child(self.picker("queue-run", "폴더 선택 후 실행", Pick::Queue(model,false),
                    ButtonVariant::Outline,cx).disabled(off))
            .child(hint(t, "재현은 기록된 순서와 시간을 사용하며 별도로 계산 시간이 듭니다."))
            .child(self.picker("queue-verify", "기존 묶음 재현", Pick::Queue(model,true),
                    ButtonVariant::Outline,cx).disabled(off))
    }

    pub(super) fn check_queue(
        &mut self,
        model: Model,
        folder: PathBuf,
        verify: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(active) = &self.active else { return };
        let Some(tool) = active.tool.clone() else {
            return;
        };
        let project = active.folder.clone();
        let limit = if verify {
            None
        } else {
            match crate::convergence::queue::seconds(&self.queue_seconds.read(cx).value()) {
                Ok(value) => Some((value, self.queue_order)),
                Err(error) => {
                    self.error = Some(error.to_string());
                    return;
                }
            }
        };
        self.run_stage(
            if verify {
                "저장한 묶음을 다시 검산하는 중…"
            } else {
                "묶음 계산과 원고 표 재현 중…"
            },
            verify,
            window,
            cx,
            move || {
                crate::convergence::queue::verified_table(&tool, &project, &folder, model, limit)
            },
            |this, result, _, _, cx| this.open_checked_draft(result, cx),
        );
    }

    fn field_row(
        &self,
        row: &[(&'static str, &'static str, &Entity<InputState>)],
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        div()
            .flex()
            .gap_2()
            .children(row.iter().map(|(id, label, input)| {
                div()
                    .flex_1()
                    .min_w_0()
                    .child(self.tokens.field(id, label, input, window, cx))
            }))
    }

    /// Masses, then one group per pair, then the conditions of the calculation.
    fn three_body_fields(&self, form: Div, window: &Window, cx: &Context<Self>) -> Div {
        const INFINITE_BUTTONS: [(&str, &str); 3] = [
            ("three-infinite1", "입자 1 질량을 무한대로"),
            ("three-infinite2", "입자 2 질량을 무한대로"),
            ("three-infinite3", "입자 3 질량을 무한대로"),
        ];
        let t = self.tokens;
        let title = |text: &'static str| div().font_weight(FontWeight::SEMIBOLD).child(text);
        let fields: Vec<_> = three_body::FIELDS
            .iter()
            .zip(&self.three_body_inputs)
            .map(|((id, label, ..), input)| (*id, *label, input))
            .collect();
        let masses = fields[..3].iter().enumerate().map(|(i, field)| {
            let infinite = three_body::is_infinite(&field.2.read(cx).value());
            let (id, name) = INFINITE_BUTTONS[i];
            div()
                .flex()
                .items_end()
                .gap_2()
                .child(
                    self.field_row(std::slice::from_ref(field), window, cx)
                        .flex_1()
                        .min_w_0(),
                )
                .child(
                    ButtonVariant::Outline
                        .apply(Button::new(id), self.palette())
                        .accessibility_label(name)
                        .disabled(self.busy.is_some())
                        .current(infinite)
                        .flex_none()
                        // The height of the field beside it.
                        .h(px(40.))
                        .when(infinite, |b| {
                            b.bg(self.palette().highlight)
                                .border_color(t.accent)
                                .text_color(t.accent)
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.toggle_infinite(i, window, cx)
                        }))
                        .child("무한대"),
                )
        });
        let pairs = three_body::PAIRS.iter().map(|(name, first)| {
            div()
                .flex()
                .flex_col()
                .gap_2()
                .pt_2()
                .border_t_1()
                .border_color(t.border)
                .child(title(name))
                .child(self.field_row(&fields[*first..first + 3], window, cx))
        });
        form.child(title("질량"))
            .child(hint(
                t,
                "아주 무거워 움직이지 않는다고 볼 입자가 있으면 '무한대'를 누르세요. 예를 들어 원자핵입니다. 한 입자만 고를 수 있고, 다시 누르면 풀립니다.",
            ))
            .children(masses)
            .child(title("쌍마다 퍼텐셜 계수"))
            .child(hint(
                t,
                "V(r) = a/r + b·r + c·r²에서 1/r, r, r²에 곱할 값입니다. 비우면 0입니다.",
            ))
            .children(pairs)
            .child(
                title("계산 조건")
                    .pt_2()
                    .border_t_1()
                    .border_color(t.border),
            )
            .children(
                fields[three_body::FIRST_SHARED..]
                    .chunks(2)
                    .map(|row| self.field_row(row, window, cx)),
            )
            .child(hint(
                t,
                if self.tool().is_some_and(|tool| tool.fast_three_body_sha256.is_some()) {
                    "선택한 Think Tank의 3체 가속 모듈로 행렬을 계산합니다. 재검산에도 같은 모듈이 필요합니다."
                } else {
                    "보통 몇 초 걸립니다. 최대 기저를 크게 하면 1분쯤 걸릴 수 있습니다."
                },
            ))
            .children(
                self.identical_problem(cx)
                    .map(|problem| self.symmetry_choice(problem, cx)),
            )
    }

    /// Never preselected. The choice is dropped when the problem changes.
    fn symmetry_choice(&self, problem: three_body::Problem, cx: &Context<Self>) -> Div {
        let t = self.tokens;
        let confirmed = self.symmetric.as_ref() == Some(&problem);
        let label = if confirmed {
            "대칭 상태로 확인함 · 취소"
        } else {
            "대칭 상태가 맞습니다"
        };
        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_2()
            .rounded(t.radius)
            .border_1()
            .border_color(if confirmed {
                t.accent
            } else {
                self.palette().error
            })
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("세 입자가 모두 같습니다"),
            )
            .child(hint(
                t,
                "이 계산은 입자를 서로 바꿔도 그대로인 공간 상태만 다룹니다. 스핀이 없는 같은 보손 셋에는 맞지만, 스핀 1/2인 같은 입자 셋에는 맞지 않습니다. 다루려는 문제에 맞을 때만 선택하세요.",
            ))
            .child(
                self.button("three-symmetric", label, ButtonVariant::Outline)
                    .current(confirmed)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.symmetric = (!confirmed).then(|| problem.clone());
                        this.error = None;
                        cx.notify();
                    })),
            )
    }

    /// One panel for each saved judgment. A folder can hold both.
    pub(super) fn convergence_controls(&self, active: &OpenStudy, cx: &Context<Self>) -> Div {
        let t = self.tokens;
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap_3()
            .children(
                active
                    .convergence
                    .iter()
                    .filter(|study| study.has_record())
                    .map(|study| self.saved_controls(study, active.tool.as_ref(), cx)),
            )
            // The numerical panel below shows the tool when it is present.
            .when(!active.auto.has_record(), |v| {
                v.child(t.panel().flex_none().p_4().child(self.tool_choice(cx)))
            })
    }

    fn saved_controls(
        &self,
        view: &ConvergenceStudy,
        tool: Option<&Tool>,
        cx: &Context<Self>,
    ) -> Div {
        let t = self.tokens;
        let model = view.model;
        let panel = t
            .panel()
            .flex_none()
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(div().font_weight(FontWeight::SEMIBOLD).child(model.name()));
        let Some(result) = &view.result else {
            return panel.child("수렴 결과 확인 필요").child(hint(
                t,
                format!("{}을 확인한 뒤 새로고침하세요. 이 파일은 덮어쓰지 않습니다. 다시 계산하려면 새 연구를 만드세요.", model.file()),
            ));
        };
        let (verify, revise) = match model {
            Model::TwoBody => ("verify-two-body", "revise-two-body"),
            Model::ThreeBody => ("verify-three-body", "revise-three-body"),
        };
        let problem = model.tool_problem(tool);
        panel
            .child(
                self.button(verify, "같은 조건으로 재검산", ButtonVariant::Outline)
                    .disabled(self.busy.is_some() || problem.is_some())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.convergence_job(Job::Verify(model), window, cx)
                    })),
            )
            .children(view.check.map(|check| {
                let text = hint(t, check_text(model, check, &result.environment()));
                if matches!(check, Check::Exact | Check::WithinRounding) {
                    text.text_color(t.accent)
                } else {
                    text
                }
            }))
            .children(problem.map(|text| hint(t, text)))
            .child(
                self.button(revise, "조건을 바꿔 새 연구", ButtonVariant::Outline)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.revise_convergence(model, None, window, cx)
                    })),
            )
            .child(hint(
                t,
                "저장된 결과는 덮어쓰지 않습니다. 새 연구에 현재 조건을 옮겨 고칠 수 있습니다.",
            ))
            .child(self.refinement_controls(view, result, tool, cx))
            .child(self.selection_controls(view, tool, cx))
    }

    pub(super) fn convergence_guide(&self, model: Model) -> Div {
        let t = self.tokens;
        if model == Model::ThreeBody {
            let title =
                |text: &'static str| div().mt_2().font_weight(FontWeight::SEMIBOLD).child(text);
            return t
                .panel()
                .p_4()
                .flex_none()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("3체 바닥상태의 에너지와 거리 수렴 검증"),
                )
                .child("쌍마다 V(r) = a/r + b·r + c·r² 퍼텐셜을 쓰는 세 입자의 바닥상태(L = 0)를 가우스 기저로 계산합니다. 기저 수, 폭 범위, 난수를 바꿔 에너지와 세 거리를 따로 판정합니다. 외부 AI나 네트워크로 보내는 내용은 없습니다.")
                .child(title("묶인 상태인지는 따로 확인"))
                .child("재검산하면 한 입자가 떠난 뒤 남는 쌍의 에너지와 비교합니다. 쿨롱·조화 모형은 해리 문턱을 계산할 수 있습니다. 선형 항이나 혼합 항이 있는 쌍은 따로 확인하세요.")
                .child(title("같은 입자"))
                .child("질량과 퍼텐셜이 같은 두 입자는 서로 바꿔도 그대로인 공간 상태로 가정하고 결과에 표시합니다. 스핀 1/2이면 스핀 단일항입니다. 세 입자가 모두 같으면 이 가정이 맞는지 직접 확인해야 시작할 수 있습니다.")
                .child(title("조건 정하기"))
                .child("최소 폭은 예상 거리보다 충분히 작게, 최대 폭은 크게 정하세요. 최대 폭이 최소 폭의 2배보다 작으면 반올림에 민감해집니다. 거리 허용치는 세 거리에 똑같이 적용합니다. 허용치는 결과를 보기 전에 정하세요.")
                .child(hint(t, "결과는 three-body-convergence.json에 한 번 저장하며 덮어쓰지 않습니다. 스핀에 의존하는 힘, 들뜬 상태, 상대론적 운동은 다루지 않습니다."));
        }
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
            .child(hint(t, "결과는 convergence.json에 한 번 저장하며 덮어쓰지 않습니다. 스핀, 높은 부분파, 상대론적 운동은 다루지 않습니다. 세 입자는 3체 수렴 검증을 쓰세요."))
    }

    pub(super) fn convergence_results(
        &self,
        view: &ConvergenceStudy,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let t = self.tokens;
        let panel = || t.panel().p_4().flex_none().flex().flex_col().gap_2();
        let title = || {
            let label = if view.refinement.is_some() {
                format!("{}  ·  초기 결과", view.model.name())
            } else {
                view.model.name().to_owned()
            };
            div().font_weight(FontWeight::SEMIBOLD).child(label)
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
                        format!("계산 {} / {}회", result.solves(), result.budget()),
                    )),
            )
            .child(hint(
                t,
                "추정 오차는 참값이 그 안에 있음을 보장하지 않습니다.",
            ))
            .children(result.symmetry.as_ref().map(|symmetry| {
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_2()
                    .rounded(t.radius)
                    .border_1()
                    .border_color(t.accent)
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .child("에너지가 수렴해도 세 입자가 묶인 상태라는 뜻은 아닙니다."),
                    )
                    .child(format!("교환 대칭  ·  {}", symmetry.assumption))
            }))
            .child(hint(t, format!("입력  ·  {}", result.input.summary())))
            .when(result.accelerated(), |panel| {
                panel.child(hint(
                    t,
                    "3체 가속 모듈 사용 · 재검산은 같은 빌드로 진행합니다.",
                ))
            });
        Some(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap_3()
                .child(summary)
                .children(view.dissociation.as_ref().map(|info| {
                    let stage = view.refinement.as_ref().map_or(0, |f|f.report.selected);
                    let panel = panel().child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("해리 문턱 대조  ·  {}",refinement::stage(stage))),
                    );
                    match info {
                        Ok(check) => panel
                            .child(check.head)
                            .when(!check.numbers.is_empty(), |p| {
                                p.child(div().text_color(t.accent).font_weight(FontWeight::MEDIUM).child(check.numbers.clone()))
                            })
                            .child(hint(t, check.channels.clone()))
                            .when_some(check.literature.as_ref(), |panel, lit| {
                                panel.child(div().mt_2().font_weight(FontWeight::SEMIBOLD)
                                    .child(format!("{} 문헌값 대조  ·  원자 단위",lit.ion)))
                                    .children(lit.rows().map(|(name,reference,diff,check)| {
                                        div().text_sm().child(format!("{name}  {reference}  ·  절대 차이 {diff}  ·  허용치 {check}"))
                                    }))
                                    .child(hint(t,"Frolov 표 I·III, Drake 표 11.6과 대조했습니다. 기존 수렴 판정은 유지합니다."))
                            }),
                        Err(message) => {
                            panel.child(hint(t, format!("대조하지 못했습니다. {message}")))
                        }
                    }
                }))
                .children(
                    view.refinement
                        .as_ref()
                        .map(|f| self.refinement_results(view, result, &f.report, cx)),
                )
                .children(
                    view.comparison
                        .as_ref()
                        .map(|comparison| self.selection_results(view, result, comparison, cx)),
                )
                .children(
                    result
                        .quantities
                        .iter()
                        .enumerate()
                        .map(|(i, q)| self.quantity_card(result, i, q, view, cx)),
                )
                .child(
                    panel()
                        .child(hint(t, format!("해석의 한계  ·  {}", result.limitations)))
                        .child(hint(
                            t,
                            format!("{}  ·  {}", result.environment(), sources.join("  ·  ")),
                        )),
                ),
        )
    }

    fn quantity_card(
        &self,
        result: &Convergence,
        index: usize,
        q: &Quantity,
        view: &ConvergenceStudy,
        cx: &Context<Self>,
    ) -> Div {
        let t = self.tokens;
        let model = view.model;
        let color = match q.verdict {
            Verdict::Inconclusive => t.ink,
            Verdict::NotConverged => self.palette().error,
            Verdict::Converged => t.accent,
        };
        let open = view.expanded == Some(index);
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
                            .apply(Button::new((model.file(), index)), self.palette())
                            .accessibility_label(format!("{} {action}", q.label))
                            .flex_none()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(active) = &mut this.active {
                                    let expanded = &mut active.convergence[model as usize].expanded;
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
        let result = Convergence::open(Model::TwoBody, &dir, "질문")
            .unwrap()
            .unwrap();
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
    fn a_verification_never_calls_an_open_question_wrong() {
        let text = |check| check_text(Model::ThreeBody, check, "환경");
        assert!(text(Check::Exact).starts_with("재검산 일치"));
        for (check, start) in [
            (Check::WithinRounding, "반올림 범위에서 일치"),
            (Check::Unconfirmed, "확인하지 못했습니다"),
            (Check::OtherCode, "재검산하지 않았습니다"),
        ] {
            let text = text(check);
            assert!(text.starts_with(start) && text.contains("저장한 환경은 환경"));
        }
        assert!(text(Check::Unconfirmed).contains("틀렸다는 뜻은 아니"));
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
        assert!(!open().has_convergence());
        fs::write(dir.join("convergence.json"), "{").unwrap();
        let study = open();
        assert!(study.convergence[0].read_error.is_some());
        assert!(!study.convergence[1].has_record());
        assert!(study.auto.state().is_some());
        fs::remove_dir_all(dir).unwrap();
    }
}

/// Click through the real window. It is created hidden and never shown or
/// activated. Other systems cannot open one on a test thread.
#[cfg(all(test, windows))]
mod window_tests {
    use super::*;
    use crate::{
        convergence::selection::Action as Compare,
        convergence::tests::{sample, three_body_sample},
        research::tests::test_folder,
        ui,
    };
    use anyhow::{bail, ensure};
    use gpui::{
        AnyWindowHandle, AsyncApp, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
        Pixels, PlatformInput, ScrollDelta, ScrollEvent, point,
    };
    use serde_json::json;
    use std::{cell::RefCell, fs, rc::Rc, time::Duration};

    const QUESTION: &str = "질문";
    const VERIFYING: Option<&str> = Some("2체 수렴 결과 재검산 중…");
    const RUNNING: Option<&str> = Some("2체 수렴 검증 중…");
    const VERIFYING_THREE: Option<&str> = Some("3체 수렴 결과 재검산 중… 1분쯤 걸릴 수 있습니다");
    const RUNNING_THREE: Option<&str> = Some("3체 수렴 검증 중… 1분쯤 걸릴 수 있습니다");

    use crate::test_window::HiddenHandle;

    struct Hidden {
        window: AnyWindowHandle,
        view: Entity<ResearchWindow>,
        cx: AsyncApp,
        handle: HiddenHandle,
        /// The size last asked for. Windows makes it smaller on a small screen.
        asked: (f32, f32),
    }

    /// Where to look for a button. Each column passes no other button that
    /// could be reached before the wanted one.
    enum Look {
        SidebarDown,
        SidebarUp,
        // The journal's initial verify button is above an explanatory note. On
        // tall views neither it nor the note necessarily reaches the bottom.
        JournalVerify,
        /// The first button above the start button, at the right. The form is
        /// scrolled back when that button is above the visible part.
        AboveStart,
        /// Distance from the right edge of the new study form.
        FormUp(f32),
        /// To the left, starting beside the button that opens a folder dialog.
        ToolbarLeft,
    }

    impl Hidden {
        fn read<T>(&self, read: impl FnOnce(&ResearchWindow, &App) -> T) -> T {
            self.cx.read_entity(&self.view, read)
        }

        fn update<T>(
            &mut self,
            update: impl FnOnce(&mut ResearchWindow, &mut Window, &mut Context<ResearchWindow>) -> T,
        ) -> Result<T> {
            let view = self.view.clone();
            self.window.update(&mut self.cx, |_, window, cx| {
                view.update(cx, |view, cx| update(view, window, cx))
            })
        }

        /// A hidden window has no size yet. `Window::resize` could activate it.
        fn size(&mut self, width: f32, height: f32) -> Result<()> {
            self.asked = (width, height);
            let scale = self
                .window
                .update(&mut self.cx, |_, window, _| window.scale_factor())?;
            self.handle.size(scale, width, height)
        }

        /// Draw first, so that the event meets the current layout.
        fn send(&mut self, event: PlatformInput) -> Result<()> {
            self.window.update(&mut self.cx, |_, window, cx| {
                window.draw(cx).clear(cx);
                window.dispatch_event(event, cx);
            })
        }

        /// Choices that a button can change without starting a job.
        fn choices(&self) -> (bool, [String; 3], Engine) {
            self.read(|view, cx| {
                let masses =
                    std::array::from_fn(|i| view.three_body_inputs[i].read(cx).value().to_string());
                (view.symmetric.is_some(), masses, view.agent)
            })
        }

        fn state(&self) -> (bool, Option<&'static str>, Option<String>) {
            self.read(|view, _| (view.creating, view.busy, view.error.clone()))
        }

        fn scroll(&mut self, x: f32, y: f32, distance: f32) -> Result<()> {
            self.send(PlatformInput::Scroll(ScrollEvent {
                position: point(px(x), px(y)),
                delta: ScrollDelta::Pixels(point(px(0.), px(distance))),
                ..Default::default()
            }))
        }

        /// Click along one line until the window reacts.
        fn press(&mut self, look: Look) -> Result<()> {
            let size = self
                .window
                .update(&mut self.cx, |_, window, _| window.viewport_size())?;
            let (width, height) = (f32::from(size.width), f32::from(size.height));
            let rows = |x: f32| (66..height as i32).step_by(12).map(move |y| (x, y as f32));
            // After scrolling to the end. Never reach the buttons above the inputs.
            const LAST_BUTTON: usize = 9;
            // The lowest mass is about 950 px above the end of the form. Stop
            // before the button above the masses, which opens a folder dialog.
            const FORM_BUTTONS: f32 = 1050.;
            let points: Vec<_> = match look {
                // Do not scan as far as the optional comparison actions.
                Look::SidebarDown => rows(60.).take(15).collect(),
                Look::SidebarUp => rows(60.).rev().take(LAST_BUTTON).collect(),
                Look::JournalVerify => rows(60.).rev().collect(),
                // The start button begins 62 px above the lower edge.
                Look::AboveStart => rows(250.)
                    .rev()
                    .skip(6)
                    .filter(|(_, y)| height - y < FORM_BUTTONS)
                    .collect(),
                Look::FormUp(inset) => rows(width.min(718.) / 2. + width / 2. - 48. - inset)
                    .rev()
                    .take(LAST_BUTTON)
                    .collect(),
                Look::ToolbarLeft => (0..12)
                    .map(|i| (width - 130. - 10. * i as f32, 27.))
                    .collect(),
            };
            if matches!(
                look,
                Look::SidebarUp | Look::JournalVerify | Look::AboveStart | Look::FormUp(_)
            ) {
                self.scroll(points[0].0, height / 2., -9999.)?;
            }
            if self.click(points)? {
                return Ok(());
            }
            // Pages overlap, so a button at an edge is whole on one of them.
            let page = height - 120.;
            let mut hidden = page;
            while matches!(look, Look::AboveStart) && hidden + 60. < FORM_BUTTONS {
                self.scroll(250., height / 2., page)?;
                let points = rows(250.).rev();
                let points = points.filter(|(_, y)| hidden + height - y < FORM_BUTTONS);
                if self.click(points.collect())? {
                    return Ok(());
                }
                hidden += page;
            }
            bail!(
                "no button reacted. The window was asked to be {:?} and shows {width} × {height}",
                self.asked
            )
        }

        /// Whether the window reacted to a click on one of the points.
        fn click(&mut self, points: Vec<(f32, f32)>) -> Result<bool> {
            let before = (self.state(), self.choices());
            for (x, y) in points {
                let position = point::<Pixels>(px(x), px(y));
                self.send(PlatformInput::MouseMove(MouseMoveEvent {
                    position,
                    ..Default::default()
                }))?;
                self.send(PlatformInput::MouseDown(MouseDownEvent {
                    button: MouseButton::Left,
                    position,
                    click_count: 1,
                    ..Default::default()
                }))?;
                self.send(PlatformInput::MouseUp(MouseUpEvent {
                    button: MouseButton::Left,
                    position,
                    click_count: 1,
                    ..Default::default()
                }))?;
                if (self.state(), self.choices()) != before {
                    return Ok(true);
                }
            }
            Ok(false)
        }

        /// Click a button that starts a job, check which one, and wait for it.
        async fn job(&mut self, look: Look, label: Option<&str>) -> Result<()> {
            self.press(look)?;
            let state = self.state();
            ensure!(state.1 == label, "unexpected reaction: {state:?}");
            self.settle().await
        }

        async fn settle(&mut self) -> Result<()> {
            for _ in 0..6000 {
                if self.state().1.is_none() {
                    return Ok(());
                }
                self.cx
                    .background_executor()
                    .timer(Duration::from_millis(20))
                    .await;
            }
            bail!("the job did not finish")
        }

        fn conditions(&self, model: Model) -> Conditions {
            self.read(|view, cx| {
                let inputs = view.inputs(model).iter();
                let values = inputs.map(|input| input.read(cx).value().to_string());
                (model, values.collect())
            })
        }

        fn check(&self, model: Model) -> Option<Check> {
            self.read(|view, _| view.active.as_ref().unwrap().convergence[model as usize].check)
        }

        fn question(&self) -> [String; 3] {
            self.read(|view, cx| {
                [&view.question, &view.hypothesis, &view.destination]
                    .map(|input| input.read(cx).value().to_string())
            })
        }

        /// Open the form of the model with these conditions.
        fn fill(&mut self, values: Conditions) -> Result<()> {
            self.update(|view, window, cx| {
                view.set_conditions(Some(values), window, cx);
                cx.notify();
            })
        }

        /// Revise, cancel, then start an ordinary new study.
        fn revise_and_cancel(&mut self, expected: &Conditions) -> Result<()> {
            self.press(Look::SidebarDown)?;
            ensure!(self.state() == (true, None, None), "not the new study form");
            ensure!(self.read(|view, _| view.carried.as_ref() == Some(expected)));
            let start = match expected.0 {
                Model::TwoBody => "2체 수렴 검증 조건을 이어받습니다",
                Model::ThreeBody => "3체 수렴 검증 조건을 이어받습니다",
            };
            let notice = self.read(|view, _| view.carried_text());
            ensure!(
                notice.as_ref().is_some_and(|text| text.starts_with(start)),
                "{notice:?}"
            );
            ensure!(
                self.question() == [QUESTION, "가설", ""],
                "question not copied"
            );
            self.press(Look::FormUp(150.))?;
            ensure!(self.state() == (false, None, None), "not cancelled");
            ensure!(self.read(|view, _| view.active.as_ref().unwrap().has_convergence()));
            self.press(Look::ToolbarLeft)?;
            ensure!(self.state() == (true, None, None), "not the new study form");
            ensure!(
                self.read(|view, _| view.carried.is_none() && view.carried_text().is_none()),
                "conditions kept"
            );
            ensure!(self.question() == ["", "", ""], "question kept");
            Ok(())
        }
    }

    fn hidden(folder: PathBuf, test: impl AsyncFnOnce(&mut Hidden) -> Result<()> + 'static) {
        // Unique, to find the handle of this window.
        let title = folder.display().to_string();
        let outcome = Rc::new(RefCell::new(None));
        let result = outcome.clone();
        gpui_platform::application().run(move |cx| {
            gpui_deck::init(cx);
            ui::preset::register_fonts(cx);
            let tokens = ui::preset::selected().tokens(false);
            let window = cx.open_window(
                WindowOptions {
                    titlebar: Some(TitlebarOptions {
                        title: Some(title.clone().into()),
                        ..Default::default()
                    }),
                    show: false,
                    focus: false,
                    ..Default::default()
                },
                move |window, cx| {
                    let research =
                        cx.new(|cx| ResearchWindow::new(tokens, Some(folder), window, cx));
                    cx.new(|cx| Root::new(research, window, cx).font_family(tokens.font))
                },
            );
            cx.spawn(async move |cx| {
                // Report errors after the loop. A panic inside it would abort.
                let run = async {
                    let window = window.await?;
                    let view = window
                        .read_with(cx, |root, _| root.view().clone())?
                        .downcast::<ResearchWindow>()
                        .ok()
                        .context("research view")?;
                    let mut hidden = Hidden {
                        window: window.into(),
                        view,
                        cx: cx.clone(),
                        handle: HiddenHandle::find(&title)?,
                        asked: (0., 0.),
                    };
                    hidden.size(1200., 560.)?;
                    hidden.settle().await?;
                    test(&mut hidden).await?;
                    ensure!(!hidden.handle.is_visible(), "the window was shown");
                    Ok(())
                };
                *result.borrow_mut() = Some(run.await);
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
        let outcome = outcome.borrow_mut().take();
        outcome.expect("the test did not finish").unwrap();
    }

    fn study(folder: &Path) {
        fs::create_dir_all(folder).unwrap();
        fs::write(
            folder.join("research.json"),
            json!({"schema_version": 1, "question": QUESTION, "hypothesis": "가설",
                   "status": "ready", "runs": []})
            .to_string(),
        )
        .unwrap();
    }

    fn tool(root: PathBuf) -> Tool {
        fs::create_dir_all(root.join("scripts")).unwrap();
        for name in [
            "research.py",
            "convergence.py",
            "_two_body.py",
            "three_body_convergence.py",
            "_three_body.py",
        ] {
            fs::write(root.join("scripts").join(name), "").unwrap();
        }
        Tool::select(root).unwrap()
    }

    fn conditions<const N: usize>(model: Model, values: [&str; N]) -> Conditions {
        (model, values.map(str::to_owned).to_vec())
    }

    /// A different value for each field, so that a changed order is noticed.
    fn distinct(model: Model) -> (serde_json::Value, Conditions) {
        if model == Model::ThreeBody {
            let mut data = three_body_sample();
            let term = |a: f64, b: f64, c: f64| json!({"inverse": a, "linear": b, "square": c});
            data["symmetry"]["identical_particles"] = json!([]);
            data["input"] = json!({
                "problem": {"masses": [0.7, null, 1.3], "potentials": {
                    "12": term(-0.1, 0.2, 0.3), "13": term(-0.4, 0.5, 0.6), "23": term(-0.8, 0.9, 1.1)}},
                "spatially_symmetric": false, "r_min": 0.05, "r_max": 12.0,
                "tolerance": {"energy": 0.004, "distance": 0.02},
                "units": {"energy": "GeV", "distance": "GeV⁻¹"},
                "settings": {"max_basis": 90, "seed": 5}});
            let values = [
                "0.7",
                "무한대",
                "1.3",
                "-0.1",
                "0.2",
                "0.3",
                "-0.4",
                "0.5",
                "0.6",
                "-0.8",
                "0.9",
                "1.1",
                "0.05",
                "12.0",
                "0.004",
                "0.02",
                "GeV",
                "GeV⁻¹",
                "90",
                "5",
            ];
            return (data, conditions(model, values));
        }
        let mut data = sample();
        data["input"] = json!({
            "problem": {"mu": 0.7, "inverse": -0.5, "linear": 0.2, "square": 0.1, "level": 2},
            "r_min": 0.3, "r_max": 5.0, "tolerance": {"energy": 0.01, "rms_radius": 0.02},
            "units": {"energy": "GeV", "rms_radius": "GeV⁻¹"}, "settings": {"max_basis": 24}});
        let values = [
            "0.7", "2", "-0.5", "0.2", "0.1", "24", "0.3", "5.0", "0.01", "0.02", "GeV", "GeV⁻¹",
        ];
        (data, conditions(model, values))
    }

    fn revises_only_the_new_study(model: Model, verifying: Option<&'static str>) {
        let dir = test_folder("window-revise");
        let folder = dir.join("study");
        study(&folder);
        let (data, expected) = distinct(model);
        let (file, data) = (folder.join(model.file()), data.to_string());
        fs::write(&file, &data).unwrap();
        let tool = tool(dir.join("tool"));
        hidden(folder, async move |w| {
            // Without a tool the first button is disabled and the next reacts.
            w.revise_and_cancel(&expected)?;
            w.update(|view, _, cx| {
                view.creating = false;
                view.active.as_mut().unwrap().tool = Some(tool);
                cx.notify();
            })?;
            w.job(Look::SidebarDown, verifying).await?;
            ensure!(w.state() == (false, None, None));
            ensure!(w.check(model) == Some(Check::OtherCode));
            ensure!(
                fs::read_to_string(&file)? == data,
                "the saved result changed"
            );
            Ok(())
        });
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn conditions_import_keeps_edits_and_does_not_trust_a_stored_confirmation() {
        let folder = test_folder("json-conditions");
        study(&folder);
        let source = folder.join("input.json");
        hidden(folder.clone(), async move |w| {
            for model in Model::ALL {
                let (record, expected) = distinct(model);
                fs::write(&source, record.to_string())?;
                w.fill((model, vec![String::new(); expected.1.len()]))?;
                w.update(|v, win, cx| v.load_conditions(model, &source, win, cx))?;
                ensure!(w.conditions(model) == expected);
                fs::write(&source, b"{}")?;
                w.update(|v, win, cx| v.load_conditions(model, &source, win, cx))?;
                ensure!(w.conditions(model) == expected);
                ensure!(w.state().2.as_deref().is_some_and(|s| s.contains("보존")));
                let mut bad = record["input"].clone();
                bad["r_max"] = json!(-1);
                fs::write(&source, bad.to_string())?;
                ensure!(Settings::read_inputs(model, &source).is_err());
            }
            let (mut identical, _) = distinct(Model::ThreeBody);
            let input = &mut identical["input"];
            input["spatially_symmetric"] = json!(true);
            input["problem"]["masses"] = json!([1.0, 1.0, 1.0]);
            for pair in ["13", "23"] {
                input["problem"]["potentials"][pair] = input["problem"]["potentials"]["12"].clone();
            }
            fs::write(&source, input.to_string())?;
            w.fill((Model::ThreeBody, vec![String::new(); 20]))?;
            w.update(|v, win, cx| v.load_conditions(Model::ThreeBody, &source, win, cx))?;
            ensure!(w.state().2.is_none() && !w.choices().0);
            ensure!(w.read(|v, cx| v.identical_problem(cx).is_some()));
            Ok(())
        });
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn invalid_batch_budget_keeps_unsaved_conditions() {
        let dir = test_folder("window-batch-budget");
        let folder = dir.join("study");
        study(&folder);
        let selected = tool(dir.join("tool"));
        hidden(folder.clone(), async move |w| {
            w.size(890., 560.)?;
            w.update(|v, _, cx| {
                v.active.as_mut().unwrap().tool = Some(selected);
                cx.notify();
            })?;
            for model in Model::ALL {
                let (_, expected) = distinct(model);
                w.fill(expected.clone())?;
                w.update(|v, win, cx| {
                    v.queue_seconds
                        .update(cx, |s, cx| s.set_value("-1", win, cx));
                    v.check_queue(model, folder.clone(), false, win, cx);
                })?;
                ensure!(w.state().1.is_none());
                ensure!(w.state().2.is_some_and(|e| e.contains("초 단위")));
                ensure!(w.conditions(model) == expected);
                ensure!(!folder.join("basis-queue.json").exists());
            }
            Ok(())
        });
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[ignore = "requires CONVERGENCE_RECORDS, a JSON list of local saved result paths"]
    fn local_input_audit() {
        let files: Vec<PathBuf> =
            serde_json::from_str(&std::env::var("CONVERGENCE_RECORDS").unwrap()).unwrap();
        assert!(!files.is_empty());
        let folder = test_folder("local-conditions");
        study(&folder);
        hidden(folder.clone(), async move |w| {
            let mut counts = [[0usize; 3]; 2];
            for file in files {
                let bytes = fs::read(&file)?;
                let row: serde_json::Value = serde_json::from_slice(&bytes)?;
                let saved: Settings = serde_json::from_value(row["input"].clone())?;
                let model = saved.model();
                let n = saved.values().len();
                w.fill((model, vec![String::new(); n]))?;
                w.update(|v, win, cx| v.load_conditions(model, &file, win, cx))?;
                let mut values = w.conditions(model).1;
                let same = |a: &[String]| match &saved {
                    Settings::TwoBody(s) => {
                        TwoBody::parse(a.try_into().unwrap()).as_ref().ok() == Some(s)
                    }
                    Settings::ThreeBody(s) => {
                        three_body::Settings::parse(a.try_into().unwrap(), Some(&s.problem))
                            .as_ref()
                            .ok()
                            == Some(s)
                    }
                };
                ensure!(w.state().2.is_none() && same(&values) && bytes == fs::read(&file)?);
                // Drop each field that the existing blank form can supply unchanged.
                for i in 0..n {
                    let old = std::mem::take(&mut values[i]);
                    if !same(&values) {
                        values[i] = old;
                    }
                }
                ensure!(same(&values));
                let c = &mut counts[model as usize];
                c[0] += 1;
                c[1] += n;
                c[2] += values.iter().filter(|v| !v.is_empty()).count();
            }
            println!("Imported records, fields and non-default fields by body count: {counts:?}");
            Ok(())
        });
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    #[ignore = "requires THINK_TANK_ROOT, POLICY_STUDY and WIDTH_MODEL for an unused local comparison"]
    fn local_policy_comparison() {
        let folder = PathBuf::from(std::env::var_os("POLICY_STUDY").unwrap());
        let path = PathBuf::from(std::env::var_os("WIDTH_MODEL").unwrap());
        let tool = Tool::select(std::env::var_os("THINK_TANK_ROOT").unwrap().into()).unwrap();
        let model = if folder.join(Model::ThreeBody.file()).exists() {
            Model::ThreeBody
        } else {
            Model::TwoBody
        };
        let file = folder.join(model.file());
        let raw = fs::read(&file).unwrap();
        assert!(!folder.join(model.selection_file()).exists());
        hidden(folder, async move |w| {
            w.update(|v, _, cx| {
                v.track = Track::Auto;
                v.active.as_mut().unwrap().tool = Some(tool);
                cx.notify();
            })?;
            w.job(
                Look::SidebarDown,
                if model == Model::TwoBody {
                    VERIFYING
                } else {
                    VERIFYING_THREE
                },
            )
            .await?;
            ensure!(w.check(model) == Some(Check::Exact), "{:?}", w.state());
            for action in [Compare::Policy(path), Compare::Verify] {
                w.update(|v, win, cx| v.compare_ranges(model, action, win, cx))?;
                w.settle().await?;
                ensure!(w.state() == (false, None, None), "{:?}", w.state());
                w.update(|v, _, cx| {
                    let current = &mut v.active.as_mut().unwrap().convergence[model as usize];
                    current.metric = selection::Metric::Elapsed;
                    current.trace = Some(3);
                    cx.notify();
                })?;
                w.window
                    .update(&mut w.cx, |_, win, cx| win.draw(cx).clear(cx))?;
            }
            w.read(|v, _| -> Result<()> {
                let active = v.active.as_ref().unwrap();
                let view = &active.convergence[model as usize];
                let cmp = view.comparison.as_ref().unwrap();
                ensure!(view.comparison_checked && cmp.series().count() == 4);
                let note = view.note(&active.folder, &active.study.question)?;
                ensure!(
                    note.contains("학습 선택")
                        && note.contains("단일 전략")
                        && note.contains("basis_policy.py")
                );
                println!("{}", cmp.policy_summary().unwrap());
                Ok(())
            })?;
            ensure!(fs::read(&file)? == raw);
            Ok(())
        });
    }

    #[test]
    fn saved_conditions_reach_only_the_study_revised_from_them() {
        revises_only_the_new_study(Model::TwoBody, VERIFYING);
    }

    #[test]
    fn saved_three_body_conditions_reach_only_the_study_revised_from_them() {
        revises_only_the_new_study(Model::ThreeBody, VERIFYING_THREE);
    }

    fn start_keeps_an_existing_result(
        model: Model,
        missing: &'static str,
        running: Option<&'static str>,
    ) {
        let dir = test_folder("window-start");
        let folder = dir.join("study");
        study(&folder);
        let tool = tool(dir.join("tool"));
        let (data, values) = distinct(model);
        let (file, data) = (folder.join(model.file()), data.to_string());
        hidden(folder, async move |w| {
            w.update(|view, _, cx| {
                view.track = Track::Auto;
                view.model = Some(model);
                view.active.as_mut().unwrap().tool = Some(tool);
                cx.notify();
            })?;
            w.press(Look::SidebarUp)?;
            let (_, busy, error) = w.state();
            ensure!(busy.is_none() && error.is_some_and(|e| e.contains(missing)));
            // The result appears on disk after the form was opened.
            w.fill(values)?;
            fs::write(&file, &data)?;
            w.job(Look::SidebarUp, running).await?;
            let error = w.state().2.context("the result was overwritten")?;
            ensure!(error.contains("덮어쓰지 않습니다"), "{error}");
            ensure!(w.read(|view, _| view.active.as_ref().unwrap().has_convergence()));
            ensure!(
                fs::read_to_string(&file)? == data,
                "the saved result changed"
            );
            Ok(())
        });
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_start_button_checks_the_inputs_and_keeps_an_existing_result() {
        start_keeps_an_existing_result(Model::TwoBody, "환산질량", RUNNING);
    }

    #[test]
    fn the_three_body_start_button_checks_the_inputs_and_keeps_an_existing_result() {
        start_keeps_an_existing_result(Model::ThreeBody, "입자 1 질량", RUNNING_THREE);
    }

    #[test]
    fn identical_particles_wait_for_a_click_that_does_not_outlive_the_problem() {
        let dir = test_folder("window-identical");
        let folder = dir.join("study");
        study(&folder);
        let tool = tool(dir.join("tool"));
        hidden(folder, async move |w| {
            let same = |mass: &str| {
                let mut values = vec![String::new(); three_body::FIELDS.len()];
                values[..3].fill(mass.into());
                for i in [4, 7, 10] {
                    values[i] = "1".into();
                }
                (12..16).for_each(|i| values[i] = "1".into());
                (Model::ThreeBody, values)
            };
            w.fill(same("1"))?;
            w.update(|view, _, _| view.active.as_mut().unwrap().tool = Some(tool))?;
            ensure!(!w.choices().0, "confirmed in advance");
            w.update(|view, window, cx| {
                view.three_body_inputs[13].update(cx, |i, cx| i.set_value("2", window, cx));
            })?;
            w.press(Look::SidebarUp)?;
            let (_, busy, error) = w.state();
            ensure!(busy.is_none() && error.as_deref() == Some(three_body::CONFIRM_SYMMETRY));
            w.press(Look::AboveStart)?;
            ensure!(w.choices().0, "not confirmed by the click");
            w.press(Look::AboveStart)?;
            ensure!(!w.choices().0, "not withdrawn by the click");
            w.press(Look::AboveStart)?;
            // Another mass is another problem.
            w.update(|view, window, cx| {
                for input in &view.three_body_inputs[..3] {
                    input.update(cx, |i, cx| i.set_value("2", window, cx));
                }
            })?;
            w.press(Look::SidebarUp)?;
            ensure!(w.state().2.as_deref() == Some(three_body::CONFIRM_SYMMETRY));
            // Filling the form again never confirms.
            w.fill(same("1"))?;
            ensure!(!w.choices().0, "the confirmation was carried over");
            Ok(())
        });
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn one_particle_at_a_time_gets_an_infinite_mass() {
        let dir = test_folder("window-infinite");
        let folder = dir.join("study");
        study(&folder);
        hidden(folder, async move |w| {
            // A low window needs scrolling. Windows may refuse the tall one.
            for height in [420., 560., 1100.] {
                w.fill((
                    Model::ThreeBody,
                    vec![String::new(); three_body::FIELDS.len()],
                ))?;
                w.size(1200., height)?;
                w.press(Look::AboveStart)?;
                ensure!(w.choices().1 == ["", "", "무한대"], "{:?}", w.choices());
            }
            w.update(|view, window, cx| view.toggle_infinite(0, window, cx))?;
            ensure!(w.choices().1 == ["무한대", "", ""], "{:?}", w.choices());
            w.update(|view, window, cx| view.toggle_infinite(0, window, cx))?;
            ensure!(w.choices().1 == ["", "", ""], "{:?}", w.choices());
            Ok(())
        });
        fs::remove_dir_all(dir).unwrap();
    }

    /// Width of a button label, to compare with the narrow sidebar.
    fn width(label: &str, window: &Window, view: &ResearchWindow) -> f32 {
        let mut style = window.text_style();
        style.font_family = view.tokens.font.into();
        style.font_weight = FontWeight::MEDIUM;
        let line = window.text_system().shape_line(
            label.to_owned().into(),
            window.rem_size() * 0.875,
            &[style.to_run(label.len())],
            None,
        );
        line.width.into()
    }

    #[test]
    fn choosing_the_other_agent_withdraws_permission_in_the_narrowest_window() {
        let dir = test_folder("window-agent");
        let folder = dir.join("study");
        study(&folder);
        // An earlier Think Tank with both commands, but only for Codex.
        tool(dir.join("tool"));
        for name in [
            "scholar.py",
            "autoresearch.py",
            "_codex_study.py",
            "_quadrature.py",
        ] {
            fs::write(dir.join("tool/scripts").join(name), "--allow-codex").unwrap();
        }
        let old = Tool::select(dir.join("tool")).unwrap();
        hidden(folder.clone(), async move |w| {
            w.size(890., 560.)?;
            w.update(|view, window, cx| {
                for label in [
                    "Claude Code·전문 조사 허용 후 시작",
                    "Claude Code 사용 허용 및 시작",
                ] {
                    let width = width(label, window, view);
                    assert!((100. ..240.).contains(&width), "{label} is {width} wide");
                }
                view.track = Track::Scholar;
                let active = view.active.as_mut().unwrap();
                active.tool = Some(old);
                active.paper.inputs.trust_module = true;
                cx.notify();
            })?;
            ensure!(w.choices().2 == Engine::Codex, "not Codex by default");
            let trusted = |w: &Hidden| {
                w.read(|view, _| view.active.as_ref().unwrap().paper.inputs.trust_module)
            };
            // The button of the chosen agent changes nothing.
            w.click(vec![(105., 88.)])?;
            ensure!(trusted(w), "permission withdrawn without a change");
            // In the numerical track the choice is below the modes.
            for (track, mode, top) in [
                (Track::Scholar, Mode::Auto, 84),
                (Track::Auto, Mode::Codex, 298),
            ] {
                w.update(|view, _, cx| {
                    view.track = track;
                    view.mode = mode;
                    view.agent = Engine::Codex;
                    view.active.as_mut().unwrap().paper.inputs.trust_module = true;
                    cx.notify();
                })?;
                let rows = (top..top + 120).step_by(12).map(|y| (215., y as f32));
                w.click(rows.collect())?;
                ensure!(w.choices().2 == Engine::Claude, "Claude Code not chosen");
                ensure!(!trusted(w), "permission kept for the other agent");
            }
            // An earlier Think Tank never starts with Codex in its place. The
            // limit is wrong, so that Codex shows an error and starts nothing.
            for (agent, reacts) in [(Engine::Claude, false), (Engine::Codex, true)] {
                w.update(|view, window, cx| {
                    view.agent = agent;
                    // Hides the button that installs Python.
                    view.active.as_mut().unwrap().prepared_python = Some("python".into());
                    view.codex_steps
                        .update(cx, |input, cx| input.set_value("9", window, cx));
                    cx.notify();
                })?;
                w.scroll(60., 280., -9999.)?;
                // The tool details below Start wrap for a long checkout path.
                // Bring Start back into view, away from the upper edge.
                w.scroll(60., 280., 160.)?;
                let rows = (90..548).rev().step_by(12).map(|y| (60., y as f32));
                ensure!(
                    w.click(rows.collect())? == reacts,
                    "{agent:?}: {:?}",
                    w.state()
                );
                let limit = |error: String| error.contains("1~3회");
                ensure!(w.state().1.is_none() && w.state().2.is_some_and(limit) == reacts);
            }
            ensure!(!folder.join("autonomy.json").exists());
            // A new folder is not created either.
            w.update(|view, _, cx| {
                view.new_tool = view.active.as_ref().unwrap().tool.clone();
                view.creating = true;
                view.agent = Engine::Claude;
                view.error = None;
                cx.notify();
            })?;
            ensure!(
                w.press(Look::FormUp(30.)).is_err(),
                "created: {:?}",
                w.state()
            );
            w.update(|view, _, cx| view.choose_agent(Engine::Codex, cx))?;
            w.press(Look::FormUp(30.))?;
            ensure!(w.state().2.is_some_and(|e| e.contains("연구 질문")));
            Ok(())
        });
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_folder_with_both_results_shows_both() {
        let dir = test_folder("window-both");
        let folder = dir.join("study");
        study(&folder);
        for model in Model::ALL {
            fs::write(folder.join(model.file()), distinct(model).0.to_string()).unwrap();
        }
        let tool = tool(dir.join("tool"));
        hidden(folder, async move |w| {
            ensure!(w.read(|view, _| {
                let active = view.active.as_ref().unwrap();
                view.track == Track::Auto && active.convergence.iter().all(|c| c.result.is_some())
            }));
            w.update(|view, _, cx| {
                view.active.as_mut().unwrap().tool = Some(tool);
                cx.notify();
            })?;
            // The upper panel belongs to the two-body result.
            w.job(Look::SidebarDown, VERIFYING).await?;
            ensure!(w.check(Model::TwoBody) == Some(Check::OtherCode));
            ensure!(w.check(Model::ThreeBody).is_none());
            w.update(|view, window, cx| {
                view.active.as_mut().unwrap().forget_checks();
                view.convergence_job(Job::Verify(Model::ThreeBody), window, cx);
            })?;
            w.settle().await?;
            ensure!(w.check(Model::TwoBody).is_none());
            ensure!(w.check(Model::ThreeBody) == Some(Check::OtherCode));
            Ok(())
        });
        fs::remove_dir_all(dir).unwrap();
    }

    /// Start, verify, revise and create with the real scripts.
    fn local(
        name: &str,
        values: Conditions,
        running: Option<&'static str>,
        verifying: Option<&'static str>,
    ) {
        let model = values.0;
        let tool = Tool::select(std::env::var_os("THINK_TANK_ROOT").unwrap().into()).unwrap();
        let threshold = model == Model::ThreeBody && tool.dissociation_sha256.is_some();
        let native = model == Model::ThreeBody && tool.fast_three_body_sha256.is_some();
        let dir = test_folder(name);
        let folder = dir.join("study");
        study(&folder);
        let file = folder.join(model.file());
        let new = [dir.join("revised"), dir.join("plain")];
        let settings = new.clone();
        hidden(folder, async move |w| {
            w.fill(values.clone())?;
            w.update(|view, _, cx| {
                view.active.as_mut().unwrap().tool = Some(tool);
                cx.notify();
            })?;
            w.job(Look::SidebarUp, running).await?;
            ensure!(w.state() == (false, None, None), "{:?}", w.state());
            let data = fs::read(&file)?;
            w.job(Look::SidebarDown, verifying).await?;
            ensure!(w.check(model) == Some(Check::Exact));
            if w.read(|view, _| {
                view.active
                    .as_ref()
                    .unwrap()
                    .tool
                    .as_ref()
                    .unwrap()
                    .selection_sha256
                    .is_some()
            }) {
                w.size(890., 560.)?;
                for action in [Compare::Local, Compare::Verify] {
                    w.update(|view, window, cx| {
                        view.compare_ranges(model, action.clone(), window, cx)
                    })?;
                    w.settle().await?;
                    ensure!(w.state() == (false, None, None), "{:?}", w.state());
                    ensure!(w.read(|view, _| {
                        let v = &view.active.as_ref().unwrap().convergence[model as usize];
                        v.comparison_checked == (action == Compare::Verify)
                            && v.comparison
                                .as_ref()
                                .is_some_and(|c| c.series().count() == 2)
                    }));
                }
                w.size(1200., 560.)?;
            }
            if w.read(|v, _| {
                v.active
                    .as_ref()
                    .unwrap()
                    .tool
                    .as_ref()
                    .unwrap()
                    .refinement_sha256
                    .is_some()
            }) {
                use crate::convergence::refinement::Action as Refine;
                let note = |v: &ResearchWindow| {
                    let active = v.active.as_ref().unwrap();
                    active.convergence[model as usize].note(&active.folder, &active.study.question)
                };
                let draft = w.read(|v, _| note(v))?;
                ensure!(draft.contains("물리량별 결과") && draft.contains(model.file()));
                ensure!(draft.contains("## 해리 문턱 대조") == threshold);
                ensure!(draft.contains("3체 가속 모듈을 사용했다") == native);
                w.size(890., 560.)?;
                for action in [Refine::Twice, Refine::Verify] {
                    w.update(|v, window, cx| v.refine(model, action, window, cx))?;
                    w.settle().await?;
                    ensure!(w.state() == (false, None, None), "{:?}", w.state());
                    let result = w.read(|v, _| note(v));
                    if action == Refine::Verify {
                        let text = result?;
                        ensure!(text.contains("## 해리 문턱 대조") == threshold);
                        ensure!(
                            text.contains("three_body_fast.py dissociation PROJECT --refined")
                                == (native && threshold)
                        );
                        if threshold {
                            ensure!(
                                text.contains("쌍 1–2 유지 시 분리 불가")
                                    && !text.contains("최저 문턱")
                            );
                        }
                        ensure!(
                            text.contains(model.refinement_file())
                                && text.contains("기존 검산")
                                && text.contains("추정 오차")
                                && text.contains("절대 허용치")
                        );
                        let has_reference = w.read(|v, _| {
                            let view = &v.active.as_ref().unwrap().convergence[model as usize];
                            view.comparison_checked
                                && view
                                    .comparison
                                    .as_ref()
                                    .is_some_and(|c| c.reference.is_some())
                        });
                        ensure!(text.contains("## 해석값과 대조") == has_reference);
                        if has_reference {
                            let path = file.with_file_name(model.selection_file());
                            let data = fs::read(&path)?;
                            let mut altered = data.clone();
                            altered.push(b' ');
                            fs::write(&path, altered)?;
                            ensure!(w.read(|v, _| note(v)).is_err());
                            fs::write(&path, data)?;
                        }
                        ensure!(!text.contains(file.parent().unwrap().to_string_lossy().as_ref()));
                    } else {
                        ensure!(result.is_err())
                    }
                }
                let path = file.with_file_name(model.refinement_file());
                let bytes = fs::read(&path)?;
                let mut altered: serde_json::Value = serde_json::from_slice(&bytes)?;
                altered["report"]["selected"] = json!(99);
                fs::write(&path, serde_json::to_vec(&altered)?)?;
                ensure!(w.read(|v, _| note(v)).is_err());
                fs::write(&path, &bytes)?;
                ensure!(
                    fs::read(&file)? == data,
                    "original convergence result changed"
                );
                w.size(1200., 560.)?;
            }
            // Starting from a proposed range changes only those two fields.
            let mut revised = values.clone();
            let first = if model == Model::TwoBody { 6 } else { 12 };
            revised.1[first] = "0.125".into();
            revised.1[first + 1] = "15.25".into();
            w.update(|view, window, cx| {
                view.revise_convergence(model, Some((0.125, 15.25)), window, cx)
            })?;
            let empty = (model, vec![String::new(); values.1.len()]);
            for (folder, expected) in new.iter().zip([revised, empty.clone()]) {
                let path = folder.display().to_string();
                w.update(|view, window, cx| {
                    for (input, value) in [(&view.question, QUESTION), (&view.destination, &path)] {
                        input.update(cx, |input, cx| input.set_value(value, window, cx));
                    }
                })?;
                w.job(Look::FormUp(30.), Some("Python 준비 및 연구 생성 중…"))
                    .await?;
                ensure!(w.state() == (false, None, None), "{:?}", w.state());
                ensure!(w.read(|view, _| &view.active.as_ref().unwrap().folder == folder));
                let found = w.conditions(model);
                ensure!(found == expected, "{found:?}");
                ensure!(!folder.join(model.file()).exists());
                let revised = expected != empty;
                ensure!(w.read(|view, _| view.model == revised.then_some(model)));
                ensure!(fs::read(&file)? == data, "the saved result changed");
                if revised {
                    w.press(Look::ToolbarLeft)?;
                    let tool = w.read(|view, _| view.active.as_ref().unwrap().tool.clone());
                    w.update(|view, _, cx| {
                        view.new_tool = tool;
                        cx.notify();
                    })?;
                }
            }
            Ok(())
        });
        for folder in settings {
            fs::remove_file(Tool::settings_path(&folder).unwrap()).unwrap();
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[ignore = "requires a completed JOURNAL_PROJECT and a trusted THINK_TANK_ROOT, no network or account"]
    fn local_journal_window() {
        let tool = Tool::select(std::env::var_os("THINK_TANK_ROOT").unwrap().into()).unwrap();
        assert!(tool.journal_sha256.is_some(), "missing journal modules");
        let folder = PathBuf::from(std::env::var_os("JOURNAL_PROJECT").unwrap());
        assert!(crate::journal::has_project(&folder));
        hidden(folder, async move |w| {
            ensure!(w.read(|v, _| v.track == Track::Events
                && v.active.as_ref().is_some_and(|a| a.journal.is_none())));
            w.update(|v, _, cx| {
                v.active.as_mut().unwrap().tool = Some(tool);
                cx.notify();
            })?;
            w.job(
                Look::JournalVerify,
                Some("학술지 연구 기록과 원고를 대조하는 중"),
            )
            .await?;
            ensure!(w.state() == (false, None, None), "{:?}", w.state());
            ensure!(w.read(|v, _| {
                v.active
                    .as_ref()
                    .and_then(|a| a.journal.as_ref())
                    .is_some_and(|s| {
                        s.current_code
                            && s.errors.is_empty()
                            && s.exported
                            && s.pdf_verified
                            && s.review.is_some()
                            && (if s.kind == "sensors" {
                                s.details
                                    .get("independent_sensor_check")
                                    .and_then(|x| x.as_bool())
                                    == Some(true)
                                    && s.files.contains_key("supplement.txt")
                                    && s.article
                                        .contains(r"\documentclass[journal,letterpaper]{IEEEtran}")
                                    && s.details.get("article_hash")
                                        == s.details.get("reviewed_hash")
                            } else {
                                s.article.contains("## Supporting information")
                            })
                            && (!s.refined
                                || (s.report_view.is_some()
                                    && s.report_tables.len() == 3
                                    && s.details.get("parent_article")
                                        != s.details.get("reviewed_hash")))
                            && s.preview.is_none()
                            && !s.author_checks.is_empty()
                    })
            }));
            w.scroll(60., 250., 9999.)?;
            w.scroll(755., 380., -1999.)?;
            Ok(())
        });
    }

    #[test]
    #[ignore = "requires THINK_TANK_ROOT and a completed EVENT_PROJECT, local verification only"]
    fn local_event_window() {
        let tool = Tool::select(std::env::var_os("THINK_TANK_ROOT").unwrap().into()).unwrap();
        let folder = PathBuf::from(std::env::var_os("EVENT_PROJECT").unwrap());
        assert!(
            folder.join("events/analysis.json").is_file()
                || folder.join("study/analysis.json").is_file()
                || folder.join("study/validation.json").is_file()
                || folder.join("study/linkage.json").is_file()
        );
        hidden(folder, async move |w| {
            ensure!(w.read(|v, _| v.track == Track::Events
                && v.active.as_ref().is_some_and(|a| a.events.is_none())));
            w.update(|view, _, cx| {
                view.active.as_mut().unwrap().tool = Some(tool);
                cx.notify();
            })?;
            w.job(Look::SidebarUp, Some("저장한 근거와 원고 대조 중"))
                .await?;
            ensure!(w.state() == (false, None, None), "{:?}", w.state());
            w.scroll(60., 250., 9999.)?;
            ensure!(w.read(|v, _| {
                v.active
                    .as_ref()
                    .and_then(|a| a.events.as_ref())
                    .is_some_and(|s| {
                        (!s.sources.is_empty()
                            || s.audit.as_ref().is_some_and(|a| !a.checks.is_empty()))
                            && !s.article.is_empty()
                            && s.audit.as_ref().is_none_or(|a| {
                                !matches!(
                                    a.validation_mode.as_deref(),
                                    Some("external" | "temporal" | "opportunities")
                                ) || (!a.linkage.is_empty()
                                    && a.predictions
                                        .iter()
                                        .filter(|p| p.stage == "holdout")
                                        .count()
                                        == 2
                                    && (a.validation_mode.as_deref() != Some("opportunities")
                                        || (a.linkage.iter().any(|s| s.contains("공백 경험"))
                                            && a.predictions
                                                .iter()
                                                .filter(|p| p.stage == "comparator")
                                                .count()
                                                == 2
                                            && s.article
                                                .contains("Uncertainty in the two contributions")))
                                    && s.article
                                        .contains("Test on a separate observation calendar"))
                            })
                    })
            }));
            Ok(())
        });
    }

    #[test]
    #[ignore = "requires THINK_TANK_ROOT with scripts/convergence.py"]
    fn local_convergence_window() {
        let values = [
            "0.7", "0", "-1.0", "0.1", "0.05", "10", "0.5", "5.0", "0.001", "0.002", "GeV", "GeV⁻¹",
        ];
        let values = conditions(Model::TwoBody, values);
        local("window-local", values, RUNNING, VERIFYING);
    }

    #[test]
    #[ignore = "requires THINK_TANK_ROOT with scripts/three_body_convergence.py"]
    fn local_convergence_window_three_body() {
        let (_, mut values) = distinct(Model::ThreeBody);
        values.1[18] = "30".into();
        local("window-local-three", values, RUNNING_THREE, VERIFYING_THREE);
    }

    #[test]
    #[ignore = "one explicit Codex request for the numeric inputs of a prepared three-body example"]
    fn live_basis_selection() {
        let tool = Tool::select(std::env::var_os("THINK_TANK_ROOT").unwrap().into()).unwrap();
        let folder = PathBuf::from(std::env::var_os("LIVE_BASIS_STUDY").unwrap());
        let model = Model::ThreeBody;
        let path = folder.join(model.file());
        let raw = fs::read(&path).unwrap();
        assert!(!folder.join(model.selection_file()).exists());
        hidden(folder, async move |w| {
            w.update(|view, window, cx| {
                view.track = Track::Auto;
                view.active.as_mut().unwrap().tool = Some(tool);
                view.compare_ranges(model, Compare::Codex, window, cx);
            })?;
            w.settle().await?;
            ensure!(w.state() == (false, None, None), "{:?}", w.state());
            w.update(|view, window, cx| {
                let v = &mut view.active.as_mut().unwrap().convergence[model as usize];
                v.trace = Some(2);
                v.metric = selection::Metric::Elapsed;
                view.compare_ranges(model, Compare::Verify, window, cx);
            })?;
            w.settle().await?;
            ensure!(w.state() == (false, None, None), "{:?}", w.state());
            ensure!(w.read(|view, _| {
                let v = &view.active.as_ref().unwrap().convergence[model as usize];
                v.comparison_checked
                    && v.comparison
                        .as_ref()
                        .is_some_and(|c| c.series().count() == 3)
            }));
            ensure!(fs::read(path)? == raw);
            Ok(())
        });
    }

    /// Create a study and run it to the end with the buttons and the real
    /// Codex. The study stays in LIVE_STUDY, which must not exist yet.
    #[test]
    #[ignore = "uses the signed-in Codex, THINK_TANK_ROOT and LIVE_STUDY for several minutes"]
    fn live_codex_study() {
        const LIVE: &str = "합성 심프슨 공식의 구간 수를 두 배로 늘리면 매끄러운 함수의 적분 오차가 약 16분의 1로 줄어드는가?";
        let tool = Tool::select(std::env::var_os("THINK_TANK_ROOT").unwrap().into()).unwrap();
        let folder = PathBuf::from(std::env::var_os("LIVE_STUDY").unwrap());
        assert!(!folder.exists(), "LIVE_STUDY exists");
        let dir = test_folder("window-live");
        study(&dir.join("study"));
        let path = folder.display().to_string();
        let record = folder.join("scholar.json");
        hidden(dir.join("study"), async move |w| {
            w.update(|view, window, cx| {
                view.new_tool = Some(tool);
                view.creating = true;
                for (input, value) in [(&view.question, LIVE), (&view.destination, &path)] {
                    input.update(cx, |input, cx| input.set_value(value, window, cx));
                }
                cx.notify();
            })?;
            w.job(Look::FormUp(30.), Some("Python 준비 및 연구 생성 중…"))
                .await?;
            ensure!(w.state() == (false, None, None), "{:?}", w.state());
            // With another question in memory both start buttons stop before
            // any request. The lower one also allows public data.
            w.update(|view, _, cx| {
                view.track = Track::Scholar;
                let active = view.active.as_mut().unwrap();
                active.study.question = "다른 질문".into();
                // Hides the button that installs Python, which is ready by now.
                active.prepared_python = Some("python".into());
                cx.notify();
            })?;
            w.settle().await?;
            w.scroll(60., 280., -9999.)?;
            let mut buttons: Vec<Vec<f32>> = vec![vec![]];
            for y in (66..548).rev().step_by(6).map(|y| y as f32) {
                if w.click(vec![(60., y)])? {
                    w.settle().await?;
                    ensure!(w.state().2.is_some(), "a study started: {:?}", w.state());
                    buttons.last_mut().unwrap().push(y);
                    w.update(|view, _, cx| {
                        view.error = None;
                        cx.notify();
                    })?;
                } else if !buttons.last().unwrap().is_empty() {
                    if buttons.len() == 2 {
                        break;
                    }
                    buttons.push(vec![]);
                }
            }
            buttons.retain(|rows| !rows.is_empty());
            ensure!(buttons.len() == 2, "not two start buttons: {buttons:?}");
            let start = &buttons[1];
            let start = start[start.len() / 2];
            w.update(|view, _, cx| {
                view.active.as_mut().unwrap().study.question = LIVE.into();
                cx.notify();
            })?;
            ensure!(w.click(vec![(60., start)])?, "no reaction: {buttons:?}");
            let mut label = None;
            for _ in 0..30 * 60 {
                let (_, busy, error) = w.state();
                if busy != label {
                    println!("{busy:?} {error:?}");
                    label = busy;
                }
                if busy.is_none() {
                    break;
                }
                w.cx.background_executor()
                    .timer(Duration::from_secs(1))
                    .await;
            }
            ensure!(w.state() == (false, None, None), "{:?}", w.state());
            // Codex may also withhold its conclusion. Only a completed study is
            // verified without another click.
            let record: serde_json::Value = serde_json::from_slice(&fs::read(record)?)?;
            let verified = w.read(|view, _| view.active.as_ref().unwrap().paper.verified);
            println!("{}, verified: {verified}", record["status"]);
            ensure!(record["status"] != "running");
            ensure!(verified == (record["status"] == "completed"));
            Ok(())
        });
        fs::remove_file(Tool::settings_path(&folder).unwrap()).unwrap();
        fs::remove_dir_all(dir).unwrap();
    }
}
