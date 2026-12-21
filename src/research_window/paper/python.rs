//! Only the pinned Think Tank runs experiments. These controls describe the
//! device and show recorded diagnostics without opening any model files.
use super::*;
use crate::scholar::{Step, TrainingBudget};
use serde_json::Value;

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) enum Choice {
    #[default]
    Restricted,
    Cpu,
    Cuda,
    LongCuda,
    Ddp,
}

impl Choice {
    pub(super) fn selection(
        self,
        hours: &str,
        percent: &str,
        ids: &str,
        ddp_config: impl FnOnce() -> Result<crate::scholar::ddp::Config>,
    ) -> Result<Option<PythonExperiment>> {
        Ok(match self {
            Self::Restricted => None,
            Self::Ddp => Some(PythonExperiment::Ddp(ddp_config()?)),
            Self::Cpu => Some(PythonExperiment::Cpu),
            Self::Cuda => Some(PythonExperiment::Cuda),
            Self::LongCuda => Some(PythonExperiment::LongCuda(TrainingBudget::parse(
                hours, percent, ids,
            )?)),
        })
    }

    pub(super) fn description(self) -> Option<&'static str> {
        match self {
            Self::Restricted => None,
            Self::Ddp => Some(
                "여러 프로세스로 기본 다층 신경망이나 사용자 PyTorch 모듈을 학습하거나 로컬 LLM을 파인튜닝합니다. 각 프로세스의 장치에 모델 한 벌이 들어가야 합니다.",
            ),
            Self::Cpu => Some(
                "모델이 작성한 Python 코드를 CPU에서 실행합니다. 공개 데이터가 없는 합성 실험도 가능합니다.",
            ),
            Self::Cuda => Some(
                "PyTorch 신경망을 GPU에서 학습합니다. 같은 학습 절차와 시드로 평가 지표를 다른 방식으로 계산해 대조합니다.",
            ),
            Self::LongCuda => Some(
                "한 PC의 GPU를 입력 순서로 사용합니다. 여러 장이면 첫 장이 기본 장치입니다. PyTorch DataParallel로 입력을 나누거나 모델을 여러 장치에 분할할 수 있습니다. 여러 서버에서 학습하려면 DDP를 선택하세요.",
            ),
        }
    }
}

impl TrainingBudget {
    pub(super) fn summary(self, t: Tokens) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_color(t.accent)
                    .child(format!("실험과 독립 검산 각 {}시간 이내", self.hours)),
            )
            .child(hint(
                t,
                format!(
                    "한 번 대조할 때 합계 최대 {}시간",
                    u16::from(self.hours) * 2
                ),
            ))
            .child(hint(
                t,
                format!(
                    "GPU {}개  ·  번호 {}",
                    self.gpu_ids().len(),
                    self.device_list().replace(',', ", ")
                ),
            ))
            .child(hint(
                t,
                format!(
                    "GPU별 PyTorch 할당기 한도 {}%  ·  RAM 64 GiB  ·  최종 가중치 32 GiB",
                    self.gpu_memory_percent
                ),
            ))
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum TrainingPause {
    Waiting,
    Ready,
    Requested,
}

impl ResearchWindow {
    /// A long check can spend time validating the CSV before a worker exists.
    /// Stop polling as soon as the marker appears or the step ends.
    pub(super) fn watch_training(folder: PathBuf, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(1))
                    .await;
                let path = folder.clone();
                let ready = cx
                    .background_executor()
                    .spawn(async move { crate::scholar::training_ready(&path) })
                    .await;
                let waiting = this
                    .update(cx, |this, cx| {
                        let Some(active) = &mut this.active else {
                            return false;
                        };
                        if active.folder != folder
                            || active.paper.pause != Some(TrainingPause::Waiting)
                        {
                            return false;
                        }
                        match ready {
                            Ok(false) => return true,
                            Ok(true) => active.paper.pause = Some(TrainingPause::Ready),
                            Err(error) => this.error = Some(format!("{error:#}")),
                        }
                        cx.notify();
                        false
                    })
                    .unwrap_or(false);
                if !waiting {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn training_pause_button(&self, state: TrainingPause, cx: &Context<Self>) -> Button {
        let label = match state {
            TrainingPause::Waiting => "학습 실행기 준비 중…",
            TrainingPause::Ready => "학습 일시정지",
            TrainingPause::Requested => "학습 일시정지 요청 중…",
        };
        self.button("pause-training", label, ButtonVariant::Primary)
            .disabled(state != TrainingPause::Ready)
            .on_click(cx.listener(|this, _, _, cx| {
                let Some(active) = &mut this.active else {
                    return;
                };
                if active.paper.pause != Some(TrainingPause::Ready) {
                    return;
                }
                match crate::scholar::request_training_pause(&active.folder) {
                    Ok(()) => {
                        active.paper.pause = Some(TrainingPause::Requested);
                        if this.execution != Some(Execution::Closing) {
                            this.execution = Some(Execution::Pausing);
                            this.busy = Some("학습 일시정지 요청 중…");
                        }
                    }
                    Err(error) => this.error = Some(format!("{error:#}")),
                }
                cx.notify();
            }))
    }

    pub(super) fn experiment_picker(
        &self,
        selected: Choice,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(div().font_weight(FontWeight::SEMIBOLD).child("실험 방식"))
            .children(
                [
                    ("restricted", "기본  ·  제한 계산 / SQL", Choice::Restricted),
                    ("python-cpu", "CPU Python 실험", Choice::Cpu),
                    ("python-cuda", "CUDA 학습  ·  10분", Choice::Cuda),
                    ("long-cuda", "장시간 CUDA  ·  단일 / 여러 GPU", Choice::LongCuda),
                    ("ddp", "DDP 분산 학습  ·  단일 / 여러 서버", Choice::Ddp),
                ]
                .into_iter()
                .map(|(id, label, choice)| {
                    let current = choice == selected;
                    self.button(id, label, ButtonVariant::Outline)
                        .current(current)
                        .when(current, |b| {
                            b.bg(self.palette().highlight)
                                .text_color(self.tokens.accent)
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(active) = &mut this.active {
                                active.paper.clear_inputs();
                                active.paper.experiment = choice;
                                cx.notify();
                            }
                        }))
                }),
            )
            .when(selected == Choice::LongCuda, |panel| {
                let t = self.tokens;
                panel.gap_2()
                    .child(t.field("training-hours", "실험·검산 각각의 시간 한도", &self.training_hours, window, cx))
                    .child(t.field("gpu-memory", "GPU별 메모리 한도 (%)", &self.gpu_memory_percent, window, cx))
                    .child(t.field("gpu-ids", "GPU 번호 (0~31)", &self.gpu_ids, window, cx))
                    .child(hint(t, "여러 장은 쉼표로 구분하세요. 첫 번호가 기본 GPU입니다. 선택한 GPU를 모두 사용할 수 있어야 합니다."))
            })
    }
}

impl PythonExperiment {
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Cpu => "CPU Python 실험",
            Self::Cuda => "CUDA Python 학습",
            Self::LongCuda(_) => "장시간 CUDA 학습",
            Self::Ddp(_) => "DDP 분산 학습",
        }
    }

    pub(super) fn action(self, data: bool, start: bool) -> &'static str {
        match (self, data, start) {
            (Self::Cpu, false, true) => "CPU Python 허용 후 실행",
            (Self::Cuda, false, true) => "CUDA Python 학습 허용 후 실행",
            (Self::Cpu, true, true) => "데이터·CPU Python 허용 후 실행",
            (Self::Cuda, true, true) => "데이터·CUDA Python 허용 후 실행",
            (Self::Cpu, false, false) => "CPU Python 허용 후 재개",
            (Self::Cuda, false, false) => "CUDA Python 학습 허용 후 재개",
            (Self::Cpu, true, false) => "데이터·CPU Python 허용 후 재개",
            (Self::Cuda, true, false) => "데이터·CUDA Python 허용 후 재개",
            (Self::LongCuda(_), false, true) => "장시간 CUDA 허용 후 실행",
            (Self::LongCuda(_), true, true) => "데이터·장시간 CUDA 허용 후 실행",
            (Self::LongCuda(_), false, false) => "장시간 CUDA 허용 후 재개",
            (Self::LongCuda(_), true, false) => "데이터·장시간 CUDA 허용 후 재개",
            (Self::Ddp(_), false, true) => "DDP 학습 허용 후 실행",
            (Self::Ddp(_), true, true) => "데이터·DDP 학습 허용 후 실행",
            (Self::Ddp(_), false, false) => "DDP 학습 허용 후 재개",
            (Self::Ddp(_), true, false) => "데이터·DDP 학습 허용 후 재개",
        }
    }

    pub(super) fn notice(self, t: Tokens, verify: bool) -> Div {
        if let Self::Ddp(config) = self {
            return ddp::notice(t, config, verify);
        }
        let consent = if verify {
            "재검산하면 저장된 Python 실험과 검산 코드를 다시 실행합니다. 먼저 코드와 출처를 확인하세요."
        } else {
            "Codex가 생성한 임의의 Python 실험과 검산 코드를 이 PC에서 실행합니다. 신뢰하는 연구만 허용하세요."
        };
        let setup = format!(
            "python scripts/setup_experiments.py --device {}",
            self.device()
        );
        div().flex().flex_col().gap_1().p_2().bg(t.field)
            .child(div().font_weight(FontWeight::SEMIBOLD).child(self.title()))
            .child(hint(t, consent))
            .when(!verify, |p| p.child(hint(t, "선택한 장치 유형과 지표를 Codex에 보냅니다. GPU 이름, 가중치와 오류 로그는 로컬에 남습니다.")))
            .child(hint(t, "Think Tank가 Windows x64에서 네트워크 권한이 없는 AppContainer와 Job Object를 사용합니다. 실행에는 시간과 메모리가 필요합니다."))
            .when(self == Self::Cuda, |p| p.child(hint(t, "실험과 독립 검산 각 10분 이내  ·  GPU 1개  ·  PyTorch 할당기 40%  ·  RAM 12 GiB  ·  가중치 512 MiB. CUDA GPU가 없으면 중단합니다.")))
            .map(|panel| match self {
                Self::LongCuda(budget) => panel.child(budget.summary(t))
                    .child(hint(t, "선택한 GPU가 하나라도 없으면 중단합니다. 창 닫기는 현재 단계가 끝난 뒤 적용됩니다."))
                    .child(hint(t, if verify {
                        "재검산은 중간 정지 없이 각 시도를 처음부터 다시 학습합니다. 시도 횟수에 따라 총 시간이 늘어납니다."
                    } else {
                        "시간·메모리 한도와 GPU 개수를 Codex에 보냅니다. GPU 번호는 로컬에 남습니다. 학습 일시정지나 시간 초과 후 재개하면 마지막 체크포인트를 사용합니다. 저장분이 없으면 해당 코드를 처음부터 학습합니다."
                    })),
                _ => panel,
            })
            .child(hint(t, "Think Tank에서 실험용 환경을 별도로 준비하세요. 새 실험에는 Python 3.15.3을 권장합니다. 재검산에는 기록된 패치 버전까지 일치해야 합니다."))
            .child(div().text_xs().font_family(EDITOR_FONT).child(setup))
    }

    pub(super) fn details(self, t: Tokens, step: &Step) -> Div {
        let check = &step.response;
        let mut panel = div()
            .flex()
            .flex_col()
            .gap_1()
            .border_t_1()
            .border_color(t.border)
            .pt_2()
            .child(div().font_weight(FontWeight::SEMIBOLD).child("실행 기록"))
            .children(diagnostics(check));
        if self != Self::Cpu
            && let Some(hash) = model_hash(check)
        {
            panel = panel
                .child(if matches!(self, Self::Ddp(c) if c.workload == Workload::CausalLm(Finetune::Lora)) {
                    "LoRA 어댑터 가중치  ·  scholar/model.safetensors"
                } else {
                    "학습 가중치  ·  scholar/model.safetensors"
                })
                .child(hint(t, format!("기록된 SHA-256  ·  {hash}"))
                    .id(("model-sha256", step.index)).overflow_x_scroll())
                .child(hint(t, "앱은 가중치를 열지 않습니다. 재검산할 때 Think Tank가 기록과 파일을 대조합니다."));
        }
        panel
    }
}

fn model_hash(check: &Value) -> Option<&str> {
    let hash = check["model_sha256"].as_str()?;
    (check["passed"] == true
        && matches!(check["runtime"]["device"].as_str(), Some("cuda" | "ddp"))
        && hash.len() == 64
        && hash.bytes().all(|b| b.is_ascii_hexdigit()))
    .then_some(hash)
}

fn diagnostics(check: &Value) -> Vec<String> {
    let runtime = &check["runtime"];
    let mut lines = Vec::new();
    let mut environment = Vec::new();
    for (key, label) in [
        ("device", "장치"),
        ("python", "Python"),
        ("torch", "PyTorch"),
    ] {
        if let Some(value) = runtime[key].as_str().filter(|v| !v.is_empty()) {
            environment.push(format!("{label} {value}"));
        }
    }
    for library in ["transformers", "peft", "tokenizers"] {
        if let Some(version) = runtime["libraries"][library].as_str() {
            environment.push(format!("{library} {version}"));
        }
    }
    if let Some(seed) = runtime["seed"].as_u64() {
        environment.push(format!("시드 {seed}"));
    }
    if !environment.is_empty() {
        lines.push(environment.join("  ·  "));
    }
    if runtime["device"] == "ddp" {
        if let Ok(saved) =
            serde_json::from_value::<crate::scholar::ddp::Recorded>(runtime["ddp_config"].clone())
        {
            let config = saved.config;
            lines.push(format!(
                "{}  ·  서버 {}대 × {}개  ·  총 {}개 프로세스",
                config.kind.label(),
                config.nodes,
                config.workers,
                config.world_size()
            ));
            if let (Some(budget), Some(names)) = (config.cuda, runtime["gpus"].as_array()) {
                for (rank, name) in names.iter().enumerate() {
                    let workers = usize::from(config.workers);
                    lines.push(format!(
                        "rank {rank}  ·  서버 {}  ·  GPU {}  ·  {}",
                        rank / workers,
                        budget.gpu_ids()[rank % workers],
                        name.as_str().unwrap_or("—")
                    ));
                }
            }
        }
    } else if let (Some(gpus), Some(ids)) = (
        runtime["gpus"].as_array(),
        runtime["training_budget"]["gpu_ids"].as_array(),
    ) {
        for (index, (gpu, id)) in gpus.iter().zip(ids).enumerate() {
            if let (Some(name), Some(id)) = (gpu.as_str(), id.as_u64()) {
                lines.push(format!("GPU {id}  ·  {name}  ·  cuda:{index}"));
            }
        }
    } else if let Some(gpu) = runtime["gpu"].as_str().filter(|s| !s.is_empty()) {
        lines.push(format!("GPU  ·  {gpu}"));
    }
    for (key, label) in [("experiment", "실험"), ("replicate", "독립 검산")] {
        if let Some(error) = check["errors"][key].as_str() {
            lines.push(format!("{label} 오류  ·  {error}"));
        }
        let training = &check["training"][key];
        if let (Some(steps), Some(params)) =
            (training["steps"].as_u64(), training["parameters"].as_u64())
        {
            lines.push(match training["trainable_parameters"].as_u64() {
                Some(count) => format!(
                    "{label}  ·  학습 {steps}단계  ·  학습 가능 {count}개 / 전체 {params}개"
                ),
                None => format!("{label}  ·  학습 {steps}단계  ·  파라미터 {params}개"),
            });
        }
    }
    if lines.is_empty() {
        lines.push("저장된 실행 환경 정보가 없습니다.".into());
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn device_and_public_data_are_separate_opt_ins() -> Result<()> {
        let mut study = PaperStudy::default();
        assert_eq!(study.start_scope(false, None), Scope::FullText);
        study.paper_limit = Some(10);
        let long = PythonExperiment::LongCuda(TrainingBudget::parse("2", "90", "1,0")?);
        for (choice, expected) in [
            (Choice::Restricted, None),
            (Choice::Cpu, Some(PythonExperiment::Cpu)),
            (Choice::Cuda, Some(PythonExperiment::Cuda)),
            (Choice::LongCuda, Some(long)),
        ] {
            let selected = choice.selection("2", "90", "1,0", || unreachable!())?;
            for allow_data in [true, false] {
                assert_eq!(
                    study.start_scope(allow_data, selected),
                    Scope::Large {
                        paper_limit: 10,
                        allow_data,
                        python: expected
                    }
                );
            }
        }
        assert!(
            Choice::LongCuda
                .selection("", "85", "0", || unreachable!())
                .is_err()
        );
        assert!(
            Choice::LongCuda
                .selection("24", "85", "0,0", || unreachable!())
                .is_err()
        );
        study.paper_limit = None;
        assert_eq!(study.start_scope(true, Some(long)), Scope::WithData);
        Ok(())
    }

    #[test]
    fn module_consent_and_input_paths_expire_with_the_sequence() {
        let mut view = PaperStudy::default();
        let workload = Workload::Module { data: false };
        view.inputs.source = Some("reviewed.py".into());
        view.inputs.trust_module = true;
        assert!(view.inputs.ready(workload));
        view.revoke();
        assert!(!view.inputs.ready(workload));
        view.inputs.trust_module = true;
        view.clear_inputs();
        assert!(view.inputs.ready(Workload::Mlp));
        assert!(!view.inputs.ready(workload));
    }

    #[test]
    fn ddp_results_include_cpu_weights_and_rank_order() {
        let hash = "b".repeat(64);
        let mut check = json!({"passed":true, "model_sha256":hash,
            "runtime":{"device":"ddp","gpu":"","gpus":[],"ddp_config":{
                "device":"cpu","backend":"gloo","nodes":1,"workers":2,"hours":1,
                "gpu_memory_percent":0,"gpu_ids":[]}}});
        assert_eq!(model_hash(&check), Some(hash.as_str()));
        check["training"]["experiment"] =
            json!({"steps":5,"parameters":65536,"trainable_parameters":512});
        assert!(diagnostics(&check)[2].contains("학습 가능 512개 / 전체 65536개"));
        check["runtime"]["libraries"] = json!({"transformers":"test-v","peft":"test-p"});
        assert!(diagnostics(&check)[0].contains("transformers test-v  ·  peft test-p"));
        assert!(diagnostics(&check)[1].contains("총 2개"));
        check["runtime"]["ddp_config"] = json!({"device":"cuda","backend":"gloo","nodes":2,"workers":2,"hours":1,"gpu_ids":[3,1],"gpu_memory_percent":85});
        check["runtime"]["gpus"] = json!(["A", "B", "C", "D"]);
        assert!(diagnostics(&check)[4].contains("서버 1  ·  GPU 3  ·  C"));
        check["passed"] = json!(false);
        assert!(model_hash(&check).is_none());
    }

    #[test]
    fn diagnostics_preserve_device_order_and_failed_attempts() {
        let lines = diagnostics(&json!({
            "runtime":{"device":"cuda","gpu":"A","gpus":["A","B"],"training_budget":{"gpu_ids":[3,1]}},
            "training":{"experiment":{"steps":128,"parameters":1024}},
            "errors":{"replicate":"test error"}
        }));
        assert_eq!(lines[1], "GPU 3  ·  A  ·  cuda:0");
        assert_eq!(lines[2], "GPU 1  ·  B  ·  cuda:1");
        assert!(lines[3].contains("128단계"));
        assert!(lines[4].contains("독립 검산 오류") && lines[4].contains("test error"));
    }

    #[test]
    fn diagnostics_show_both_training_runs_and_only_a_passed_cuda_hash() {
        let hash = "a".repeat(64);
        let mut check = json!({
            "passed":true, "model_sha256":hash,
            "runtime":{"device":"cuda","gpu":"Test GPU","seed":42,"torch":"2.x","python":"3.x"},
            "training":{"experiment":{"steps":10,"parameters":128},"replicate":{"steps":20,"parameters":256}}
        });
        let lines = diagnostics(&check);
        assert!(lines[0].contains("시드 42"));
        assert!(lines[1].contains("Test GPU"));
        assert!(
            lines[2].contains("실험") && lines[2].contains("10단계") && lines[2].contains("128개")
        );
        assert!(
            lines[3].contains("독립 검산")
                && lines[3].contains("20단계")
                && lines[3].contains("256개")
        );
        assert_eq!(model_hash(&check), Some(hash.as_str()));
        check["passed"] = json!(false);
        assert_eq!(model_hash(&check), None);
        check["passed"] = json!(true);
        check["runtime"]["device"] = json!("cpu");
        check["runtime"]["gpu"] = json!("");
        check["training"] = json!({});
        assert_eq!(model_hash(&check), None);
        assert_eq!(diagnostics(&check).len(), 1);
    }
}
