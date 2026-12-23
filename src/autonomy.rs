//! Read checkpoints without running code. Each invocation advances at most one
//! experiment so the window owns every decision to continue or pause.
use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context as _, Result, ensure};
use serde::Deserialize;
use sha2::{Digest as _, Sha256};

use crate::agent::{Engine, recorded};
use crate::research::{Point, Script, Study, Tool, checked_output};

const STATE: &str = "autonomy.json";
const REPORT: &str = "research-report.md";

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Auto,
    Mixing,
    Integral,
    Csv,
    Codex,
}

pub struct Settings {
    mode: Mode,
    agent: Engine,
    input: Option<PathBuf>,
    max_steps: usize,
    atol: f64,
}

impl Settings {
    pub fn new(
        mode: Mode,
        agent: Engine,
        input: Option<PathBuf>,
        limit: &str,
        tolerance: &str,
    ) -> Result<Self> {
        let max_steps = if limit.trim().is_empty() {
            if mode == Mode::Codex { 3 } else { 16 }
        } else {
            limit
                .trim()
                .parse()
                .context("실험 한도에 1~64 사이의 정수를 입력하세요")?
        };
        ensure!((1..=64).contains(&max_steps), "실험 한도는 1~64회입니다");
        ensure!(
            mode != Mode::Codex || max_steps <= 3,
            "AI 자율 연구는 1~3회까지 실험할 수 있습니다"
        );
        let atol: f64 = if tolerance.trim().is_empty() {
            1e-5
        } else {
            tolerance
                .trim()
                .parse()
                .context("절대 허용치에 숫자를 입력하세요")?
        };
        ensure!(
            atol.is_finite() && atol > 0.,
            "절대 허용치에는 0보다 큰 유한한 수를 입력하세요"
        );
        ensure!(
            (mode == Mode::Csv) == input.is_some(),
            "CSV 분석에는 입력 파일을 직접 선택하세요"
        );
        Ok(Self {
            mode,
            agent,
            input,
            max_steps,
            atol,
        })
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Running,
    Completed,
    Inconclusive,
    BudgetExhausted,
}

#[derive(Deserialize, PartialEq)]
pub struct Step {
    pub index: usize,
    pub action: String,
    pub observation: String,
    pub reason: String,
    pub next_step: String,
    pub points: Vec<Point>,
}

#[derive(Deserialize)]
pub struct Checkpoint {
    schema_version: u32,
    pub mode: Mode,
    #[serde(default, deserialize_with = "recorded")]
    pub agent: Engine,
    pub status: Status,
    question: String,
    pub hypothesis: String,
    pub alternative: String,
    pub plan: String,
    pub stop_when: String,
    pub max_steps: usize,
    pub codex_requests: Option<usize>,
    pub atol: f64,
    pub steps: Vec<Step>,
    pub conclusion: String,
    pub limitations: String,
    #[serde(skip)]
    pub report: Option<String>,
    #[serde(skip)]
    revision: [u8; 32],
}

impl Checkpoint {
    pub fn open(folder: &Path, question: &str) -> Result<Option<Self>> {
        let path = folder.join(STATE);
        let report = folder.join(REPORT);
        if !path.try_exists()? {
            ensure!(
                !report.try_exists()?,
                "기존 보고서가 있습니다. 해당 연구의 autonomy.json을 확인하거나 새 연구 폴더를 사용하세요"
            );
            return Ok(None);
        }
        ensure!(
            path.is_file() && !path.is_symlink(),
            "autonomy.json은 일반 파일이어야 합니다"
        );
        let data = fs::read(path)?;
        let mut state: Self =
            serde_json::from_slice(&data).context("autonomy.json 형식을 확인하세요")?;
        ensure!(
            state.schema_version == 1 && state.question == question,
            "autonomy.json의 버전 또는 연구 질문이 일치하지 않습니다"
        );
        ensure!(
            state.mode == Mode::Codex || state.agent == Engine::Codex,
            "autonomy.json의 연구 방식과 AI가 맞지 않습니다"
        );
        ensure!(
            (1..=64).contains(&state.max_steps)
                && state.steps.len() <= state.limit()
                && (!state.running() || state.steps.len() < state.limit())
                && state.mode != Mode::Auto
                && (state.mode != Mode::Codex
                    || state
                        .codex_requests
                        .is_none_or(|n| n > state.steps.len() && n <= 4))
                && state.atol.is_finite()
                && state.atol > 0.,
            "autonomy.json의 실험 한도, 허용치와 상태를 확인하세요"
        );
        for (i, step) in state.steps.iter().enumerate() {
            ensure!(
                step.index == i + 1
                    && step
                        .points
                        .iter()
                        .all(|p| p.size > 0 && p.value.is_finite()),
                "autonomy.json의 {}번째 실험 기록을 확인하세요",
                i + 1
            );
        }
        state.revision = Sha256::digest(&data).into();
        if !state.running() && report.is_file() && !report.is_symlink() {
            state.report =
                Some(fs::read_to_string(report).context("research-report.md를 읽지 못했습니다")?);
        }
        Ok(Some(state))
    }

    pub fn limit(&self) -> usize {
        if self.mode == Mode::Codex {
            self.max_steps.min(3)
        } else {
            self.max_steps
        }
    }

    pub fn running(&self) -> bool {
        self.status == Status::Running
    }

    pub fn matches_saved(&self, folder: &Path) -> Result<bool> {
        Ok(Self::open(folder, &self.question)?
            .is_some_and(|saved| saved.revision == self.revision && saved.report == self.report))
    }

    /// The agent that designs and reviews this study, if any.
    pub fn agent(&self) -> Option<Engine> {
        (self.mode == Mode::Codex).then_some(self.agent)
    }
}

pub enum Job {
    Start(Settings),
    Step { allow: Option<Engine> },
    Verify,
}

impl Job {
    // Permission belongs only to this user-initiated sequence. The checkpoint
    // may require it but cannot grant it, even for a resumed study.
    pub fn allowed(&self) -> Option<Engine> {
        match self {
            Self::Start(settings) if settings.mode == Mode::Codex => Some(settings.agent),
            Self::Step { allow } => *allow,
            _ => None,
        }
    }

    fn configure(
        &self,
        command: &mut std::process::Command,
        folder: &Path,
        previous: Option<&Checkpoint>,
    ) -> Result<()> {
        match self {
            Self::Start(settings) => {
                ensure!(
                    previous.is_none(),
                    "이미 자율 연구 기록이 있습니다. 새 연구 폴더를 사용하세요"
                );
                let mode = match settings.mode {
                    Mode::Auto => "auto",
                    Mode::Mixing => "mixing",
                    Mode::Integral => "integral",
                    Mode::Csv => "csv",
                    Mode::Codex => "codex",
                };
                command
                    .arg("start")
                    .arg(folder)
                    .args(["--mode", mode])
                    .arg("--max-steps")
                    .arg(settings.max_steps.to_string())
                    .arg("--atol")
                    .arg(settings.atol.to_string());
                if let Some(input) = &settings.input {
                    ensure!(
                        input.is_absolute() && input.is_file(),
                        "선택한 CSV를 찾지 못했습니다. 다시 선택하세요"
                    );
                    command.arg("--input").arg(input);
                }
            }
            Self::Step { allow } => {
                let state = previous
                    .filter(|s| s.running())
                    .context("진행 중인 실험이 없습니다")?;
                ensure!(
                    *allow == state.agent(),
                    "연구 방식이나 AI가 다릅니다. 새로고침 후 전송 범위를 확인하세요"
                );
                command.arg("step").arg(folder);
            }
            Self::Verify => {
                ensure!(previous.is_some(), "재검산할 자율 연구 기록이 없습니다");
                command.arg("verify").arg(folder);
            }
        }
        if let Some(agent) = self.allowed() {
            command.arg(agent.consent());
        }
        Ok(())
    }

    pub fn execute(
        self,
        tool: &Tool,
        folder: &Path,
        question: &str,
        previous: Option<&Checkpoint>,
    ) -> Result<Checkpoint> {
        let agent = self
            .allowed()
            .or_else(|| previous.and_then(Checkpoint::agent));
        if let Some(agent) = agent {
            tool.check_agent(agent, Script::Codex)?;
        }
        ensure!(
            Study::open(folder)?.question == question,
            "질문이 변경되었습니다. 연구를 새로고침하세요"
        );
        let current = Checkpoint::open(folder, question)?;
        ensure!(
            current.as_ref().map(|s| s.revision) == previous.map(|s| s.revision),
            "다른 작업에서 연구 기록이 변경되었습니다. 새로고침하고 확인하세요"
        );
        let mut command = tool.script(
            folder,
            if agent.is_some() {
                Script::Codex
            } else {
                Script::Auto
            },
            matches!(self, Self::Start(_)),
        )?;
        self.configure(&mut command, folder, previous)?;
        let output = checked_output(&mut command)?;
        let result: serde_json::Value = serde_json::from_slice(&output)
            .context("자율 연구 응답을 읽지 못했습니다. 새로고침하세요")?;
        let state =
            Checkpoint::open(folder, question)?.context("autonomy.json이 저장되지 않았습니다")?;
        match self {
            Self::Start(settings) => ensure!(
                state.running()
                    && state.steps.is_empty()
                    && state.max_steps == settings.max_steps
                    && state.atol == settings.atol
                    && (state.mode != Mode::Codex || state.agent == settings.agent)
                    && (settings.mode == state.mode
                        || (settings.mode == Mode::Auto
                            && matches!(state.mode, Mode::Mixing | Mode::Integral))),
                "저장된 실험 계획이 요청과 다릅니다. 새로고침하세요"
            ),
            Self::Step { .. } => {
                let before = previous.unwrap();
                let out_of_requests = before.mode == Mode::Codex
                    && before.codex_requests == Some(4)
                    && state.status == Status::BudgetExhausted
                    && state.steps.len() == before.steps.len();
                ensure!(
                    state.mode == before.mode
                        && state.agent == before.agent
                        && state.max_steps == before.max_steps
                        && state.atol == before.atol
                        && (state.steps.len() == before.steps.len() + 1 || out_of_requests)
                        && state.steps.starts_with(&before.steps),
                    "실험이 한 단계씩 저장되지 않았습니다. 새로고침하여 기록을 확인하세요"
                );
            }
            Self::Verify => ensure!(
                result["verified"] == true
                    && state.revision == previous.unwrap().revision
                    && state.report == previous.unwrap().report,
                "저장된 결과와 재검산 결과가 일치하지 않습니다"
            ),
        }
        Ok(state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::research::{Action, tests::test_folder};
    use serde_json::json;

    #[test]
    fn validates_limits_and_requires_an_explicit_csv() {
        let defaults = Settings::new(Mode::Auto, Engine::Codex, None, "", "").unwrap();
        assert_eq!((defaults.max_steps, defaults.atol), (16, 1e-5));
        for (limit, tolerance) in [("0", ""), ("65", ""), ("", "0"), ("", "NaN"), ("", "inf")] {
            assert!(Settings::new(Mode::Integral, Engine::Codex, None, limit, tolerance).is_err());
        }
        assert!(Settings::new(Mode::Csv, Engine::Codex, None, "", "").is_err());
        assert!(
            Settings::new(Mode::Mixing, Engine::Codex, Some("data.csv".into()), "", "").is_err()
        );
        assert!(
            Settings::new(
                Mode::Csv,
                Engine::Codex,
                Some("data.csv".into()),
                "64",
                "1e-7"
            )
            .is_ok()
        );
    }

    #[test]
    fn offline_open_keeps_empty_observations_and_rejects_inconsistent_history() {
        let dir = test_folder("checkpoint");
        let mut data = json!({
            "schema_version":1,"mode":"integral","status":"running","question":"질문",
            "hypothesis":"가설","alternative":"경쟁 가설","plan":"계획","stop_when":"기준",
            "max_steps":16,"atol":1e-5,"steps":[{"index":1,"action":"계산","observation":"정의역",
            "reason":"근거","next_step":"다음","points":[]}],"conclusion":"","limitations":"",
            "tool": "malicious.py","report":"injected"
        });
        let load = |value: &serde_json::Value| {
            fs::write(dir.join(STATE), value.to_string()).unwrap();
            Checkpoint::open(&dir, "질문")
        };
        let read = load(&data).unwrap().unwrap();
        assert!(read.running() && read.steps[0].points.is_empty() && read.report.is_none());
        assert!(Checkpoint::open(&dir, "다른 질문").is_err());
        data["steps"][0]["index"] = json!(2);
        assert!(load(&data).is_err());
        data["steps"][0]["index"] = json!(1);
        data["status"] = json!("inconclusive");
        fs::write(dir.join(REPORT), "저장된 보고서").unwrap();
        assert_eq!(
            load(&data).unwrap().unwrap().report.as_deref(),
            Some("저장된 보고서")
        );
        fs::remove_file(dir.join(STATE)).unwrap();
        assert!(Checkpoint::open(&dir, "질문").is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_record_names_only_claude_and_an_old_tool_never_falls_back() -> Result<()> {
        let dir = test_folder("agent-checkpoint");
        fs::write(
            dir.join("research.json"),
            r#"{"schema_version":1,"question":"q","hypothesis":"","status":"ready","runs":[]}"#,
        )?;
        let mut data = json!({
            "schema_version":1,"mode":"codex","status":"running","question":"q",
            "hypothesis":"","alternative":"","plan":"","stop_when":"","max_steps":3,
            "atol":1e-5,"steps":[],"conclusion":"","limitations":"","codex_requests":1
        });
        let read = |data: &serde_json::Value| {
            fs::write(dir.join(STATE), data.to_string())?;
            Checkpoint::open(&dir, "q")?.context("missing")
        };
        assert_eq!(read(&data)?.agent(), Some(Engine::Codex));
        for unknown in [json!("codex"), json!("other"), json!(null), json!(1)] {
            data["agent"] = unknown;
            assert!(read(&data).is_err());
        }
        data["agent"] = json!("claude");
        let saved = read(&data)?;
        assert_eq!(saved.agent(), Some(Engine::Claude));
        data["mode"] = json!("integral");
        assert!(read(&data).is_err());
        data["mode"] = json!("codex");
        read(&data)?;

        let root = dir.join("tool");
        fs::create_dir_all(root.join("scripts"))?;
        for name in ["research.py", "autoresearch.py"] {
            fs::write(root.join("scripts").join(name), "--allow-codex")?;
        }
        let tool = Tool::select(root)?;
        let settings = Settings::new(Mode::Codex, Engine::Claude, None, "", "")?;
        let step = Job::Step {
            allow: Some(Engine::Claude),
        };
        for (job, previous) in [
            (Job::Start(settings), None),
            (step, Some(&saved)),
            (Job::Verify, Some(&saved)),
        ] {
            let error = job.execute(&tool, &dir, "q", previous).err().unwrap();
            assert_eq!(error.to_string(), crate::research::NEEDS_UPDATE);
        }
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn approval_never_comes_from_a_checkpoint() -> Result<()> {
        let mut state: Checkpoint = serde_json::from_value(json!({
            "schema_version":1,"mode":"codex","status":"running","question":"x",
            "hypothesis":"","alternative":"","plan":"","stop_when":"","max_steps":16,
            "atol":1e-5,"steps":[],"conclusion":"","limitations":"","allow_codex":true
        }))?;
        let flags = |job: Job, saved: Option<&Checkpoint>| -> Result<Vec<String>> {
            let mut command = std::process::Command::new("unused");
            job.configure(&mut command, Path::new("project"), saved)?;
            Ok(command
                .get_args()
                .map(|s| s.to_string_lossy().into_owned())
                .collect())
        };
        assert_eq!(state.limit(), 3);
        assert!(Settings::new(Mode::Codex, Engine::Codex, None, "4", "").is_err());
        assert!(
            Settings::new(Mode::Codex, Engine::Codex, Some("data.csv".into()), "", "").is_err()
        );
        let start = flags(
            Job::Start(Settings::new(Mode::Codex, Engine::Codex, None, "", "")?),
            None,
        )?;
        assert_eq!(
            start,
            [
                "start",
                "project",
                "--mode",
                "codex",
                "--max-steps",
                "3",
                "--atol",
                "0.00001",
                "--allow-codex"
            ]
        );
        let step = |allow| Job::Step { allow };
        assert!(flags(step(None), Some(&state)).is_err());
        assert_eq!(
            flags(step(Some(Engine::Codex)), Some(&state))?,
            ["step", "project", "--allow-codex"]
        );
        assert_eq!(flags(Job::Verify, Some(&state))?, ["verify", "project"]);
        let claude = Settings::new(Mode::Codex, Engine::Claude, None, "", "")?;
        let start = flags(Job::Start(claude), None)?;
        assert_eq!(start[start.len() - 1], "--allow-claude");
        assert!(!start.iter().any(|arg| arg == "--allow-codex"));
        // A saved study keeps its own agent.
        assert!(flags(step(Some(Engine::Claude)), Some(&state)).is_err());
        state.agent = Engine::Claude;
        assert!(flags(step(Some(Engine::Codex)), Some(&state)).is_err());
        assert_eq!(
            flags(step(Some(Engine::Claude)), Some(&state))?,
            ["step", "project", "--allow-claude"]
        );
        assert_eq!(flags(Job::Verify, Some(&state))?, ["verify", "project"]);
        state.agent = Engine::Codex;
        state.mode = Mode::Mixing;
        assert!(flags(step(Some(Engine::Codex)), Some(&state)).is_err());
        assert_eq!(flags(step(None), Some(&state))?, ["step", "project"]);
        let auto = flags(
            Job::Start(Settings::new(Mode::Auto, Engine::Codex, None, "", "")?),
            None,
        )?;
        assert!(!auto.iter().any(|v| v == "--allow-codex"));
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires a Store Codex installation"]
    fn store_codex_for_approved_study() -> Result<()> {
        let cli = crate::agent::store_codex().context("missing Store CLI")?;
        assert!(cli.is_file() && cli.ends_with("app/resources/codex.exe"));
        Ok(())
    }

    #[test]
    #[ignore = "requires THINK_TANK_ROOT and an existing RESEARCH_PROJECT"]
    fn replay_recorded_study() -> Result<()> {
        let tool = Tool::select(std::env::var_os("THINK_TANK_ROOT").unwrap().into())?;
        let folder = PathBuf::from(std::env::var_os("RESEARCH_PROJECT").unwrap());
        let question = Study::open(&folder)?.question;
        let saved = Checkpoint::open(&folder, &question)?.context("missing checkpoint")?;
        let verified = Job::Verify.execute(&tool, &folder, &question, Some(&saved))?;
        assert_eq!(verified.report, saved.report);
        assert_eq!(verified.codex_requests, saved.codex_requests);
        Ok(())
    }

    /// Local test double only. It never imports a model or a user's checkout.
    #[test]
    #[ignore]
    fn local_research_codex_double() -> Result<()> {
        agent_double(Engine::Codex)
    }

    #[test]
    #[ignore]
    fn local_research_claude_double() -> Result<()> {
        agent_double(Engine::Claude)
    }

    fn agent_double(agent: Engine) -> Result<()> {
        let dir = test_folder(agent.consent().trim_start_matches('-'));
        let folder = dir.join("임시 연구");
        let root = dir.join("tool");
        fs::create_dir_all(root.join("scripts"))?;
        fs::create_dir(&folder)?;
        fs::write(
            folder.join("research.json"),
            r#"{"schema_version":1,"question":"x","hypothesis":"","status":"ready","runs":[]}"#,
        )?;
        for name in ["research.py", "_codex_study.py", "_quadrature.py"] {
            fs::write(root.join("scripts").join(name), "")?;
        }
        fs::write(
            root.join("scripts/autoresearch.py"),
            r#"
import json, pathlib, sys
op, folder = sys.argv[1:3]
sent = [a for a in sys.argv if a in ("--allow-codex", "--allow-claude")]
assert len(sent) == (op != "verify"), sent
path = pathlib.Path(folder) / "autonomy.json"
if op == "start":
    s = dict(schema_version=1, mode="codex", status="running", question="x", hypothesis="h",
             alternative="a", plan="p", stop_when="s", max_steps=3, atol=1e-5, steps=[],
             conclusion="", limitations="", codex_requests=1)
    if sent == ["--allow-claude"]:
        s["agent"] = "claude"
else:
    s = json.loads(path.read_text())
if op == "step":
    s["codex_requests"] += 1
    i = len(s["steps"]) + 1
    s["steps"].append(dict(index=i, action="a", observation="o", reason="r", next_step="n", points=[]))
    if i == 2:
        s.update(status="completed", conclusion="test")
        path.with_name("research-report.md").write_text("test")
if op != "verify":
    path.write_text(json.dumps(s))
print(json.dumps(dict(verified=op == "verify")))
"#,
        )?;
        let tool = Tool::select(root)?;
        let run = |job: Job, prev: Option<&Checkpoint>| job.execute(&tool, &folder, "x", prev);
        let plan = run(
            Job::Start(Settings::new(Mode::Codex, agent, None, "", "")?),
            None,
        )?;
        let step = || Job::Step { allow: Some(agent) };
        let first = run(step(), Some(&plan))?;
        assert_eq!(first.codex_requests, Some(2));
        let saved = Checkpoint::open(&folder, "x")?.unwrap();
        assert!(saved.running());
        assert!(run(Job::Step { allow: None }, Some(&saved)).is_err());
        let done = run(step(), Some(&saved))?;
        assert_eq!(done.agent(), Some(agent));
        assert_eq!(done.status, Status::Completed);
        assert_eq!(done.codex_requests, Some(3));
        assert_eq!(run(Job::Verify, Some(&done))?.codex_requests, Some(3));
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    #[ignore]
    fn local_research_autonomy() -> Result<()> {
        let tool = Tool::select(std::env::var_os("THINK_TANK_ROOT").unwrap().into())?;
        let dir = test_folder("autonomy");
        let csv = dir.join("관측 입력.csv");
        fs::write(&csv, "size,value\n1,2\n2,1.5\n4,1.25\n8,1.125\n16,1.0625\n")?;
        let start = |mode, input, limit| {
            Job::Start(Settings::new(mode, Engine::Codex, input, limit, "").unwrap())
        };
        let init = |folder: &Path, question: &str| {
            tool.execute(
                folder,
                Action::Init {
                    question: question.to_owned(),
                    hypothesis: String::new(),
                },
            )
        };
        for (name, question, options, mode, status) in [
            (
                "두 준위",
                "두 준위 혼합각의 격자 오차와 적분 상한 편향을 구분할 수 있을까?",
                start(Mode::Auto, None, ""),
                Mode::Mixing,
                Status::Completed,
            ),
            (
                "적분",
                "integrate sin(x) from 0 to pi",
                start(Mode::Auto, None, ""),
                Mode::Integral,
                Status::Completed,
            ),
            (
                "예산",
                "0부터 1까지 exp(-x*x) 적분",
                start(Mode::Integral, None, "1"),
                Mode::Integral,
                Status::BudgetExhausted,
            ),
            (
                "관측",
                "관측값이 수렴할까?",
                start(Mode::Csv, Some(csv.clone()), ""),
                Mode::Csv,
                Status::Completed,
            ),
        ] {
            let folder = dir.join(name);
            init(&folder, question)?;
            fs::write(
                folder.join("autoresearch.py"),
                "raise RuntimeError('project code')",
            )?;
            let manual = fs::read(folder.join("research.json"))?;
            let run =
                |job: Job, prev: Option<&Checkpoint>| job.execute(&tool, &folder, question, prev);
            let plan = run(options, None)?;
            assert_eq!(plan.mode, mode);
            assert!(plan.running() && plan.steps.is_empty());
            assert!(run(start(Mode::Auto, None, ""), None).is_err());
            let first = run(Job::Step { allow: None }, Some(&plan))?;
            assert_eq!(first.steps.len(), 1);
            assert!(run(Job::Step { allow: None }, Some(&plan)).is_err());
            let mut state = Checkpoint::open(&folder, question)?.unwrap();
            while state.running() {
                state = run(Job::Step { allow: None }, Some(&state))?;
            }
            assert_eq!(state.status, status);
            assert!(!state.conclusion.is_empty() && !state.limitations.is_empty());
            assert!(
                state
                    .report
                    .as_ref()
                    .is_some_and(|s| s.contains(&state.conclusion))
            );
            run(Job::Verify, Some(&state))?;
            assert_eq!(fs::read(folder.join("research.json"))?, manual);
            println!(
                "{mode:?} · {} experiments · {status:?} · verified",
                state.steps.len()
            );
            if mode == Mode::Csv {
                fs::write(folder.join(REPORT), "changed")?;
                assert!(run(Job::Verify, Some(&state)).is_err());
            }
        }
        let unsupported = dir.join("미지원");
        let question = "고대 문헌의 연대는?";
        init(&unsupported, question)?;
        assert!(
            start(Mode::Auto, None, "")
                .execute(&tool, &unsupported, question, None)
                .is_err()
        );
        assert!(!unsupported.join(STATE).exists());
        fs::remove_dir_all(dir)?;
        Ok(())
    }
}
