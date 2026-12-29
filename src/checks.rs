//! The checks pane: Think Tank's evidence check of `claims.json`, its format
//! check of a Markdown manuscript, and the submission bundle's checklist.
//! The scripts only check locations, hashes and format rules; they do not
//! judge whether a claim is true.

use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{Context as _, Result, bail};
use gpui::{
    AnyElement, Context, EventEmitter, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    Window, div, px,
};
use gpui_deck::Button;
mod education;
use serde::Deserialize;
use serde_json::Value;

use crate::{
    agent::bundle_dir,
    thinktank,
    toolchain::{self, Toolchain},
    ui::{Palette, preset::Tokens, recipes::ButtonVariant},
};

/// What the scripts found for one project folder.
#[derive(Default)]
pub struct Report {
    pub tool_version: String,
    pub evidence: Section<Evidence>,
    pub format: Section<Format>,
    pub checklist: Section<Vec<ChecklistItem>>,
}

/// A check that ran, could not run, or does not apply to this folder.
#[derive(Default)]
pub enum Section<T> {
    Done(T),
    Failed(String),
    #[default]
    Skipped,
    NotApplicable(&'static str),
}

pub struct Evidence {
    pub manuscript: PathBuf,
    pub claims: Vec<Claim>,
}

pub struct Claim {
    pub id: String,
    pub claim: String,
    pub kind: String,
    pub bindings_match: bool,
    pub issues: Vec<String>,
    /// 0-based manuscript line holding the claim's quote, when found.
    pub line: Option<usize>,
}

pub struct Format {
    pub venue: String,
    pub fixes: Vec<Fix>,
    pub pending: Vec<String>,
    pub passed: usize,
}

pub struct Fix {
    pub reason: String,
    pub how_to_fix: String,
}

pub struct ChecklistItem {
    pub done: bool,
    pub text: String,
}

/// Runs every check that applies to `root`. Blocks; run it in the background.
pub fn run(root: &Path, manuscript: &Path) -> Result<Report> {
    let claims = root.join("claims.json").is_file();
    let markdown = manuscript.extension().is_some_and(|ext| ext == "md");
    let venue = if markdown { venue(root) } else { None };
    let mut report = Report {
        tool_version: "폴더만 확인 · 적용할 원고 검사 없음".to_owned(),
        evidence: Section::NotApplicable("claims.json이 없습니다"),
        format: Section::NotApplicable(if markdown {
            "bundle-plan.json에 투고처(venue_id)가 없습니다"
        } else {
            "Think Tank 형식 검사는 Markdown 원고만 지원합니다"
        }),
        ..Report::default()
    };
    if claims || venue.is_some() {
        let tools = toolchain::prepare()?;
        report.tool_version = format!(
            "Think Tank {} · {}",
            tools.skill.short_commit(),
            tools.version
        );
        if claims {
            report.evidence = evidence_for(evidence(&tools, root), manuscript);
        }
        if let Some(venue) = venue {
            report.format = section(format(&tools, manuscript, &venue));
        }
    }
    let checklist = bundle_dir(root).join("checklist.md");
    report.checklist = match fs::read_to_string(&checklist) {
        Ok(text) => Section::Done(parse_checklist(&text)),
        Err(_) => Section::NotApplicable("제출 묶음이 아직 없습니다"),
    };
    Ok(report)
}

fn evidence_for(result: Result<Evidence>, manuscript: &Path) -> Section<Evidence> {
    match result {
        Ok(ledger) if !crate::document::same_path(&ledger.manuscript, manuscript) => {
            Section::NotApplicable("claims.json은 다른 원고를 가리킵니다")
        }
        other => section(other),
    }
}

fn section<T>(result: Result<T>) -> Section<T> {
    match result {
        Ok(value) => Section::Done(value),
        Err(error) => Section::Failed(format!("{error:#}")),
    }
}

/// The venue the draft was prepared for.
fn venue(root: &Path) -> Option<String> {
    let plan: Value =
        serde_json::from_str(&fs::read_to_string(root.join("bundle-plan.json")).ok()?).ok()?;
    plan.get("venue_id")?.as_str().map(str::to_owned)
}

fn evidence(tools: &Toolchain, root: &Path) -> Result<Evidence> {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_nanos());
    // The script writes into a new folder; remove it once read.
    let output = thinktank::data_dir()
        .context("앱 데이터 폴더를 찾지 못했습니다")?
        .join("checks")
        .join(format!("{}-{stamp}", std::process::id()));
    fs::create_dir_all(output.parent().unwrap_or(&output))?;
    let result = tools
        .script("research_workspace.py")
        .arg("evidence")
        .arg("--root")
        .arg(root)
        .arg("--ledger")
        .arg(root.join("claims.json"))
        .arg("--output-dir")
        .arg(&output)
        .current_dir(root)
        .output()
        .context("근거 검사를 실행하지 못했습니다");
    let report = fs::read_to_string(output.join("evidence.json"));
    let _ = fs::remove_dir_all(&output);
    let result = result?;
    let Ok(report) = report else {
        bail!("{}", tail(&result.stderr));
    };
    parse_evidence(&report, root)
}

fn format(tools: &Toolchain, manuscript: &Path, venue: &str) -> Result<Format> {
    let output = tools
        .script("think_tank.py")
        .args(["--lang", "ko", "check"])
        .arg(manuscript)
        .args(["--venue", venue, "--json"])
        .current_dir(manuscript.parent().unwrap_or(manuscript))
        .output()
        .context("형식 검사를 실행하지 못했습니다")?;
    // The check exits with 1 when it finds something to fix.
    parse_format(&String::from_utf8_lossy(&output.stdout)).with_context(|| tail(&output.stderr))
}

fn tail(stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr);
    let lines: Vec<&str> = text.lines().rev().take(6).collect();
    lines.into_iter().rev().collect::<Vec<_>>().join("\n")
}

fn text_of(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

fn parse_evidence(json: &str, root: &Path) -> Result<Evidence> {
    #[derive(Deserialize)]
    struct Report {
        manuscript: String,
        claims: Vec<Raw>,
    }
    #[derive(Deserialize)]
    struct Raw {
        id: String,
        #[serde(default)]
        claim: String,
        #[serde(default)]
        kind: String,
        #[serde(default)]
        manuscript_quote: String,
        #[serde(default)]
        issues: Vec<Value>,
        #[serde(default)]
        sources: Vec<Source>,
        bindings_match: bool,
    }
    #[derive(Deserialize)]
    struct Source {
        path: String,
        #[serde(default)]
        issues: Vec<Value>,
    }
    let report: Report = serde_json::from_str(json).context("근거 보고서를 읽지 못했습니다")?;
    let manuscript = root.join(&report.manuscript);
    let text = fs::read_to_string(&manuscript).unwrap_or_default();
    let claims = report
        .claims
        .into_iter()
        .map(|raw| {
            let mut issues: Vec<String> = raw.issues.iter().map(text_of).collect();
            for source in &raw.sources {
                issues.extend(
                    source
                        .issues
                        .iter()
                        .map(|issue| format!("{}: {}", source.path, text_of(issue))),
                );
            }
            Claim {
                line: quote_line(&text, &raw.manuscript_quote),
                id: raw.id,
                claim: raw.claim,
                kind: raw.kind,
                bindings_match: raw.bindings_match,
                issues,
            }
        })
        .collect();
    Ok(Evidence { manuscript, claims })
}

/// The line where `quote` starts, matching fewer of its opening words until
/// one line holds them, so a quote that wraps across source lines is found.
fn quote_line(text: &str, quote: &str) -> Option<usize> {
    let words: Vec<&str> = quote.split_whitespace().take(6).collect();
    let lines: Vec<String> = text
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect();
    (3.min(words.len()).max(1)..=words.len())
        .rev()
        .find_map(|count| {
            let opening = words[..count].join(" ");
            lines.iter().position(|line| line.contains(&opening))
        })
}

fn parse_format(json: &str) -> Result<Format> {
    #[derive(Deserialize)]
    struct Report {
        venue_id: String,
        items: Vec<Item>,
        fixes: Vec<RawFix>,
        #[serde(default)]
        pending: Vec<Value>,
    }
    #[derive(Deserialize)]
    struct Item {
        status: String,
    }
    #[derive(Deserialize)]
    struct RawFix {
        reason: String,
        #[serde(default)]
        how_to_fix: String,
    }
    let report: Report = serde_json::from_str(json).context("형식 검사 결과를 읽지 못했습니다")?;
    Ok(Format {
        venue: report.venue_id,
        passed: report
            .items
            .iter()
            .filter(|item| item.status == "passed")
            .count(),
        fixes: report
            .fixes
            .into_iter()
            .map(|fix| Fix {
                reason: fix.reason,
                how_to_fix: fix.how_to_fix,
            })
            .collect(),
        pending: report.pending.iter().map(text_of).collect(),
    })
}

fn parse_checklist(text: &str) -> Vec<ChecklistItem> {
    text.lines()
        .filter_map(|line| {
            let rest = line.trim_start().strip_prefix("- [")?;
            let (mark, text) = rest.split_once(']')?;
            Some(ChecklistItem {
                done: mark.eq_ignore_ascii_case("x"),
                text: text.trim().to_owned(),
            })
        })
        .collect()
}

/// Requests from the checks pane to the rest of the window.
pub enum ChecksEvent {
    /// A claim was clicked: open the manuscript at this 0-based line.
    JumpTo(PathBuf, usize),
}

pub struct Checks {
    /// The folder and manuscript being checked.
    target: Option<(PathBuf, PathBuf)>,
    generation: u64,
    running: bool,
    result: Option<Result<Report, SharedString>>,
    publication: Option<Result<education::Output, SharedString>>,
    tokens: Tokens,
}

impl EventEmitter<ChecksEvent> for Checks {}

impl Checks {
    pub fn new(tokens: Tokens) -> Self {
        Self {
            target: None,
            generation: 0,
            running: false,
            result: None,
            publication: None,
            tokens,
        }
    }

    /// Only a saved manuscript can be checked by the file-based scripts.
    pub fn set_target(&mut self, target: Option<(PathBuf, PathBuf)>, cx: &mut Context<Self>) {
        if self.target == target {
            return;
        }
        self.generation += 1;
        self.running = false;
        self.result = None;
        self.publication = None;
        self.target = target;
        cx.notify();
    }

    #[cfg(all(test, windows))]
    pub fn manuscript(&self) -> Option<&Path> {
        self.target.as_ref().map(|(_, path)| path.as_path())
    }

    pub fn run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((root, manuscript)) = self.target.clone() else {
            return;
        };
        let generation = self.generation;
        self.publication = None;
        self.running = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { run(&root, &manuscript) })
                .await;
            this.update(cx, |this, cx| {
                // A save at the same path can still change all checked values.
                if generation != this.generation {
                    return;
                }
                this.running = false;
                this.result = Some(result.map_err(|error| format!("{error:#}").into()));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn palette(&self) -> Palette {
        Palette {
            control_height: gpui::rems(1.625),
            font_size: gpui::rems(0.8125),
            ..self.tokens.palette()
        }
    }

    fn heading(&self, title: String, summary: Option<String>) -> impl IntoElement {
        div()
            .mt_3()
            .flex()
            .items_baseline()
            .gap_2()
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .children(
                summary.map(|summary| div().text_xs().text_color(self.tokens.muted).child(summary)),
            )
    }

    fn note(&self, text: impl Into<SharedString>, error: bool) -> AnyElement {
        let color = if error {
            self.palette().error
        } else {
            self.tokens.muted
        };
        div()
            .text_xs()
            .text_color(color)
            .child(text.into())
            .into_any_element()
    }

    fn render_evidence(&self, section: &Section<Evidence>, cx: &Context<Self>) -> Vec<AnyElement> {
        let evidence = match section {
            Section::Done(evidence) => evidence,
            other => {
                return vec![
                    self.heading("근거".into(), None).into_any_element(),
                    self.section_note(other),
                ];
            }
        };
        let matched = evidence
            .claims
            .iter()
            .filter(|claim| claim.bindings_match)
            .count();
        let mut rows = vec![
            self.heading(
                "근거".into(),
                Some(format!(
                    "주장 {}개 · 위치와 해시 일치 {matched}개",
                    evidence.claims.len()
                )),
            )
            .into_any_element(),
            self.note(
                "인용 위치와 해시만 확인합니다. 주장이 참인지는 판단하지 않습니다.",
                false,
            ),
        ];
        let error = self.palette().error;
        for (index, claim) in evidence.claims.iter().enumerate() {
            let mark = if claim.bindings_match { "✓" } else { "✕" };
            let mark_color = if claim.bindings_match {
                self.tokens.accent
            } else {
                error
            };
            // A button sizes to its content, so the row is given the full
            // width for long claims to wrap.
            let body =
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .gap_2()
                    .child(
                        div()
                            .w(px(12.))
                            .flex_none()
                            .text_color(mark_color)
                            .child(mark),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(claim.id.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(self.tokens.muted)
                                            .child(claim.kind.clone()),
                                    ),
                            )
                            .child(div().text_xs().child(claim.claim.clone()))
                            .children(claim.issues.iter().map(|issue| {
                                div().text_xs().text_color(error).child(issue.clone())
                            })),
                    );
            rows.push(match claim.line {
                Some(line) => {
                    let path = evidence.manuscript.clone();
                    Button::new(("claim", index))
                        .accessibility_label(format!(
                            "원고 {}번째 줄로 이동: {}",
                            line + 1,
                            claim.claim
                        ))
                        .w_full()
                        .p_1()
                        .rounded_sm()
                        .flex()
                        .justify_start()
                        .text_color(self.tokens.ink)
                        .hover(|style| style.bg(self.tokens.accent.opacity(0.08)))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.emit(ChecksEvent::JumpTo(path.clone(), line))
                        }))
                        .child(body)
                        .into_any_element()
                }
                None => div().p_1().child(body).into_any_element(),
            });
        }
        rows
    }

    fn render_format(&self, section: &Section<Format>) -> Vec<AnyElement> {
        let format = match section {
            Section::Done(format) => format,
            other => {
                return vec![
                    self.heading("형식".into(), None).into_any_element(),
                    self.section_note(other),
                ];
            }
        };
        let mut rows = vec![
            self.heading(
                format!("형식 · {}", format.venue),
                Some(format!(
                    "고칠 것 {}개 · 사람 확인 {}개 · 통과 {}개",
                    format.fixes.len(),
                    format.pending.len(),
                    format.passed
                )),
            )
            .into_any_element(),
        ];
        let error = self.palette().error;
        rows.extend(format.fixes.iter().map(|fix| {
            div()
                .p_1()
                .flex()
                .flex_col()
                .child(div().text_xs().text_color(error).child(fix.reason.clone()))
                .child(
                    div()
                        .text_xs()
                        .text_color(self.tokens.muted)
                        .child(fix.how_to_fix.clone()),
                )
                .into_any_element()
        }));
        rows.extend(format.pending.iter().map(|pending| {
            div()
                .p_1()
                .text_xs()
                .child(format!("사람 확인: {pending}"))
                .into_any_element()
        }));
        rows
    }

    fn render_checklist(&self, section: &Section<Vec<ChecklistItem>>) -> Vec<AnyElement> {
        let items = match section {
            Section::Done(items) => items,
            other => {
                return vec![
                    self.heading("폴더의 제출 묶음".into(), None)
                        .into_any_element(),
                    self.section_note(other),
                ];
            }
        };
        let open = items.iter().filter(|item| !item.done).count();
        let mut rows = vec![
            self.heading(
                "폴더의 제출 묶음".into(),
                Some(format!("남은 항목 {open}개 / {}개", items.len())),
            )
            .into_any_element(),
        ];
        rows.extend(items.iter().map(|item| {
            div()
                .p_1()
                .flex()
                .gap_2()
                .text_xs()
                .child(div().flex_none().child(if item.done { "☑" } else { "☐" }))
                .child(div().flex_1().min_w_0().child(item.text.clone()))
                .into_any_element()
        }));
        rows
    }

    fn section_note<T>(&self, section: &Section<T>) -> AnyElement {
        match section {
            Section::Failed(error) => self.note(error.clone(), true),
            Section::NotApplicable(reason) => self.note(*reason, false),
            Section::Skipped | Section::Done(_) => self.note("검사하지 않았습니다", false),
        }
    }
}

impl Render for Checks {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = self.tokens;
        let status: SharedString = if self.running {
            "저장된 원고와 폴더 검사 중…".into()
        } else {
            match &self.result {
                Some(Ok(report)) => report.tool_version.clone().into(),
                _ => "".into(),
            }
        };
        let toolbar = div()
            .h(px(38.))
            .flex_none()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .bg(tokens.surface)
            .border_b_1()
            .border_color(tokens.border)
            .child(
                ButtonVariant::Secondary
                    .apply(Button::new("run-checks"), self.palette())
                    .accessibility_label("근거, 형식, 제출 묶음 검사 실행")
                    .disabled(self.running || self.target.is_none())
                    .on_click(cx.listener(|this, _, window, cx| this.run(window, cx)))
                    .child("검사 실행"),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(tokens.muted)
                    .truncate()
                    .child(status),
            );
        let mut body: Vec<AnyElement> = Vec::new();
        match &self.result {
            None => body.push(self.note(
                match self.target {
                    Some(_) => "근거와 투고 형식, 폴더의 제출 묶음을 확인합니다. 근거 또는 형식 검사가 필요하면 첫 실행에 Git·uv·Python과 패키지를 앱 전용 폴더에 준비합니다.",
                    None => "원고를 열거나 편집한 내용을 저장한 뒤 검사하세요.",
                },
                false,
            )),
            Some(Err(error)) => body.push(self.note(error.clone(), true)),
            Some(Ok(report)) => {
                if let Section::Done(format) = &report.format
                    && matches!(format.venue.as_str(), "kace" | "ieee-tlt")
                {
                    body.extend(self.education_actions(&format.venue, cx));
                }
                body.extend(self.render_evidence(&report.evidence, cx));
                body.extend(self.render_format(&report.format));
                body.extend(self.render_checklist(&report.checklist));
            }
        }
        div()
            .id("checks")
            .role(Role::Region)
            .aria_label("검사")
            .size_full()
            .flex()
            .flex_col()
            .bg(tokens.canvas)
            .child(toolbar)
            .child(
                div()
                    .id("checks-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_3()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .children(body),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standalone_draft_needs_no_toolchain_for_a_local_checklist() {
        let dir = crate::research::tests::test_folder("standalone");
        let paper = dir.join("원고.md");
        fs::write(&paper, "# 실험").unwrap();
        let bundle = bundle_dir(&dir);
        fs::create_dir(&bundle).unwrap();
        let list = bundle.join("checklist.md");
        fs::write(&list, "- [ ] 검토\n").unwrap();
        let report = run(&dir, &paper).unwrap();
        assert!(matches!(report.evidence, Section::NotApplicable(_)));
        assert!(matches!(report.format, Section::NotApplicable(_)));
        assert!(
            matches!(report.checklist, Section::Done(items) if items.len() == 1 && !items[0].done)
        );
        fs::remove_file(list).unwrap();
        fs::remove_dir(bundle).unwrap();
        fs::remove_file(paper).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn claims_for_another_manuscript_cannot_pass_for_a_copy_in_the_same_folder() {
        let source = Path::new("paper.md");
        let ledger = || {
            Ok(Evidence {
                manuscript: source.to_owned(),
                claims: vec![],
            })
        };
        assert!(matches!(evidence_for(ledger(), source), Section::Done(_)));
        assert!(matches!(
            evidence_for(ledger(), Path::new("edited.md")),
            Section::NotApplicable(_)
        ));
        assert!(matches!(
            evidence_for(Err(anyhow::anyhow!("invalid")), source),
            Section::Failed(_)
        ));
    }

    #[test]
    fn finds_a_quote_that_wraps_across_lines() {
        let text = "intro\nScripts collect, inspect and\npackage authored files; they never";
        assert_eq!(
            quote_line(text, "Scripts collect, inspect and package"),
            Some(1)
        );
        assert_eq!(quote_line(text, "absent words here"), None);
        assert_eq!(quote_line(text, ""), None);
    }

    #[test]
    fn reads_checklist_items() {
        let items = parse_checklist("# Title\n- [ ] Confirm rights\n- [x] Done\ntext");
        assert_eq!(items.len(), 2);
        assert!(!items[0].done && items[1].done);
        assert_eq!(items[0].text, "Confirm rights");
    }

    #[test]
    fn counts_format_results() {
        let json = r#"{"venue_id":"joss","items":[{"status":"passed"},{"status":"failed"}],
            "fixes":[{"reason":"No abstract","how_to_fix":"Add one"}],"pending":["Confirm authors"]}"#;
        let format = parse_format(json).unwrap();
        assert_eq!(
            (format.passed, format.fixes.len(), format.pending.len()),
            (1, 1, 1)
        );
    }
}
