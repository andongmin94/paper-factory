//! The paper track shares the research window's stage and close controls.
//! Reading a record or switching pages never grants permission to run it.
mod ddp;
mod python;
mod sources;

use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

use super::*;
use crate::{
    autonomy::Status,
    research::Script,
    scholar::{
        Job, PythonExperiment, Record, Scope, Snapshot,
        ddp::{Config, Kind, Network},
        workload::{Finetune, Inputs, Workload},
    },
    workspace::EDITOR_FONT,
};

fn whole_bodies(name: &str) -> String {
    format!(
        "설계와 검토 단계에는 {name}에 저장한 본문 전체를 보냅니다. 초안 작성과 교정 단계에는 본문 중 채택한 인용문과 앞뒤 문맥만 보냅니다."
    )
}

fn batched_bodies(name: &str) -> String {
    format!(
        "{name}에 한 번에 최대 5편, 합계 280,000자까지 각 편의 본문 전체를 보냅니다. 이후 설계와 검토에는 문헌별 요약과 인용을 사용합니다."
    )
}

const PRIOR_EXCERPTS: &str =
    "이전 방식의 모델 입력 범위입니다. 본문이 편당 70,000자를 넘으면 각 절의 앞부분만 포함합니다.";

#[derive(Clone, Copy, Default, PartialEq)]
enum Page {
    #[default]
    Progress,
    Literature(usize),
    Section(usize, usize, usize),
    Evidence,
    Experiments,
    Paper,
}

#[derive(Default)]
pub(super) struct PaperStudy {
    saved: Option<Arc<Snapshot>>,
    error: Option<String>,
    page: Page,
    paper_limit: Option<usize>,
    experiment: python::Choice,
    ddp_kind: Kind,
    workload: Workload,
    pub(super) inputs: Inputs,
    // In-memory permission for the current sequence only.
    grant: Option<(Config, Network)>,
    pause: Option<python::TrainingPause>,
    search_started: Option<Instant>,
    pub(super) verified: bool,
}

impl PaperStudy {
    pub(super) fn revoke(&mut self) {
        self.grant = None;
        self.inputs.trust_module = false;
    }

    pub(super) fn clear_inputs(&mut self) {
        self.grant = None;
        self.inputs = Inputs::default();
    }

    pub(super) fn open(folder: &Path, question: &str) -> Self {
        match Snapshot::open(folder, question) {
            Ok(saved) => Self {
                saved: saved.map(Arc::new),
                ..Self::default()
            },
            Err(error) => Self {
                error: Some(format!("{error:#}")),
                ..Self::default()
            },
        }
    }

    fn start_scope(&self, allow_data: bool, python: Option<PythonExperiment>) -> Scope {
        match self.paper_limit {
            Some(paper_limit) => Scope::Large {
                paper_limit,
                allow_data,
                python,
            },
            None if allow_data => Scope::WithData,
            None => Scope::FullText,
        }
    }

    pub(super) fn has_record(&self) -> bool {
        self.saved.is_some() || self.error.is_some()
    }

    pub(super) fn page_id(&self) -> gpui::SharedString {
        match self.page {
            Page::Progress => "paper-progress".into(),
            Page::Literature(n) => format!("paper-literature-{n}").into(),
            Page::Section(i, j, offset) => format!("paper-body-{i}-{j}-{offset}").into(),
            Page::Evidence => "paper-evidence".into(),
            Page::Experiments => "paper-experiments".into(),
            Page::Paper => "paper-manuscript".into(),
        }
    }
}

impl ResearchWindow {
    fn paper_job(&mut self, job: Job, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy.is_some() || self.track != Track::Scholar {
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
        let previous = active.paper.saved.clone();
        let inputs = active.paper.inputs.clone();
        let network = active
            .paper
            .grant
            .filter(|(config, _)| job.python() == Some(PythonExperiment::Ddp(*config)))
            .map(|(_, net)| net);
        active.paper.verified = false;
        if job.is_training_step(previous.as_deref()) {
            active.paper.pause = Some(python::TrainingPause::Waiting);
            Self::watch_training(folder.clone(), cx);
        }
        let searching = job.is_search_step(previous.as_deref());
        if searching {
            let start = Instant::now();
            active.paper.search_started = Some(start);
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_secs(5)).await;
                    let running = this.update(cx, |this, cx| {
                        let active = this.active.as_ref().and_then(|a| a.paper.search_started)
                            == Some(start);
                        if active {
                            cx.notify();
                        }
                        active
                    });
                    if !running.unwrap_or(false) {
                        break;
                    }
                }
            })
            .detach();
        }
        let label = match job {
            Job::Step(..) if searching => "공개 문헌 검색 중…",
            Job::Start(_, scope) if scope.python().is_some() => "실험 환경 준비 및 연구 시작 중…",
            Job::Start(Engine::Codex, _) => "Codex 준비 및 논문 연구 시작 중…",
            Job::Start(Engine::Claude, _) => "Claude Code 준비 및 논문 연구 시작 중…",
            Job::Step(Engine::Codex, _) => "Codex로 논문 연구 진행 중…",
            Job::Step(Engine::Claude, _) => "Claude Code로 논문 연구 진행 중…",
            Job::Verify => "오프라인 재검산 중…",
            Job::VerifyPython(PythonExperiment::Cpu) => "CPU Python 재검산 중…",
            Job::VerifyPython(PythonExperiment::Cuda) => "CUDA 학습 재검산 중…",
            Job::VerifyPython(PythonExperiment::LongCuda(_)) => "장시간 CUDA 재학습·검산 중…",
            Job::VerifyPython(PythonExperiment::Ddp(_)) => "DDP 재학습·검산 중…",
        };
        self.run_stage(
            label,
            job.is_verify(),
            window,
            cx,
            move || {
                match job.execute(
                    &tool.with_agent(job.allowed()),
                    &folder,
                    &question,
                    previous.as_deref(),
                    network,
                    &inputs,
                ) {
                    Ok(saved) => Ok(saved),
                    // A failed request can still consume budget. Never retry it automatically.
                    Err(error) => Err((
                        format!("{error:#}"),
                        Box::new(PaperStudy::open(&folder, &question)),
                    )),
                }
            },
            move |this, result, advancing, window, cx| {
                let Some(active) = &mut this.active else {
                    return;
                };
                active.paper.search_started = None;
                let pause = active.paper.pause.take();
                match result {
                    Ok(saved) => {
                        let next = job.next(saved.record.status);
                        active.paper.saved = Some(Arc::new(saved));
                        active.paper.verified = job.is_verify();
                        if advancing && let Some(next) = next {
                            this.paper_job(next, window, cx);
                            return;
                        }
                    }
                    Err((message, saved)) => {
                        // A setup error before start leaves the user's device choice intact.
                        if saved.has_record() || active.paper.has_record() {
                            active.paper = *saved;
                        }
                        if pause != Some(python::TrainingPause::Requested)
                            || !message.contains("학습을 일시정지했습니다")
                        {
                            this.error = Some(message);
                        }
                    }
                }
                active.paper.clear_inputs();
                if network.is_some() {
                    for input in [&this.ddp_addr, &this.ddp_port] {
                        input.update(cx, |input, cx| input.set_value("", window, cx));
                    }
                }
            },
        );
    }

    fn edit_paper(&mut self, cx: &mut Context<Self>) {
        let Some(active) = &self.active else { return };
        let Some(text) = active
            .paper
            .saved
            .as_ref()
            .and_then(|saved| saved.editable_paper(active.paper.verified))
        else {
            return;
        };
        // Use precisely the text that passed verification, without rereading a
        // potentially changed file or touching any open editor.
        self.open_checked_draft(Ok(text.replace("\r\n", "\n")), cx);
    }

    fn paper_limit_picker(&self, selected: Option<usize>, cx: &Context<Self>) -> Div {
        let choose = |id, label, limit| {
            let current = selected == limit;
            self.button(id, label, ButtonVariant::Outline)
                .current(current)
                .when(current, |b| {
                    b.bg(self.palette().highlight)
                        .text_color(self.tokens.accent)
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(active) = &mut this.active {
                        active.paper.revoke();
                        active.paper.paper_limit = limit;
                        if limit.is_none() {
                            active.paper.clear_inputs();
                            active.paper.experiment = python::Choice::default();
                        }
                        cx.notify();
                    }
                }))
        };
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("본문 수 상한"),
            )
            .child(choose("small-study", "기본  ·  최대 2편", None))
            .child(hint(self.tokens, "대규모 연구  ·  1~50편"))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .child(choose("limit-1", "1편", Some(1)))
                    .child(choose("limit-10", "10편", Some(10)))
                    .child(choose("limit-30", "30편", Some(30)))
                    .child(choose("limit-50", "50편", Some(50))),
            )
            .when_some(selected, |panel, n| {
                panel.child(
                    div()
                        .flex()
                        .justify_between()
                        .items_center()
                        .child(
                            choose("fewer-papers", "−1편", Some(n - 1))
                                .disabled(n <= 1 || self.busy.is_some()),
                        )
                        .child(format!("최대 {n}편"))
                        .child(
                            choose("more-papers", "+1편", Some(n + 1))
                                .disabled(n >= 50 || self.busy.is_some()),
                        ),
                )
            })
    }

    pub(super) fn paper_controls(
        &self,
        active: &OpenStudy,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let t = self.tokens;
        let view = &active.paper;
        let record = view.saved.as_ref().map(|s| &s.record);
        let agent = record.map_or(self.agent, |r| r.agent);
        let name = agent.name();
        let outdated = active
            .tool
            .as_ref()
            .is_some_and(|tool| tool.check_agent(agent, Script::Scholar).is_err());
        let mut disabled = self.busy.is_some()
            || outdated
            || active
                .tool
                .as_ref()
                .is_none_or(|t| t.scholar_sha256.is_none());
        let advancing = matches!(
            self.execution,
            Some(Execution::Advancing | Execution::Pausing | Execution::Closing)
        );
        let mut controls = t.panel().flex_none().p_4().flex().flex_col().gap_3();
        if let Some(record) = record {
            let status = match record.status {
                Status::Running if advancing => "진행 중",
                Status::Running => "일시정지",
                Status::Completed => "완료",
                Status::Inconclusive => "판단 유보",
                Status::BudgetExhausted => "예산 소진",
            };
            controls = controls
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(status))
                        .child(hint(
                            t,
                            format!(
                                "{name}  {} / {}회",
                                record.codex_requests, record.max_requests
                            ),
                        )),
                )
                .child(div().w_full().h(px(6.)).rounded_full().bg(t.field).child(
                    div().h_full().rounded_full().bg(t.accent).w(gpui::relative(
                        record.codex_requests as f32 / record.max_requests as f32,
                    )),
                ))
                .children(
                    record
                        .search_requests
                        .map(|n| hint(t, format!("검색 단계 시도  ·  {n} / 2회"))),
                )
                .child(hint(
                    t,
                    match record.scope() {
                        Scope::Legacy => "서지·초록 조사  ·  v1",
                        Scope::FullText => "전문·인용 조사",
                        Scope::WithData => "전문·인용 조사와 공개 데이터",
                        Scope::Large {
                            allow_data: true, ..
                        } => "대규모 연구와 공개 데이터",
                        Scope::Large { .. } => "대규모 연구",
                    },
                ))
                .children(
                    record
                        .host_python
                        .as_ref()
                        .map(|version| hint(t, format!("연구 시작 시 Python {version}"))),
                )
                .children(record.scope().python().map(|device| {
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(device.title())
                }))
                .children(record.worker_python().map(|version| {
                    hint(
                        t,
                        format!(
                            "실험용 Python {version}  ·  재개와 재검산에도 같은 버전이 필요합니다."
                        ),
                    )
                }))
                .children(record.scope().paper_limit().map(|limit| {
                    hint(
                        t,
                        format!(
                            "본문 {} / {}편 읽음  ·  상한 {limit}편",
                            record.read_count(),
                            record.review_sources.texts.len()
                        ),
                    )
                }))
                .child(div().text_color(t.accent).child(record.phase.clone()))
                .when_some(view.search_started, |panel, start| {
                    let seconds = start.elapsed().as_secs();
                    panel.child(hint(t, format!("검색 시작 후 {}분 {:02}초  ·  검색을 마치면 확보한 본문 수와 검색 횟수를 갱신합니다.", seconds / 60, seconds % 60)))
                })
                .child(hint(
                    t,
                    format!(
                        "저장된 단계 {}개  ·  공개 문헌 {}건",
                        record.steps.len(),
                        record.sources.len()
                    ),
                ));
        }
        if view.error.is_some() {
            controls = controls.child(
                "논문 연구 기록을 확인하고 새로고침하세요. 다른 탭의 분석은 계속 볼 수 있습니다.",
            );
        } else if advancing {
            controls = controls.child(self.pause_button(cx))
                .child(hint(t, "현재 단계를 마치고 저장한 뒤 멈춥니다. 이미 시작한 요청은 사용량에 포함될 수 있습니다."));
            match record.and_then(|r| r.scope().python()) {
                Some(PythonExperiment::LongCuda(budget)) => {
                    controls = controls.child(budget.summary(t))
                }
                Some(PythonExperiment::Ddp(config)) => {
                    controls = controls.child(ddp::summary(t, config))
                }
                _ => {}
            }
            if let Some(state) = view.pause {
                controls = controls.child(self.training_pause_button(state, cx))
                    .child(hint(t, "학습 일시정지는 실행기에 지금 중지를 요청합니다. 같은 설정으로 재개하면 마지막 저장분을 사용합니다. 저장분이 없으면 해당 학습을 처음부터 실행합니다."));
            }
        } else if record.is_none_or(|r| r.status == Status::Running) {
            let is_new = record.is_none();
            let scope = if let Some(record) = record {
                record.scope()
            } else {
                controls = controls
                    .child(self.agent_choice(cx))
                    .child(self.paper_limit_picker(view.paper_limit, cx));
                if view.paper_limit.is_some() {
                    controls = controls.child(self.experiment_picker(view.experiment, window, cx));
                }
                if view.experiment == python::Choice::Ddp {
                    controls = controls.child(self.ddp_picker(view, window, cx));
                }
                let python = match view.experiment.selection(
                    &self.training_hours.read(cx).value(),
                    &self.gpu_memory_percent.read(cx).value(),
                    &self.gpu_ids.read(cx).value(),
                    || self.ddp_config(view, cx),
                ) {
                    Ok(selected) => selected,
                    Err(error) => {
                        return controls
                            .child(hint(t, error.to_string()).text_color(self.palette().error))
                            .child(self.tool_choice(cx));
                    }
                };
                view.start_scope(false, python)
            };
            let limit = scope.paper_limit();
            let python = scope.python();
            let local = python.is_some_and(PythonExperiment::local);
            let budget = record.map_or(limit.unwrap_or(0) + 10, |r| r.max_requests);
            controls = controls
                .child(div().font_weight(FontWeight::SEMIBOLD).child("이번 실행의 전송 범위"))
                .child(div().text_color(t.accent).child(format!("연구당 {name} 최대 {budget}회")))
                .child(hint(t, format!("시작·재개 시 {name} CLI가 없으면 앱 전용 폴더에 설치합니다. 로그인은 직접 진행하세요.")))
                .child(hint(t, "중단된 시도도 계정 사용량에 포함될 수 있습니다. 검색 단계는 총 2회까지입니다."))
                .child(hint(t, if local {
                    format!("로그인한 {name}에 질문, 공개 문헌, 학습 방식과 JSON 설계, 지표·검토 의견·초안을 보냅니다. 로컬 경로나 민감한 내용은 질문에서 빼세요.")
                } else {
                    format!("로그인한 {name}에 질문, 공개 문헌과 이번 연구의 설계·코드·결과·초안·검토 의견을 보냅니다. 기존 원고와 개인 CSV는 첨부하지 않습니다. 민감한 질문은 보내지 마세요.")
                }))
                .child(hint(t, if scope == Scope::Legacy {
                    "기존 연구는 OpenAlex와 Crossref에 검색어만 보냅니다. 전문과 데이터를 조회하지 않습니다."
                } else {
                    "OpenAlex·Crossref와 Europe PMC에 검색어와 공개 식별자를 보냅니다. arXiv에는 OpenAlex 서지에서 확인한 공개 arXiv ID만 보냅니다."
                }));
            if let Some(n) = limit {
                controls = controls
                    .child(hint(t, format!("PMC·arXiv의 CC BY·CC0 본문을 최대 {n}편, 편당 280,000자까지 보관합니다. 실제 확보한 편수는 더 적을 수 있습니다.")))
                    .child(hint(t, batched_bodies(name)));
            } else if scope != Scope::Legacy {
                controls = controls.child(hint(t, "식별자·판본과 CC BY·CC0 이용 조건을 확인한 PMC 공개 클라우드의 JATS XML과 arXiv HTML을 합쳐 최대 2편을 보관합니다. arXiv는 최대 1편입니다."));
                if record.is_none_or(|r| r.review_sources.complete_bodies() || r.sources.is_empty())
                {
                    controls = controls
                        .child(hint(t, "두 편을 합쳐 모든 절의 본문을 최대 280,000자까지 보관합니다. 온전히 담을 수 없는 논문은 본문 목록에서 제외하고 이유를 표시합니다."))
                        .child(hint(t, whole_bodies(name)));
                } else {
                    controls = controls.child(hint(t, PRIOR_EXCERPTS));
                }
            }
            if let Some(device) = python {
                controls = controls.child(device.notice(t, name, false)).child(hint(t, if is_new {
                    "아래 실행 버튼을 누르면 선택한 장치의 PyTorch와 필수 패키지 설치도 허용합니다. 로컬 LLM은 학습 라이브러리를 추가합니다. 수 GB를 내려받을 수 있습니다."
                } else {
                    "재개 시 패키지를 설치하지 않습니다. 기록된 실험용 Python과 패키지를 먼저 준비하세요."
                }));
            }
            if let Some(PythonExperiment::Ddp(config)) = python {
                let (network, allowed) = self.ddp_consent(view, config, window, cx);
                controls = controls.child(network);
                disabled |= !allowed;
            }
            let data_notice = || {
                hint(
                    t,
                    if matches!(python, Some(PythonExperiment::Ddp(_))) {
                        format!(
                            "데이터도 허용하면 UCI·Zenodo에 검색어와 공개 식별자를 보냅니다. 공개 CSV 한 개를 최대 2 GiB·256열까지 저장하고 {name}에 설명과 최대 3행을 보냅니다. DDP 학습기는 검증한 수치 표를 사용합니다."
                        )
                    } else if python.is_some() {
                        format!(
                            "공개 데이터도 허용하면 UCI·Zenodo에 검색어와 공개 식별자를 보냅니다. 공개 CSV 한 개를 최대 2 GiB·256열까지 저장해 격리 실험에 제공합니다. {name}에는 자료 설명과 최대 3행을 보냅니다."
                        )
                    } else if limit.is_some() {
                        format!(
                            "데이터까지 허용하면 UCI·Zenodo에 검색어와 공개 식별자를 보냅니다. 공개 CSV 한 개를 최대 2 GiB·256열까지 저장합니다. {name}에는 자료 설명과 최대 3행을 보내며 전체 행은 로컬에서 읽기 전용 SQL로 분석합니다."
                        )
                    } else {
                        format!(
                            "공개 데이터까지 허용하면 UCI·Zenodo에 검색어와 공개 자료 식별자만 보냅니다. 재사용이 허용된 CSV를 내려받고 {name}에 설명과 작은 표본을 보냅니다."
                        )
                    },
                )
            };
            if scope.allows_data() {
                controls = controls.child(data_notice());
            } else if scope != Scope::Legacy && !local {
                controls = controls.child(hint(
                    t,
                    "공개 데이터 조회 없이 진행합니다. 데이터가 꼭 필요하면 판단을 유보합니다.",
                ));
            }
            let label: SharedString = match scope {
                Scope::Legacy => format!("{name}·검색 허용 후 재개").into(),
                Scope::FullText if is_new => format!("{name}·전문 조사 허용 후 시작").into(),
                Scope::FullText => format!("{name}·전문 조사 허용 후 재개").into(),
                Scope::WithData => "데이터까지 허용 후 재개".into(),
                Scope::Large {
                    python: Some(device),
                    allow_data,
                    ..
                } => device.action(allow_data, is_new).into(),
                Scope::Large {
                    allow_data: true, ..
                } => "대규모·데이터 허용 후 재개".into(),
                Scope::Large { .. } if is_new => "대규모 조사 허용 후 시작".into(),
                Scope::Large { .. } => "대규모 조사 허용 후 재개".into(),
            };
            let job = if is_new {
                Job::Start(agent, scope)
            } else {
                Job::Step(agent, scope)
            };
            controls = controls.child(
                self.button("allow-scholar", label, ButtonVariant::Primary)
                    .disabled(disabled)
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.paper_job(job, window, cx)),
                    ),
            );
            if is_new && !local {
                let with_data = view.start_scope(true, python);
                let label = match python {
                    Some(device) => device.action(true, true),
                    None if limit.is_some() => "대규모·데이터 허용 후 시작",
                    None => "데이터까지 허용 후 시작",
                };
                controls = controls.child(data_notice()).child(
                    self.button("allow-data", label, ButtonVariant::Outline)
                        .disabled(disabled)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.paper_job(Job::Start(agent, with_data), window, cx)
                        })),
                );
            }
        } else {
            let python = record.and_then(|r| r.scope().python());
            let label = match python {
                Some(PythonExperiment::Cpu) => "CPU Python 재실행·검산 허용",
                Some(PythonExperiment::Cuda) => "CUDA Python 재학습·검산 허용",
                Some(PythonExperiment::LongCuda(_)) => "장시간 CUDA 재학습·검산 허용",
                Some(PythonExperiment::Ddp(_)) => "DDP 재학습·검산 허용",
                None => "오프라인 재검산",
            };
            controls = controls.children(python.map(|device| device.notice(t, name, true)));
            if let Some(PythonExperiment::Ddp(config)) = python {
                let (network, allowed) = self.ddp_consent(view, config, window, cx);
                controls = controls.child(network);
                disabled |= !allowed;
            }
            controls = controls
                .child(
                    self.button("replay-scholar", label, ButtonVariant::Outline)
                        .disabled(disabled)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.paper_job(
                                python.map_or(Job::Verify, Job::VerifyPython),
                                window,
                                cx,
                            )
                        })),
                )
                .child(
                    hint(
                        t,
                        if view.verified {
                            "기록과 재검산 일치".into()
                        } else {
                            format!("{name} 호출과 문헌 검색 없이 확인합니다.")
                        },
                    )
                    .when(view.verified, |h| h.text_color(t.accent)),
                );
        }
        if outdated {
            controls = controls.child(hint(t, NEEDS_UPDATE).text_color(self.palette().error));
        }
        if view
            .saved
            .as_ref()
            .is_some_and(|s| s.editable_paper(view.verified).is_some())
        {
            controls = controls
                .child(
                    self.button("edit-paper", "새 편집 창에서 열기", ButtonVariant::Primary)
                        .on_click(cx.listener(|this, _, _, cx| this.edit_paper(cx))),
                )
                .child(hint(
                    t,
                    "검산된 초안을 새 Markdown 원고로 엽니다. 편집본은 새 이름으로 저장하세요.",
                ));
        }
        if let Some(record) = record {
            let literature = if record.scope() == Scope::Legacy {
                "선행 문헌"
            } else {
                "문헌과 인용"
            };
            let experiments = if record.ddp_config.is_some() {
                "DDP 설계와 결과"
            } else if record.scope().allows_data() {
                "데이터와 실험"
            } else {
                "실험 코드와 결과"
            };
            controls = controls.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .pt_2()
                    .border_t_1()
                    .border_color(t.border)
                    .children(
                        [
                            ("stage-log", "진행 기록", Page::Progress),
                            ("sources", literature, Page::Literature(0)),
                            ("design", "근거와 검토", Page::Evidence),
                            ("programs", experiments, Page::Experiments),
                            ("article", "논문과 참고문헌", Page::Paper),
                        ]
                        .into_iter()
                        .map(|(id, label, page)| {
                            let selected = view.page == page
                                || (matches!(page, Page::Literature(_))
                                    && matches!(
                                        view.page,
                                        Page::Literature(_) | Page::Section(..)
                                    ));
                            self.button(id, label, ButtonVariant::Ghost)
                                .disabled(false)
                                .current(selected)
                                .justify_start()
                                .when(selected, |b| {
                                    b.bg(self.palette().highlight).text_color(t.accent)
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(active) = &mut this.active {
                                        active.paper.page = page;
                                        cx.notify();
                                    }
                                }))
                        }),
                    ),
            );
        }
        controls.child(
            div()
                .pt_3()
                .border_t_1()
                .border_color(t.border)
                .child(self.tool_choice(cx)),
        )
    }
}

impl ResearchWindow {
    pub(super) fn paper_results(&self, active: &OpenStudy, cx: &Context<Self>) -> Div {
        let t = self.tokens;
        let view = &active.paper;
        let mut content = div()
            .flex()
            .flex_col()
            .gap_3()
            .flex_none()
            .child(self.study_header(active));
        if let Some(error) = &view.error {
            return content.child(
                card(t, "기록을 읽을 수 없습니다")
                    .child(div().text_color(self.palette().error).child(error.clone())),
            );
        }
        if let Some((config, net)) = view.grant {
            content = content.child(self.join_instructions(config, net, cx));
        }
        let Some(saved) = &view.saved else {
            return content
                .child(card(t,"질문에서 논문 초안까지")
                    .child("기존 연구 폴더에서 문헌 조사와 실험을 별도로 진행합니다. 수치 연구와 수동 분석 기록은 유지합니다.")
                    .child(hint(t,"현재 연구 질문만 출발점으로 사용합니다. 첫 허용 이후에는 단계마다 버튼을 누를 필요가 없습니다.")))
                .child(card(t,"공개 문헌 조사")
                    .child("왼쪽에서 기본 조사 또는 대규모 연구를 선택하세요. 대규모 연구는 본문을 최대 50편까지 나누어 읽고, 문헌별 요약과 인용을 연구 설계에 활용합니다. 실제 확보한 본문과 제외 사유를 확인할 수 있습니다."))
                .child(card(t,"실험과 독립 검산")
                    .child("기본 방식은 제한 계산과 공개 CSV의 SQL 분석을 지원합니다. 대규모 연구에서는 CPU Python 실험, CUDA 학습, DDP 분산 학습도 선택할 수 있습니다. 로컬 모델을 사용하는 DDP에서는 각 서버가 입력을 직접 준비합니다.")
                    .when_some(view.experiment.description(), |panel, help| panel.child(hint(t, help))))
                .when(view.experiment == python::Choice::Ddp, |panel| panel.child(ddp::setup(t,view.workload)))
                .child(card(t,"검토와 집필")
                    .child("근거와 한계를 반영해 탐색적 초안을 작성하고 검토합니다. 근거 부족이나 지원하지 않는 실험은 사유를 표시합니다. 외부 투고는 하지 않습니다."));
        };
        let record = &saved.record;
        if !record.conclusion.is_empty() {
            content = content.child(card(t, "결론과 종료 판단").child(record.conclusion.clone()));
        }
        match view.page {
            Page::Progress => {
                content =
                    content.child(card(t, "진행 기록").child(record.phase.clone()).child(hint(
                        t,
                        "최근 단계부터 표시합니다. 왼쪽에서 문헌, 근거, 코드와 원고를 확인하세요.",
                    )));
                if record.scope().python().is_some()
                    && record.status == Status::Completed
                    && !view.verified
                    && self.execution.is_none()
                {
                    content = content.child(card(t, "실험 재검산 대기")
                        .child("실험 설계와 결과를 먼저 확인하세요. 왼쪽에서 재실행을 허용하고 재검산을 통과하면 원고를 새 편집 창에서 열 수 있습니다."));
                }
                if record.scope() != Scope::Legacy {
                    content = content.child(sources::coverage(t, record));
                }
                for step in record.steps.iter().rev() {
                    content = content.child(
                        card(t, format!("#{}  ·  {}", step.index, step.stage))
                            .child(step.summary.clone()),
                    );
                }
            }
            Page::Literature(page) => return self.literature(content, record, page, cx),
            Page::Section(i, j, offset) => {
                return content.child(self.read_section(record, i, j, offset, cx));
            }
            Page::Evidence => {
                let design = record.latest("design");
                let mut plan = card(t, "가설과 실험 설계");
                if !design.is_object() {
                    plan = plan.child(hint(
                        t,
                        "저장된 실험 설계가 없습니다. 진행 기록에서 조사 상태를 확인하세요.",
                    ));
                }
                for (key, label) in [
                    ("kind", "실험 유형"),
                    ("hypothesis", "가설"),
                    ("alternative", "경쟁 가설"),
                    ("method", "방법"),
                    ("decision_rule", "판정 기준"),
                    ("missing_data", "결측값 처리"),
                    ("limitations", "한계"),
                ] {
                    if let Some(text) = design[key].as_str().filter(|s| !s.is_empty()) {
                        plan = plan.child(hint(t, label)).child(text.to_owned());
                    }
                }
                content = content.child(plan);
                if let Some(items) = design["evidence"].as_array() {
                    if record.scope().paper_limit().is_some() {
                        let used = record.cited_bodies();
                        content = content.child(card(t, "문헌 근거 종합")
                            .child(format!("읽기 기록 {}편  ·  설계에 인용한 본문 {used}편  ·  전체 근거 {}건", record.read_count(), items.len()))
                            .child(hint(t, "각 근거의 원문과 설계에 반영한 이유를 확인하세요. 채택하지 않은 문헌의 요약은 문헌과 인용에 남습니다.")));
                    }
                    for (index, item) in items.iter().enumerate() {
                        content = content.child(self.evidence_card(record, index, item, cx));
                    }
                }
                let mut review = card(t, "검토와 교정");
                let assessment = record.latest("review");
                if !assessment.is_object() {
                    review = review.child(hint(t, "저장된 검토가 없습니다."));
                }
                for (key, label) in [
                    ("verdict", "판정"),
                    ("critique", "검토 의견"),
                    ("changes", "수정 사항"),
                ] {
                    if let Some(value) = assessment[key].as_str() {
                        review = review.child(hint(t, label)).child(value.to_owned());
                    }
                }
                content = content.child(review);
            }
            Page::Experiments => {
                if record.scope().allows_data() {
                    content = content.child(self.dataset(record, cx));
                }
                if let Some(saved) = &record.ddp_config
                    && let Some(inputs) = &saved.manifest
                {
                    content = content.child(ddp::input_summary(t, saved.config.workload, inputs));
                }
                content = content.child(hint(t, if record.ddp_config.is_some() {
                    "두 JSON 설계로 같은 조건에서 학습하고 직접 계산한 지표와 집계한 지표를 대조합니다."
                } else if record.scope().python().is_some() {
                    "Think Tank가 격리 환경에서 실험과 독립 검산을 수행합니다. 앱은 저장된 코드와 결과만 표시합니다."
                } else {
                    "평가는 Think Tank의 제한된 환경에서 이루어집니다. 앱은 코드를 읽기 전용으로 표시합니다."
                }));
                for (attempt, step) in record
                    .steps
                    .iter()
                    .filter(|s| s.key.as_deref() == Some("check"))
                    .collect::<Vec<_>>()
                    .into_iter()
                    .enumerate()
                    .rev()
                {
                    let check = &step.response;
                    let verdict = if check["passed"] == true {
                        "대조 일치"
                    } else {
                        "대조 실패"
                    };
                    let mut panel = card(
                        t,
                        format!(
                            "{}차 시도  ·  {verdict}  ·  단계 #{}",
                            attempt + 1,
                            step.index
                        ),
                    )
                    .child(hint(t, sources::experiment_basis(record)))
                    .child(step.summary.clone());
                    if let Some(metrics) = record.latest("design")["metrics"].as_array() {
                        for metric in metrics {
                            if let Some(key) = metric["key"].as_str() {
                                let label = metric["label"].as_str().unwrap_or(key);
                                let unit = metric["unit"].as_str().unwrap_or_default();
                                let observed = |method: &str| {
                                    check["values"][method][key]
                                        .as_number()
                                        .map(|v| v.to_string())
                                        .unwrap_or_else(|| "—".into())
                                };
                                panel = panel.child(
                                    div().border_t_1().border_color(t.border).pt_2().child(
                                        format!(
                                            "{label}  {unit}  ·  실험 {}  /  독립 검산 {}",
                                            observed("experiment"),
                                            observed("replicate")
                                        ),
                                    ),
                                );
                            }
                        }
                    }
                    if let Some(device) = record.scope().python() {
                        panel = panel.child(device.details(t, step));
                    }
                    content = content.child(panel);
                }
                let [experiment, replicate] = record.code_files();
                for (key, name, title, file) in [
                    (
                        "experiment",
                        experiment,
                        if record.ddp_config.is_some() {
                            "실험 설계 · 직접 평가"
                        } else {
                            "실험 코드"
                        },
                        &saved.experiment,
                    ),
                    (
                        "replicate",
                        replicate,
                        if record.ddp_config.is_some() {
                            "검산 설계 · 집계 평가"
                        } else {
                            "독립 검산 코드"
                        },
                        &saved.replicate,
                    ),
                ] {
                    let latest = record.latest(key);
                    let text = file.as_deref().or_else(|| latest["code"].as_str());
                    let mut panel = artifact(t, name, title, text);
                    if let Some(approach) = latest["approach"].as_str() {
                        panel = panel.child(hint(t, approach.to_owned()));
                    }
                    if file.is_none() && text.is_some() {
                        panel = panel.child(hint(t, "단계 기록에서 읽은 미확정 내용입니다."));
                    }
                    content = content.child(panel);
                }
                content = content.child(artifact(
                    t,
                    "results.json",
                    "대조 기록",
                    saved.results.as_deref(),
                ));
            }
            Page::Paper => {
                let ready = saved.editable_paper(view.verified).is_some();
                let notice = if ready {
                    "재검산을 통과한 탐색적 초안입니다. 새 편집 창에서 수정하세요. 원본을 바꾸면 검산에 실패할 수 있습니다."
                } else if record.status == Status::Completed {
                    "미검산 초안입니다. 재검산이 일치해야 별도 원고로 열 수 있습니다."
                } else {
                    "완료된 논문 연구가 아닙니다. 중간 자료는 검토용으로만 표시합니다."
                };
                let mut paper = card(t, "논문 초안  ·  paper.md").child(hint(t, notice));
                if let Some(text) = &saved.paper {
                    paper = paper.child(
                        div()
                            .id("draft-text")
                            .overflow_x_scroll()
                            .child(text.clone()),
                    );
                } else if let Some(draft) = record.latest("draft").as_object() {
                    paper = paper.child(hint(
                        t,
                        "검토 전 원고의 일부입니다. 지표와 인용은 교정 후 확정됩니다.",
                    ));
                    for section in [
                        "title",
                        "abstract",
                        "introduction",
                        "methods",
                        "results",
                        "discussion",
                        "limitations",
                        "conclusion",
                    ] {
                        if let Some(value) = draft.get(section).and_then(|v| v.as_str()) {
                            paper = paper.child(hint(t, section)).child(value.to_owned());
                        }
                    }
                } else {
                    paper = paper.child("저장된 초안이 없습니다.");
                }
                content = content.child(paper).child(artifact(
                    t,
                    "references.bib",
                    "참고문헌",
                    saved.references.as_deref(),
                ));
            }
        }
        content
    }
}

fn card(tokens: Tokens, title: impl Into<gpui::SharedString>) -> Div {
    tokens
        .panel()
        .p_4()
        .flex_none()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tokens.accent)
                .child(title.into()),
        )
}

fn artifact(t: Tokens, name: &'static str, title: &str, text: Option<&str>) -> Div {
    let panel = card(t, format!("{title}  ·  {name}"));
    match text {
        Some(text) => panel.child(
            div()
                .id(name)
                .font_family(EDITOR_FONT)
                .text_xs()
                .whitespace_nowrap()
                .overflow_x_scroll()
                .child(text.to_owned()),
        ),
        None => panel.child(hint(t, "저장된 파일이 없습니다.")),
    }
}
