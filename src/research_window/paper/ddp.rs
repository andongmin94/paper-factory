//! The rendezvous address is provided by the operator for one sequence.
//! No network settings are taken from a paper or from the saved study.
use super::*;
use crate::scholar::ddp::{Config, Kind, Network};

pub(super) fn summary(t: Tokens, config: Config) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(div().text_color(t.accent).child(config.kind.label()))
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

pub(super) fn notice(t: Tokens, config: Config, verify: bool) -> Div {
    div().flex().flex_col().gap_2().p_2().bg(t.field)
        .child(div().font_weight(FontWeight::SEMIBOLD).child("DDP 분산 학습"))
        .child(summary(t,config))
        .child(hint(t,"프로젝트 전용 가상환경에서 Think Tank의 내장 PyTorch 학습기를 실행합니다. JSON 설계만 읽으며 생성한 Python 코드를 실행하지 않습니다."))
        .when(config.cuda.is_some(), |panel|panel.child(hint(t,match config.kind {
            Kind::CudaGloo => "Windows Gloo는 GPU에서 학습하고 CPU를 거쳐 통신합니다.",
            _ => "Linux NCCL은 GPU끼리 직접 통신합니다.",
        })))
        .child(hint(t, if verify {
            "문헌 검색이나 Codex 요청 없이 각 시도의 학습을 처음부터 반복합니다. 재검산 중에는 일시정지할 수 없습니다."
        } else {
            "Codex에 장치 유형과 백엔드, 서버·프로세스 수, 시간 한도를 보내 분류·회귀 실험을 설계합니다. 학습 도중 중지한 뒤 같은 설정으로 재개하면 마지막 저장분부터, 저장분이 없으면 처음부터 실행합니다."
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
    pub(super) fn ddp_config(&self, kind: Kind, cx: &Context<Self>) -> Result<Config> {
        let value = |input: &Entity<InputState>| input.read(cx).value();
        let (percent, ids) = if kind == Kind::Cpu {
            Default::default()
        } else {
            (value(&self.ddp_memory), value(&self.ddp_ids))
        };
        Config::parse(
            kind,
            &default_value(&value(&self.ddp_nodes), "1"),
            &default_value(&value(&self.ddp_workers), "2"),
            &default_value(&value(&self.ddp_hours), "1"),
            &percent,
            &ids,
        )
    }

    pub(super) fn ddp_picker(&self, selected: Kind, window: &Window, cx: &Context<Self>) -> Div {
        let t = self.tokens;
        div().flex().flex_col().gap_2()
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
                                active.paper.grant=None;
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
        if config.nodes == 1 {
            return (
                panel.child(hint(t, "이 컴퓨터의 프로세스끼리만 통신합니다.")),
                true,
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
            .child(hint(t,"PyTorch 통신에는 자체 인증과 암호화가 없습니다. 신뢰하는 격리 사설망에서만 허용하세요. 주 서버가 검증한 수치 표와 설계를 전달하고 학습 정보를 교환합니다."))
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
        (panel, approved)
    }
}
