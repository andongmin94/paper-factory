//! Runs the author's own coding agent — Claude Code or Codex — in its
//! documented headless mode for revision proposals and reviews.
//!
//! The app never handles credentials: each CLI uses the login the author
//! already set up. Revisions and reviews are read-only. Only drafting in a
//! separate new folder requests write access.

use std::{
    env, fs,
    io::Write as _,
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use anyhow::{Context as _, Result, bail};
use serde::Deserialize;

use crate::{thinktank::Skill, toolchain::Toolchain};

/// Read-only built-in Claude Code tools. Edit, Write and command tools are not offered.
const READ_TOOLS: &str = "Read,Glob,Grep";

const REVISED_OPEN: &str = "<<<REVISED";
const REVISED_CLOSE: &str = "REVISED>>>";

pub use crate::toolchain::cli::{Engine, recorded};
use crate::toolchain::{self, cli, uv};

/// Only probe the filesystem while opening the picker. Installation and login
/// checks run on the selected request's background thread.
pub fn refresh_engines(engines: &mut Vec<Engine>, selected: &mut usize) {
    let installed = |engine: Engine| {
        candidates(engine).any(|p| p.is_file())
            || crate::thinktank::data_dir()
                .is_some_and(|data| engine.cached(&data.join("tools")).is_file())
    };
    *engines = ordered(engines.get(*selected).copied(), installed);
    *selected = 0;
}

fn ordered(chosen: Option<Engine>, installed: impl Fn(Engine) -> bool) -> Vec<Engine> {
    if chosen == Some(Engine::Codex)
        || (chosen.is_none() && !installed(Engine::Claude) && installed(Engine::Codex))
    {
        vec![Engine::Codex, Engine::Claude]
    } else {
        vec![Engine::Claude, Engine::Codex]
    }
}

fn candidates(engine: Engine) -> impl Iterator<Item = PathBuf> {
    let path = env::var_os("PATH").unwrap_or_default();
    let mut candidates: Vec<_> = env::split_paths(&path)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(engine.binary()))
        .collect();
    if let Some(home) = env::home_dir() {
        candidates.push(home.join(".local/bin").join(engine.binary()));
        if engine == Engine::Codex {
            let codex = env::var_os("CODEX_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".codex"));
            candidates.push(
                codex
                    .join("packages/standalone/current/bin")
                    .join(engine.binary()),
            );
        }
    }
    #[cfg(windows)]
    if engine == Engine::Codex
        && let Some(local) = env::var_os("LOCALAPPDATA")
    {
        candidates.push(PathBuf::from(local).join("Programs/OpenAI/Codex/bin/codex.exe"));
    }
    let bundled = move || match engine {
        Engine::Claude => bundled_claude(),
        Engine::Codex => bundled_codex(),
    };
    candidates
        .into_iter()
        .chain(std::iter::once_with(bundled).flatten())
}

fn prepare(engine: Engine, project: &Path, trusted: Option<&Path>) -> Result<PathBuf> {
    let resolved = project.canonicalize()?;
    let safe = |p: &Path| {
        !p.starts_with(project)
            && toolchain::from_path(p, Some(&resolved))
            && p.canonicalize().is_ok_and(|file| {
                !file
                    .ancestors()
                    .any(|dir| dir.join("research.json").is_file())
            })
    };
    let mut existing = candidates(engine).find(|p| safe(p) && engine.version(p, None).is_ok());
    if existing.is_none()
        && let Some(root) = trusted
        && safe(&engine.cached(root))
    {
        existing = Some(engine.local(root, true, None)?);
    }
    let exe = match existing {
        Some(path) => path,
        None => {
            let tools = crate::thinktank::data_dir()
                .context("앱 데이터 폴더를 찾지 못했습니다.")?
                .join("tools");
            anyhow::ensure!(
                !tools.starts_with(project)
                    && !tools.canonicalize().is_ok_and(|p| p.starts_with(&resolved)),
                "연구 폴더와 앱 도구 폴더를 분리하세요."
            );
            engine.local(&tools, uv::offline(), None)?
        }
    };
    engine.check_login(&exe)?;
    Ok(exe)
}

/// PATH for a research command. Only the chosen agent is prepared and checked,
/// and Think Tank finds it in the first folder.
pub(crate) fn path_for(
    engine: Engine,
    project: &Path,
    trusted: &Path,
) -> Result<std::ffi::OsString> {
    let exe = prepare(engine, project, Some(trusted))?;
    let path = env::var_os("PATH").unwrap_or_default();
    Ok(env::join_paths(
        std::iter::once(exe.parent().unwrap().to_owned()).chain(env::split_paths(&path)),
    )?)
}

/// The desktop app keeps the CLI in `Claude-Data\claude_*\claude-code\<version>\<build>`;
/// the newest one wins.
#[cfg(windows)]
fn bundled_claude() -> Option<PathBuf> {
    let data = PathBuf::from(env::var_os("LOCALAPPDATA")?).join("Claude-Data");
    let children = |dir: PathBuf| {
        fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
    };
    children(data)
        .flat_map(|install| children(install.join("claude-code")))
        .flat_map(children)
        .map(|build| build.join("claude.exe"))
        .filter(|path| path.is_file())
        .max_by_key(|path| fs::metadata(path).and_then(|meta| meta.modified()).ok())
}

#[cfg(not(windows))]
fn bundled_claude() -> Option<PathBuf> {
    None
}

/// Resolve the current user's Store installation without scanning WindowsApps.
#[cfg(windows)]
pub(crate) fn store_codex() -> Option<PathBuf> {
    use windows::{
        Management::Deployment::PackageManager,
        core::{HSTRING, h},
    };
    let packages = PackageManager::new()
        .ok()?
        .FindPackagesByUserSecurityIdPackageFamilyName(
            &HSTRING::new(),
            h!("OpenAI.Codex_2p2nqsd0c76g0"),
        )
        .ok()?;
    packages
        .First()
        .ok()?
        .filter_map(|p| p.InstalledPath().ok())
        .map(|dir| PathBuf::from(dir.to_os_string()).join("app/resources/codex.exe"))
        .find(|path| path.is_file())
}

/// Check the versioned desktop CLI directory, then the Store package.
#[cfg(windows)]
fn bundled_codex() -> Option<PathBuf> {
    let bin = PathBuf::from(env::var_os("LOCALAPPDATA")?).join("OpenAI/Codex/bin");
    fs::read_dir(bin)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path().join("codex.exe"))
        .filter(|path| path.is_file())
        .max_by_key(|path| fs::metadata(path).and_then(|meta| meta.modified()).ok())
        .or_else(store_codex)
}

#[cfg(target_os = "macos")]
fn bundled_codex() -> Option<PathBuf> {
    env::home_dir()
        .map(|home| home.join("Applications"))
        .into_iter()
        .chain([PathBuf::from("/Applications")])
        .map(|apps| apps.join("Codex.app/Contents/Resources/codex"))
        .find(|path| path.is_file())
}

#[cfg(not(any(windows, target_os = "macos")))]
fn bundled_codex() -> Option<PathBuf> {
    None
}

/// A running agent process that the app can stop.
#[derive(Clone, Default)]
pub struct Cancel {
    child: Arc<Mutex<Option<Child>>>,
    cancelled: Arc<AtomicBool>,
}

impl Cancel {
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        if let Some(child) = self.child.lock().unwrap().as_mut() {
            let _ = child.kill();
        }
    }
}

/// What to revise and how.
pub struct Revision<'a> {
    /// Manuscript file, relative to the project folder.
    pub file: &'a Path,
    pub instruction: &'a str,
    /// The text to revise: the selection, or the whole file.
    pub original: &'a str,
    pub is_selection: bool,
}

/// Asks `engine` for a revised version of `revision.original`.
pub fn revise(
    engine: &Engine,
    project: &Path,
    revision: &Revision,
    cancel: &Cancel,
) -> Result<String> {
    let scope = if revision.is_selection {
        "the selected passage below"
    } else {
        "the entire file below"
    };
    let prompt = format!(
        "You are helping an author edit the LaTeX manuscript `{file}` in the current folder.\n\
         Author's instruction: {instruction}\n\n\
         Revise only {scope}. You may read other files in this folder for context, but do not \
         modify any file or run commands that change anything. Keep LaTeX commands, labels and \
         citations intact unless the instruction asks otherwise, and keep the author's language.\n\
         Reply with the complete revised text only, between a line `{REVISED_OPEN}` and a line \
         `{REVISED_CLOSE}`, with nothing else.\n\n<<<ORIGINAL\n{original}\nORIGINAL>>>\n",
        file = revision.file.display(),
        instruction = revision.instruction,
        original = revision.original,
    );
    let path = prepare(*engine, project, None)?;
    let reply = match engine {
        Engine::Claude => run_claude(&path, project, &prompt, READ_TOOLS, &[], None, cancel)?,
        Engine::Codex => run_codex(&path, project, &prompt, &read_only(), None, cancel)?,
    };
    extract_revision(&reply, revision.original, engine.name())
}

/// Asks `engine` to review the manuscript with the app's copy of Think Tank.
///
/// Claude Code loads the copy as a plugin for this run only; Codex, which has
/// no per-run skill option, is pointed at the same `SKILL.md`. Neither touches
/// the user's own agent configuration.
pub fn review(
    engine: &Engine,
    project: &Path,
    file: &Path,
    skill: &Skill,
    cancel: &Cancel,
) -> Result<String> {
    let path = prepare(*engine, project, None)?;
    let environment = skill.git.environment(Vec::new());
    let task = format!(
        "Review the manuscript `{file}` in the current folder, following the skill's review \
         path. Read the manuscript and the files it includes. Do not modify, create or export \
         any file. Write the review in Korean as plain text: the main findings first, then \
         concrete revision suggestions with line or section references.",
        file = file.display(),
    );
    match engine {
        Engine::Claude => {
            // A plugin directory without a manifest is named after its folder.
            let prompt = format!("/think-tank:think-tank {task}");
            let extra = [
                "--plugin-dir".into(),
                skill.dir.clone().into_os_string(),
                // The skill's reference files live outside the project folder.
                "--add-dir".into(),
                skill.dir.clone().into_os_string(),
            ];
            run_claude(
                &path,
                project,
                &prompt,
                "Read,Glob,Grep,Skill",
                &extra,
                Some(&environment),
                cancel,
            )
        }
        Engine::Codex => {
            let prompt = format!(
                "Use the Agent Skill \"Think Tank\". Its instructions are in `{dir}`; read that \
                 file first, follow it, and resolve its references and scripts from the folder \
                 that contains it.\n\n{task}",
                dir = skill.dir.join("SKILL.md").display(),
            );
            run_codex(
                &path,
                project,
                &prompt,
                &read_only(),
                Some(&environment),
                cancel,
            )
        }
    }
}

fn read_only() -> Vec<std::ffi::OsString> {
    vec!["--sandbox".into(), "read-only".into()]
}

/// Tools for drafting: read, write inside the article folder, run the
/// skill's scripts, search the web for literature, and start the one
/// independent reviewer.
const DRAFT_TOOLS: &str = if cfg!(windows) {
    "Read,Glob,Grep,Skill,Write,Edit,Bash,PowerShell,WebFetch,WebSearch,Agent"
} else {
    "Read,Glob,Grep,Skill,Write,Edit,Bash,WebFetch,WebSearch,Agent"
};

/// Asks `engine` to draft an article from `repository` with the latest Think
/// Tank, writing only into `article` (a new, empty folder) and the bundle
/// folder beside it. Takes as long as the skill needs, often 30-60 minutes.
pub fn draft(
    engine: &Engine,
    tools: &Toolchain,
    repository: &str,
    venue: &str,
    article: &Path,
    cancel: &Cancel,
) -> Result<String> {
    let bundle = bundle_dir(article);
    let venue = if venue.is_empty() {
        String::new()
    } else if matches!(venue, "kace" | "ieee-tlt") {
        format!(
            "- The author explicitly chose {venue}. Read references/{venue}.md, use paper.md and \
             the {venue} skeleton, check and export paths. Keep this exact venue_id in bundle-plan.json. \
             If unsuitable, explain and stop. For kace disclose required fees and produce an anonymous \
             outline with evidence and author tasks only. Leave argument, interpretation and conclusions \
             to the author. Never claim learning gains from a tool benchmark.\n"
        )
    } else {
        format!(
            "- The author targets {venue}. Choose it in the venue selection unless no \
             supported article type there fits the evidence; then say why and choose the best \
             fit.\n"
        )
    };
    let task = format!(
        "Follow the skill's \"New repository to draft\" path for the GitHub repository \
         {repository}.\n\
         {venue}\
         - The current folder `{article}` is the article root; write only there, except for \
         the final bundle, which goes to `{bundle}`.\n\
         - Run the skill's scripts with the app's `python` first on PATH ({version}), with its requirements \
         installed. `pandoc` and `tectonic` are on PATH as well.\n\
         - There is no author to interview, and executing the input repository is not \
         authorized.\n\
         - Name the manuscript `paper.md`, or `paper.tex` when the chosen venue's route is \
         LaTeX; compile LaTeX with `tectonic -X compile paper.tex`.\n\
         - Keep the claim ledger as `claims.json`, the evidence report under `evidence/`, \
         `venue-selection.md`, `guidance.md`, the review and the single revision's change log \
         under `review/`, and `bundle-plan.json` in the article root.\n\
         - Do not publish, upload, submit or contact anyone.\n\
         When finished, reply in Korean in at most 12 lines: the chosen venue and article \
         type, the manuscript file name, the draft status and the most important missing \
         evidence.",
        article = article.display(),
        bundle = bundle.display(),
        version = tools.version,
    );
    let path = prepare(*engine, article, None)?;
    let environment = tools.environment();
    match engine {
        Engine::Claude => {
            let prompt = format!("/think-tank:think-tank {task}");
            let extra = [
                "--plugin-dir".into(),
                tools.skill.dir.clone().into_os_string(),
                "--add-dir".into(),
                tools.skill.dir.clone().into_os_string(),
                "--add-dir".into(),
                bundle.into_os_string(),
            ];
            run_claude(
                &path,
                article,
                &prompt,
                DRAFT_TOOLS,
                &extra,
                Some(&environment),
                cancel,
            )
        }
        Engine::Codex => {
            let prompt = format!(
                "Use the Agent Skill \"Think Tank\". Its instructions are in `{dir}`; read that \
                 file first, follow it, and resolve its references and scripts from the folder \
                 that contains it.\n\n{task}",
                dir = tools.skill.dir.join("SKILL.md").display(),
            );
            // The bundle is written next to the article, and the skill clones the
            // repository and reads sources over the network.
            let parent = article.parent().unwrap_or(article).as_os_str().to_owned();
            let sandbox = vec![
                "--sandbox".into(),
                "workspace-write".into(),
                "-c".into(),
                "sandbox_workspace_write.network_access=true".into(),
                "--add-dir".into(),
                parent,
            ];
            run_codex(
                &path,
                article,
                &prompt,
                &sandbox,
                Some(&environment),
                cancel,
            )
        }
    }
}

/// Whether a finished run left the manuscript that `draft` asks for.
pub fn has_manuscript(article: &Path) -> bool {
    ["paper.md", "paper.tex"].iter().any(|name| {
        article
            .join(name)
            .metadata()
            .is_ok_and(|file| file.len() > 0)
    })
}

/// Where a draft's submission bundle goes: a sibling of the article folder.
pub fn bundle_dir(article: &Path) -> PathBuf {
    let name = article
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "paper".into());
    article.with_file_name(format!("{name}-bundle"))
}

#[derive(Deserialize)]
struct ClaudeOutput {
    result: Option<String>,
    #[serde(default)]
    is_error: bool,
}

fn run_claude(
    claude: &Path,
    project: &Path,
    prompt: &str,
    tools: &str,
    extra: &[std::ffi::OsString],
    environment: Option<&[(&str, std::ffi::OsString)]>,
    cancel: &Cancel,
) -> Result<String> {
    let mut command = Command::new(claude);
    command
        .args(["-p", "--output-format", "json", "--no-session-persistence"])
        .args(["--tools", tools, "--allowedTools", tools])
        .args(extra)
        .current_dir(project);
    if let Some(vars) = environment {
        command
            .env_remove("VIRTUAL_ENV")
            .env_remove("PYPANDOC_PANDOC")
            .envs(vars.iter().cloned());
    }
    let (status, stdout, stderr) = run_process(command, prompt, cancel, "Claude Code")?;
    match serde_json::from_str::<ClaudeOutput>(stdout.trim()).ok() {
        Some(ClaudeOutput {
            result: Some(result),
            is_error: false,
        }) if status.success() => Ok(result),
        Some(ClaudeOutput {
            result: Some(result),
            ..
        }) => bail!("Claude Code가 실패했습니다: {result}"),
        _ => bail!("Claude Code가 실패했습니다: {}", failure(&stdout, &stderr)),
    }
}

fn run_codex(
    codex: &Path,
    project: &Path,
    prompt: &str,
    sandbox: &[std::ffi::OsString],
    environment: Option<&[(&str, std::ffi::OsString)]>,
    cancel: &Cancel,
) -> Result<String> {
    let reply_file = env::temp_dir().join(format!(
        "paper-factory-codex-{}-{}.txt",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |time| time.as_nanos())
    ));
    let mut command = Command::new(codex);
    command
        .args(["exec", "--skip-git-repo-check", "--ignore-user-config"])
        .args(sandbox)
        .args(["--ephemeral", "--color", "never", "--cd"])
        .arg(project)
        .arg("--output-last-message")
        .arg(&reply_file)
        .current_dir(project);
    // Without the user's config Codex has no Windows sandbox, and `exec` then
    // rejects every command. This one needs no administrator setup.
    if cfg!(windows) {
        command.args(["-c", "windows.sandbox=\"unelevated\""]);
    }
    // `-` reads the prompt from stdin.
    command.arg("-");
    if let Some(vars) = environment {
        command
            .env_remove("VIRTUAL_ENV")
            .env_remove("PYPANDOC_PANDOC")
            .envs(vars.iter().cloned());
    }
    let result = run_process(command, prompt, cancel, "Codex");
    let reply = fs::read_to_string(&reply_file);
    let _ = fs::remove_file(&reply_file);
    let (status, stdout, stderr) = result?;
    match reply {
        Ok(reply) if status.success() && !reply.trim().is_empty() => Ok(reply),
        _ => bail!("Codex가 실패했습니다: {}", failure(&stdout, &stderr)),
    }
}

/// The end of a failed run's output, where CLIs print the reason.
fn failure(stdout: &str, stderr: &str) -> String {
    let text = if stderr.trim().is_empty() {
        stdout.trim()
    } else {
        stderr.trim()
    };
    // Codex echoes the prompt to stderr; its own error lines say what went wrong.
    let mut errors: Vec<&str> = text
        .lines()
        .filter(|line| line.starts_with("ERROR") || line.starts_with("error:"))
        .collect();
    errors.dedup();
    if !errors.is_empty() {
        return errors.join("\n");
    }
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(12)..].join("\n")
}

/// Runs `command` with `prompt` on stdin, so long passages are not limited by
/// the command line, and returns its status and output.
fn run_process(
    mut command: Command,
    prompt: &str,
    cancel: &Cancel,
    name: &str,
) -> Result<(ExitStatus, String, String)> {
    if cancel.cancelled.load(Ordering::SeqCst) {
        bail!("작업을 취소했습니다");
    }
    cli::account_only(&mut command);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command
        .spawn()
        .with_context(|| format!("{name}을(를) 실행하지 못했습니다"))?;
    let mut stdin = child.stdin.take().context("입력을 열지 못했습니다")?;
    let stdout = child.stdout.take().context("출력을 열지 못했습니다")?;
    let stderr = child.stderr.take().context("오류 출력을 열지 못했습니다")?;
    *cancel.child.lock().unwrap() = Some(child);
    stdin.write_all(prompt.as_bytes())?;
    drop(stdin);
    let reader = std::thread::spawn(move || std::io::read_to_string(stderr).unwrap_or_default());
    let stdout = std::io::read_to_string(stdout)?;
    let stderr = reader.join().unwrap_or_default();
    let status = cancel
        .child
        .lock()
        .unwrap()
        .take()
        .with_context(|| format!("{name} 프로세스를 잃었습니다"))?
        .wait()?;
    if cancel.cancelled.load(Ordering::SeqCst) {
        bail!("작업을 취소했습니다");
    }
    Ok((status, stdout, stderr))
}

/// The text between the revision markers, keeping the original's trailing newline.
fn extract_revision(reply: &str, original: &str, engine: &str) -> Result<String> {
    let start = reply
        .find(REVISED_OPEN)
        .with_context(|| format!("{engine} 답에 수정본이 없습니다"))?;
    let body = &reply[start + REVISED_OPEN.len()..];
    let end = body
        .rfind(REVISED_CLOSE)
        .with_context(|| format!("{engine} 답의 수정본이 끝나지 않았습니다"))?;
    let body = &body[..end];
    let body = body
        .strip_prefix("\r\n")
        .or_else(|| body.strip_prefix('\n'))
        .unwrap_or(body);
    // Models often add blank lines before the closing marker; the original's
    // own line endings decide how the passage ends.
    let mut revised = body.trim_end_matches(['\n', '\r']).to_owned();
    revised.push_str(&original[original.trim_end_matches(['\n', '\r']).len()..]);
    Ok(revised)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_engines_are_available_and_selection_wins_over_detection() {
        use Engine::*;
        assert_eq!(ordered(None, |_| false), [Claude, Codex]);
        assert_eq!(ordered(None, |e| e == Codex), [Codex, Claude]);
        assert_eq!(ordered(Some(Claude), |e| e == Codex), [Claude, Codex]);
        assert_eq!(ordered(Some(Codex), |_| true), [Codex, Claude]);
    }

    #[test]
    fn a_draft_needs_a_manuscript() {
        let article = env::temp_dir().join(format!("paper-factory-draft-{}", std::process::id()));
        fs::create_dir_all(&article).unwrap();
        fs::write(article.join("venue-selection.md"), "IEEE Software").unwrap();
        fs::write(article.join("paper.md"), "").unwrap();
        assert!(!has_manuscript(&article));
        fs::write(article.join("paper.md"), "# 제목").unwrap();
        assert!(has_manuscript(&article));
        fs::remove_dir_all(&article).unwrap();
    }

    #[test]
    fn extracts_the_revision_between_markers() {
        let reply = "Sure.\n<<<REVISED\n\\section{서론}\n새 문장.\nREVISED>>>\n";
        assert_eq!(
            extract_revision(reply, "\\section{서론}\n옛 문장.\n", "Codex").unwrap(),
            "\\section{서론}\n새 문장.\n"
        );
        assert_eq!(
            extract_revision("<<<REVISED\n짧게\nREVISED>>>", "길게", "Codex").unwrap(),
            "짧게"
        );
        assert!(extract_revision("no markers", "x", "Codex").is_err());
        // A blank line before the closing marker is not part of the passage.
        assert_eq!(
            extract_revision("<<<REVISED\n새 문장.\n\nREVISED>>>", "옛 문장.\n", "Codex").unwrap(),
            "새 문장.\n"
        );
    }
}
