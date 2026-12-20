//! Paper Factory only reads the scholar track's fixed files. The selected
//! Think Tank checkout handles retrieval, restricted evaluation and replay.
use std::{fs, io::ErrorKind, path::Path, process::Command};

use anyhow::{Context as _, Result, ensure};
use serde::Deserialize;
use sha2::{Digest as _, Sha256};

use crate::{
    agent,
    autonomy::Status,
    research::{Script, Study, Tool, checked_output},
    toolchain,
};

const RECORD: &str = "scholar.json";

#[derive(Deserialize, PartialEq)]
pub struct Step {
    pub index: usize,
    pub stage: String,
    pub summary: String,
    pub key: Option<String>,
    #[serde(default)]
    pub response: serde_json::Value,
}

#[derive(Deserialize)]
pub struct Source {
    pub id: String,
    pub title: String,
    pub url: String,
    pub year: Option<i32>,
    #[serde(default)]
    pub authors: Vec<String>,
    #[serde(default)]
    pub venue: String,
    #[serde(default)]
    pub provider: String,
    #[serde(rename = "abstract")]
    pub abstract_text: String,
}

#[derive(Deserialize)]
pub struct Record {
    schema_version: u32,
    question: String,
    pub status: Status,
    pub phase: String,
    pub codex_requests: usize,
    pub max_requests: usize,
    pub search_requests: Option<usize>,
    pub steps: Vec<Step>,
    pub sources: Vec<Source>,
    pub conclusion: String,
}

impl Record {
    pub fn latest(&self, key: &str) -> &serde_json::Value {
        self.steps
            .iter()
            .rev()
            .find(|step| step.key.as_deref() == Some(key))
            .map_or(&serde_json::Value::Null, |step| &step.response)
    }
}

pub struct Snapshot {
    pub record: Record,
    pub experiment: Option<String>,
    pub replicate: Option<String>,
    pub results: Option<String>,
    pub paper: Option<String>,
    pub references: Option<String>,
    revision: [u8; 32],
}

fn read_local(folder: &Path, name: &str, hash: &mut Sha256) -> Result<Option<String>> {
    let path = folder.join(name);
    let metadata = match path.symlink_metadata() {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        other => other?,
    };
    let expected = folder
        .canonicalize()?
        .join(name.replace('/', std::path::MAIN_SEPARATOR_STR));
    ensure!(
        metadata.is_file() && path.canonicalize()? == expected,
        "{name}은 연구 폴더 안의 일반 파일이어야 합니다"
    );
    let text = fs::read_to_string(path).with_context(|| format!("{name}을 읽지 못했습니다"))?;
    hash.update(name);
    hash.update(Sha256::digest(text.as_bytes()));
    Ok(Some(text))
}

impl Snapshot {
    pub fn open(folder: &Path, question: &str) -> Result<Option<Self>> {
        let mut hash = Sha256::new();
        let Some(json) = read_local(folder, RECORD, &mut hash)? else {
            return Ok(None);
        };
        let record: Record =
            serde_json::from_str(&json).context("scholar.json 형식을 확인하세요")?;
        ensure!(
            record.schema_version == 1 && record.question == question,
            "scholar.json의 버전 또는 연구 질문이 일치하지 않습니다"
        );
        ensure!(
            (1..=10).contains(&record.max_requests) && record.codex_requests <= record.max_requests,
            "scholar.json의 Codex 요청 예산을 확인하세요"
        );
        ensure!(
            record
                .steps
                .iter()
                .enumerate()
                .all(|(i, s)| s.index == i + 1),
            "scholar.json의 단계 순서가 잘못되었습니다"
        );
        let mut artifact = |name: &str| read_local(folder, name, &mut hash);
        Ok(Some(Self {
            record,
            experiment: artifact("scholar/experiment.py")?,
            replicate: artifact("scholar/replicate.py")?,
            results: artifact("scholar/results.json")?,
            paper: artifact("scholar/paper.md")?,
            references: artifact("scholar/references.bib")?,
            revision: hash.finalize().into(),
        }))
    }

    pub fn running(&self) -> bool {
        self.record.status == Status::Running
    }

    pub fn editable_paper(&self, verified: bool) -> Option<&str> {
        if verified && self.record.status == Status::Completed {
            self.paper.as_deref().filter(|text| !text.trim().is_empty())
        } else {
            None
        }
    }
}

/// Start and Step belong to a sequence explicitly authorized in the window.
/// Verify cannot trigger another step or acquire model/search permission.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Job {
    Start,
    Step,
    Verify,
}

#[derive(Deserialize)]
struct Reply {
    status: Status,
    step_count: usize,
    verified: Option<bool>,
}

impl Job {
    pub fn next(self, status: Status) -> Option<Self> {
        match (self, status) {
            (Self::Verify, _) => None,
            (_, Status::Running) => Some(Self::Step),
            (_, Status::Completed) => Some(Self::Verify),
            _ => None,
        }
    }

    fn configure(self, command: &mut Command, folder: &Path) -> Result<()> {
        let action = match self {
            Self::Start => "start",
            Self::Step => "step",
            Self::Verify => "verify",
        };
        command.arg(action).arg(folder);
        if self != Self::Verify {
            command.args(["--allow-codex", "--allow-search"]);
            agent::add_bundled_codex(command)?;
        }
        Ok(())
    }

    pub fn execute(
        self,
        tool: &Tool,
        folder: &Path,
        question: &str,
        previous: Option<&Snapshot>,
    ) -> Result<Snapshot> {
        match self {
            Self::Start => ensure!(previous.is_none(), "이미 논문 연구 기록이 있습니다"),
            Self::Step => ensure!(
                previous.is_some_and(Snapshot::running),
                "재개할 논문 연구가 없습니다"
            ),
            Self::Verify => ensure!(
                previous.is_some_and(|s| !s.running()),
                "종료한 논문 연구만 재검산할 수 있습니다"
            ),
        }
        let python = toolchain::research_python()?;
        let mut command = tool.script(&python, folder, Script::Scholar)?;
        ensure!(
            Study::open(folder)?.question == question,
            "질문이 바뀌었습니다. 새로고침하세요"
        );
        let current = Snapshot::open(folder, question)?;
        ensure!(
            current.as_ref().map(|s| s.revision) == previous.map(|s| s.revision),
            "논문 연구 기록 또는 산출물이 바뀌었습니다. 새로고침한 뒤 확인하세요"
        );
        self.configure(&mut command, folder)?;
        let output = checked_output(&mut command)?;
        let reply: Reply =
            serde_json::from_slice(&output).context("논문 연구 응답을 읽지 못했습니다")?;
        let saved =
            Snapshot::open(folder, question)?.context("scholar.json이 저장되지 않았습니다")?;
        let record = &saved.record;
        ensure!(
            reply.status == record.status && reply.step_count == record.steps.len(),
            "응답과 저장된 논문 연구 상태가 다릅니다. 새로고침하세요"
        );
        match self {
            Self::Verify => ensure!(
                reply.verified == Some(true) && saved.revision == previous.unwrap().revision,
                "검산에 실패했거나 기록이 변경되었습니다. 원본을 확인하세요"
            ),
            Self::Step => {
                let before = &previous.unwrap().record;
                ensure!(
                    record.max_requests == before.max_requests
                        && record.codex_requests >= before.codex_requests
                        && record.steps.starts_with(&before.steps)
                        && (record.steps.len() == before.steps.len() + 1
                            || (!saved.running() && record.steps.len() == before.steps.len())),
                    "실험이 한 단계씩 저장되지 않았습니다. 자동 실행을 멈췄습니다"
                );
            }
            Self::Start => {}
        }
        Ok(saved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::research::tests::test_folder;
    use serde_json::json;
    use std::path::PathBuf;

    #[test]
    fn only_an_approved_sequence_can_advance() -> Result<()> {
        let folder = Path::new("한글 연구");
        for (job, verb) in [
            (Job::Start, "start"),
            (Job::Step, "step"),
            (Job::Verify, "verify"),
        ] {
            let mut command = Command::new("unused");
            job.configure(&mut command, folder)?;
            let mut expected = vec![verb, "한글 연구"];
            if job != Job::Verify {
                expected.extend(["--allow-codex", "--allow-search"]);
            }
            assert_eq!(command.get_args().collect::<Vec<_>>(), expected);
        }
        assert_eq!(Job::Start.next(Status::Running), Some(Job::Step));
        assert_eq!(Job::Step.next(Status::Completed), Some(Job::Verify));
        assert_eq!(Job::Step.next(Status::Inconclusive), None);
        assert_eq!(Job::Step.next(Status::BudgetExhausted), None);
        assert_eq!(Job::Verify.next(Status::Completed), None);
        assert_eq!(Job::Verify.next(Status::Running), None);
        Ok(())
    }

    #[test]
    fn open_is_read_only_and_ignores_injected_paths_and_permission() -> Result<()> {
        let folder = test_folder("read-scholar");
        let path = folder.join(RECORD);
        let mut data = json!({
            "schema_version":1,"question":"q","status":"running","phase":"조사",
            "codex_requests":1,"max_requests":10,"conclusion":"",
            "steps":[{"index":1,"stage":"검색어","summary":"abc"}],
            "sources":[{"id":"S1","title":"t","url":"https://example.org","year":null,"abstract":""}],
            "allow_codex":true,"allow_search":true,"verified":true,"tool":"wrong.py","paper":"secret"
        });
        let read = |data: &serde_json::Value| -> Result<Snapshot> {
            fs::write(&path, data.to_string())?;
            Snapshot::open(&folder, "q")?.context("missing scholar.json")
        };
        let saved = read(&data)?;
        assert!(saved.running() && saved.paper.is_none());
        assert_eq!(saved.record.sources[0].year, None);
        assert!(saved.editable_paper(true).is_none());
        assert!(Snapshot::open(&folder, "other").is_err());
        assert!(!folder.join("scholar").exists());
        data["max_requests"] = json!(11);
        assert!(read(&data).is_err());
        data["max_requests"] = json!(10);
        data["steps"][0]["index"] = json!(2);
        assert!(read(&data).is_err());
        fs::remove_dir_all(folder)?;
        Ok(())
    }

    /// No model, network or installed Think Tank is used by this double.
    #[test]
    #[ignore = "local Python 3.11+ required"]
    fn local_research_scholar_double() -> Result<()> {
        let dir = test_folder("scholar-double");
        let project = dir.join("이전 연구");
        let root = dir.join("tool");
        fs::create_dir_all(root.join("scripts"))?;
        fs::create_dir(&project)?;
        let manual =
            r#"{"schema_version":1,"question":"q","hypothesis":"","status":"ready","runs":[]}"#;
        fs::write(project.join("research.json"), manual)?;
        fs::write(project.join("autonomy.json"), "keep")?;
        fs::write(project.join("paper.md"), "user manuscript")?;
        fs::write(
            project.join("scholar.py"),
            "raise RuntimeError('project code')",
        )?;
        fs::write(root.join("scripts/research.py"), "")?;
        fs::write(
            root.join("scripts/scholar.py"),
            r#"
import json, pathlib, sys
op, folder, *flags = sys.argv[1:]
assert flags == ([] if op == "verify" else ["--allow-codex", "--allow-search"])
root = pathlib.Path(folder)
path = root / "scholar.json"
out = root / "scholar"
if op == "start":
    assert not path.exists()
    s = dict(schema_version=1, question="q", status="running", phase="search", steps=[],
             sources=[], codex_requests=0, max_requests=10, conclusion="")
else:
    s = json.loads(path.read_text())
if op == "step":
    i = len(s["steps"]) + 1
    s["steps"].append(dict(index=i, key="query", response={"queries":["term"]}, stage="query", summary="term"))
    s["codex_requests"] += 1
    if i == 2:
        out.mkdir()
        for name in ("experiment.py", "replicate.py"):
            (out / name).write_text("raise RuntimeError('never execute this text')")
        (out / "results.json").write_text("{}")
        (out / "paper.md").write_text("draft")
        (out / "references.bib").write_text("refs")
        s.update(status="completed", phase="done", conclusion="ok")
if op != "verify":
    path.write_text(json.dumps(s))
else:
    assert (out / "paper.md").read_text() == "draft"
print(json.dumps(dict(file="ignored", status=s["status"], step_count=len(s["steps"]), verified=op=="verify")))
"#,
        )?;
        let tool = Tool::select(root)?;
        let call = |job: Job, old: Option<&Snapshot>| job.execute(&tool, &project, "q", old);
        let planned = call(Job::Start, None)?;
        let first = call(Job::Step, Some(&planned))?;
        assert_eq!(first.record.latest("query")["queries"][0], "term");
        assert!(call(Job::Start, None).is_err());
        assert!(call(Job::Step, Some(&planned)).is_err());
        let resumed = Snapshot::open(&project, "q")?.unwrap();
        let done = call(Job::Step, Some(&resumed))?;
        assert!(done.editable_paper(false).is_none());
        assert!(
            done.experiment
                .as_deref()
                .unwrap()
                .contains("never execute")
        );
        let verified = call(Job::Verify, Some(&done))?;
        assert_eq!(verified.editable_paper(true), Some("draft"));
        assert_eq!(verified.record.codex_requests, 2);
        assert!(call(Job::Step, Some(&verified)).is_err());
        fs::write(project.join("scholar/paper.md"), "tampered")?;
        assert!(call(Job::Verify, Some(&done)).is_err());
        assert_eq!(fs::read_to_string(project.join("research.json"))?, manual);
        assert_eq!(fs::read_to_string(project.join("autonomy.json"))?, "keep");
        assert_eq!(
            fs::read_to_string(project.join("paper.md"))?,
            "user manuscript"
        );
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    #[ignore = "requires THINK_TANK_ROOT and a completed RESEARCH_PROJECT"]
    fn replay_scholar_study() -> Result<()> {
        let tool = Tool::select(
            std::env::var_os("THINK_TANK_ROOT")
                .context("THINK_TANK_ROOT")?
                .into(),
        )?;
        let folder =
            PathBuf::from(std::env::var_os("RESEARCH_PROJECT").context("RESEARCH_PROJECT")?);
        let question = Study::open(&folder)?.question;
        let saved = Snapshot::open(&folder, &question)?.context("missing scholar.json")?;
        let verified = Job::Verify.execute(&tool, &folder, &question, Some(&saved))?;
        assert_eq!(verified.record.status, Status::Completed);
        assert_eq!(saved.revision, verified.revision);
        assert!(verified.editable_paper(true).is_some());
        assert!(verified.references.is_some() && verified.results.is_some());
        assert!(verified.experiment.is_some() && verified.replicate.is_some());
        Ok(())
    }
}
