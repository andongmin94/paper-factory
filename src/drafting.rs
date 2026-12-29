//! "New paper": asks the author's agent to draft an article from a GitHub
//! repository with the latest Think Tank, then opens the result.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use gpui::{
    AppContext as _, Context, Entity, EventEmitter, Focusable as _, FontWeight,
    InteractiveElement as _, IntoElement, ParentElement as _, PathPromptOptions, Render, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _, px,
};
use gpui_deck::{
    Button, Dialog, DialogBackdrop, DialogClose, DialogDescription, DialogPopup, DialogState,
    DialogTitle, Input, InputAccessibility, InputState,
};

use crate::{
    agent::{self, Cancel, Engine},
    toolchain,
    ui::{Palette, preset::Tokens, recipes::ButtonVariant},
};

pub enum DraftEvent {
    /// A draft finished; open its article folder.
    Open(PathBuf),
}

struct Running {
    started: Instant,
    article: PathBuf,
    engine: &'static str,
    cancel: Cancel,
}

pub struct DraftWizard {
    tokens: Tokens,
    dialog: Entity<DialogState>,
    result_dialog: Entity<DialogState>,
    repository: Entity<InputState>,
    venue: Entity<InputState>,
    parent: PathBuf,
    engines: Vec<Engine>,
    engine: usize,
    running: Option<Running>,
    result: Option<(bool, SharedString)>,
}

impl EventEmitter<DraftEvent> for DraftWizard {}

impl DraftWizard {
    pub fn new(tokens: Tokens, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let repository = cx.new(|cx| {
            let mut state =
                InputState::new(window, cx).placeholder("https://github.com/owner/repository");
            state.set_accessibility(
                InputAccessibility::new(Some(Role::TextInput))
                    .with_label(Some("GitHub 저장소 주소".into())),
            );
            state.set_editor_style(tokens.editor_style());
            state
        });
        let venue = cx.new(|cx| {
            let mut state = InputState::new(window, cx)
                .placeholder("투고처 (비우면 세 곳을 비교해 고름, 예: IEEE Software)");
            state.set_accessibility(
                InputAccessibility::new(Some(Role::TextInput)).with_label(Some("투고처".into())),
            );
            state.set_editor_style(tokens.editor_style());
            state
        });
        let focus = repository.focus_handle(cx);
        let dialog = cx.new(|cx| DialogState::new(cx).with_initial_focus(&focus));
        let result_dialog = cx.new(DialogState::new);
        cx.observe(&dialog, |_, _, cx| cx.notify()).detach();
        cx.observe(&result_dialog, |_, _, cx| cx.notify()).detach();
        cx.observe(&repository, |_, _, cx| cx.notify()).detach();
        let parent = std::env::home_dir()
            .map(|home| home.join("Documents").join("Paper Factory"))
            .unwrap_or_default();
        Self {
            tokens,
            dialog,
            result_dialog,
            repository,
            venue,
            parent,
            engines: Vec::new(),
            engine: 0,
            running: None,
            result: None,
        }
    }

    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.running.is_some() {
            return;
        }
        agent::refresh_engines(&mut self.engines, &mut self.engine);
        self.dialog.update(cx, |dialog, cx| dialog.open(window, cx));
    }

    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        if let Some(running) = &self.running {
            running.cancel.cancel();
        }
        cx.notify();
    }

    /// The toolbar's progress line while a draft is being written.
    pub fn running_label(&self) -> Option<SharedString> {
        let running = self.running.as_ref()?;
        let minutes = running.started.elapsed().as_secs() / 60;
        Some(
            format!(
                "{} 준비·초안 작성 중 · {} · {minutes}분",
                running.engine,
                stage(&running.article)
            )
            .into(),
        )
    }

    fn choose_parent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("논문 폴더를 만들 곳".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = chosen.await
                && let Some(parent) = paths.into_iter().next()
            {
                this.update(cx, |this, cx| {
                    this.parent = parent;
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let url = self.repository.read(cx).value().trim().to_owned();
        let venue = self.venue.read(cx).value().trim().to_owned();
        let Some(name) = repository_name(&url) else {
            return;
        };
        let Some(engine) = self.engines.get(self.engine).copied() else {
            return;
        };
        let article = unique_folder(&self.parent, &format!("{name}-paper"));
        if let Err(error) = std::fs::create_dir_all(&article) {
            self.finish(
                false,
                format!("논문 폴더를 만들지 못했습니다: {error}"),
                window,
                cx,
            );
            return;
        }
        self.dialog
            .update(cx, |dialog, cx| dialog.close(window, cx));
        let cancel = Cancel::default();
        self.running = Some(Running {
            started: Instant::now(),
            article: article.clone(),
            engine: engine.name(),
            cancel: cancel.clone(),
        });
        cx.notify();
        // Refresh the elapsed time and file count while the agent works.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(5)).await;
                let running = this
                    .update(cx, |this, cx| {
                        cx.notify();
                        this.running.is_some()
                    })
                    .unwrap_or(false);
                if !running {
                    break;
                }
            }
        })
        .detach();
        cx.spawn_in(window, async move |this, cx| {
            let folder = article.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    let tools = toolchain::prepare()?;
                    let summary = agent::draft(&engine, &tools, &url, &venue, &folder, &cancel)?;
                    // The agent can stop early and still exit successfully.
                    anyhow::ensure!(
                        agent::has_manuscript(&folder),
                        "{}가 원고를 만들지 않고 끝났습니다.\n\n{summary}",
                        engine.name()
                    );
                    anyhow::Ok(format!(
                        "Think Tank {} · {} · {}\n{}\n\n{summary}",
                        tools.skill.short_commit(),
                        tools.version,
                        engine.name(),
                        folder.display()
                    ))
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                this.running = None;
                match result {
                    Ok(summary) => {
                        cx.emit(DraftEvent::Open(article));
                        this.finish(true, summary, window, cx);
                    }
                    // An empty folder from a run that never started is removed.
                    Err(error) if std::fs::remove_dir(&article).is_ok() => {
                        this.finish(false, format!("{error:#}"), window, cx)
                    }
                    Err(error) => this.finish(
                        false,
                        format!("{error:#}\n\n작업 폴더: {}", article.display()),
                        window,
                        cx,
                    ),
                }
            })
            .ok();
        })
        .detach();
    }

    fn finish(&mut self, ok: bool, text: String, window: &mut Window, cx: &mut Context<Self>) {
        self.result = Some((ok, text.into()));
        self.result_dialog
            .update(cx, |dialog, cx| dialog.open(window, cx));
        cx.notify();
    }

    fn palette(&self) -> Palette {
        Palette {
            control_height: gpui::rems(2.125),
            font_size: gpui::rems(0.875),
            ..self.tokens.palette()
        }
    }

    fn popup(&self, width: f32) -> DialogPopup {
        let tokens = self.tokens;
        DialogPopup::new()
            .w(px(width))
            .max_h(px(720.))
            .p_6()
            .flex()
            .flex_col()
            .gap_3()
            .rounded(tokens.radius)
            .bg(tokens.surface)
            .border_1()
            .border_color(tokens.border)
            .text_color(tokens.ink)
            .font_family(tokens.font)
            .shadow_lg()
    }

    fn render_request(&self, cx: &Context<Self>) -> impl IntoElement {
        let tokens = self.tokens;
        let palette = self.palette();
        let url = self.repository.read(cx).value();
        let name = repository_name(url.trim());
        let target = name
            .as_deref()
            .map(|name| unique_folder(&self.parent, &format!("{name}-paper")));
        let engines = self.engines.iter().enumerate().map(|(index, engine)| {
            let selected = index == self.engine;
            if selected {
                ButtonVariant::Secondary
            } else {
                ButtonVariant::Ghost
            }
            .apply(Button::new(("draft-engine", index)), palette)
            .accessibility_label(engine.name())
            .current(selected)
            .when(selected, |this| this.text_color(tokens.accent))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.engine = index;
                cx.notify();
            }))
            .child(engine.name())
        });
        let popup = self
            .popup(600.)
            .child(
                DialogTitle::new()
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("저장소로 새 논문 쓰기"),
            )
            .child(
                DialogDescription::new()
                    .text_sm()
                    .text_color(tokens.muted)
                    .child(
                        "선택한 AI의 CLI와 Git·uv·Python이 없으면 앱 전용 폴더에 설치합니다. 첫 로그인은 직접 진행합니다. Think Tank로 저장소를 읽고, 투고처를 정하지 않으면 학술지 세 곳을 비교해 고른 뒤, 영문 초안과 근거 기록을 새 폴더에 씁니다. 독립 검토 한 번과 수정 한 번까지 하고 멈춥니다. 30~60분이 걸리고 AI 사용량이 많습니다. 저장소 코드는 실행하지 않습니다.",
                    ),
            )
            .child(
                div()
                    .h(px(40.))
                    .px_3()
                    .flex()
                    .items_center()
                    .rounded(tokens.radius)
                    .border_1()
                    .border_color(tokens.border)
                    .bg(tokens.field)
                    .child(div().flex_1().child(Input::new(&self.repository))),
            )
            .child(
                div()
                    .h(px(40.))
                    .px_3()
                    .flex()
                    .items_center()
                    .rounded(tokens.radius)
                    .border_1()
                    .border_color(tokens.border)
                    .bg(tokens.field)
                    .child(div().flex_1().child(Input::new(&self.venue))),
            )
            .child(
                div().flex().items_center().gap_1().children(
                    [("kace", "컴퓨터교육학회논문지 · 영문"), ("ieee-tlt", "IEEE TLT")]
                        .into_iter().enumerate().map(|(i, (id, label))| {
                            ButtonVariant::Secondary
                                .apply(Button::new(("education-venue", i)), palette)
                                .accessibility_label(label)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.venue.update(cx, |input, cx| input.set_value(id, window, cx));
                                }))
                                .child(label)
                        })
                ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_sm()
                    .child(div().text_color(tokens.muted).child("만들 폴더"))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(target.map_or_else(
                                || "저장소 주소를 넣으면 표시됩니다".to_owned(),
                                |path| path.display().to_string(),
                            )),
                    )
                    .child(
                        ButtonVariant::Ghost
                            .apply(Button::new("draft-parent"), palette)
                            .accessibility_label("논문 폴더를 만들 곳 바꾸기")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.choose_parent(window, cx)
                            }))
                            .child("위치 바꾸기"),
                    ),
            )
            .when(self.engines.len() > 1, |this| {
                this.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(
                            div()
                                .text_sm()
                                .text_color(tokens.muted)
                                .mr_1()
                                .child("쓸 AI"),
                        )
                        .children(engines),
                )
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(DialogClose::new(&self.dialog).trigger(|button| {
                        ButtonVariant::Ghost
                            .apply(button, palette)
                            .accessibility_label("취소")
                            .child("취소")
                    }))
                    .child(
                        ButtonVariant::Primary
                            .apply(Button::new("draft-start"), palette)
                            .accessibility_label("초안 쓰기 시작")
                            .disabled(name.is_none() || self.engines.is_empty())
                            .on_click(cx.listener(|this, _, window, cx| this.start(window, cx)))
                            .child("초안 쓰기 시작"),
                    ),
            );
        Dialog::new(&self.dialog)
            .accessibility_label("저장소로 새 논문 쓰기")
            .backdrop(backdrop())
            .popup(popup)
    }

    fn render_result(&self) -> impl IntoElement {
        let tokens = self.tokens;
        let palette = self.palette();
        let (ok, text) = self
            .result
            .clone()
            .unwrap_or((true, SharedString::default()));
        let popup = self
            .popup(760.)
            .child(
                DialogTitle::new()
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(if ok {
                        "초안을 만들었습니다"
                    } else {
                        "초안을 만들지 못했습니다"
                    }),
            )
            .child(
                div()
                    .id("draft-result")
                    .max_h(px(520.))
                    .overflow_y_scroll()
                    .p_3()
                    .rounded(tokens.radius)
                    .border_1()
                    .border_color(tokens.border)
                    .bg(tokens.canvas)
                    .text_sm()
                    .when(!ok, |this| this.text_color(palette.error))
                    .child(text),
            )
            .child(div().flex().justify_end().child(
                DialogClose::new(&self.result_dialog).trigger(|button| {
                    ButtonVariant::Outline
                        .apply(button, palette)
                        .accessibility_label("닫기")
                        .child("닫기")
                }),
            ));
        Dialog::new(&self.result_dialog)
            .accessibility_label("초안 작성 결과")
            .backdrop(backdrop())
            .popup(popup)
    }
}

fn backdrop() -> DialogBackdrop {
    DialogBackdrop::new()
        .absolute()
        .inset_0()
        .bg(gpui::black())
        .opacity(0.35)
}

/// `owner/repository` from a GitHub address, as the repository name.
fn repository_name(url: &str) -> Option<String> {
    let rest = url
        .strip_prefix("https://github.com/")
        .or_else(|| url.strip_prefix("http://github.com/"))
        .or_else(|| url.strip_prefix("github.com/"))?;
    let mut parts = rest
        .trim_end_matches('/')
        .trim_end_matches(".git")
        .split('/');
    let owner = parts.next().filter(|part| !part.is_empty())?;
    let name = parts.next().filter(|part| !part.is_empty())?;
    let valid = |part: &str| {
        part.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    (valid(owner) && valid(name) && parts.next().is_none()).then(|| name.to_owned())
}

/// `parent/name`, or `parent/name-2` and so on when it already exists.
fn unique_folder(parent: &Path, name: &str) -> PathBuf {
    let first = parent.join(name);
    if !first.exists() {
        return first;
    }
    (2..)
        .map(|index| parent.join(format!("{name}-{index}")))
        .find(|path| !path.exists())
        .unwrap_or(first)
}

/// How far a draft has come, from the files the task asks the agent to keep.
fn stage(article: &Path) -> &'static str {
    if agent::bundle_dir(article).is_dir() {
        "제출 묶음"
    } else if article.join("review").join("review.md").is_file() {
        "검토 반영"
    } else if article.join("paper.md").is_file() || article.join("paper.tex").is_file() {
        "원고 작성·검토"
    } else if article.join("venue-selection.md").is_file() {
        "원고 작성"
    } else {
        "저장소 읽기·투고처 비교"
    }
}

impl Render for DraftWizard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .child(self.render_request(cx))
            .child(self.render_result())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_repository_names_from_github_addresses() {
        assert_eq!(
            repository_name("https://github.com/andongmin94/think-tank"),
            Some("think-tank".into())
        );
        assert_eq!(
            repository_name("https://github.com/owner/repo.git/"),
            Some("repo".into())
        );
        assert_eq!(repository_name("https://gitlab.com/owner/repo"), None);
        assert_eq!(repository_name("https://github.com/owner"), None);
        assert_eq!(
            repository_name("https://github.com/owner/repo/tree/main"),
            None
        );
        assert_eq!(repository_name("https://github.com/own er/repo"), None);
    }

    #[test]
    fn reads_the_stage_from_the_files_written_so_far() {
        let parent = std::env::temp_dir().join(format!("pf-stage-{}", std::process::id()));
        let article = parent.join("demo-paper");
        std::fs::create_dir_all(article.join("review")).unwrap();
        assert_eq!(stage(&article), "저장소 읽기·투고처 비교");
        std::fs::write(article.join("venue-selection.md"), "").unwrap();
        assert_eq!(stage(&article), "원고 작성");
        std::fs::write(article.join("paper.md"), "").unwrap();
        assert_eq!(stage(&article), "원고 작성·검토");
        std::fs::write(article.join("review").join("review.md"), "").unwrap();
        assert_eq!(stage(&article), "검토 반영");
        std::fs::create_dir_all(agent::bundle_dir(&article)).unwrap();
        assert_eq!(stage(&article), "제출 묶음");
        std::fs::remove_dir_all(&parent).unwrap();
    }
}
