//! Only the pinned Think Tank runs experiments. These controls describe the
//! device and show recorded diagnostics without opening any model files.
use super::*;
use crate::scholar::Step;
use serde_json::Value;

impl ResearchWindow {
    pub(super) fn experiment_picker(
        &self,
        selected: Option<PythonExperiment>,
        cx: &Context<Self>,
    ) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(div().font_weight(FontWeight::SEMIBOLD).child("실험 방식"))
            .children(
                [
                    ("restricted", "기본  ·  제한 계산 / SQL", None),
                    ("python-cpu", "CPU Python 실험", Some(PythonExperiment::Cpu)),
                    (
                        "python-cuda",
                        "CUDA Python 학습",
                        Some(PythonExperiment::Cuda),
                    ),
                ]
                .into_iter()
                .map(|(id, label, python)| {
                    let current = python == selected;
                    self.button(id, label, ButtonVariant::Outline)
                        .current(current)
                        .when(current, |b| {
                            b.bg(self.palette().highlight)
                                .text_color(self.tokens.accent)
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(active) = &mut this.active {
                                active.paper.python = python;
                                cx.notify();
                            }
                        }))
                }),
            )
    }
}

impl PythonExperiment {
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Cpu => "CPU Python 실험",
            Self::Cuda => "CUDA Python 학습",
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
        }
    }

    pub(super) fn notice(self, t: Tokens, verify: bool) -> Div {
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
            .when(self == Self::Cuda, |p| p.child(hint(t, "PyTorch 학습에 CUDA GPU와 GPU 메모리를 사용합니다. GPU가 없으면 중단합니다.")))
            .child(hint(t, "환경이 없으면 Think Tank 폴더에서 직접 준비하세요."))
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
        if self == Self::Cuda
            && let Some(hash) = model_hash(check)
        {
            panel = panel
                .child("학습 가중치  ·  scholar/model.safetensors")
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
        && check["runtime"]["device"] == "cuda"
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
    if let Some(seed) = runtime["seed"].as_u64() {
        environment.push(format!("시드 {seed}"));
    }
    if !environment.is_empty() {
        lines.push(environment.join("  ·  "));
    }
    if let Some(gpu) = runtime["gpu"].as_str().filter(|s| !s.is_empty()) {
        lines.push(format!("GPU  ·  {gpu}"));
    }
    for (key, label) in [("experiment", "실험"), ("replicate", "독립 검산")] {
        let training = &check["training"][key];
        if let (Some(steps), Some(params)) =
            (training["steps"].as_u64(), training["parameters"].as_u64())
        {
            lines.push(format!(
                "{label}  ·  학습 {steps}단계  ·  파라미터 {params}개"
            ));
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
    fn device_and_public_data_are_separate_opt_ins() {
        let mut study = PaperStudy::default();
        assert_eq!(study.start_scope(false), Scope::FullText);
        study.paper_limit = Some(10);
        assert_eq!(study.start_scope(true).python(), None);
        for device in [PythonExperiment::Cpu, PythonExperiment::Cuda] {
            study.python = Some(device);
            for data in [true, false] {
                assert_eq!(
                    study.start_scope(data),
                    Scope::Large {
                        paper_limit: 10,
                        allow_data: data,
                        python: Some(device)
                    }
                );
            }
        }
        study.paper_limit = None;
        assert_eq!(study.start_scope(true), Scope::WithData);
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
