//! The manuscript window: a LaTeX or Markdown document in a GPUI Deck editor.

mod revision;
mod search;

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};

use futures::channel::oneshot;
use gpui::{
    AnyElement, AppContext as _, Axis, Context, Entity, FocusHandle, FontWeight,
    InteractiveElement as _, IntoElement, ParentElement as _, PathPromptOptions, PromptLevel,
    Render, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Task,
    Window, actions, div, prelude::FluentBuilder as _, px,
};
use gpui_deck::{
    AlertDialog, Button, DialogBackdrop, DialogClose, DialogDescription, DialogEvent, DialogPopup,
    DialogState, DialogTitle, InputAccessibility, InputEditorStyle, Resizable, ResizablePanel,
    ResizableState,
    input::{EditorState, Escape, InputEvent, Position, Replace, Search},
};

use crate::{
    assistant::{Accepted, Assistant, AssistantEvent, Snapshot},
    checks::{Checks, ChecksEvent},
    compile::{self, Problem},
    document::{Document, same_path},
    drafting::{DraftEvent, DraftWizard},
    highlight::{self, Language},
    latex::Heading,
    pdf::PdfDocument,
    preview::{PdfPreview, PreviewEvent},
    project::{self, Include},
    toolchain,
    ui::{
        Palette,
        preset::Tokens,
        recipes::{ButtonVariant, Kbd, KbdGroup},
    },
};

actions!(
    paper_factory,
    [
        Open, OpenFolder, NewPaper, Save, SaveAs, Compile, AskAgent, ZoomIn, ZoomOut, ZoomToFit
    ]
);

const NO_PDF_HINT: &str = "컴파일(Ctrl+B)하면 PDF가 여기에 표시됩니다.";

/// The platform's primary shortcut modifier, as printed on its keys.
#[cfg(target_os = "macos")]
pub const MODIFIER_KEY: &str = "⌘";
#[cfg(not(target_os = "macos"))]
pub const MODIFIER_KEY: &str = "Ctrl";

#[cfg(target_os = "windows")]
pub const EDITOR_FONT: &str = "Consolas";
#[cfg(target_os = "macos")]
pub const EDITOR_FONT: &str = "Menlo";
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub const EDITOR_FONT: &str = "DejaVu Sans Mono";

/// The answer to the unsaved-changes dialog.
enum Choice {
    Save,
    Discard,
    Cancel,
}

enum ResearchWindow {
    Closed,
    Opening,
    Open(gpui::WindowHandle<gpui_deck::Root>),
}

pub struct Workspace {
    research: ResearchWindow,
    editor: Entity<EditorState>,
    search: Option<search::Bar>,
    revision: Option<revision::Comparison>,
    document: Document,
    dirty: bool,
    /// Set once the user has resolved unsaved changes for a pending close.
    close_confirmed: bool,
    /// Modal unsaved-changes dialog; it blocks editing while open.
    discard_dialog: Entity<DialogState>,
    discard_cancel_focus: FocusHandle,
    /// Receives the dialog's answer while it is open.
    pending_choice: Option<oneshot::Sender<Choice>>,
    /// The current file's manuscript language.
    language: Language,
    outline: Vec<Heading>,
    /// Files the current document pulls in.
    includes: Vec<Include>,
    /// The manuscript folder and its source files, relative to it.
    project_root: Option<PathBuf>,
    files: Vec<PathBuf>,
    /// The document to compile; the current file when it is a document itself.
    main: Option<PathBuf>,
    assistant: Entity<Assistant>,
    drafts: Entity<DraftWizard>,
    preview: Entity<PdfPreview>,
    /// Only the newest PDF read or compilation may update this pane.
    preview_request: u64,
    checks: Entity<Checks>,
    right: RightPane,
    compiling: bool,
    tokens: Tokens,
    /// Outline, editor and preview widths, resizable by dragging their dividers.
    panes: Entity<ResizableState>,
    _subscriptions: [Subscription; 8],
}

#[derive(Clone, Copy, PartialEq)]
enum RightPane {
    Preview,
    Checks,
    Revision,
}

pub enum Manuscript {
    File(Option<PathBuf>),
    ResearchDraft {
        text: String,
        folder: PathBuf,
        tool: Option<Box<crate::research::Tool>>,
    },
}

impl Workspace {
    pub fn new(
        manuscript: Manuscript,
        tokens: Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let editor = cx.new(|cx| {
            let mut editor = EditorState::new(window, cx)
                .searchable(false)
                .soft_wrap(true)
                .language(Language::Latex.name());
            editor.set_highlighter_factory(highlight::factory(), cx);
            editor.set_editor_style(InputEditorStyle {
                editor_active_line: Some(tokens.accent.opacity(0.06)),
                editor_gutter_background: Some(tokens.surface),
                highlight_styles: highlight::styles(),
                ..tokens.editor_style()
            });
            editor.set_accessibility(
                InputAccessibility::new(Some(Role::MultilineTextInput))
                    .with_label(Some("원고".into())),
            );
            editor
        });
        let editor_events = cx.subscribe_in(&editor, window, |this, editor, event, window, cx| {
            if !matches!(event, InputEvent::Change) {
                return;
            }
            let text = editor.read(cx).value();
            if let Some(revision) = &mut this.revision {
                revision.clear();
            }
            this.update_outline(&text);
            if !this.dirty {
                this.dirty = true;
                this.checks
                    .update(cx, |checks, cx| checks.set_target(None, cx));
                this.refresh_title(window);
            }
            cx.notify();
        });

        // Cursor moves change the outline's current section.
        let editor_observation = cx.observe(&editor, |_, _, cx| cx.notify());

        let discard_cancel_focus = cx.focus_handle();
        let discard_dialog =
            cx.new(|cx| DialogState::new(cx).with_initial_focus(&discard_cancel_focus));
        let dialog_observation = cx.observe(&discard_dialog, |_, _, cx| cx.notify());
        // Escape or the cancel button closes the dialog without an explicit answer.
        let dialog_events = cx.subscribe(&discard_dialog, |this, _, event, _| {
            if let DialogEvent::Closed(_) = event
                && let Some(sender) = this.pending_choice.take()
            {
                let _ = sender.send(Choice::Cancel);
            }
        });

        let preview = cx.new(|_| PdfPreview::new(tokens));
        let panes = cx.new(|cx| {
            ResizableState::new(
                Axis::Horizontal,
                [
                    ResizablePanel::new(0.16)
                        .limits(0.08..=0.3)
                        .pixel_limits(px(160.)..=px(360.))
                        .collapsible(0.),
                    ResizablePanel::new(0.42).pixel_limits(px(320.)..=px(10_000.)),
                    ResizablePanel::new(0.42).pixel_limits(px(280.)..=px(10_000.)),
                ],
                cx,
            )
        });
        let preview_events = cx.subscribe_in(&preview, window, |this, _, event, window, cx| {
            let PreviewEvent::JumpTo(file, line) = event;
            // Engine paths are relative to the compiled document's folder.
            let base = this
                .main
                .as_deref()
                .and_then(Path::parent)
                .map(Path::to_path_buf);
            if let Some(base) = base {
                this.open_at(base.join(file), Some(*line), window, cx);
            }
        });
        let assistant = cx.new(|cx| Assistant::new(tokens, window, cx));
        let assistant_events = cx.subscribe_in(&assistant, window, |this, _, event, window, cx| {
            let AssistantEvent::Apply(accepted) = event;
            this.apply_revision(accepted, window, cx);
        });
        let drafts = cx.new(|cx| DraftWizard::new(tokens, window, cx));
        let draft_events = cx.subscribe_in(&drafts, window, |this, _, event, window, cx| {
            let DraftEvent::Open(root) = event;
            this.open_draft(root.clone(), window, cx);
        });
        let checks = cx.new(|_| Checks::new(tokens));
        let check_events = cx.subscribe_in(&checks, window, |this, _, event, window, cx| {
            let ChecksEvent::JumpTo(path, line) = event;
            this.open_at(path.clone(), Some(*line), window, cx);
        });

        let weak = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            weak.update(cx, |this, cx| this.should_close(window, cx))
                .unwrap_or(true)
        });

        let mut this = Self {
            research: ResearchWindow::Closed,
            editor,
            search: None,
            revision: None,
            document: Document::default(),
            dirty: false,
            close_confirmed: false,
            discard_dialog,
            discard_cancel_focus,
            pending_choice: None,
            language: Language::Latex,
            outline: Vec::new(),
            includes: Vec::new(),
            project_root: None,
            files: Vec::new(),
            main: None,
            assistant,
            drafts,
            preview,
            preview_request: 0,
            checks,
            right: RightPane::Preview,
            compiling: false,
            tokens,
            panes,
            _subscriptions: [
                editor_events,
                editor_observation,
                dialog_observation,
                dialog_events,
                preview_events,
                assistant_events,
                draft_events,
                check_events,
            ],
        };
        match manuscript {
            Manuscript::File(Some(path)) => this.load(&path, window, cx),
            Manuscript::File(None) => {}
            Manuscript::ResearchDraft { text, folder, tool } => {
                // No associated file, project discovery, compilation or agent calls.
                this.document = Document::scholar_draft();
                this.language = Language::Markdown;
                this.outline = this.language.outline(&text);
                let text = SharedString::from(text);
                this.revision = Some(revision::Comparison::new(text.clone(), folder, tool));
                this.editor.update(cx, |editor, cx| {
                    editor.set_highlighter(Language::Markdown.name(), cx);
                    editor.set_value(text, window, cx);
                });
                this.dirty = true;
            }
        }
        this.editor
            .update(cx, |editor, cx| editor.focus(window, cx));
        this.refresh_title(window);
        this
    }

    fn load(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        self.load_file(path, None, window, cx);
    }

    fn load_file(
        &mut self,
        path: &Path,
        study: Option<&Path>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let opened = match study {
            Some(folder) => Document::edited_copy(path, folder),
            None => Document::open(path),
        };
        match opened {
            Ok((document, text)) => {
                self.search = None;
                if study.is_none() {
                    self.revision = None;
                    if self.right == RightPane::Revision {
                        self.right = RightPane::Preview;
                    }
                }
                self.language = Language::of(path);
                self.update_outline(&text);
                let language = self.language;
                self.editor.update(cx, |editor, cx| {
                    editor.close_search(cx);
                    editor.set_highlighter(language.name(), cx);
                    editor.set_value(text, window, cx);
                    // A native file dialog leaves the window without a focused element.
                    editor.focus(window, cx);
                });
                self.document = document;
                self.dirty = false;
                if study.is_some() {
                    self.right = RightPane::Revision;
                    self.check_revision(window, cx);
                }
                let text = self.editor.read(cx).value();
                self.refresh_project(&text, cx);
                self.refresh_title(window);
                cx.notify();
                true
            }
            Err(error) => {
                show_error(window, cx, "파일을 열지 못했습니다", &error);
                false
            }
        }
    }

    /// Loads `pdf` in the background and shows it.
    fn show_pdf(&mut self, pdf: PathBuf, cx: &mut Context<Self>) {
        let request = self.preview_request;
        cx.spawn(async move |this, cx| {
            let document = cx
                .background_executor()
                .spawn(async move { PdfDocument::open(&pdf) })
                .await;
            this.update(cx, |this, cx| {
                if request != this.preview_request {
                    return;
                }
                this.preview.update(cx, |preview, cx| match document {
                    Ok(document) => {
                        let status = format!("{}쪽 · 저장된 PDF", document.page_sizes.len());
                        preview.set_document(Arc::new(document), Some(status.into()), None, cx)
                    }
                    Err(error) => preview.set_message(format!("{error:#}"), cx),
                });
            })
            .ok();
        })
        .detach();
    }

    fn compile(&mut self, _: &Compile, window: &mut Window, cx: &mut Context<Self>) {
        if self.compiling {
            return;
        }
        let Some(engine) = compile::find_engine() else {
            self.preview.update(cx, |preview, cx| {
                preview.set_problems(
                    vec![Problem {
                        text: "Tectonic을 찾지 못했습니다. PATH 또는 ~/.local/tectonic에 tectonic을 설치하세요."
                            .into(),
                        location: None,
                    }],
                    cx,
                )
            });
            return;
        };
        // The engine reads the file on disk, so unsaved edits are saved first.
        let saved = if self.dirty || self.document.path.is_none() {
            self.save(false, window, cx)
        } else {
            Task::ready(true)
        };
        self.compiling = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let job = match saved.await {
                true => this
                    .update(cx, |this, _| {
                        this.preview_request += 1;
                        this.main.clone().map(|tex| (tex, this.preview_request))
                    })
                    .ok()
                    .flatten(),
                false => None,
            };
            let Some((tex, request)) = job else {
                this.update(cx, |this, cx| {
                    this.compiling = false;
                    cx.notify();
                })
                .ok();
                return;
            };
            let started = Instant::now();
            let result = cx
                .background_executor()
                .spawn(async move {
                    // Markdown goes through Pandoc, with Tectonic as its PDF engine.
                    let outcome = if Language::of(&tex) == Language::Markdown {
                        let pandoc = toolchain::pandoc()?;
                        compile::compile_markdown(&pandoc, &engine, &tex)?
                    } else {
                        compile::compile(&engine, &tex)?
                    };
                    let document = outcome.pdf.as_deref().map(PdfDocument::open).transpose()?;
                    anyhow::Ok((outcome.log, document))
                })
                .await;
            let seconds = started.elapsed().as_secs_f32();
            this.update(cx, |this, cx| {
                this.compiling = false;
                if request != this.preview_request {
                    cx.notify();
                    return;
                }
                this.preview.update(cx, |preview, cx| match result {
                    Ok((log, Some(document))) => {
                        let status =
                            format!("{}쪽 · 컴파일 {seconds:.1}초", document.page_sizes.len());
                        preview.set_document(
                            Arc::new(document),
                            Some(status.into()),
                            compile::missing_glyphs(&log),
                            cx,
                        )
                    }
                    Ok((log, None)) => preview.set_problems(compile::problems(&log), cx),
                    Err(error) => preview.set_problems(
                        vec![Problem {
                            text: format!("{error:#}"),
                            location: None,
                        }],
                        cx,
                    ),
                });
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn jump_to(&mut self, line: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, cx| {
            editor.set_cursor_position(Position::new(line as u32, 0), window, cx);
        });
    }

    fn update_outline(&mut self, text: &str) {
        self.outline = self.language.outline(text);
        self.includes = match self.language {
            Language::Latex => project::includes(text),
            Language::Markdown => Vec::new(),
        };
    }

    /// Finds the project folder, its sources and the document to compile.
    fn refresh_project(&mut self, text: &str, cx: &mut Context<Self>) {
        let Some(path) = self.document.path.clone() else {
            return;
        };
        let root = self
            .project_root
            .clone()
            .filter(|root| path.starts_with(root))
            .unwrap_or_else(|| project::find_root(&path, text));
        self.files = project::scan(&root);
        let main = project::main_document(&root, &path, text, &self.files);
        self.checks.update(cx, |checks, cx| {
            checks.set_target(Some((root.clone(), main.clone())), cx)
        });
        self.project_root = Some(root);
        // Keep the preview when switching between chapters of one manuscript.
        if self.main.as_ref() == Some(&main) {
            return;
        }
        let pdf = main.with_extension("pdf");
        self.main = Some(main);
        self.preview_request += 1;
        let exists = pdf.is_file();
        self.preview.update(cx, |preview, cx| {
            preview.set_message(
                if exists {
                    "저장된 PDF를 여는 중…"
                } else {
                    NO_PDF_HINT
                },
                cx,
            )
        });
        if exists {
            self.show_pdf(pdf, cx);
        }
    }

    /// Opens `path`, after resolving unsaved changes, and moves to `line`.
    fn open_at(
        &mut self,
        path: PathBuf,
        line: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let same = self
            .document
            .path
            .as_deref()
            .is_some_and(|current| same_path(current, &path));
        if same {
            if let Some(line) = line {
                self.jump_to(line, window, cx);
            }
            return;
        }
        let confirmed = self.confirm_discard(window, cx);
        cx.spawn_in(window, async move |this, cx| {
            if !confirmed.await {
                return;
            }
            this.update_in(cx, |this, window, cx| {
                this.load(&path, window, cx);
                if let Some(line) = line {
                    this.jump_to(line, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn open_folder(&mut self, _: &OpenFolder, window: &mut Window, cx: &mut Context<Self>) {
        let confirmed = self.confirm_discard(window, cx);
        cx.spawn_in(window, async move |this, cx| {
            if !confirmed.await {
                return;
            }
            let Ok(chosen) = cx.update(|_, cx| {
                cx.prompt_for_paths(PathPromptOptions {
                    files: false,
                    directories: true,
                    multiple: false,
                    prompt: Some("폴더 열기".into()),
                })
            }) else {
                return;
            };
            let Ok(Ok(Some(paths))) = chosen.await else {
                return;
            };
            let Some(root) = paths.into_iter().next() else {
                return;
            };
            this.update_in(cx, |this, window, cx| this.show_project(root, window, cx))
                .ok();
        })
        .detach();
    }

    /// Opens a project folder, after resolving unsaved changes.
    /// Opens a finished draft with its checks running.
    fn open_draft(&mut self, root: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let confirmed = self.confirm_discard(window, cx);
        cx.spawn_in(window, async move |this, cx| {
            if confirmed.await {
                this.update_in(cx, |this, window, cx| {
                    if this.show_project(root, window, cx) {
                        this.right = RightPane::Checks;
                        this.checks.update(cx, |checks, cx| checks.run(window, cx));
                    }
                })
                .ok();
            }
        })
        .detach();
    }

    /// Loads a folder's manuscript: a Think Tank `paper.tex` or `paper.md`
    /// first, then the folder's main LaTeX document, then any manuscript.
    fn show_project(&mut self, root: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let files = project::scan(&root);
        let paper = ["paper.tex", "paper.md"]
            .into_iter()
            .map(|name| root.join(name))
            .find(|path| path.is_file());
        // Without a current file, prefer the folder's main document.
        let placeholder = root.join(".paper-factory-none.tex");
        let main = project::main_document(&root, &placeholder, "", &files);
        let first = files
            .iter()
            .find(|file| {
                file.extension()
                    .is_some_and(|ext| ext == "tex" || ext == "md")
            })
            .map(|file| root.join(file));
        let Some(path) = paper.or((main != placeholder).then_some(main)).or(first) else {
            show_message(window, cx, "이 폴더에는 .tex나 .md 원고가 없습니다");
            return false;
        };
        let previous = self.project_root.replace(root);
        if !self.load_file(&path, None, window, cx) {
            self.project_root = previous;
            return false;
        }
        true
    }

    fn new_paper(&mut self, _: &NewPaper, window: &mut Window, cx: &mut Context<Self>) {
        self.drafts.update(cx, |drafts, cx| drafts.open(window, cx));
    }

    /// Opens the AI request dialog for the selection, or the whole file.
    fn ask_agent(&mut self, _: &AskAgent, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(file), Some(project)) = (self.document.path.clone(), self.project_root.clone())
        else {
            return show_message(window, cx, "AI에게 요청하려면 먼저 원고를 저장하세요");
        };
        let editor = self.editor.read(cx);
        let text = editor.value().to_string();
        let selected = editor.selected_range();
        let range = if selected.is_empty() {
            0..text.len()
        } else {
            selected
        };
        let snapshot = Snapshot {
            file,
            project,
            text,
            range,
        };
        self.assistant
            .update(cx, |assistant, cx| assistant.open(snapshot, window, cx));
    }

    /// Puts an accepted revision into the editor, unless the text changed since the request.
    fn apply_revision(&mut self, accepted: &Accepted, window: &mut Window, cx: &mut Context<Self>) {
        let Accepted { snapshot, revised } = accepted;
        let same_file = self
            .document
            .path
            .as_deref()
            .is_some_and(|current| same_path(current, &snapshot.file));
        if !same_file || *self.editor.read(cx).value() != *snapshot.text {
            return show_message(
                window,
                cx,
                "요청한 뒤 원고가 바뀌어 수정안을 적용하지 않았습니다. 다시 요청하세요.",
            );
        }
        let range = snapshot.range.clone();
        let revised = revised.clone();
        self.editor.update(cx, |editor, cx| {
            editor.set_selected_range(range, cx);
            editor.replace(revised, window, cx);
            editor.focus(window, cx);
        });
    }

    fn write(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let text = self.editor.read(cx).value();
        match self.document.save_to(path, &text) {
            Ok(()) => {
                let language = Language::of(path);
                if language != self.language {
                    self.language = language;
                    self.editor
                        .update(cx, |editor, cx| editor.set_highlighter(language.name(), cx));
                    self.update_outline(&text);
                }
                self.refresh_project(&text, cx);
                self.dirty = false;
                self.refresh_title(window);
                cx.notify();
                true
            }
            Err(error) => {
                show_error(window, cx, "저장하지 못했습니다", &error);
                false
            }
        }
    }

    /// Saves the manuscript, asking for a path when it has none or `choose_path` is set.
    /// Resolves to whether the text is now on disk.
    fn save(
        &mut self,
        choose_path: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        if let (Some(path), false) = (self.document.path.clone(), choose_path) {
            return Task::ready(self.write(&path, window, cx));
        }
        let directory = self
            .document
            .path
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
            .or_else(std::env::home_dir)
            .unwrap_or_default();
        let name = self.document.display_name();
        let chosen = cx.prompt_for_new_path(&directory, Some(&name));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = chosen.await else {
                return false;
            };
            this.update_in(cx, |this, window, cx| this.write(&path, window, cx))
                .unwrap_or(false)
        })
    }

    /// Resolves to true when the current text may be replaced or discarded.
    fn confirm_discard(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Task<bool> {
        if !self.dirty {
            return Task::ready(true);
        }
        // One question at a time: a second request while the dialog is open is declined.
        if self.pending_choice.is_some() {
            return Task::ready(false);
        }
        let (sender, answer) = oneshot::channel();
        self.pending_choice = Some(sender);
        self.discard_dialog
            .update(cx, |dialog, cx| dialog.open(window, cx));
        cx.spawn_in(window, async move |this, cx| match answer.await {
            Ok(Choice::Save) => {
                match this.update_in(cx, |this, window, cx| this.save(false, window, cx)) {
                    Ok(saved) => saved.await,
                    Err(_) => false,
                }
            }
            Ok(Choice::Discard) => true,
            Ok(Choice::Cancel) | Err(_) => false,
        })
    }

    fn choose(&mut self, choice: Choice, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(sender) = self.pending_choice.take() {
            let _ = sender.send(choice);
        }
        self.discard_dialog
            .update(cx, |dialog, cx| dialog.close(window, cx));
    }

    fn render_discard_dialog(&self, cx: &Context<Self>) -> AlertDialog {
        let tokens = self.tokens;
        let palette = self.palette();
        let message = format!("{}의 변경 내용을 저장할까요?", self.document.display_name());
        let detail = "저장하지 않으면 변경 내용이 사라집니다.";
        let popup = DialogPopup::new()
            .w(px(440.))
            .p_6()
            .flex()
            .flex_col()
            .gap_2()
            .rounded(tokens.radius)
            .bg(tokens.surface)
            .border_1()
            .border_color(tokens.border)
            .text_color(tokens.ink)
            .shadow_lg()
            .child(
                DialogTitle::new()
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(message.clone()),
            )
            .child(
                DialogDescription::new()
                    .text_sm()
                    .text_color(tokens.muted)
                    .child(detail),
            )
            .child(
                div()
                    .mt_4()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(DialogClose::new(&self.discard_dialog).trigger(|button| {
                        ButtonVariant::Outline
                            .apply(button.track_focus(&self.discard_cancel_focus), palette)
                            .accessibility_label("취소")
                            .child("취소")
                    }))
                    .child(
                        ButtonVariant::Ghost
                            .apply(Button::new("discard-changes"), palette)
                            .accessibility_label("저장 안 함")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.choose(Choice::Discard, window, cx)
                            }))
                            .child("저장 안 함"),
                    )
                    .child(
                        ButtonVariant::Primary
                            .apply(Button::new("save-changes"), palette)
                            .accessibility_label("저장")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.choose(Choice::Save, window, cx)
                            }))
                            .child("저장"),
                    ),
            );
        AlertDialog::new(&self.discard_dialog)
            .accessibility_label(message)
            .accessibility_description(detail)
            .backdrop(
                DialogBackdrop::new()
                    .absolute()
                    .inset_0()
                    .bg(gpui::black())
                    .opacity(0.35),
            )
            .popup(popup)
    }

    fn open(&mut self, _: &Open, window: &mut Window, cx: &mut Context<Self>) {
        let confirmed = self.confirm_discard(window, cx);
        cx.spawn_in(window, async move |this, cx| {
            if !confirmed.await {
                return;
            }
            let Ok(chosen) = cx.update(|_, cx| {
                cx.prompt_for_paths(PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: Some("열기".into()),
                })
            }) else {
                return;
            };
            let Ok(Ok(Some(paths))) = chosen.await else {
                return;
            };
            if let Some(path) = paths.into_iter().next() {
                this.update_in(cx, |this, window, cx| this.load(&path, window, cx))
                    .ok();
            }
        })
        .detach();
    }

    fn save_action(&mut self, _: &Save, window: &mut Window, cx: &mut Context<Self>) {
        self.save(false, window, cx).detach();
    }

    fn save_as_action(&mut self, _: &SaveAs, window: &mut Window, cx: &mut Context<Self>) {
        self.save(true, window, cx).detach();
    }

    fn should_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.close_confirmed || !self.dirty {
            return true;
        }
        let confirmed = self.confirm_discard(window, cx);
        cx.spawn_in(window, async move |this, cx| {
            if confirmed.await {
                this.update_in(cx, |this, window, _| {
                    this.close_confirmed = true;
                    window.remove_window();
                })
                .ok();
            }
        })
        .detach();
        false
    }

    fn refresh_title(&self, window: &mut Window) {
        let marker = if self.dirty { "● " } else { "" };
        window.set_window_title(&format!(
            "{marker}{} — Paper Factory",
            self.document.display_name()
        ));
    }
}

#[cfg(all(test, windows))]
#[test]
fn checks_and_preview_follow_the_saved_manuscript() {
    use std::{fs, time::Duration};
    let dir = crate::research::tests::test_folder("saved-manuscript");
    let a = dir.join("첫 원고.md");
    let b = dir.join("편집본.md");
    let old_pdf = a.with_extension("pdf");
    // Opening the old PDF will fail in the background after Save As.
    fs::write(&old_pdf, b"incomplete PDF").unwrap();
    let (first, second) = (a.clone(), b.clone());
    crate::test_window::manuscript(Manuscript::File(None), async move |w, view, cx| {
        w.update(cx, |_, win, cx| {
            view.update(cx, |v, cx| {
                v.editor
                    .update(cx, |editor, cx| editor.set_value("# 실험 결과", win, cx));
                assert!(v.write(&first, win, cx));
                assert_eq!(v.language, Language::Markdown);
                assert_eq!(v.outline.len(), 1);
                assert_eq!(v.checks.read(cx).manuscript(), Some(first.as_path()));
                let request = v.preview_request;
                assert!(v.write(&second, win, cx));
                assert!(v.preview_request > request);
                assert_eq!(v.checks.read(cx).manuscript(), Some(second.as_path()));
                v.right = RightPane::Checks;
            });
            win.draw(cx).clear(cx);
        })?;
        cx.background_executor()
            .timer(Duration::from_millis(100))
            .await;
        w.update(cx, |_, win, cx| {
            view.update(cx, |v, cx| {
                assert_eq!(v.preview.read(cx).message(), Some(NO_PDF_HINT));
                v.editor
                    .update(cx, |editor, cx| editor.replace("변경", win, cx));
            });
        })?;
        w.update(cx, |_, win, cx| {
            view.update(cx, |v, cx| {
                assert!(v.dirty && v.checks.read(cx).manuscript().is_none());
                assert!(v.write(&second, win, cx));
                assert_eq!(v.checks.read(cx).manuscript(), Some(second.as_path()));
                v.load(&first, win, cx);
                assert_eq!(v.checks.read(cx).manuscript(), Some(first.as_path()));
            });
        })?;
        Ok(())
    });
    assert_eq!(fs::read_to_string(&a).unwrap(), "# 실험 결과");
    assert!(fs::read_to_string(&b).unwrap().contains("변경"));
    for file in [a, b, old_pdf] {
        fs::remove_file(file).unwrap();
    }
    fs::remove_dir(dir).unwrap();
}

fn show_message(window: &mut Window, cx: &mut gpui::App, message: &str) {
    notify(window, cx, PromptLevel::Info, message, None);
}

fn show_error(window: &mut Window, cx: &mut gpui::App, message: &str, error: &anyhow::Error) {
    let detail = format!("{error:#}");
    notify(window, cx, PromptLevel::Critical, message, Some(&detail));
}

/// Shows a one-button prompt. The prompt closes when its answer receiver is
/// dropped, so the receiver is held until the author dismisses it.
fn notify(
    window: &mut Window,
    cx: &mut gpui::App,
    level: PromptLevel,
    message: &str,
    detail: Option<&str>,
) {
    let answer = window.prompt(level, message, detail, &["확인"], cx);
    cx.foreground_executor()
        .spawn(async move {
            answer.await.ok();
        })
        .detach();
}

/// A titled card holding one of the three panes.
fn pane(
    tokens: Tokens,
    title: &'static str,
    extra: Option<AnyElement>,
    body: AnyElement,
) -> AnyElement {
    tokens
        .panel()
        .size_full()
        .flex()
        .flex_col()
        .overflow_hidden()
        .child(
            div()
                .h(px(38.))
                .flex_none()
                .flex()
                .items_center()
                .gap_2()
                .px_3()
                .border_b_1()
                .border_color(tokens.border)
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(tokens.muted)
                        .child(title),
                )
                .children(extra),
        )
        .child(div().flex_1().min_h_0().child(body))
        .into_any_element()
}

/// The keycaps for a modifier shortcut such as Ctrl+B.
fn shortcut(id: &'static str, key: &'static str, palette: Palette) -> KbdGroup {
    KbdGroup::new(id, palette)
        .key(Kbd::new((id, 0usize), MODIFIER_KEY, palette))
        .key(Kbd::new((id, 1usize), key, palette))
}

impl Workspace {
    fn palette(&self) -> Palette {
        Palette {
            control_height: gpui::rems(2.125),
            font_size: gpui::rems(0.875),
            ..self.tokens.palette()
        }
    }

    fn open_research(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.research {
            ResearchWindow::Opening => return,
            ResearchWindow::Open(handle)
                if handle
                    .update(cx, |_, window, _| window.activate_window())
                    .is_ok() =>
            {
                return;
            }
            _ => {}
        }
        self.research = ResearchWindow::Opening;
        let opening = crate::research_window::open(self.tokens, None, cx);
        cx.spawn_in(window, async move |this, cx| {
            let result = opening.await;
            this.update_in(cx, |this, window, cx| {
                this.research = match result {
                    Ok(handle) => ResearchWindow::Open(handle),
                    Err(error) => {
                        show_error(window, cx, "연구 창을 열지 못했습니다", &error);
                        ResearchWindow::Closed
                    }
                };
            })
            .ok();
        })
        .detach();
    }

    fn render_toolbar(&self, window: &Window, cx: &Context<Self>) -> impl IntoElement {
        let tokens = self.tokens;
        let width = window.viewport_size().width;
        let compact = width < px(1060.);
        let palette = self.palette();
        let name = self.document.display_name();
        let folder: SharedString = match &self.document.path {
            Some(path) => path
                .parent()
                .map(|dir| dir.display().to_string())
                .unwrap_or_default()
                .into(),
            None => "저장되지 않은 새 원고".into(),
        };
        let action = |id: &'static str, label: &'static str| {
            ButtonVariant::Ghost
                .apply(Button::new(id), palette)
                .accessibility_label(label)
                .when(compact, |v| v.px_2())
                .child(label)
        };
        div()
            .min_h(px(52.))
            .py_2()
            .flex_none()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_1()
            .px_4()
            .bg(tokens.surface)
            .border_b_1()
            .border_color(tokens.border)
            .child(
                div()
                    .mr_3()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .size(px(22.))
                            .rounded(px(6.))
                            .bg(tokens.accent)
                            .text_color(tokens.on_accent)
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child("P"),
                    )
                    .when(width >= px(930.), |v| {
                        v.child(
                            div()
                                .font_family(tokens.heading)
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("Paper Factory"),
                        )
                    }),
            )
            .child(
                ButtonVariant::Secondary
                    .apply(Button::new("research"), palette)
                    .accessibility_label("연구 작업공간 열기")
                    .text_color(tokens.accent)
                    .on_click(cx.listener(|this, _, window, cx| this.open_research(window, cx)))
                    .child("연구"),
            )
            .child(
                action("open", "열기")
                    .on_click(cx.listener(|this, _, window, cx| this.open(&Open, window, cx))),
            )
            .child(
                action("new-paper", "새 논문").on_click(
                    cx.listener(|this, _, window, cx| this.new_paper(&NewPaper, window, cx)),
                ),
            )
            .child(action("open-folder", "폴더 열기").on_click(
                cx.listener(|this, _, window, cx| this.open_folder(&OpenFolder, window, cx)),
            ))
            .child(
                action("save", "저장").on_click(
                    cx.listener(|this, _, window, cx| this.save_action(&Save, window, cx)),
                ),
            )
            .child(action("save-as", "다른 이름으로 저장").on_click(
                cx.listener(|this, _, window, cx| this.save_as_action(&SaveAs, window, cx)),
            ))
            .child(
                div()
                    .id("document-status")
                    .role(Role::Label)
                    .aria_label(format!("{name} {folder}"))
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .mx_2()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(name),
                    )
                    .when(self.dirty, |this| {
                        this.child(
                            div()
                                .size(px(7.))
                                .flex_none()
                                .rounded_full()
                                .bg(tokens.accent),
                        )
                    })
                    .when(width >= px(1150.), |v| {
                        v.child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .text_color(tokens.muted)
                                .child(folder),
                        )
                    }),
            )
            .children(self.drafts.read(cx).running_label().map(|label| {
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .mr_2()
                    .child(div().text_sm().text_color(tokens.accent).child(label))
                    .child(
                        ButtonVariant::Ghost
                            .apply(Button::new("cancel-draft"), palette)
                            .accessibility_label("초안 작성 취소")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.drafts.update(cx, |drafts, cx| drafts.cancel(cx))
                            }))
                            .child("취소"),
                    )
            }))
            .child(match self.assistant.read(cx).running_label() {
                Some(label) => div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .mr_2()
                    .child(div().text_sm().text_color(tokens.accent).child(label))
                    .child(
                        ButtonVariant::Ghost
                            .apply(Button::new("cancel-agent"), palette)
                            .accessibility_label("AI 작업 취소")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.assistant
                                    .update(cx, |assistant, cx| assistant.cancel(cx))
                            }))
                            .child("취소"),
                    )
                    .into_any_element(),
                None => ButtonVariant::Outline
                    .apply(Button::new("ask-agent"), palette)
                    .accessibility_label("AI에게 요청")
                    .mr_2()
                    .gap_2()
                    .on_click(
                        cx.listener(|this, _, window, cx| this.ask_agent(&AskAgent, window, cx)),
                    )
                    .child("AI 요청")
                    .when(!compact, |v| {
                        v.child(
                            div()
                                .text_xs()
                                .text_color(tokens.muted)
                                .child(format!("{MODIFIER_KEY}+K")),
                        )
                    })
                    .into_any_element(),
            })
            .when(!compact, |v| {
                v.child(shortcut("compile-keys", "B", palette).mr_2())
            })
            .child(
                ButtonVariant::Primary
                    .apply(Button::new("compile"), palette)
                    .accessibility_label("컴파일")
                    .disabled(self.compiling)
                    .px_4()
                    .font_weight(FontWeight::MEDIUM)
                    .on_click(cx.listener(|this, _, window, cx| this.compile(&Compile, window, cx)))
                    .child(if self.compiling {
                        "컴파일 중…"
                    } else {
                        "컴파일"
                    }),
            )
    }

    fn render_files(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let tokens = self.tokens;
        let palette = self.palette();
        let root = self.project_root.as_ref()?;
        if self.files.len() < 2 {
            return None;
        }
        let current = self.document.path.as_deref();
        let rows = self.files.iter().enumerate().map(|(index, file)| {
            let path = root.join(file);
            let selected = current.is_some_and(|current| same_path(current, &path));
            let is_main = self
                .main
                .as_deref()
                .is_some_and(|main| same_path(main, &path));
            // Nested files keep their folder, so copies such as `exported/manuscript.md`
            // are not mistaken for the manuscript.
            let name = file
                .components()
                .map(|part| part.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            ButtonVariant::Ghost
                .apply(Button::new(("file", index)), palette)
                .accessibility_label(file.display().to_string())
                .current(selected)
                .w_full()
                .h(px(28.))
                .flex_none()
                .gap_2()
                .pl(px(10.))
                .pr_2()
                .justify_start()
                .text_color(if selected { tokens.accent } else { tokens.ink })
                .when(selected, |this| this.bg(palette.highlight))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_at(path.clone(), None, window, cx)
                }))
                .child(div().min_w_0().truncate().child(name))
                .when(is_main, |this| {
                    this.child(
                        div()
                            .flex_none()
                            .px_1()
                            .rounded_sm()
                            .text_xs()
                            .text_color(tokens.accent)
                            .bg(palette.highlight)
                            .child("기본"),
                    )
                })
        });
        Some(
            div()
                .id("files")
                .role(Role::Navigation)
                .aria_label("프로젝트 파일")
                .flex_none()
                .max_h(px(220.))
                .p_1()
                .flex()
                .flex_col()
                .overflow_y_scroll()
                .border_b_1()
                .border_color(tokens.border)
                .children(rows)
                .into_any_element(),
        )
    }

    fn render_outline(&self, cx: &Context<Self>) -> AnyElement {
        let tokens = self.tokens;
        let palette = self.palette();
        let cursor_line = self.editor.read(cx).cursor_position().line as usize;
        // The section containing the cursor is the last heading at or above it.
        let current = self
            .outline
            .iter()
            .rposition(|heading| heading.line <= cursor_line);
        // Indent relative to the document's top heading level.
        let top = self
            .outline
            .iter()
            .map(|heading| heading.level)
            .min()
            .unwrap_or(0);
        let headings = self.outline.iter().enumerate().map(|(index, heading)| {
            let line = heading.line;
            let depth = heading.level - top;
            let selected = current == Some(index);
            let item = ButtonVariant::Ghost
                .apply(Button::new(("heading", index)), palette)
                .accessibility_label(heading.title.clone())
                .current(selected)
                .w_full()
                .h(px(30.))
                .flex_none()
                .px_2()
                .justify_start()
                .text_color(if selected {
                    tokens.accent
                } else if depth == 0 {
                    tokens.ink
                } else {
                    tokens.muted
                })
                .when(selected, |this| {
                    this.bg(palette.highlight).font_weight(FontWeight::MEDIUM)
                })
                .on_click(cx.listener(move |this, _, window, cx| this.jump_to(line, window, cx)))
                .child(div().truncate().child(heading.title.clone()));
            (line, item.into_any_element())
        });
        // Included files appear where the document pulls them in.
        let base = self
            .document
            .path
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf);
        let links = self
            .includes
            .iter()
            .enumerate()
            .filter_map(|(index, include)| {
                let path = base.as_ref()?.join(&include.target);
                let label = format!("↳ {}", include.target.display());
                let item = ButtonVariant::Ghost
                    .apply(Button::new(("include", index)), palette)
                    .accessibility_label(format!("{} 열기", include.target.display()))
                    .w_full()
                    .h(px(28.))
                    .flex_none()
                    .px_2()
                    .justify_start()
                    .text_xs()
                    .text_color(tokens.accent)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_at(path.clone(), None, window, cx)
                    }))
                    .child(div().truncate().child(label));
                Some((include.line, item.into_any_element()))
            });
        let mut entries: Vec<(usize, AnyElement)> = headings.chain(links).collect();
        entries.sort_by_key(|(line, _)| *line);
        let outline = if entries.is_empty() {
            div()
                .p_3()
                .text_sm()
                .text_color(tokens.muted)
                .child("\\section을 쓰면 여기에 목차가 생깁니다.")
                .into_any_element()
        } else {
            div()
                .id("outline")
                .role(Role::Navigation)
                .aria_label("목차")
                .flex_1()
                .min_h_0()
                .p_1()
                .flex()
                .flex_col()
                .overflow_y_scroll()
                .children(entries.into_iter().map(|(_, item)| item))
                .into_any_element()
        };
        let body = div()
            .size_full()
            .flex()
            .flex_col()
            .children(self.render_files(cx))
            .child(outline)
            .into_any_element();
        let title = if self.files.len() < 2 {
            "목차"
        } else {
            "파일 · 목차"
        };
        pane(tokens, title, None, body)
    }

    fn render_editor(&self, window: &Window, cx: &Context<Self>) -> AnyElement {
        let tokens = self.tokens;
        let position = self.editor.read(cx).cursor_position();
        let extra = div()
            .ml_auto()
            .flex()
            .gap_2()
            .items_center()
            .child(self.find_button(cx))
            .text_xs()
            .text_color(tokens.muted)
            .child(format!(
                "{}줄 {}칸",
                position.line + 1,
                position.character + 1
            ))
            .into_any_element();
        let body = div()
            .size_full()
            .flex()
            .flex_col()
            .on_action(
                cx.listener(|this, _: &Search, window, cx| this.open_search(false, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &Replace, window, cx| this.open_search(true, window, cx)),
            )
            .on_action(cx.listener(|this, _: &Escape, window, cx| {
                if this.search.is_some() {
                    this.close_search(window, cx);
                } else {
                    cx.propagate();
                }
            }))
            .bg(tokens.surface)
            .children(self.render_search(window, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .pr_2()
                    .font_family(EDITOR_FONT)
                    .text_size(px(14.5))
                    .child(self.editor.clone()),
            )
            .into_any_element();
        pane(tokens, "원고", Some(extra), body)
    }
}

impl Workspace {
    /// Only research drafts have a checked starting text for revision review.
    fn render_right(&self, cx: &Context<Self>) -> AnyElement {
        let tokens = self.tokens;
        let palette = Palette {
            control_height: gpui::rems(1.5),
            font_size: gpui::rems(0.8125),
            ..tokens.palette()
        };
        let tab = |id: &'static str, label: &'static str, pane: RightPane| {
            let variant = if self.right == pane {
                ButtonVariant::Secondary
            } else {
                ButtonVariant::Ghost
            };
            variant
                .apply(Button::new(id), palette)
                .accessibility_label(format!("{label} 보기"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.right = pane;
                    cx.notify();
                }))
                .child(label)
        };
        let body: AnyElement = match (self.right, &self.revision) {
            (RightPane::Checks, _) => self.checks.clone().into_any_element(),
            (RightPane::Revision, Some(comparison)) => {
                comparison.render(tokens, self.can_resume_draft(cx), cx)
            }
            _ => self.preview.clone().into_any_element(),
        };
        tokens
            .panel()
            .size_full()
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_none()
                    .flex()
                    .gap_1()
                    .px_2()
                    .py_1()
                    .border_b_1()
                    .border_color(tokens.border)
                    .child(tab("tab-pdf", "PDF", RightPane::Preview))
                    .child(tab("tab-checks", "검사", RightPane::Checks))
                    .when(self.revision.is_some(), |bar| {
                        bar.child(tab("tab-revision", "검산본 대조", RightPane::Revision))
                    }),
            )
            .child(div().flex_1().min_h_0().child(body))
            .into_any_element()
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = self.tokens;
        let palette = self.palette();
        div()
            .id("workspace")
            .key_context("Workspace")
            .on_action(cx.listener(Self::open))
            .on_action(cx.listener(Self::save_action))
            .on_action(cx.listener(Self::save_as_action))
            .on_action(cx.listener(Self::compile))
            .on_action(cx.listener(Self::open_folder))
            .on_action(cx.listener(Self::new_paper))
            .on_action(cx.listener(Self::ask_agent))
            .on_action(cx.listener(|this, _: &ZoomIn, _, cx| {
                this.preview.update(cx, |preview, cx| preview.zoom_in(cx))
            }))
            .on_action(cx.listener(|this, _: &ZoomOut, _, cx| {
                this.preview.update(cx, |preview, cx| preview.zoom_out(cx))
            }))
            .on_action(cx.listener(|this, _: &ZoomToFit, _, cx| {
                this.preview
                    .update(cx, |preview, cx| preview.zoom_to_fit(cx))
            }))
            .size_full()
            .flex()
            .flex_col()
            .bg(tokens.canvas)
            .text_color(tokens.ink)
            .text_size(px(14.))
            .font_family(tokens.font)
            .child(self.render_toolbar(window, cx))
            .child(
                Resizable::new("panes", &self.panes)
                    .flex_1()
                    .min_h_0()
                    .p_2()
                    .panel(self.render_outline(cx))
                    .handle(move |index, handle| {
                        handle
                            .accessibility_label(if index == 0 {
                                "목차 너비"
                            } else {
                                "편집기와 미리보기 너비"
                            })
                            .w(px(8.))
                            .rounded_sm()
                            .hover(|style| style.bg(palette.highlight))
                            .focus_visible(|style| style.bg(palette.highlight))
                    })
                    .panel(self.render_editor(window, cx))
                    .panel(self.render_right(cx)),
            )
            .child(self.assistant.clone())
            .child(self.drafts.clone())
            .child(self.render_discard_dialog(cx))
    }
}
