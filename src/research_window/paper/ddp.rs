//! The rendezvous address is provided by the operator for one sequence.
//! No network settings are taken from a paper or from the saved study.
use super::*;
use crate::scholar::{
    ddp::{Config, Kind, Network},
    workload::Manifest,
};

pub(super) fn setup(t: Tokens, workload: Workload) -> Div {
    let panel = card(t, workload.label());
    match workload {
        Workload::Mlp => panel.child("합성 자료로 시작하거나 공개 CSV 조회까지 허용해 수치형 표로 학습합니다."),
        Workload::Module { .. } => panel
            .child("연구 폴더 밖의 .py 파일 하나에 build_model(), build_datasets(data_path), loss(model, batch)를 정의하세요. 필요한 경우 collate_fn(samples)도 제공할 수 있습니다.")
            .child(hint(t,"Think Tank의 examples/ddp_cnn.py를 참고하세요. 데이터 파일을 생략하면 data_path에 None이 전달됩니다. 훈련 자료는 전체 프로세스 수 이상, 검증 자료는 1건 이상 필요합니다.")),
        Workload::CausalLm(_) => panel
            .child("주 서버는 새 연구 시작 시 학습 라이브러리를 준비합니다. 추가 서버는 requirements-llm.txt를 설치하세요. 모델과 학습 문서는 서버마다 직접 선택합니다.")
            .child(hint(t,".jsonl은 JSONL로, 다른 확장자는 일반 텍스트로 읽습니다. examples/ddp_sft.jsonl을 참고하세요. 비어 있지 않은 첫 문서부터 5개마다 1개를 검증에 사용합니다. 나머지 훈련 문서가 전체 프로세스 수 이상이어야 합니다.")),
    }
}

pub(super) fn input_summary(t: Tokens, workload: Workload, inputs: &Manifest) -> Div {
    let (source, data) = inputs.hashes();
    let (label, metric) = match workload {
        Workload::CausalLm(_) => (
            "베이스 모델",
            "검증 손실은 대상 토큰당 평균 음의 로그우도(NLL)입니다.",
        ),
        _ => (
            "PyTorch 모듈",
            "모듈이 반환한 검증 손실을 유효 항목 수로 가중 평균합니다.",
        ),
    };
    card(t, workload.label())
        .child(metric)
        .when_some(inputs.format_label(), |panel, label| panel.child(hint(t, label)))
        .child(hint(t, format!("{label} SHA-256")))
        .child(path_label("ddp-source-hash", source.to_owned(), t))
        .when_some(data, |panel, hash| panel
            .child(hint(t, "학습 데이터 SHA-256"))
            .child(path_label("ddp-data-hash", hash.to_owned(), t)))
        .child(hint(t,"Think Tank가 기록한 입력 해시입니다. 재개와 재검산에는 같은 내용의 파일을 다시 선택하세요."))
        .when(matches!(workload, Workload::CausalLm(_)), |panel| panel.child(hint(t,
            "학습과 대조가 끝나면 Think Tank의 ddp_train.py export로 PEFT 어댑터 또는 전체 Transformers 모델을 새 폴더에 내보낼 수 있습니다.")))
}

pub(super) fn summary(t: Tokens, config: Config) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(div().text_color(t.accent).child(config.workload.label()))
        .child(config.kind.label())
        .child(format!(
            "서버 {}대 × 프로세스 {}개 = 총 {}개",
            config.nodes,
            config.workers,
            config.world_size()
        ))
        .child(hint(
            t,
            format!("실험과 독립 검산 각 {}시간 이내", config.hours),
        ))
        .when_some(config.cuda, |panel, budget| {
            panel.child(hint(
                t,
                format!(
                    "서버별 GPU {}  ·  각 {}%",
                    budget.device_list().replace(',', ", "),
                    budget.gpu_memory_percent
                ),
            ))
        })
}

pub(super) fn notice(t: Tokens, name: &str, config: Config, verify: bool) -> Div {
    div().flex().flex_col().gap_2().p_2().bg(t.field)
        .child(div().font_weight(FontWeight::SEMIBOLD).child("DDP 분산 학습"))
        .child(summary(t,config))
        .child(hint(t,"모든 서버의 Python 패치 버전과 PyTorch 버전을 맞추세요. 재검산은 설치 없이 진행합니다."))
        .child(hint(t, match config.workload {
            Workload::Mlp => "Think Tank의 내장 학습기가 합성 자료 또는 공개 수치형 CSV와 JSON 설계로 학습합니다.",
            Workload::Module { .. } => "이 서버에서 직접 검토한 .py 파일의 모델과 데이터셋, 손실 함수를 사용합니다. 모델이 생성한 코드는 배포하지 않습니다.",
            Workload::CausalLm(Finetune::Lora) => "베이스 모델을 고정하고 LoRA 어댑터만 학습·저장합니다. 기본 rank 8, alpha 16입니다.",
            Workload::CausalLm(Finetune::Full) => "베이스 모델의 전체 가중치를 학습·저장합니다. 각 장치의 메모리와 디스크 여유를 확인하세요.",
        }))
        .when(config.workload.local(), |panel| panel
            .child(hint(t,format!("공개 CSV는 요청하지 않습니다. Think Tank는 로컬 경로와 입력 파일을 {name}나 참여 서버에 보내지 않습니다. 연구에는 입력 해시를 기록합니다."))))
        .when(config.cuda.is_some(), |panel|panel.child(hint(t,match config.kind {
            Kind::CudaGloo => "Windows Gloo는 GPU에서 학습하고 CPU를 거쳐 통신합니다.",
            _ => "Linux NCCL은 GPU끼리 직접 통신합니다.",
        })))
        .child(hint(t, if verify {
            format!("문헌 검색이나 {name} 요청 없이 각 시도의 학습을 처음부터 반복합니다. 재검산 중에는 일시정지할 수 없습니다.")
        } else {
            format!("{name}에 장치 유형과 백엔드, 서버·프로세스 수, 시간 한도를 보내 학습을 설계합니다. 학습 도중 중지한 뒤 같은 설정으로 재개하면 마지막 저장분부터, 저장분이 없으면 처음부터 실행합니다.")
        }))
}

impl ResearchWindow {
    pub(super) fn join_instructions(
        &self,
        config: Config,
        net: Network,
        cx: &Context<Self>,
    ) -> Div {
        let t = self.tokens;
        let panel = card(t, "추가 서버 참여 명령");
        let Ok(command) = config.join(net) else {
            return panel.child("DDP 서버 설정을 확인하세요.");
        };
        let checking = self
            .active
            .as_ref()
            .is_some_and(|a| a.paper.pause.is_some())
            || self.execution == Some(Execution::Verifying);
        let timing = if checking {
            "아직 참여하지 않은 각 서버에서 지금 실행하세요. 참여 대기는 최대 300초입니다."
        } else {
            "주 서버에서 DDP 학습과 검산 단계가 시작되면 실행하세요. 참여 대기는 최대 300초입니다."
        };
        panel
            .child(div().text_color(t.accent).child(timing))
            .child(format!(
                "이 앱이 주 서버(0)입니다. 나머지 각 서버에서 같은 버전의 Think Tank를 열고 --node-rank에 1부터 {}까지 서로 다른 번호를 지정하세요.",
                config.nodes - 1
            ))
            .child(hint(t, "모든 서버의 실험용 Python 버전을 맞추세요. 3.12로 학습한 연구라면 참여 명령에 --python-version 3.12를 추가하세요."))
            .when(config.workload.local(), |panel| panel.child(hint(t, "각 서버에서 꺾쇠 부분을 해당 서버의 로컬 경로로 바꾸세요. 파일 내용과 학습 방식이 모두 일치해야 합니다.")))
            .when(matches!(config.workload, Workload::Module { .. }), |panel| panel.child(hint(t,
                "모듈은 각 서버의 사용자 권한으로 실행됩니다. 서버마다 직접 코드를 확인한 뒤 동의하면 --trust-ddp-module을 직접 추가하세요. 복사한 명령에는 이 권한이 없습니다.")))
            .child(
                div().id("ddp-join-command").overflow_x_scroll().bg(t.field)
                    .p_2().font_family(EDITOR_FONT).text_sm().child(command.clone()),
            )
            .child(
                self.button("copy-ddp-join", "참여 명령 복사 (주소·포트 포함)", ButtonVariant::Outline)
                    .disabled(false)
                    .on_click(cx.listener(move |_,_,_,cx| {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(command.clone()));
                    })),
            )
            .child(hint(t,"한 번 참여하면 실험과 독립 검산 한 쌍을 처리합니다. 학습 재개와 재시도, 재검산마다 각 서버에서 다시 참여하세요."))
    }
}

fn default_value(value: &str, fallback: &'static str) -> String {
    if value.trim().is_empty() {
        fallback.into()
    } else {
        value.into()
    }
}

impl ResearchWindow {
    pub(super) fn ddp_config(&self, view: &PaperStudy, cx: &Context<Self>) -> Result<Config> {
        let kind = view.ddp_kind;
        let value = |input: &Entity<InputState>| input.read(cx).value();
        let (percent, ids) = if kind == Kind::Cpu {
            Default::default()
        } else {
            (value(&self.ddp_memory), value(&self.ddp_ids))
        };
        let mut config = Config::parse(
            kind,
            &default_value(&value(&self.ddp_nodes), "1"),
            &default_value(&value(&self.ddp_workers), "2"),
            &default_value(&value(&self.ddp_hours), "1"),
            &percent,
            &ids,
        )?;
        config.workload = match view.workload {
            Workload::Module { .. } => Workload::Module {
                data: view.inputs.data.is_some(),
            },
            other => other,
        };
        Ok(config)
    }

    pub(super) fn ddp_picker(&self, view: &PaperStudy, window: &Window, cx: &Context<Self>) -> Div {
        let t = self.tokens;
        let selected = view.ddp_kind;
        div().flex().flex_col().gap_2()
            .child(div().font_weight(FontWeight::SEMIBOLD).child("학습할 모델"))
            .children([
                ("ddp-mlp", Workload::Mlp),
                ("ddp-module", Workload::Module { data: false }),
                ("ddp-lora", Workload::CausalLm(Finetune::Lora)),
                ("ddp-full", Workload::CausalLm(Finetune::Full)),
            ].into_iter().map(|(id, workload)| {
                let current = workload == view.workload;
                self.button(id, workload.label(), ButtonVariant::Outline)
                    .current(current)
                    .when(current, |b| b.bg(self.palette().highlight).text_color(t.accent))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(active) = &mut this.active && !current {
                            let view = &mut active.paper;
                            if matches!((view.workload, workload), (Workload::CausalLm(_), Workload::CausalLm(_))) {
                                view.revoke();
                            } else {
                                view.clear_inputs();
                            }
                            view.workload = workload;
                            cx.notify();
                        }
                    }))
            }))
            .child(div().font_weight(FontWeight::SEMIBOLD).child("DDP 장치와 통신 방식"))
            .children([("ddp-cpu",Kind::Cpu),("ddp-gloo",Kind::CudaGloo),("ddp-nccl",Kind::CudaNccl)]
                .into_iter().map(|(id,kind)| {
                    self.button(id,kind.label(),ButtonVariant::Outline)
                        .current(kind==selected)
                        .disabled(!kind.supported() || self.busy.is_some())
                        .when(kind==selected,|b| b.bg(self.palette().highlight).text_color(t.accent))
                        .on_click(cx.listener(move |this,_,_,cx| {
                            if let Some(active) = &mut this.active {
                                active.paper.ddp_kind=kind;
                                active.paper.revoke();
                                cx.notify();
                            }
                        }))
                }))
            .child(t.field("ddp-nodes","전체 서버 수 (1~32)",&self.ddp_nodes,window,cx))
            .child(t.field("ddp-workers","서버당 프로세스 수 (1~32)",&self.ddp_workers,window,cx))
            .child(t.field("ddp-hours","구현당 시간 한도 (1~168시간)",&self.ddp_hours,window,cx))
            .when(selected!=Kind::Cpu,|p|p
                .child(t.field("ddp-memory","GPU별 메모리 한도 (%)",&self.ddp_memory,window,cx))
                .child(t.field("ddp-ids","서버별 GPU 번호 (0~31)",&self.ddp_ids,window,cx))
                .child(hint(t,"각 프로세스에 GPU 한 장을 사용합니다. 번호를 쉼표로 구분하세요. 비우면 0번부터 순서대로 배정합니다.")))
    }

    fn local_inputs(&self, view: &PaperStudy, workload: Workload, cx: &Context<Self>) -> Div {
        let t = self.tokens;
        let inputs = &view.inputs;
        let module = matches!(workload, Workload::Module { .. });
        let optional = module && view.saved.is_none();
        let (label, pick) = if module {
            ("PyTorch 모듈 선택 (.py)", Pick::DdpModule)
        } else {
            ("베이스 모델 폴더 선택", Pick::DdpModel)
        };
        let mut panel = div().flex().flex_col().gap_2()
            .child(div().font_weight(FontWeight::SEMIBOLD).child("이번 실행의 로컬 입력"))
            .child(hint(t, "경로는 저장하지 않습니다. 각 서버가 같은 파일을 직접 지정해야 합니다."))
            .when(!module, |panel| panel.child(hint(t,
                "Transformers의 config.json, tokenizer.json과 단일·분할 safetensors가 필요합니다. 원격 코드와 자동 다운로드를 사용하지 않습니다.")))
            .child(self.picker("ddp-select-source", label, pick, ButtonVariant::Outline, cx))
            .when_some(inputs.source.as_ref(), |panel, path|
                panel.child(path_label("ddp-selected-source", path.display().to_string(), t)));
        if optional || !matches!(workload, Workload::Module { data: false }) {
            let label = if optional {
                "데이터 파일 선택 (선택 사항)"
            } else {
                "학습 데이터 파일 선택 (필수)"
            };
            panel = panel
                .when(!module, |panel| panel.child(hint(t,
                    "UTF-8 텍스트는 한 줄에 한 문서, JSONL은 text 또는 prompt와 completion을 사용하세요. 문답은 응답 토큰만 평가합니다.")))
                .child(self.picker("ddp-select-data", label, Pick::DdpData, ButtonVariant::Outline, cx))
                .when_some(inputs.data.as_ref(), |panel, path|
                    panel.child(path_label("ddp-selected-data", path.display().to_string(), t)));
            if optional && inputs.data.is_some() {
                panel = panel.child(
                    self.button("ddp-clear-data", "데이터 선택 해제", ButtonVariant::Ghost)
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(active) = &mut this.active {
                                active.paper.revoke();
                                active.paper.inputs.data = None;
                                cx.notify();
                            }
                        })),
                );
            }
        }
        if module {
            let trusted = inputs.trust_module;
            panel = panel
                .child(div().text_sm().text_color(self.palette().error)
                    .child("이 모듈은 AppContainer 밖에서 서버 사용자 권한으로 실행됩니다. 파일과 네트워크에 접근할 수 있습니다. 직접 검토한 코드만 허용하세요."))
                .child(self.button("trust-ddp-module", if trusted { "모듈 실행 허용됨 · 취소" } else { "이번 실행만 모듈 신뢰·허용" }, ButtonVariant::Outline)
                    .current(trusted)
                    .disabled(self.busy.is_some() || inputs.source.is_none())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(active) = &mut this.active {
                            active.paper.inputs.trust_module = !trusted;
                            cx.notify();
                        }
                    })));
        }
        panel
    }

    /// The grant is bound to both the exact topology and the entered endpoint.
    pub(super) fn ddp_consent(
        &self,
        view: &PaperStudy,
        config: Config,
        window: &Window,
        cx: &Context<Self>,
    ) -> (Div, bool) {
        let t = self.tokens;
        let mut panel = div().flex().flex_col().gap_2();
        if !config.kind.supported() {
            return (panel.child(hint(t,"이 연구의 장치와 통신 방식을 지원하는 운영체제에서 실행하세요. Windows CUDA는 Gloo, Linux CUDA는 NCCL을 사용합니다.")),false);
        }
        let ready = view.inputs.ready(config.workload);
        if config.workload.local() && self.execution.is_none() {
            panel = panel.child(self.local_inputs(view, config.workload, cx));
        }
        if config.nodes == 1 {
            return (
                panel.child(hint(t, "DDP 통신은 이 컴퓨터의 프로세스끼리만 합니다.")),
                ready,
            );
        }
        if self.execution.is_some() {
            return (
                panel.child(hint(t, "허용한 서버 간 통신을 사용합니다.")),
                false,
            );
        }
        panel = panel
            .child(div().font_weight(FontWeight::SEMIBOLD).child("이번 실행의 서버 간 통신"))
            .child(hint(t,"PyTorch 통신에는 자체 인증과 암호화가 없습니다. 신뢰하는 격리 사설망에서만 허용하세요."))
            .child(hint(t, if config.workload.local() {
                "설정과 입력 해시를 대조하고 가중치·체크포인트·기울기 등 학습 정보를 동기화합니다."
            } else {
                "주 서버가 검증한 수치 표와 설계를 전달하고 학습 정보를 교환합니다."
            }))
            .child(hint(t,"서버 접속과 방화벽 설정은 직접 관리하세요. 주소와 포트는 저장하지 않습니다. 다른 서버는 매 대조마다 참여 명령을 실행해야 합니다."))
            .child(t.field("ddp-addr","주 서버 IPv4 주소",&self.ddp_addr,window,cx))
            .child(t.field("ddp-port","주 서버 포트 (1024~65535)",&self.ddp_port,window,cx));
        let net = match Network::parse(
            &self.ddp_addr.read(cx).value(),
            &self.ddp_port.read(cx).value(),
        ) {
            Ok(net) => net,
            Err(error) => return (panel.child(hint(t, error.to_string())), false),
        };
        let approved = view.grant == Some((config, net));
        panel = panel.child(
            self.button(
                "ddp-consent",
                if approved {
                    "통신 허용됨 · 취소"
                } else {
                    "이번 실행만 서버 간 통신 허용"
                },
                ButtonVariant::Outline,
            )
            .current(approved)
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(active) = &mut this.active {
                    active.paper.grant = (!approved).then_some((config, net));
                    cx.notify();
                }
            })),
        );
        (panel, approved && ready)
    }
}
