//! The persisted manifest identifies inputs by content. Paths and host-code
//! permission come from this invocation alone, never from a study or a peer.
use std::{
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Result, ensure};
use serde::Deserialize;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Finetune {
    Lora,
    Full,
}

impl Finetune {
    pub fn name(self) -> &'static str {
        match self {
            Self::Lora => "lora",
            Self::Full => "full",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Workload {
    #[default]
    Mlp,
    Module {
        data: bool,
    },
    CausalLm(Finetune),
}

impl Workload {
    pub fn local(self) -> bool {
        self != Self::Mlp
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Mlp => "기본 다층 신경망 · 분류 / 회귀",
            Self::Module { .. } => "사용자 PyTorch 모듈",
            Self::CausalLm(Finetune::Lora) => "로컬 LLM · LoRA",
            Self::CausalLm(Finetune::Full) => "로컬 LLM · 전체 파인튜닝",
        }
    }

    // The peer must choose its own files and explicitly opt in to host execution.
    pub fn join_options(self) -> String {
        match self {
            Self::Mlp => String::new(),
            Self::Module { data } => {
                let mut args = r#" --ddp-module "<이 서버의 모듈.py>""#.to_owned();
                if data {
                    args.push_str(r#" --ddp-data "<이 서버의 데이터 파일>""#);
                }
                args
            }
            Self::CausalLm(method) => format!(
                r#" --ddp-model "<이 서버의 베이스 모델 폴더>" --ddp-data "<이 서버의 학습 문서>" --ddp-finetune {}"#,
                method.name()
            ),
        }
    }
}

#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum DataFormat {
    Jsonl,
    Text,
}

#[derive(Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Manifest {
    Module {
        module_sha256: String,
        data_sha256: Option<String>,
    },
    CausalLm {
        model_sha256: String,
        data_sha256: String,
        data_format: DataFormat,
        finetune: Finetune,
    },
}

impl Manifest {
    pub fn format_label(&self) -> Option<&'static str> {
        match self {
            Self::Module { .. } => None,
            Self::CausalLm { data_format, .. } => Some(match data_format {
                DataFormat::Jsonl => "학습 문서 형식 · JSONL (.jsonl)",
                DataFormat::Text => "학습 문서 형식 · 일반 텍스트",
            }),
        }
    }

    pub fn hashes(&self) -> (&str, Option<&str>) {
        match self {
            Self::Module {
                module_sha256,
                data_sha256,
            } => (module_sha256, data_sha256.as_deref()),
            Self::CausalLm {
                model_sha256,
                data_sha256,
                ..
            } => (model_sha256, Some(data_sha256)),
        }
    }

    pub fn workload(&self) -> Result<Workload> {
        let (model, data) = self.hashes();
        for hash in [Some(model), data].into_iter().flatten() {
            ensure!(
                hash.len() == 64
                    && hash
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
                "DDP 입력 파일의 SHA-256 기록을 확인하세요."
            );
        }
        Ok(match self {
            Self::Module { .. } => Workload::Module {
                data: data.is_some(),
            },
            Self::CausalLm { finetune, .. } => Workload::CausalLm(*finetune),
        })
    }
}

#[derive(Clone, Default)]
pub struct Inputs {
    pub source: Option<PathBuf>,
    pub data: Option<PathBuf>,
    pub trust_module: bool,
}

impl Inputs {
    pub fn ready(&self, workload: Workload) -> bool {
        match workload {
            Workload::Mlp => self.source.is_none() && self.data.is_none() && !self.trust_module,
            Workload::Module { data } => {
                self.source.is_some() && self.trust_module && self.data.is_some() == data
            }
            Workload::CausalLm(_) => {
                self.source.is_some() && self.data.is_some() && !self.trust_module
            }
        }
    }

    pub fn configure(&self, cmd: &mut Command, project: &Path, workload: Workload) -> Result<()> {
        ensure!(
            self.ready(workload),
            "이번 실행의 DDP 입력과 모듈 실행 동의를 확인하세요."
        );
        let Some(source) = self.source.as_deref() else {
            return Ok(());
        };
        ensure!(source.is_absolute(), "DDP 입력의 전체 경로가 필요합니다.");
        match workload {
            Workload::Module { .. } => {
                ensure!(
                    source
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("py"))
                        && source.is_file()
                        && !source.canonicalize()?.starts_with(project.canonicalize()?),
                    "연구 폴더 밖에서 직접 확인한 .py 모듈 파일을 선택하세요."
                );
                cmd.arg("--ddp-module")
                    .arg(source)
                    .arg("--trust-ddp-module");
            }
            Workload::CausalLm(method) => {
                ensure!(source.is_dir(), "로컬 LLM 베이스 모델 폴더를 선택하세요.");
                cmd.arg("--ddp-model")
                    .arg(source)
                    .args(["--ddp-finetune", method.name()]);
            }
            Workload::Mlp => unreachable!(),
        }
        if let Some(data) = &self.data {
            ensure!(
                data.is_absolute() && data.is_file(),
                "이 서버에서 사용할 학습 데이터 파일을 선택하세요."
            );
            cmd.arg("--ddp-data").arg(data);
        }
        Ok(())
    }

    pub fn redact(&self, mut message: String) -> String {
        for path in [&self.data, &self.source].into_iter().flatten() {
            let path = path.to_string_lossy();
            for value in [
                path.to_string(),
                path.replace('\\', "/"),
                path.replace('\\', "\\\\"),
            ] {
                message = message.replace(&value, "[DDP 로컬 입력]");
            }
        }
        message
    }
}

#[cfg(test)]
pub(super) fn replay_inputs() -> Result<(Workload, Inputs)> {
    use std::env;
    let module = env::var_os("RESEARCH_DDP_MODULE");
    let model = env::var_os("RESEARCH_DDP_MODEL");
    let trust = env::var_os("RESEARCH_TRUST_DDP_MODULE");
    let data = env::var_os("RESEARCH_DDP_DATA").map(PathBuf::from);
    let method = env::var_os("RESEARCH_DDP_FINETUNE");
    let (workload, source) = match (module, model) {
        (Some(path), None) if method.is_none() && trust.as_deref() == Some("1".as_ref()) => (
            Workload::Module {
                data: data.is_some(),
            },
            Some(path.into()),
        ),
        (None, Some(path)) if trust.is_none() && data.is_some() => {
            let method = match method.as_deref().unwrap_or("lora".as_ref()).to_str() {
                Some("lora") => Finetune::Lora,
                Some("full") => Finetune::Full,
                _ => anyhow::bail!("RESEARCH_DDP_FINETUNE must be lora or full"),
            };
            (Workload::CausalLm(method), Some(path.into()))
        }
        (None, None) if data.is_none() && method.is_none() && trust.is_none() => {
            return Ok((Workload::Mlp, Inputs::default()));
        }
        _ => anyhow::bail!(
            "Set RESEARCH_DDP_MODULE with RESEARCH_TRUST_DDP_MODULE=1, or RESEARCH_DDP_MODEL with RESEARCH_DDP_DATA"
        ),
    };
    Ok((
        workload,
        Inputs {
            source,
            data,
            trust_module: trust.is_some(),
        },
    ))
}
