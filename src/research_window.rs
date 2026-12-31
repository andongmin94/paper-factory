//! Research leaves the manuscript untouched. Codex and Claude Code require
//! an explicit start or resume.

mod autonomous;
mod convergence;
mod events;
mod journal;
mod notes;
mod paper;

use std::path::PathBuf;

use autonomous::AutoStudy;
use convergence::{Conditions, ConvergenceStudy};
use paper::PaperStudy;

use anyhow::{Context as _, Result};
use gpui::{
    App, AppContext as _, Context, Div, Entity, Focusable as _, FontWeight,
    InteractiveElement as _, IntoElement, ParentElement as _, PathPromptOptions, Render, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, TitlebarOptions, Window,
    WindowBounds, WindowHandle, WindowOptions, div, prelude::FluentBuilder as _, px, size,
};
use gpui_deck::{Button, InputAccessibility, InputState, Root};

use crate::{
    agent::Engine,
    autonomy::Mode,
    convergence::{FIELDS, Model, three_body},
    research::{Action, Kind, NEEDS_UPDATE, Run, Source, Study, Tool},
    trend::Trend,
    ui::{Palette, preset::Tokens, recipes::ButtonVariant},
};

pub fn open(
    tokens: Tokens,
    folder: Option<PathBuf>,
    cx: &mut App,
) -> gpui::Task<Result<WindowHandle<Root>>> {
    cx.open_window(
        WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some("연구 작업공간 — Paper Factory".into()),
                ..Default::default()
            }),
            window_bounds: Some(WindowBounds::centered(None, size(px(1200.), px(820.)), cx)),
            window_min_size: Some(size(px(890.), px(560.))),
            ..Default::default()
        },
        move |window, cx| {
            let research = cx.new(|cx| ResearchWindow::new(tokens, folder, window, cx));
            cx.new(|cx| Root::new(research, window, cx).font_family(tokens.font))
        },
    )
}

#[derive(Clone, Copy, PartialEq)]
enum Track {
    Scholar,
    Events,
    Auto,
    Manual,
}

#[derive(Clone, Copy, PartialEq)]
enum Execution {
    Advancing,
    Pausing,
    Verifying,
    Closing,
}

struct VerifiedRun {
    id: String,
    csv_checked: bool,
}

struct OpenStudy {
    folder: PathBuf,
    study: Study,
    tool: Option<Tool>,
    prepared_python: Option<PathBuf>,
    selected: usize,
    comparison: Option<usize>,
    trend: Option<Trend>,
    verified: Option<VerifiedRun>,
    auto: AutoStudy,
    convergence: [ConvergenceStudy; 2],
    paper: PaperStudy,
    events: Option<crate::events::Study>,
    journal: Option<crate::journal::State>,
}

impl OpenStudy {
    fn new(
        folder: PathBuf,
        study: Study,
        tool: Option<Tool>,
        verified: Option<VerifiedRun>,
    ) -> Self {
        let selected = study
            .runs
            .iter()
            .position(|run| verified.as_ref().is_some_and(|v| v.id == run.id))
            .unwrap_or_else(|| study.runs.len().saturating_sub(1));
        let trend = study.runs.get(selected).map(|run| Trend::new(run, None));
        Self {
            auto: AutoStudy::open(&folder, &study.question),
            convergence: Model::ALL
                .map(|model| ConvergenceStudy::open(model, &folder, &study.question)),
            paper: PaperStudy::open(&folder, &study.question),
            events: None,
            journal: None,
            folder,
            study,
            tool,
            prepared_python: None,
            selected,
            comparison: None,
            trend,
            verified,
        }
    }

    fn has_convergence(&self) -> bool {
        self.convergence.iter().any(ConvergenceStudy::has_record)
    }

    /// A check made with one tool says nothing about another.
    fn forget_checks(&mut self) {
        self.verified = None;
        self.events = None;
        self.journal = None;
        self.auto.verified = false;
        for study in &mut self.convergence {
            study.forget_check();
        }
    }

    fn select(&mut self, index: usize, compare: bool) {
        if compare {
            self.comparison =
                (self.comparison != Some(index) && index != self.selected).then_some(index);
        } else {
            if self.comparison == Some(index) {
                self.comparison = Some(self.selected);
            }
            self.selected = index;
        }
        let runs = &self.study.runs;
        self.trend = Some(Trend::new(
            &runs[self.selected],
            self.comparison.map(|i| &runs[i]),
        ));
    }
}

#[derive(Clone, Copy)]
enum Pick {
    Conditions(Model),
    WidthPolicy(Model),
    Queue(Model, bool),
    Journal(&'static str),
    Destination,
    Open,
    ThinkTank,
    Csv,
    VerifyCsv,
    AutoCsv,
    EventPlan,
    EventCounts,
    RegisterFollowup,
    LinkageStudy,
    ValidateFollowup,
    PoolKeys,
    ReadTexts,
    CheckTexts,
    CorrectText,
    DdpModule,
    DdpModel,
    DdpData,
}

struct ResearchWindow {
    tokens: Tokens,
    question: Entity<InputState>,
    hypothesis: Entity<InputState>,
    destination: Entity<InputState>,
    new_tool: Option<Tool>,
    creating: bool,
    active: Option<OpenStudy>,
    atol: Entity<InputState>,
    track: Track,
    mode: Mode,
    // For a new study. A saved study keeps the agent in its record.
    agent: Engine,
    csv: Option<PathBuf>,
    max_steps: Entity<InputState>,
    codex_steps: Entity<InputState>,
    tolerance: Entity<InputState>,
    training_hours: Entity<InputState>,
    gpu_memory_percent: Entity<InputState>,
    gpu_ids: Entity<InputState>,
    ddp_nodes: Entity<InputState>,
    ddp_workers: Entity<InputState>,
    ddp_hours: Entity<InputState>,
    ddp_memory: Entity<InputState>,
    ddp_ids: Entity<InputState>,
    ddp_addr: Entity<InputState>,
    ddp_port: Entity<InputState>,
    // The convergence study chosen among the numerical modes.
    model: Option<Model>,
    two_body_inputs: [Entity<InputState>; FIELDS.len()],
    queue_seconds: Entity<InputState>,
    queue_order: crate::convergence::queue::Order,
    three_body_inputs: [Entity<InputState>; three_body::FIELDS.len()],
    // The problem for which the user confirmed a symmetric spatial state.
    symmetric: Option<three_body::Problem>,
    // Conditions copied into the study being created.
    carried: Option<Conditions>,
    execution: Option<Execution>,
    busy: Option<&'static str>,
    error: Option<String>,
}

impl ResearchWindow {
    fn new(
        tokens: Tokens,
        folder: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let weak = cx.weak_entity();
        window.on_window_should_close(cx, move |_, cx| {
            weak.update(cx, |this, cx| {
                if this.execution.is_some() {
                    this.execution = Some(Execution::Closing);
                    this.busy = Some("현재 작업을 마치고 닫는 중…");
                    cx.notify();
                    false
                } else {
                    true
                }
            })
            .unwrap_or(true)
        });
        let mut field = |label: &'static str, hint: &'static str| {
            let input = cx.new(|cx| {
                let mut state = InputState::new(window, cx).placeholder(hint);
                state.set_accessibility(
                    InputAccessibility::new(Some(Role::TextInput)).with_label(Some(label.into())),
                );
                state.set_editor_style(tokens.editor_style());
                state
            });
            cx.observe(&input, |_, _, cx| cx.notify()).detach();
            input
        };
        let mut this = Self {
            tokens,
            question: field(
                "연구 질문",
                "예) 두 준위 혼합각의 격자 오차와 적분 상한 편향을 구분할 수 있을까?",
            ),
            hypothesis: field("가설", "예) 격자 간격을 절반으로 줄이면 오차도 감소한다."),
            destination: field(
                "연구 폴더",
                "새 폴더의 전체 경로를 입력하거나 빈 폴더를 선택하세요",
            ),
            new_tool: None,
            creating: true,
            active: None,
            atol: field("절대 허용치", "예) 1e-6"),
            track: Track::Scholar,
            mode: Mode::Auto,
            agent: Engine::default(),
            csv: None,
            max_steps: field("실험 한도", "16"),
            codex_steps: field("AI 자율 연구 실험 한도", "3"),
            tolerance: field("자율 연구 절대 허용치", "1e-5"),
            training_hours: field("구현당 학습 시간", "1~168시간"),
            queue_seconds: field("묶음 추가 검산 예산(초)", "0이면 첫 검산만"),
            queue_order: crate::convergence::queue::Order::Rate,
            gpu_memory_percent: field("GPU별 메모리 비율", "기본 85"),
            gpu_ids: field("GPU 번호", "기본 0  ·  예) 1,0"),
            ddp_nodes: field("전체 서버 수", "기본 1"),
            ddp_workers: field("서버당 프로세스 수", "기본 2"),
            ddp_hours: field("DDP 시간 한도", "기본 1시간"),
            ddp_memory: field("DDP GPU별 메모리 비율", "기본 85"),
            ddp_ids: field("서버별 GPU 번호", "기본 0번부터 순서대로"),
            ddp_addr: field("주 서버 IPv4 주소", "사설 IPv4 또는 127.0.0.1"),
            ddp_port: field("주 서버 포트", "예) 29500"),
            model: None,
            two_body_inputs: FIELDS.map(|(_, label, placeholder)| field(label, placeholder)),
            three_body_inputs: three_body::FIELDS
                .map(|(_, _, name, placeholder)| field(name, placeholder)),
            symmetric: None,
            carried: None,
            execution: None,
            busy: None,
            error: None,
        };
        for input in [
            &this.ddp_nodes,
            &this.ddp_workers,
            &this.ddp_hours,
            &this.ddp_memory,
            &this.ddp_ids,
            &this.ddp_addr,
            &this.ddp_port,
        ] {
            cx.subscribe(input, |this, _, event, cx| {
                if matches!(event, gpui_deck::input::InputEvent::Change)
                    && this.execution.is_none()
                    && let Some(active) = &mut this.active
                {
                    active.paper.revoke();
                    cx.notify();
                }
            })
            .detach();
        }
        if let Some(path) = folder {
            match std::path::absolute(path) {
                Ok(folder) => this.start(folder, None, window, cx),
                Err(error) => this.error = Some(error.to_string()),
            }
        } else {
            this.question.focus_handle(cx).focus(window, cx);
        }
        this
    }

    fn tool(&self) -> Option<&Tool> {
        if self.creating {
            self.new_tool.as_ref()
        } else {
            self.active.as_ref()?.tool.as_ref()
        }
    }

    fn choose(&mut self, target: Pick, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        let prompt = match target {
            Pick::Journal("paired-check") => "비교할 CSV와 손실 기준을 지정한 로컬 JSON 선택",
            Pick::Journal("venues") => "학술지별 규정과 연구 주제를 담은 JSON 선택",
            Pick::Journal("target") => "선택한 학술지와 관련 논문 대조를 담은 JSON 선택",
            Pick::Journal("prepare") => "확인 중인 저자 초안 JSON 선택",
            Pick::Journal("plan-validation") => {
                "새 자료를 보기 전에 비교 기준과 대상 자료원을 정한 JSON 선택"
            }
            Pick::Journal("refine") => "측정 입력 목록과 비교 대상·예측 방향을 기록한 JSON 선택",
            Pick::Journal("references") => "출판 정보와 데이터 출처를 담은 JSON 선택",
            Pick::Journal("baseline") => "이전 연구와 재현용 원자료 목록을 가리키는 JSON 선택",
            Pick::Journal("plan-revision") => {
                "새 비교 기준과 기존에 확인한 결과를 구분한 분석 계획 선택"
            }
            Pick::Journal("reanalyze" | "replay-revision") => {
                "재분석에 쓸 파일 이름과 로컬 경로를 담은 JSON 선택"
            }
            Pick::Journal("correct") => "고칠 구절과 바꿀 구절을 적은 JSON 선택",
            Pick::Journal("author") => "최종 원고와 커버레터에 사용할 저자 확인 JSON 선택",
            Pick::Journal("reproduce") => "보충자료와 대조할 로컬 입력 파일 목록 JSON 선택",
            Pick::Journal("context") => "공개 자료의 열과 처리 방법을 적은 JSON 선택",
            Pick::Journal("provenance" | "check-archives") => {
                "원본 파일과 공개 경로, 해시를 연결할 JSON 선택"
            }
            Pick::Journal("evidence" | "queries" | "check-texts") => {
                "검색어와 논문 목록을 담은 JSON 선택"
            }
            Pick::Journal(_) => "분석 계획 JSON 선택",
            Pick::Conditions(_) => "조건 JSON 또는 기존 수렴 검증 JSON 선택",
            Pick::WidthPolicy(_) => "로컬 폭 선택 모형 JSON 선택",
            Pick::Queue(_, true) => "기존 묶음 결과와 원본이 함께 있는 폴더 선택",
            Pick::Queue(_, false) => "model.json과 inputs가 있는 폴더 선택 후 검산 시작",
            Pick::Destination => "빈 연구 폴더 선택",
            Pick::Open => "research.json이 있는 폴더 열기",
            Pick::ThinkTank => "신뢰하는 Think Tank 루트 선택",
            Pick::Csv | Pick::AutoCsv => "분석할 CSV 파일 선택",
            Pick::VerifyCsv => "실행 당시 원본 CSV 선택",
            Pick::EventPlan => "관측 단위와 자료를 지정한 연구 계획 JSON 선택",
            Pick::EventCounts => "이 연구에 사용한 원본 또는 후속 계획 JSON 선택",
            Pick::RegisterFollowup => "후속 분석 또는 심사 이후 추가 검증 계획 JSON 선택",
            Pick::LinkageStudy => "연결 규칙을 비교할 기존 사건 연구의 research.json 선택",
            Pick::ValidateFollowup => "고정한 검증 계획 JSON 선택",
            Pick::PoolKeys => "키 통합 탐색에 쓸 검증 계획 JSON 선택",
            Pick::CorrectText => "재심 전 본문 교정 JSON 선택",
            Pick::ReadTexts | Pick::CheckTexts => {
                "공개 논문과 근거 위치가 적힌 전문 목록 JSON 선택"
            }
            Pick::DdpModule => "검토한 PyTorch 모듈 파일 선택 (.py)",
            Pick::DdpModel => "로컬 Transformers 베이스 모델 폴더 선택",
            Pick::DdpData => "이 서버의 학습 데이터 파일 선택",
        };
        let file = matches!(
            target,
            Pick::Csv
                | Pick::Conditions(_)
                | Pick::WidthPolicy(_)
                | Pick::Journal(_)
                | Pick::AutoCsv
                | Pick::VerifyCsv
                | Pick::DdpModule
                | Pick::DdpData
                | Pick::EventPlan
                | Pick::EventCounts
                | Pick::RegisterFollowup
                | Pick::LinkageStudy
                | Pick::ValidateFollowup
                | Pick::PoolKeys
                | Pick::ReadTexts
                | Pick::CheckTexts
                | Pick::CorrectText
        );
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: file,
            directories: !file,
            multiple: false,
            prompt: Some(prompt.into()),
        });
        self.busy = Some("경로 선택 중…");
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let chosen = chosen
                .await
                .context("경로 선택이 중단되었습니다")
                .and_then(|result| result);
            this.update_in(cx, |this, window, cx| {
                this.busy = None;
                cx.notify();
                let path = match chosen {
                    Ok(paths) => paths.and_then(|paths| paths.into_iter().next()),
                    Err(error) => {
                        this.error = Some(format!("{error:#}"));
                        return;
                    }
                };
                let Some(path) = path else { return };
                this.error = None;
                match target {
                    Pick::Conditions(model) => this.load_conditions(model, &path, window, cx),
                    Pick::Queue(model, verify) => this.check_queue(model, path, verify, window, cx),
                    Pick::WidthPolicy(model) => this.compare_ranges(
                        model,
                        crate::convergence::selection::Action::Policy(path),
                        window,
                        cx,
                    ),
                    Pick::Journal(stage) => {
                        this.run_journal(crate::journal::Action::Plan(stage, path), window, cx)
                    }
                    Pick::Destination => this.destination.update(cx, |input, cx| {
                        input.set_value(path.display().to_string(), window, cx);
                    }),
                    Pick::Open => this.start(path, None, window, cx),
                    Pick::AutoCsv => this.csv = Some(path),
                    Pick::EventPlan => {
                        this.run_events(crate::events::Action::Prepare(path), window, cx)
                    }
                    Pick::EventCounts => {
                        this.run_events(crate::events::Action::Counts(path), window, cx)
                    }
                    Pick::RegisterFollowup => {
                        this.run_events(crate::events::Action::Register(path), window, cx)
                    }
                    Pick::LinkageStudy => {
                        this.run_events(crate::events::Action::Linkage(path), window, cx)
                    }
                    Pick::ValidateFollowup => {
                        this.run_events(crate::events::Action::Validate(path), window, cx)
                    }
                    Pick::PoolKeys => {
                        this.run_events(crate::events::Action::PoolKeys(path), window, cx)
                    }
                    Pick::ReadTexts => {
                        this.run_events(crate::events::Action::Evidence(path), window, cx)
                    }
                    Pick::CheckTexts => {
                        this.run_events(crate::events::Action::CheckTexts(path), window, cx)
                    }
                    Pick::CorrectText => {
                        this.run_events(crate::events::Action::Correct(path), window, cx)
                    }
                    Pick::DdpModule | Pick::DdpModel | Pick::DdpData => {
                        if let Some(active) = &mut this.active {
                            active.paper.revoke();
                            if matches!(target, Pick::DdpData) {
                                active.paper.inputs.data = Some(path);
                            } else {
                                active.paper.inputs.source = Some(path);
                            }
                        }
                    }
                    Pick::Csv => this.run(Source::Csv(path), window, cx),
                    Pick::VerifyCsv => {
                        if let Some(active) = &this.active
                            && let Some(run) = active.study.runs.get(active.selected)
                            && run.kind == Kind::Csv
                        {
                            this.start(
                                active.folder.clone(),
                                Some(Action::Verify {
                                    id: run.id.clone(),
                                    source: Some(path),
                                }),
                                window,
                                cx,
                            );
                        }
                    }
                    Pick::ThinkTank => match Tool::select(path) {
                        Ok(tool) if this.creating => this.new_tool = Some(tool),
                        Ok(tool) => {
                            if let Some(active) = &mut this.active {
                                active.paper.clear_inputs();
                                active.tool = Some(tool);
                                active.prepared_python = None;
                                active.paper.verified = false;
                                active.forget_checks();
                                this.remember_tool();
                            }
                        }
                        Err(error) => this.error = Some(format!("{error:#}")),
                    },
                }
            })
            .ok();
        })
        .detach();
    }

    fn remember_tool(&mut self) {
        if let Some(active) = &self.active
            && let Some(tool) = &active.tool
            && let Err(error) = tool.save(&active.folder)
        {
            self.error = Some(format!(
                "이 연구의 Think Tank 설정을 저장하지 못했습니다. {error:#}"
            ));
        }
    }

    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let folder = PathBuf::from(self.destination.read(cx).value().trim());
        let question = self.question.read(cx).value().trim().to_owned();
        let hypothesis = self.hypothesis.read(cx).value().trim().to_owned();
        if question.is_empty() || !folder.is_absolute() {
            self.error = Some("연구 질문과 연구 폴더의 전체 경로를 입력하세요.".to_owned());
            cx.notify();
            return;
        }
        self.start(
            folder,
            Some(Action::Init {
                question,
                hypothesis,
            }),
            window,
            cx,
        );
    }

    fn run(&mut self, source: Source, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(active) = &self.active {
            let atol = self.atol.read(cx).value().trim().to_owned();
            self.start(
                active.folder.clone(),
                Some(Action::Run { source, atol }),
                window,
                cx,
            );
        }
    }

    fn lock_inputs(&self, disabled: bool, cx: &mut Context<Self>) {
        for input in [
            &self.question,
            &self.hypothesis,
            &self.destination,
            &self.atol,
            &self.max_steps,
            &self.codex_steps,
            &self.tolerance,
            &self.training_hours,
            &self.queue_seconds,
            &self.gpu_memory_percent,
            &self.gpu_ids,
            &self.ddp_nodes,
            &self.ddp_workers,
            &self.ddp_hours,
            &self.ddp_memory,
            &self.ddp_ids,
            &self.ddp_addr,
            &self.ddp_port,
        ]
        .into_iter()
        .chain(&self.two_body_inputs)
        .chain(&self.three_body_inputs)
        {
            input.update(cx, |input, cx| input.set_disabled(disabled, cx));
        }
    }

    // Only the live window can authorize another stage. Closing waits for the
    // current child to finish writing its checkpoint, then closes this window.
    fn run_stage<T: Send + 'static>(
        &mut self,
        label: &'static str,
        verify: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
        run: impl FnOnce() -> T + Send + 'static,
        finish: impl FnOnce(&mut Self, T, bool, &mut Window, &mut Context<Self>) + 'static,
    ) {
        if self.busy.is_some() {
            return;
        }
        self.error = None;
        self.busy = Some(label);
        self.execution = Some(if verify {
            Execution::Verifying
        } else {
            Execution::Advancing
        });
        self.lock_inputs(true, cx);
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx.background_executor().spawn(async move { run() }).await;
            this.update_in(cx, |this, window, cx| {
                let execution = this.execution.take();
                this.busy = None;
                if execution == Some(Execution::Closing) {
                    window.remove_window();
                    return;
                }
                finish(
                    this,
                    result,
                    execution == Some(Execution::Advancing),
                    window,
                    cx,
                );
                if this.busy.is_none() {
                    this.lock_inputs(false, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Only replace the displayed project after a complete, valid read.
    fn start(
        &mut self,
        folder: PathBuf,
        action: Option<Action>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy.is_some() {
            return;
        }
        let tool = self.tool().cloned();
        self.busy = Some(match &action {
            None => "연구 여는 중…",
            Some(Action::Init { .. }) => "Python 준비 및 연구 생성 중…",
            Some(Action::Run {
                source: Source::Demo,
                ..
            }) => "수치 예제 계산 중…",
            Some(Action::Run { .. }) => "CSV 분석 중…",
            Some(Action::Verify {
                source: Some(_), ..
            }) => "원본 CSV와 저장된 분석 대조 중…",
            Some(Action::Verify { .. }) => "저장된 실행 검증 중…",
        });
        self.error = None;
        cx.notify();
        self.lock_inputs(true, cx);
        let initializing = matches!(action, Some(Action::Init { .. }));
        if matches!(action, Some(Action::Verify { .. }))
            && let Some(active) = &mut self.active
        {
            active.verified = None;
        }
        let switching = action.is_none() || initializing;
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let mut verified = None;
                    let (study, tool) = match action {
                        None => (Study::open(&folder)?, Tool::saved(&folder)),
                        Some(job) => {
                            let tool =
                                tool.context("신뢰하는 Think Tank 폴더를 먼저 선택하세요")?;
                            if let Action::Verify { id, source } = &job {
                                verified = Some(VerifiedRun {
                                    id: id.clone(),
                                    csv_checked: source.is_some(),
                                });
                            }
                            (tool.execute(&folder, job)?, Some(tool))
                        }
                    };
                    anyhow::Ok(OpenStudy::new(folder, study, tool, verified))
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                this.busy = None;
                this.lock_inputs(false, cx);
                match result {
                    Ok(active) => {
                        let carried = this.carried.clone().filter(|_| initializing);
                        this.drop_carried(window, cx);
                        if switching {
                            this.track = if crate::journal::has_project(&active.folder)
                                || active.folder.join("study/observations.json").is_file()
                                || active.folder.join("study/registration.json").is_file()
                                || active.folder.join("study/linkage.json").is_file()
                                || active.folder.join("events/counts.json").is_file()
                            {
                                Track::Events
                            } else if active.paper.has_record() {
                                Track::Scholar
                            } else if active.auto.has_record() || active.has_convergence() {
                                Track::Auto
                            } else if !active.study.runs.is_empty() {
                                Track::Manual
                            } else if active
                                .tool
                                .as_ref()
                                .is_some_and(|t| t.scholar_sha256.is_some())
                            {
                                Track::Scholar
                            } else {
                                Track::Auto
                            };
                            this.mode = Mode::Auto;
                            if !initializing
                                && this
                                    .active
                                    .as_ref()
                                    .is_none_or(|old| old.folder != active.folder)
                            {
                                this.agent = Engine::default();
                            }
                            this.csv = None;
                            for input in [
                                &this.atol,
                                &this.max_steps,
                                &this.codex_steps,
                                &this.tolerance,
                                &this.ddp_nodes,
                                &this.ddp_workers,
                                &this.ddp_hours,
                                &this.ddp_memory,
                                &this.ddp_ids,
                                &this.ddp_addr,
                                &this.ddp_port,
                            ] {
                                input.update(cx, |input, cx| input.set_value("", window, cx));
                            }
                            this.set_conditions(carried, window, cx);
                        }
                        this.active = Some(active);
                        this.creating = false;
                        if initializing {
                            this.remember_tool();
                            for input in [&this.question, &this.hypothesis, &this.destination] {
                                input.update(cx, |input, cx| input.set_value("", window, cx));
                            }
                            this.new_tool = None;
                        }
                    }
                    Err(error) => this.error = Some(format!("{error:#}")),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl ResearchWindow {
    fn palette(&self) -> Palette {
        Palette {
            control_height: gpui::rems(2.125),
            font_size: gpui::rems(0.875),
            ..self.tokens.palette()
        }
    }

    fn button(
        &self,
        id: &'static str,
        label: impl Into<SharedString>,
        variant: ButtonVariant,
    ) -> Button {
        let label = label.into();
        variant
            .apply(Button::new(id), self.palette())
            .accessibility_label(label.clone())
            .disabled(self.busy.is_some())
            .flex_none()
            .child(label)
    }

    /// The same choice as in the manuscript editor. Permission given for one
    /// agent never carries over to the other.
    fn agent_choice(&self, cx: &Context<Self>) -> gpui::Stateful<Div> {
        let t = self.tokens;
        div()
            .id("research-agent")
            .role(Role::RadioGroup)
            .aria_label("작업할 AI")
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .child(
                div()
                    .text_sm()
                    .text_color(t.muted)
                    .mr_1()
                    .child("작업할 AI"),
            )
            .children(
                [
                    ("agent-codex", Engine::Codex),
                    ("agent-claude", Engine::Claude),
                ]
                .map(|(id, agent)| {
                    let selected = self.agent == agent;
                    self.button(
                        id,
                        agent.name(),
                        if selected {
                            ButtonVariant::Secondary
                        } else {
                            ButtonVariant::Ghost
                        },
                    )
                    .current(selected)
                    .when(selected, |b| b.text_color(t.accent))
                    .on_click(cx.listener(move |this, _, _, cx| this.choose_agent(agent, cx)))
                }),
            )
    }

    fn choose_agent(&mut self, agent: Engine, cx: &mut Context<Self>) {
        if self.agent == agent {
            return;
        }
        self.agent = agent;
        self.error = None;
        if let Some(active) = &mut self.active {
            active.paper.revoke();
        }
        cx.notify();
    }

    fn picker(
        &self,
        id: &'static str,
        label: &'static str,
        target: Pick,
        variant: ButtonVariant,
        cx: &Context<Self>,
    ) -> Button {
        self.button(id, label, variant)
            .on_click(cx.listener(move |this, _, window, cx| this.choose(target, window, cx)))
    }

    fn toolbar(&self, cx: &Context<Self>) -> Div {
        let t = self.tokens;
        div()
            .h(px(54.))
            .flex_none()
            .flex()
            .items_center()
            .gap_2()
            .px_4()
            .bg(t.surface)
            .border_b_1()
            .border_color(t.border)
            .child(
                div()
                    .size(px(22.))
                    .rounded(px(6.))
                    .bg(t.accent)
                    .text_color(t.on_accent)
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child("P"),
            )
            .child(
                div()
                    .font_family(t.heading)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("연구 작업공간"),
            )
            .when(!self.creating, |bar| {
                bar.children(
                    [
                        ("paper-tab", "논문 연구", Track::Scholar),
                        ("events-tab", "연구 검증", Track::Events),
                        ("auto-tab", "수치 연구", Track::Auto),
                        ("manual-tab", "수동 분석", Track::Manual),
                    ]
                    .into_iter()
                    .map(|(id, label, track)| {
                        let selected = self.track == track;
                        self.button(
                            id,
                            label,
                            if selected {
                                ButtonVariant::Secondary
                            } else {
                                ButtonVariant::Ghost
                            },
                        )
                        .current(selected)
                        .when(selected, |b| b.text_color(t.accent))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(active) = &mut this.active {
                                active.paper.clear_inputs();
                            }
                            this.track = track;
                            this.error = None;
                            cx.notify();
                        }))
                    }),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_xs()
                    .text_color(t.accent)
                    .children(self.busy),
            )
            .when(!self.creating, |bar| {
                bar.child(
                    self.button("refresh", "새로고침", ButtonVariant::Ghost)
                        .on_click(cx.listener(|this, _, window, cx| {
                            if let Some(active) = &this.active {
                                this.start(active.folder.clone(), None, window, cx);
                            }
                        })),
                )
                .child(
                    self.button("new-study", "새 연구", ButtonVariant::Outline)
                        .on_click(cx.listener(|this, _, window, cx| {
                            if let Some(active) = &mut this.active {
                                active.paper.clear_inputs();
                            }
                            this.drop_carried(window, cx);
                            this.creating = true;
                            this.error = None;
                            this.question.focus_handle(cx).focus(window, cx);
                            cx.notify();
                        })),
                )
            })
            .child(self.picker(
                "open-study",
                "연구 열기",
                Pick::Open,
                ButtonVariant::Outline,
                cx,
            ))
    }

    fn prepare_python(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(active) = &self.active else { return };
        let Some(tool) = active.tool.clone() else {
            return;
        };
        let folder = active.folder.clone();
        self.run_stage(
            "연구용 Python 준비 중…",
            true,
            window,
            cx,
            move || {
                tool.script(&folder, crate::research::Script::Manual, true)
                    .map(|cmd| cmd.get_program().to_owned().into())
            },
            |this, result, _, _, _| match result {
                Ok(path) => {
                    if let Some(active) = &mut this.active {
                        active.prepared_python = Some(path);
                    }
                }
                Err(error) => this.error = Some(format!("{error:#}")),
            },
        );
    }

    fn tool_choice(&self, cx: &Context<Self>) -> Div {
        let t = self.tokens;
        let mut block = div().flex_none().flex().flex_col().gap_2().child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .child("로컬 Think Tank"),
                )
                .child(self.picker(
                    "local-tool",
                    if self.tool().is_some() {
                        "변경"
                    } else {
                        "폴더 선택"
                    },
                    Pick::ThinkTank,
                    ButtonVariant::Outline,
                    cx,
                )),
        );
        if let Some(tool) = self.tool() {
            block = block
                .child(path_label("tool-path", tool.root.display().to_string(), t))
                .child(hint(
                    t,
                    format!("research.py · SHA-256 {}", short(&tool.sha256)),
                ));
            if self.creating || self.track == Track::Scholar {
                block = block.child(hint(t, match &tool.scholar_sha256 {
                    Some(hash) => format!("논문 연구 도구 · SHA-256 {}", short(hash)),
                    None => "논문 연구에는 scripts/scholar.py가 필요합니다. 해당 모듈을 포함한 로컬 Think Tank를 확인하고 변경을 눌러 다시 선택하세요.".into(),
                }));
            }
            if self.creating || self.track == Track::Auto {
                block = block.child(hint(t, match &tool.auto_sha256 {
                    Some(hash) => format!("자율 연구 도구 · SHA-256 {}", short(hash)),
                    None => "자율 연구를 사용하려면 변경을 눌러 scripts/autoresearch.py가 있는 폴더를 선택하세요.".into(),
                }));
            }
        } else {
            block = block.child(hint(t, "scripts/research.py가 있는 신뢰할 수 있는 폴더를 선택하세요. 이 연구에만 설정됩니다."));
        }
        block = block.child(hint(t, "연구를 만들거나 시작할 때 필요한 uv 최신 안정판과 Python 3.15.3을 이 도구 폴더에 자동 설치합니다. 열기·재개·재검산에는 설치하지 않습니다."));
        if !self.creating
            && let Some(active) = &self.active
            && active.tool.is_some()
        {
            block = if let Some(path) = &active.prepared_python {
                block.child(path_label(
                    "prepared-python",
                    format!("준비된 Python · {}", path.display()),
                    t,
                ))
            } else {
                block.child(
                    self.button(
                        "prepare-python",
                        "연구용 Python 준비",
                        ButtonVariant::Outline,
                    )
                    .on_click(cx.listener(|this, _, window, cx| this.prepare_python(window, cx))),
                )
            };
        }
        block
    }

    fn form(&self, window: &Window, cx: &Context<Self>) -> gpui::Stateful<Div> {
        let t = self.tokens;
        let busy = self.busy.is_some();
        let outdated = self
            .new_tool
            .as_ref()
            .is_some_and(|tool| !tool.supports(self.agent));
        let form = t.panel().w_full().max_w(px(670.)).flex_none().p_6().flex().flex_col().gap_4()
            .child(div().text_xl().font_weight(FontWeight::SEMIBOLD).child("새 연구"))
            .child(hint(t, "질문을 저장한 뒤 논문 연구, 수치 연구 또는 수동 분석을 선택하세요. 논문 연구는 별도 동의 후 전문·인용 조사부터 초안 작성까지 진행합니다. 공개 데이터 사용은 선택 사항입니다."))
            .children(self.carried_text().map(|text| hint(t, text).text_color(t.accent)))
            .child(t.field("question", "연구 질문", &self.question, window, cx))
            .child(hint(t, "논문 연구를 사용하려면 질문에서 개인정보와 비공개 자료를 빼세요."))
            .child(t.field("hypothesis", "가설 (선택)", &self.hypothesis, window, cx))
            .child(div().flex().gap_2().items_end()
                .child(div().flex_1().min_w_0().child(t.field("destination", "연구 폴더", &self.destination, window, cx)))
                .child(self.picker("browse-destination", "찾기", Pick::Destination, ButtonVariant::Outline, cx).h(px(40.))))
            .child(div().flex().flex_col().gap_1()
                .child(self.agent_choice(cx))
                .child(hint(t, "논문 연구와 AI 자율 연구에 사용합니다. 시작한 뒤에는 바꿀 수 없습니다. 여기서 고른 것만으로 내용을 보내지는 않습니다.")))
            .child(div().pt_3().border_t_1().border_color(t.border).child(self.tool_choice(cx)))
            .when(outdated, |form| form.child(hint(t, NEEDS_UPDATE).text_color(self.palette().error)))
            .child(div().flex().items_center().justify_end().gap_2().mt_1()
                .when(self.active.is_some(), |row| row.child(
                    self.button("cancel-new", "현재 연구로 돌아가기", ButtonVariant::Ghost)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.drop_carried(window, cx);
                            this.creating = false;
                            this.error = None;
                            cx.notify();
                        }))))
                .child(self.button("init-study", "연구 만들기", ButtonVariant::Primary)
                    .disabled(busy || outdated || self.new_tool.is_none())
                    .on_click(cx.listener(|this, _, window, cx| this.create(window, cx)))));
        div()
            .id("new-study-form")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .items_center()
            .p_6()
            .child(form)
    }

    fn controls(&self, window: &Window, cx: &Context<Self>) -> Div {
        let t = self.tokens;
        let disabled = self.busy.is_some() || self.tool().is_none();
        t.panel()
            .flex_none()
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(div().font_weight(FontWeight::SEMIBOLD).child("수렴성 분석"))
            .child(t.field("atol", "절대 허용치 (선택)", &self.atol, window, cx))
            .child(
                self.picker(
                    "analyze-csv",
                    "CSV 선택 후 분석",
                    Pick::Csv,
                    ButtonVariant::Primary,
                    cx,
                )
                .disabled(disabled),
            )
            .child(hint(
                t,
                "UTF-8 · size,value 헤더 · 양의 정수와 유한한 실수. 인접 값의 변화를 살핍니다.",
            ))
            .child(
                self.button("run-demo", "수치 예제 실행", ButtonVariant::Outline)
                    .disabled(disabled)
                    .on_click(
                        cx.listener(|this, _, window, cx| this.run(Source::Demo, window, cx)),
                    ),
            )
            .child(hint(
                t,
                "내장 예제는 x²의 0~1 적분을 계산합니다. 기본 절대오차 허용치는 1e-6입니다.",
            ))
            .child(
                div()
                    .pt_3()
                    .border_t_1()
                    .border_color(t.border)
                    .child(self.tool_choice(cx)),
            )
    }

    fn history(&self, active: &OpenStudy, cx: &Context<Self>) -> Div {
        let t = self.tokens;
        let (selected_index, other, items): (_, _, Vec<_>) = if self.track == Track::Auto {
            let auto = &active.auto;
            let entries = auto
                .state()
                .into_iter()
                .flat_map(|state| &state.steps)
                .map(|step| (format!("실험 #{}", step.index), step.action.clone()))
                .collect();
            (auto.selected, auto.comparison, entries)
        } else {
            let entries = active
                .study
                .runs
                .iter()
                .enumerate()
                .map(|(i, run)| {
                    let detail = run
                        .input
                        .as_ref()
                        .and_then(|input| input.path.file_name())
                        .map(|file| file.to_string_lossy().into_owned())
                        .unwrap_or_else(|| short(&run.id));
                    (run_label(i, run), detail)
                })
                .collect();
            (active.selected, active.comparison, entries)
        };
        let count = items.len();
        let entries = items
            .into_iter()
            .enumerate()
            .rev()
            .map(|(i, (label, detail))| {
                let selected = selected_index == i;
                let comparing = other == Some(i);
                let pick = |compare| {
                    cx.listener(move |this, _: &gpui::ClickEvent, _, cx| {
                        if let Some(active) = &mut this.active {
                            if this.track == Track::Auto {
                                active.auto.select(i, compare);
                            } else {
                                active.select(i, compare);
                            }
                            cx.notify();
                        }
                    })
                };
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        ButtonVariant::Ghost
                            .apply(Button::new(("run", i)), self.palette())
                            .disabled(self.busy.is_some())
                            .accessibility_label(label.clone())
                            .current(selected)
                            .flex_1()
                            .min_w_0()
                            .h(px(56.))
                            .justify_start()
                            .px_2()
                            .when(selected, |b| {
                                b.bg(self.palette().highlight).text_color(t.accent)
                            })
                            .on_click(pick(false))
                            .child(
                                div()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(div().font_weight(FontWeight::MEDIUM).child(label))
                                    .child(hint(t, detail).truncate()),
                            ),
                    )
                    .when(!selected, |row| {
                        row.child(
                            ButtonVariant::Ghost
                                .apply(Button::new(("compare", i)), self.palette())
                                .disabled(self.busy.is_some())
                                .accessibility_label(format!("{}번 실행 비교 전환", i + 1))
                                .current(comparing)
                                .text_xs()
                                .px_2()
                                .when(comparing, |b| b.bg(t.field))
                                .on_click(pick(true))
                                .child(if comparing { "해제" } else { "비교" }),
                        )
                    })
            });
        t.panel()
            .flex_none()
            .p_2()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .p_2()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("실행 기록  {count}")),
            )
            .when(count == 0, |v| {
                v.child(hint(t, "아직 실행한 실험이 없습니다.").p_2())
            })
            .children(entries)
    }
}

impl ResearchWindow {
    fn summary(&self, active: &OpenStudy, index: usize, cx: &Context<Self>) -> Div {
        let t = self.tokens;
        let run = &active.study.runs[index];
        let primary = index == active.selected;
        let color = if primary { t.accent } else { t.chart[0] };
        let mut details = vec![format!("관측점 {}개", run.points.len())];
        if let Some(atol) = run.conditions.as_ref().and_then(|c| c.atol) {
            details.push(format!("허용치 {atol:e}"));
        }
        if let Some(python) = &run.python {
            details.push(format!("Python {python}"));
        }
        if let Some(hash) = &run.code_sha256 {
            details.push(format!("코드 {}", short(hash)));
        }
        let mut card = t
            .panel()
            .flex_1()
            .min_w_0()
            .p_4()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .size(px(9.))
                            .bg(color)
                            .when(primary, |v| v.rounded_full()),
                    )
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(color)
                            .child(run_label(index, run)),
                    ),
            )
            .child(hint(t, details.join("  ·  ")));
        if let Some(input) = &run.input {
            card = card.child(path_label(
                if primary {
                    "primary-input"
                } else {
                    "comparison-input"
                },
                format!(
                    "{}  ·  SHA-256 {}  ·  {}",
                    input.path.file_name().unwrap_or_default().to_string_lossy(),
                    short(&input.sha256),
                    input.path.parent().unwrap_or(&input.path).display()
                ),
                t,
            ));
        }
        card = card
            .child(div().mt_1().font_weight(FontWeight::SEMIBOLD).child("결론"))
            .child(run.conclusion.clone())
            .child(
                div()
                    .mt_1()
                    .text_color(t.accent)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("다음 실험"),
            )
            .child(run.next_step.clone());
        if primary && run.code_sha256.is_some() {
            let id = run.id.clone();
            let folder = active.folder.clone();
            card = card.child(
                div()
                    .mt_1()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        self.button("verify", "저장된 실행 검증", ButtonVariant::Outline)
                            .disabled(self.busy.is_some() || active.tool.is_none())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.start(
                                    folder.clone(),
                                    Some(Action::Verify {
                                        id: id.clone(),
                                        source: None,
                                    }),
                                    window,
                                    cx,
                                );
                            })),
                    )
                    .flex_wrap()
                    .when(run.kind == Kind::Csv, |v| {
                        v.child(
                            self.picker(
                                "verify-csv",
                                "원본 CSV 대조",
                                Pick::VerifyCsv,
                                ButtonVariant::Outline,
                                cx,
                            )
                            .disabled(self.busy.is_some() || active.tool.is_none()),
                        )
                    })
                    .when_some(
                        active.verified.as_ref().filter(|v| v.id == run.id),
                        |v, check| {
                            v.child(
                                hint(
                                    t,
                                    if check.csv_checked {
                                        "원본 CSV와 재계산 일치"
                                    } else if run.kind == Kind::Csv {
                                        "저장 수치만 일치"
                                    } else {
                                        "재계산 일치"
                                    },
                                )
                                .text_color(t.accent),
                            )
                            .child(
                                self.button(
                                    "manual-draft",
                                    "검산 결과로 원고 열기",
                                    ButtonVariant::Outline,
                                )
                                .on_click(cx.listener(|this, _, _, cx| this.edit_manual(cx))),
                            )
                        },
                    ),
            );
        }
        card
    }

    fn study_header(&self, active: &OpenStudy) -> Div {
        let t = self.tokens;
        let study = &active.study;
        t.panel()
            .p_4()
            .flex_none()
            .flex()
            .flex_col()
            .gap_2()
            .child(path_label(
                "study-path",
                active.folder.display().to_string(),
                t,
            ))
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(study.question.clone()),
            )
            .children(
                [
                    ("입력한 가설", Some(study.hypothesis.as_str())),
                    ("대안 가설", study.alternative.as_deref()),
                    ("초기 계획", study.plan.as_deref()),
                    ("중단 기준", study.stop_when.as_deref()),
                ]
                .into_iter()
                .filter_map(|(label, value)| {
                    let text = value.filter(|s| !s.is_empty())?;
                    Some(
                        div()
                            .text_color(t.muted)
                            .child(format!("{label}  ·  {text}")),
                    )
                }),
            )
    }

    fn results(&self, active: &OpenStudy, cx: &Context<Self>) -> Div {
        let t = self.tokens;
        let mut content = div()
            .flex()
            .flex_col()
            .gap_3()
            .flex_none()
            .child(self.study_header(active));
        if let Some(trend) = &active.trend {
            content = content
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .gap_3()
                        .child(self.summary(active, active.selected, cx))
                        .children(active.comparison.map(|i| self.summary(active, i, cx))),
                )
                .child(trend.render(t, active.selected, active.comparison));
        } else {
            content = content.child(t.panel().p_6().flex_none().flex().flex_col().gap_3()
                .child(div().font_weight(FontWeight::SEMIBOLD).child("첫 실험을 선택하세요"))
                .child("계산하거나 측정한 크기와 값을 CSV로 불러오면 크기에 따른 변화와 다음 실험을 확인할 수 있습니다.")
                .child(hint(t, "수치 예제는 분석 절차를 확인하는 별도 계산입니다. 연구 질문의 증거로 해석하지 마세요.")));
        }
        content
    }
}

fn hint(tokens: Tokens, text: impl Into<gpui::SharedString>) -> Div {
    div().text_xs().text_color(tokens.muted).child(text.into())
}

fn path_label(id: &'static str, path: String, tokens: Tokens) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_wrap()
        .overflow_x_scroll()
        .children(
            path.split_inclusive(['/', '\\'])
                .map(|part| hint(tokens, part.to_owned()).flex_none()),
        )
}

fn short(text: &str) -> String {
    text.chars().take(12).collect()
}

fn run_label(index: usize, run: &Run) -> String {
    let kind = match run.kind {
        Kind::Demo => "수치 예제",
        Kind::Csv => "CSV 입력",
    };
    format!("#{}  {kind}", index + 1)
}

impl Render for ResearchWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.tokens;
        let error = self.palette().error;
        let layout = div()
            .size_full()
            .flex()
            .flex_col()
            .bg(t.canvas)
            .font_family(t.font)
            .text_color(t.ink)
            .text_size(px(14.))
            .child(self.toolbar(cx))
            .children(self.error.as_ref().map(|message| {
                div()
                    .id("research-error")
                    .role(Role::Alert)
                    .flex_none()
                    .max_h(px(108.))
                    .overflow_y_scroll()
                    .px_4()
                    .py_2()
                    .text_color(error)
                    .bg(error.opacity(0.06))
                    .aria_label(message.clone())
                    .child(message.clone())
            }));
        if !self.creating
            && let Some(active) = &self.active
        {
            layout.child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .gap_3()
                    .p_3()
                    .child(
                        div()
                            .id(match self.track {
                                Track::Scholar => "paper-sidebar",
                                Track::Events => "events-sidebar",
                                Track::Auto if active.has_convergence() => "convergence-sidebar",
                                Track::Auto => "auto-sidebar",
                                Track::Manual => "research-sidebar",
                            })
                            .w(px(298.))
                            .flex_none()
                            .min_h_0()
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .child(match self.track {
                                Track::Scholar => self.paper_controls(active, window, cx),
                                Track::Events => self.event_controls(active, cx),
                                Track::Auto => {
                                    let saved = active.has_convergence();
                                    div()
                                        .flex_none()
                                        .flex()
                                        .flex_col()
                                        .gap_3()
                                        .when(saved, |v| {
                                            v.child(self.convergence_controls(active, cx))
                                        })
                                        .when(!saved || active.auto.has_record(), |v| {
                                            v.child(self.auto_controls(active, window, cx))
                                        })
                                }
                                Track::Manual => self.controls(window, cx),
                            })
                            .when(
                                self.track == Track::Manual
                                    || self.track == Track::Auto
                                        && (active.auto.has_record()
                                            || self.model.is_none() && !active.has_convergence()),
                                |sidebar| sidebar.child(self.history(active, cx)),
                            ),
                    )
                    .child(
                        div()
                            .id(match self.track {
                                Track::Scholar => active.paper.page_id(),
                                Track::Events => "event-results".into(),
                                Track::Manual => "research-results".into(),
                                Track::Auto if active.auto.show_report => "report".into(),
                                Track::Auto => "auto-results".into(),
                            })
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .overflow_y_scroll()
                            .child(match self.track {
                                Track::Scholar => self.paper_results(active, cx),
                                Track::Events => self.event_results(active),
                                Track::Auto => self.auto_results(active, cx),
                                Track::Manual => self.results(active, cx),
                            }),
                    ),
            )
        } else {
            layout.child(self.form(window, cx))
        }
    }
}
