//! DDP persists the topology and input hashes. Rendezvous details belong to one
//! explicitly authorized invocation sequence and are never deserialized.
use std::net::Ipv4Addr;

use anyhow::{Context as _, Result, bail, ensure};
use serde::Deserialize;

use super::{
    TrainingBudget, TrainingOptions,
    workload::{Manifest, Workload},
};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Kind {
    #[default]
    Cpu,
    CudaGloo,
    CudaNccl,
}

impl Kind {
    fn from_names(device: &str, backend: &str) -> Result<Self> {
        match (device, backend) {
            ("cpu", "gloo") => Ok(Self::Cpu),
            ("cuda", "gloo") => Ok(Self::CudaGloo),
            ("cuda", "nccl") => Ok(Self::CudaNccl),
            _ => bail!("DDP는 CPU·Gloo 또는 CUDA·Gloo/NCCL 조합을 사용하세요."),
        }
    }

    pub fn supported(self) -> bool {
        match self {
            Self::Cpu => true,
            Self::CudaGloo => cfg!(windows),
            Self::CudaNccl => cfg!(target_os = "linux"),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Cpu => "CPU · Gloo",
            Self::CudaGloo => "CUDA · Gloo (Windows)",
            Self::CudaNccl => "CUDA · NCCL (Linux)",
        }
    }
}

#[derive(Deserialize)]
struct Options {
    device: String,
    backend: String,
    nodes: u8,
    workers: u8,
    hours: u8,
    gpu_ids: Vec<u8>,
    gpu_memory_percent: u8,
    workload: Option<Manifest>,
}

#[derive(Deserialize, PartialEq)]
#[serde(try_from = "Options")]
pub struct Recorded {
    pub config: Config,
    pub manifest: Option<Manifest>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Config {
    pub kind: Kind,
    pub nodes: u8,
    pub workers: u8,
    pub hours: u8,
    pub cuda: Option<TrainingBudget>,
    pub workload: Workload,
}

impl TryFrom<Options> for Recorded {
    type Error = anyhow::Error;

    fn try_from(opts: Options) -> Result<Self> {
        let kind = Kind::from_names(&opts.device, &opts.backend)?;
        let cuda = if kind == Kind::Cpu {
            ensure!(
                opts.gpu_ids.is_empty() && opts.gpu_memory_percent == 0,
                "CPU DDP에는 GPU 설정을 쓸 수 없습니다."
            );
            None
        } else {
            Some(
                TrainingOptions {
                    hours: opts.hours,
                    gpu_ids: opts.gpu_ids,
                    gpu_memory_percent: opts.gpu_memory_percent,
                }
                .try_into()?,
            )
        };
        let mut config = Config::new(kind, opts.nodes, opts.workers, opts.hours, cuda)?;
        if let Some(manifest) = &opts.workload {
            config.workload = manifest.workload()?;
        }
        Ok(Self {
            config,
            manifest: opts.workload,
        })
    }
}

impl Recorded {
    pub fn check_runtime(&self, runtime: &serde_json::Value, passed: bool) -> Result<()> {
        let used: Self = serde_json::from_value(runtime["ddp_config"].clone())
            .context("DDP 실행 구성을 읽지 못했습니다")?;
        ensure!(
            runtime["device"] == "ddp"
                && self == &used
                && runtime["world_size"] == self.config.world_size(),
            "DDP 입력 해시, 설정 또는 전체 프로세스 수가 실행 기록과 다릅니다."
        );
        let names = runtime["gpus"]
            .as_array()
            .context("DDP 장치 목록을 확인하세요")?;
        // The plan may have failed validation before any rank joined.
        let valid = if self.config.cuda.is_some() && (passed || !names.is_empty()) {
            names.len() == self.config.world_size()
                && names
                    .iter()
                    .all(|n| n.as_str().is_some_and(|v| !v.is_empty()))
                && names[0] == runtime["gpu"]
        } else {
            names.is_empty() && runtime["gpu"] == ""
        };
        ensure!(valid, "DDP 장치 기록이 설정과 다릅니다.");
        Ok(())
    }
}

impl Config {
    fn new(
        kind: Kind,
        nodes: u8,
        workers: u8,
        hours: u8,
        cuda: Option<TrainingBudget>,
    ) -> Result<Self> {
        ensure!(
            (1..=32).contains(&nodes) && (1..=32).contains(&workers),
            "서버 수와 서버당 프로세스 수는 각각 1~32입니다."
        );
        ensure!(
            (1..=168).contains(&hours),
            "구현당 시간 한도는 1~168시간입니다."
        );
        let config = Self {
            kind,
            nodes,
            workers,
            hours,
            cuda,
            workload: Workload::Mlp,
        };
        ensure!(
            (2..=256).contains(&config.world_size()),
            "서버 수 × 서버당 프로세스 수는 2~256이어야 합니다."
        );
        if let Some(budget) = cuda {
            ensure!(
                budget.gpu_ids().len() == workers as usize,
                "각 서버의 GPU 번호를 프로세스 수만큼 지정하세요."
            );
        }
        Ok(config)
    }

    pub fn parse(
        kind: Kind,
        nodes: &str,
        workers: &str,
        hours: &str,
        percent: &str,
        ids: &str,
    ) -> Result<Self> {
        let nodes = nodes
            .trim()
            .parse()
            .context("서버 수는 1~32 사이의 정수로 입력하세요.")?;
        let workers: u8 = workers
            .trim()
            .parse()
            .context("서버당 프로세스 수는 1~32 사이의 정수로 입력하세요.")?;
        let cuda = if kind == Kind::Cpu {
            ensure!(
                percent.is_empty() && ids.is_empty(),
                "CPU DDP에는 GPU 설정을 쓸 수 없습니다."
            );
            None
        } else {
            let defaults;
            let ids = if ids.trim().is_empty() {
                defaults = (0..workers)
                    .map(|n| n.to_string())
                    .collect::<Vec<_>>()
                    .join(",");
                &defaults
            } else {
                ids
            };
            Some(TrainingBudget::parse(hours, percent, ids)?)
        };
        Self::new(
            kind,
            nodes,
            workers,
            hours
                .trim()
                .parse()
                .context("시간 한도를 정수로 입력하세요.")?,
            cuda,
        )
    }

    pub fn world_size(self) -> usize {
        usize::from(self.nodes) * usize::from(self.workers)
    }

    pub fn args(self, network: Option<Network>) -> Result<Vec<String>> {
        ensure!(
            (self.nodes > 1) == network.is_some(),
            "서버가 여러 대일 때만 이번 실행의 서버 간 통신을 허용하세요."
        );
        ensure!(
            self.kind.supported(),
            "이 운영체제에서 지원하지 않는 DDP 백엔드입니다. Windows CUDA는 Gloo, Linux CUDA는 NCCL을 사용하세요."
        );
        let device = if self.kind == Kind::Cpu {
            "cpu"
        } else {
            "cuda"
        };
        let backend = if self.kind == Kind::CudaNccl {
            "nccl"
        } else {
            "gloo"
        };
        let mut args = vec![
            "--ddp-device".into(),
            device.into(),
            "--ddp-backend".into(),
            backend.into(),
            "--ddp-nodes".into(),
            self.nodes.to_string(),
            "--ddp-workers".into(),
            self.workers.to_string(),
            "--training-hours".into(),
            self.hours.to_string(),
        ];
        if let Some(budget) = self.cuda {
            args.extend([
                "--gpu-ids".into(),
                budget.device_list(),
                "--gpu-memory-percent".into(),
                budget.gpu_memory_percent.to_string(),
            ]);
        }
        if let Some(net) = network {
            args.extend([
                "--master-addr".into(),
                net.addr.to_string(),
                "--master-port".into(),
                net.port.to_string(),
                "--allow-ddp-network".into(),
            ]);
        }
        Ok(args)
    }

    pub fn join(self, network: Network) -> Result<String> {
        Ok(format!(
            "python scripts/ddp_train.py join --node-rank 1 {}{}",
            self.args(Some(network))?.join(" "),
            self.workload.join_options()
        ))
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct Network {
    addr: Ipv4Addr,
    port: u16,
}

impl Network {
    pub fn parse(addr: &str, port: &str) -> Result<Self> {
        let addr: Ipv4Addr = addr
            .trim()
            .parse()
            .context("주 서버의 사설 IPv4 주소를 입력하세요.")?;
        ensure!(
            addr.is_private() || addr == Ipv4Addr::LOCALHOST,
            "서버에는 사설 IPv4, 한 컴퓨터에서의 모의 실행에는 127.0.0.1을 사용하세요."
        );
        let port: u16 = port
            .trim()
            .parse()
            .context("포트는 1024~65535 사이의 정수로 입력하세요.")?;
        ensure!(port >= 1024, "포트는 1024~65535 사이의 정수로 입력하세요.");
        Ok(Self { addr, port })
    }

    pub fn redact(self, message: &str) -> String {
        message
            .replace(&self.addr.to_string(), "[주 서버]")
            .replace(&self.port.to_string(), "[포트]")
    }
}

#[cfg(test)]
pub(super) fn replay_settings() -> Result<(Config, Option<Network>)> {
    use std::env;
    let required = |name: &str| {
        env::var(name).with_context(|| format!("{name} must be explicit for DDP replay"))
    };
    let kind = Kind::from_names(
        &required("RESEARCH_DDP_DEVICE")?,
        &required("RESEARCH_DDP_BACKEND")?,
    )?;
    let percent = env::var("RESEARCH_GPU_MEMORY_PERCENT").ok();
    let ids = env::var("RESEARCH_GPU_IDS").ok();
    ensure!(
        kind != Kind::Cpu || (percent.is_none() && ids.is_none()),
        "CPU DDP does not accept GPU options"
    );
    let config = Config::parse(
        kind,
        &required("RESEARCH_DDP_NODES")?,
        &required("RESEARCH_DDP_WORKERS")?,
        &required("RESEARCH_TRAINING_HOURS")?,
        percent.as_deref().unwrap_or(""),
        ids.as_deref().unwrap_or(""),
    )?;
    let addr = "RESEARCH_MASTER_ADDR";
    let port = "RESEARCH_MASTER_PORT";
    let allow = "RESEARCH_ALLOW_DDP_NETWORK";
    let network = if config.nodes > 1 {
        ensure!(
            required(allow)? == "1",
            "Set RESEARCH_ALLOW_DDP_NETWORK=1 only for a trusted private network"
        );
        Some(Network::parse(&required(addr)?, &required(port)?)?)
    } else {
        ensure!(
            [addr, port, allow]
                .iter()
                .all(|key| env::var_os(key).is_none()),
            "Single-node DDP does not accept network options"
        );
        None
    };
    Ok((config, network))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::Engine;
    use crate::scholar::{Job, PythonExperiment, Scope};
    use serde_json::json;
    use std::{path::Path, process::Command};

    #[test]
    fn ddp_topology_and_per_node_gpu_order() -> Result<()> {
        for (nodes, workers, hours) in [
            ("0", "2", "1"),
            ("1", "1", "1"),
            ("33", "2", "1"),
            ("1", "33", "1"),
            ("32", "9", "1"),
            ("1", "2", "169"),
            ("1", "2", "0"),
        ] {
            assert!(Config::parse(Kind::Cpu, nodes, workers, hours, "", "").is_err());
        }
        assert!(Config::parse(Kind::Cpu, "1", "2", "1", "85", "").is_err());
        assert!(Config::parse(Kind::Cpu, "1", "2", "1", "", "0").is_err());
        assert!(Kind::from_names("cpu", "nccl").is_err());
        for ids in ["1", "0,0", "0,32"] {
            assert!(Config::parse(Kind::CudaGloo, "1", "2", "1", "", ids).is_err());
        }
        let default = Config::parse(Kind::CudaNccl, "32", "8", "168", "", "")?;
        assert_eq!(default.world_size(), 256);
        assert_eq!(default.cuda.unwrap().device_list(), "0,1,2,3,4,5,6,7");
        assert_eq!(default.cuda.unwrap().gpu_memory_percent, 85);
        let cuda = Config::parse(Kind::CudaGloo, "2", "2", "2", "90", "3,1")?;
        let mut runtime = json!({
            "device":"ddp","world_size":4,"gpu":"A","gpus":["A","B","C","D"],
            "ddp_config":{"device":"cuda","backend":"gloo","nodes":2,"workers":2,"hours":2,"gpu_ids":[3,1],"gpu_memory_percent":90}
        });
        let saved = Recorded {
            config: cuda,
            manifest: None,
        };
        saved.check_runtime(&runtime, true)?;
        runtime["gpus"] = json!([]);
        runtime["gpu"] = json!("");
        saved.check_runtime(&runtime, false)?;
        assert!(saved.check_runtime(&runtime, true).is_err());
        runtime["gpu"] = json!("A");
        runtime["gpus"] = json!(["A", "B"]);
        assert!(saved.check_runtime(&runtime, true).is_err());
        runtime["gpus"] = json!(["A", "B", "C", "D"]);
        runtime["ddp_config"]["gpu_ids"] = json!([1, 3]);
        assert!(saved.check_runtime(&runtime, true).is_err());
        let net = Network::parse("10.0.0.1", "29500")?;
        if cfg!(windows) {
            assert!(default.args(Some(net)).is_err());
            assert!(
                cuda.join(net)?
                    .contains("--gpu-ids 3,1 --gpu-memory-percent 90")
            );
        }
        Ok(())
    }

    #[test]
    fn local_ddp_consent_is_explicit_and_never_copied_to_peers() -> Result<()> {
        use crate::scholar::workload::{Finetune, Inputs};
        let mut config = Config::parse(Kind::Cpu, "2", "1", "1", "", "")?;
        let net = Network::parse("10.0.0.1", "29500")?;
        let mut inputs = Inputs {
            source: Some(std::env::current_dir()?.join("inside-project.py")),
            ..Default::default()
        };
        config.workload = Workload::Module { data: false };
        assert!(!inputs.ready(config.workload));
        let join = config.join(net)?;
        assert!(join.contains("--ddp-module") && !join.contains("--trust-ddp-module"));
        assert!(!join.contains("--ddp-data") && !join.contains("inside-project"));
        inputs.trust_module = true;
        assert!(inputs.ready(config.workload));
        config.workload = Workload::Module { data: true };
        assert!(!inputs.ready(config.workload));
        assert!(config.join(net)?.contains("--ddp-data"));
        inputs.data = Some("corpus".into());
        assert!(inputs.ready(config.workload));
        config.workload = Workload::CausalLm(Finetune::Full);
        assert!(!inputs.ready(config.workload));
        inputs.trust_module = false;
        assert!(inputs.ready(config.workload));
        let join = config.join(net)?;
        assert!(join.contains("--ddp-model") && join.contains("--ddp-finetune full"));
        assert!(join.contains("--ddp-data") && !join.contains("--trust-ddp-module"));
        let scope = Scope::Large {
            paper_limit: 1,
            allow_data: true,
            python: Some(PythonExperiment::Ddp(config)),
        };
        for job in [
            Job::Start(Engine::Codex, scope),
            Job::Step(Engine::Codex, scope),
        ] {
            let error = job
                .configure(
                    &mut Command::new("unused"),
                    Path::new("project"),
                    Some(net),
                    &inputs,
                )
                .unwrap_err();
            assert!(error.to_string().contains("공개 CSV"));
        }
        Ok(())
    }

    #[test]
    fn local_ddp_requires_matching_input_hashes_for_every_attempt() -> Result<()> {
        use crate::scholar::workload::Finetune;
        let mut runtime = json!({
            "device":"ddp","world_size":2,"gpu":"","gpus":[],
            "ddp_config":{"device":"cpu","backend":"gloo","nodes":1,"workers":2,"hours":1,"gpu_ids":[],"gpu_memory_percent":0,
                "workload":{"kind":"causal_lm","finetune":"lora","model_sha256":"a".repeat(64),
                    "data_sha256":"b".repeat(64),"data_format":"jsonl"}}
        });
        let saved: Recorded = serde_json::from_value(runtime["ddp_config"].clone())?;
        assert_eq!(saved.config.workload, Workload::CausalLm(Finetune::Lora));
        saved.check_runtime(&runtime, true)?;
        runtime["ddp_config"]["workload"]["data_format"] = json!("text");
        assert!(saved.check_runtime(&runtime, true).is_err());
        runtime["ddp_config"]["workload"]["data_format"] = json!("jsonl");
        runtime["ddp_config"]["workload"]["data_sha256"] = json!("c".repeat(64));
        assert!(saved.check_runtime(&runtime, true).is_err());
        assert!(saved.check_runtime(&runtime, false).is_err());
        for work in [
            json!({"kind":"module","module_sha256":"invalid","data_sha256":null}),
            json!({"kind":"module","module_sha256":"a".repeat(64),"data_sha256":null,"module":"run.py"}),
            json!({"kind":"causal_lm","finetune":"lora","model_sha256":"a".repeat(64),"data_sha256":null,"data_format":"jsonl"}),
            json!({"kind":"causal_lm","finetune":"lora","model_sha256":"a".repeat(64),"data_sha256":"b".repeat(64),"data_format":"other"}),
            json!({"kind":"causal_lm","finetune":"unknown","model_sha256":"a".repeat(64),"data_sha256":"b".repeat(64),"data_format":"text"}),
        ] {
            runtime["ddp_config"]["workload"] = work;
            assert!(serde_json::from_value::<Recorded>(runtime["ddp_config"].clone()).is_err());
        }
        Ok(())
    }

    #[test]
    fn ddp_network_is_per_sequence_and_never_implied_by_replay() -> Result<()> {
        for ip in [
            "",
            "8.8.8.8",
            "127.0.0.2",
            "localhost",
            "10.0.0.1:29500",
            "172.32.1.1",
            "169.254.1.2",
            "::1",
        ] {
            assert!(Network::parse(ip, "29500").is_err());
        }
        for port in ["", "1023", "65536", "12.5"] {
            assert!(Network::parse("127.0.0.1", port).is_err());
        }
        for ip in ["127.0.0.1", "172.31.1.1", "192.168.0.1", "10.0.0.1"] {
            Network::parse(ip, "1024")?;
        }
        let net = Network::parse("10.0.0.1", "29500")?;
        let masked = net.redact("10.0.0.1:29500");
        assert!(!masked.contains("10.0.0.1") && !masked.contains("29500"));
        let local = Config::parse(Kind::Cpu, "1", "2", "1", "", "")?;
        let cluster = Config::parse(Kind::Cpu, "2", "1", "1", "", "")?;
        assert!(local.args(Some(net)).is_err());
        assert!(cluster.args(None).is_err());
        let local_args = local.args(None)?.join(" ");
        assert_eq!(
            local_args,
            "--ddp-device cpu --ddp-backend gloo --ddp-nodes 1 --ddp-workers 2 --training-hours 1"
        );
        let join = cluster.join(net)?;
        assert_eq!(
            join,
            "python scripts/ddp_train.py join --node-rank 1 --ddp-device cpu --ddp-backend gloo --ddp-nodes 2 --ddp-workers 1 --training-hours 1 --master-addr 10.0.0.1 --master-port 29500 --allow-ddp-network"
        );
        let device = PythonExperiment::Ddp(cluster);
        let scope = Scope::Large {
            paper_limit: 1,
            allow_data: true,
            python: Some(device),
        };
        for job in [
            Job::Start(Engine::Codex, scope),
            Job::Step(Engine::Codex, scope),
            Job::VerifyPython(device),
        ] {
            let mut cmd = Command::new("unused");
            assert!(
                job.configure(
                    &mut Command::new("unused"),
                    Path::new("project"),
                    None,
                    &Default::default()
                )
                .is_err()
            );
            job.configure(
                &mut cmd,
                Path::new("project"),
                Some(net),
                &Default::default(),
            )?;
            let args = cmd
                .get_args()
                .map(|s| s.to_str().unwrap())
                .collect::<Vec<_>>();
            for opt in ["--allow-codex", "--allow-search", "--allow-data"] {
                assert_eq!(args.contains(&opt), !job.is_verify());
            }
            assert!(args.join(" ").ends_with(&format!(
                "--python-experiment ddp {}",
                cluster.args(Some(net))?.join(" ")
            )));
        }
        assert!(
            Job::Verify
                .configure(
                    &mut Command::new("unused"),
                    Path::new("project"),
                    Some(net),
                    &Default::default()
                )
                .is_err()
        );
        Ok(())
    }
}
