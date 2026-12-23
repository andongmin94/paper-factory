//! Compare the current text with the verified draft that opened this editor.
//! The local checker receives text through stdin; editing never overwrites the study.
use super::*;
use crate::research::{Script, Tool};
use anyhow::{Context as _, Result, ensure};
use serde::Deserialize;
use std::{io::Write as _, process::Stdio};

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Number,
    Operator,
    Formula,
    Citation,
    Link,
    Table,
}

impl Kind {
    fn label(&self) -> &'static str {
        match self {
            Self::Number => "수치",
            Self::Operator => "연산 기호",
            Self::Formula => "수식",
            Self::Citation => "인용",
            Self::Link => "링크",
            Self::Table => "표 행",
        }
    }
}

#[derive(Deserialize)]
struct Change {
    kind: Kind,
    old_line: Option<usize>,
    new_line: Option<usize>,
    old: Option<String>,
    new: Option<String>,
}

#[derive(Deserialize)]
struct Report {
    total: usize,
    changes: Vec<Change>,
}

fn compare(tool: &Tool, folder: &Path, original: &str, edited: &str) -> Result<Report> {
    let input = serde_json::to_vec(&serde_json::json!({"original":original,"edited":edited}))?;
    let mut child = tool
        .script(folder, Script::Revision, false)?
        .arg("--stdin")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("원고 대조 도구를 시작할 수 없습니다")?;
    let sent = child
        .stdin
        .take()
        .context("원고 대조 입력을 열지 못했습니다")?
        .write_all(&input);
    let output = child.wait_with_output()?;
    ensure!(
        output.status.success(),
        "원고를 대조하지 못했습니다. {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    sent?;
    let report: Report =
        serde_json::from_slice(&output.stdout).context("원고 대조 결과를 읽지 못했습니다")?;
    let lines = edited.lines().count();
    ensure!(
        report.changes.len() == report.total.min(100)
            && report.changes.iter().all(|change| {
                (change.old.is_some() || change.new.is_some())
                    && change.new_line.is_some() == change.new.is_some()
                    && change
                        .new_line
                        .is_none_or(|line| (1..=lines).contains(&line))
            }),
        "원고 대조 결과의 줄 번호나 변경 수가 맞지 않습니다"
    );
    Ok(report)
}

pub(super) struct Comparison {
    original: SharedString,
    folder: PathBuf,
    tool: Option<Box<Tool>>,
    running: bool,
    result: Option<Result<Report, String>>,
}

impl Comparison {
    pub(super) fn new(original: SharedString, folder: PathBuf, tool: Option<Box<Tool>>) -> Self {
        Self {
            original,
            folder,
            tool,
            running: false,
            result: None,
        }
    }

    pub(super) fn clear(&mut self) {
        self.result = None;
    }

    pub(super) fn render(
        &self,
        tokens: Tokens,
        can_resume: bool,
        cx: &Context<Workspace>,
    ) -> AnyElement {
        let enabled = self
            .tool
            .as_ref()
            .is_some_and(|tool| tool.revision_sha256.is_some());
        let note = |s: &str| div().text_xs().text_color(tokens.muted).child(s.to_owned());
        let mut body = div()
            .id("revision-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_3()
            .p_3();
        if !enabled {
            body = body.child(note("연구 창에서 revision_check.py가 있는 로컬 Think Tank를 다시 선택한 뒤 검산한 원고를 여세요."));
        } else {
            body = body.child(note("이 창을 열 때의 검산본과 지금 원고를 비교합니다. 숫자, 일부 단위와 수식, 인용, 링크, 표 행을 살핍니다. 문장의 의미는 직접 확인하세요."));
        }
        match &self.result {
            None => {}
            Some(Err(error)) => {
                body = body.child(
                    div()
                        .text_color(tokens.palette().error)
                        .child(error.clone()),
                )
            }
            Some(Ok(report)) => {
                let title = match report.total {
                    0 => "대조한 항목에서 변경을 찾지 못했습니다.".to_owned(),
                    n if n > report.changes.len() => {
                        format!("변경 {n}건 중 처음 {}건", report.changes.len())
                    }
                    n => format!("확인할 변경 {n}건"),
                };
                body = body.child(div().font_weight(FontWeight::SEMIBOLD).child(title));
                for (i, change) in report.changes.iter().enumerate() {
                    let mut card = div()
                        .flex_none()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .border_t_1()
                        .border_color(tokens.border)
                        .pt_2()
                        .text_sm();
                    let mut row = div().flex().flex_wrap().items_center().gap_2().child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(change.kind.label()),
                    );
                    if let Some(line) = change.new_line {
                        row = row.child(
                            ButtonVariant::Ghost
                                .apply(Button::new(("revision-jump", i)), tokens.palette())
                                .accessibility_label(format!("편집본 {line}줄로 이동"))
                                .text_color(tokens.accent)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.jump_to(line - 1, window, cx)
                                }))
                                .child(format!("편집본 {line}줄로 이동")),
                        );
                    } else {
                        row = row.child(note("편집본에서 삭제됨"));
                    }
                    card = card.child(row);
                    if let (Some(old), Some(line)) = (&change.old, change.old_line) {
                        card = card.child(note(&format!("검산본 {line}줄  ·  {old}")));
                    }
                    if let Some(new) = &change.new {
                        card = card.child(format!("편집본  ·  {new}"));
                    }
                    body = body.child(card);
                }
            }
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .p_2()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        ButtonVariant::Secondary
                            .apply(Button::new("check-revision"), tokens.palette())
                            .accessibility_label("편집본을 검산본과 대조")
                            .disabled(!enabled || self.running)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.check_revision(window, cx)),
                            )
                            .child(if self.running {
                                "대조 중…"
                            } else {
                                "편집본 대조"
                            }),
                    )
                    .when(enabled && can_resume, |bar| {
                        bar.child(
                            ButtonVariant::Outline
                                .apply(Button::new("resume-revision"), tokens.palette())
                                .accessibility_label("저장한 편집본 열어 대조")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.choose_edited_copy(window, cx)
                                }))
                                .child("저장한 편집본 열기"),
                        )
                    })
                    .child(note("로컬 실행 · 저장 불필요")),
            )
            .child(body)
            .into_any_element()
    }
}

impl Workspace {
    pub(super) fn can_resume_draft(&self, cx: &gpui::App) -> bool {
        self.document.path.is_none()
            && self.revision.as_ref().is_some_and(|draft| {
                !draft.running && self.editor.read(cx).value() == draft.original
            })
    }

    fn choose_edited_copy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("저장한 편집본 열기".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = chosen.await && let Some(path) = paths.first() {
                this.update_in(cx, |this, window, cx| {
                    if !this.resume_draft(path, window, cx) {
                        show_message(window, cx, "이미 편집하거나 대조 중인 원고를 유지했습니다. 검산본을 새 창에서 다시 여세요.");
                    }
                }).ok();
            }
        }).detach();
    }

    fn resume_draft(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // Recheck after the native picker returns. No user edits may be lost.
        if !self.can_resume_draft(cx) {
            return false;
        }
        let Some(folder) = self.revision.as_ref().map(|draft| draft.folder.clone()) else {
            return false;
        };
        self.load_file(path, Some(&folder), window, cx);
        true
    }

    pub(super) fn check_revision(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.revision.as_mut().filter(|v| !v.running) else {
            return;
        };
        let Some(tool) = view.tool.clone() else {
            return;
        };
        let original = view.original.clone();
        let folder = view.folder.clone();
        let edited = self.editor.read(cx).value();
        view.running = true;
        view.clear();
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let input = edited.clone();
            let result = cx
                .background_executor()
                .spawn(async move { compare(&tool, &folder, &original, &input) })
                .await;
            this.update(cx, |this, cx| {
                if let Some(view) = this.revision.as_mut() {
                    view.running = false;
                    // The editor remains usable while Python runs.
                    if this.editor.read(cx).value() == edited {
                        view.result = Some(result.map_err(|err| format!("{err:#}")));
                    }
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }
}

/// Check the real stdio bridge with an unsaved, in-memory draft.
#[cfg(all(test, windows))]
#[test]
#[ignore = "requires THINK_TANK_ROOT with scripts/revision_check.py"]
fn local_revision_window() {
    use crate::research::tests::test_folder;
    use std::{fs, time::Duration};
    const BASE: &str = "# 수렴 조건과 오차\n\n허용치는 0.001로 두었다 [S12].\n\n| 물리량 | 계산값 |\n| --- | ---: |\n| 에너지 | 3.5 |\n\n$E = a + b$\n";
    const EDIT: &str = "# 수렴 조건과 오차\n\n허용치는 0.01로 두었다 [S21].\n\n| 물리량 | 계산값 |\n| --- | ---: |\n| 에너지 | 35 |\n\n$E = a - b$\n";
    let tool = Tool::select(std::env::var_os("THINK_TANK_ROOT").unwrap().into()).unwrap();
    let folder = test_folder("revision");
    let source = Manuscript::ResearchDraft {
        text: BASE.into(),
        folder: folder.clone(),
        tool: Some(Box::new(tool)),
    };
    let saved = folder.join("저장한 원고.md");
    let disk = format!("\u{feff}{}", EDIT.replace('\n', "\r\n"));
    fs::write(&saved, &disk).unwrap();
    let path = saved.clone();
    crate::test_window::manuscript(source, async move |w, view, cx| {
        let edit = |text: &'static str, win: &mut Window, cx: &mut gpui::App| {
            view.read(cx).editor.clone().update(cx, |editor, cx| {
                editor.select_all(win, cx);
                editor.replace(text, win, cx);
            });
        };
        for stale in [true, false] {
            if !stale {
                // The edit event is delivered before the file picker returns.
                w.update(cx, |_, win, cx| {
                    assert!(!view.update(cx, |v, cx| v.resume_draft(&path, win, cx)));
                    edit(BASE, win, cx);
                })?;
            }
            w.update(cx, |_, win, cx| {
                if stale {
                    view.update(cx, |v, cx| {
                        v.right = RightPane::Revision;
                        v.check_revision(win, cx);
                    });
                    edit(EDIT, win, cx);
                } else {
                    assert!(view.update(cx, |v, cx| v.resume_draft(&path, win, cx)));
                }
                win.draw(cx).clear(cx);
            })?;
            for _ in 0..600 {
                if !cx.read_entity(&view, |v, _| v.revision.as_ref().unwrap().running) {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(20))
                    .await;
            }
            cx.read_entity(&view, |v, cx| -> Result<()> {
                let r = v.revision.as_ref().context("no draft")?;
                ensure!(!r.running && v.editor.read(cx).value().as_ref() == EDIT);
                if stale {
                    ensure!(r.result.is_none(), "stale result was displayed");
                } else {
                    ensure!(v.document.path.as_ref() == Some(&path) && !v.can_resume_draft(cx));
                    ensure!(!v.dirty, "newly opened copy has unsaved changes");
                    ensure!(v.right == RightPane::Revision);
                    let report = r
                        .result
                        .as_ref()
                        .context("missing result")?
                        .as_ref()
                        .map_err(|e| anyhow::anyhow!("{e}"))?;
                    ensure!(report.total == 4);
                    ensure!(
                        report
                            .changes
                            .iter()
                            .filter_map(|c| c.new_line)
                            .eq([3, 3, 7, 9])
                    );
                }
                Ok(())
            })?;
        }
        w.update(cx, |_, win, cx| {
            win.draw(cx).clear(cx);
            view.read(cx)
                .editor
                .clone()
                .update(cx, |editor, cx| editor.replace("수정", win, cx));
        })?;
        ensure!(cx.read_entity(&view, |v, _| v.revision.as_ref().unwrap().result.is_none()));
        Ok(())
    });
    assert_eq!(fs::read_to_string(&saved).unwrap(), disk);
    fs::remove_file(saved).unwrap();
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
    fs::remove_dir(folder).unwrap();
}
