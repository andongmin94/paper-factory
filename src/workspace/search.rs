//! Literal search in the active editor only. GPUI Deck owns matching, UTF-8
//! selections, replacements and undo. No files are written by these commands.
use super::*;
use gpui::{Div, Focusable as _, MouseButton};
use gpui_deck::{Input, InputState};

pub(super) struct Bar {
    query: Entity<InputState>,
    replacement: Entity<InputState>,
    replace: bool,
    _events: [Subscription; 2],
}

fn select_match(editor: &mut EditorState, cx: &mut Context<EditorState>) {
    let matches = &editor.search_session().matcher;
    if let Some(index) = matches.current() {
        editor.set_selected_range(matches.matched_ranges()[index].clone(), cx);
    }
}

/// Exercise real editor shortcuts and undo without opening a visible window.
#[cfg(all(test, windows))]
#[test]
fn search_and_replace_in_manuscript() {
    use anyhow::{Context as _, Result, ensure};
    use gpui::{AsyncApp, Keystroke, WindowBounds, WindowOptions, size};
    use gpui_deck::Root;
    use std::{cell::RefCell, rc::Rc};
    const ORIGINAL: &str = "첫 원고 🔭 E e E\n반지름과 에너지\n반지름 반지름";
    let outcome = Rc::new(RefCell::new(None));
    let result = outcome.clone();
    gpui_platform::application().run(move |cx| {
        gpui_deck::init(cx);
        crate::ui::preset::register_fonts(cx);
        let tokens = crate::ui::preset::selected().tokens(false);
        let mut entity = None;
        let handle = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::centered(size(px(1200.), px(730.)), cx)),
                show: false,
                focus: false,
                ..Default::default()
            },
            |window, cx| {
                let view = cx.new(|cx| Workspace::new(Manuscript::File(None), tokens, window, cx));
                view.read(cx)
                    .editor
                    .clone()
                    .update(cx, |editor, cx| editor.set_value(ORIGINAL, window, cx));
                entity = Some(view.clone());
                cx.new(|cx| Root::new(view, window, cx).font_family(tokens.font))
            },
        );
        cx.spawn(async move |cx| {
            let run = || -> Result<()> {
                let w: gpui::AnyWindowHandle = handle?.into();
                let view = entity.context("workspace")?;
                let title = format!("Paper Factory search test {}", std::process::id());
                let scale = w.update(cx, |_, win, _| {
                    win.set_window_title(&title);
                    win.scale_factor()
                })?;
                let hidden = crate::test_window::HiddenHandle::find(&title)?;
                hidden.size(scale, 1200., 730.)?;
                w.update(cx, |_, win, cx| {
                    win.draw(cx).clear(cx);
                    view.read(cx)
                        .editor
                        .clone()
                        .update(cx, |editor, cx| editor.focus(win, cx));
                })?;
                let key = |cx: &mut AsyncApp, key: &'static str| {
                    w.update(cx, |_, win, cx| {
                        win.draw(cx).clear(cx);
                        win.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx);
                    })
                };
                let field = |cx: &mut AsyncApp, replace: bool, value: &'static str| -> Result<()> {
                    let input = cx
                        .read_entity(&view, |v, _| {
                            v.search.as_ref().map(|bar| {
                                if replace {
                                    bar.replacement.clone()
                                } else {
                                    bar.query.clone()
                                }
                            })
                        })
                        .context("find panel did not open")?;
                    w.update(cx, |_, win, cx| {
                        input.update(cx, |field, cx| {
                            field.focus(win, cx);
                            field.select_all(win, cx);
                            field.replace(value, win, cx);
                        });
                    })
                };
                let state = |cx: &AsyncApp| {
                    cx.read_entity(&view, |v, cx| {
                        let editor = v.editor.read(cx);
                        (
                            editor.search_session().matcher.label(),
                            editor.value().to_string(),
                            v.dirty,
                        )
                    })
                };
                key(cx, "ctrl-f")?;
                field(cx, false, "E")?;
                ensure!(state(cx).0 == "1/2", "case: {:?}", state(cx));
                field(cx, false, "없는 낱말")?;
                key(cx, "ctrl-h")?;
                field(cx, true, "거리")?;
                key(cx, "enter")?;
                ensure!(
                    state(cx) == ("0/0".into(), ORIGINAL.into(), false),
                    "no match: {:?}",
                    state(cx)
                );
                key(cx, "ctrl-f")?;
                field(cx, false, "반지름")?;
                ensure!(
                    state(cx) == ("1/3".into(), ORIGINAL.into(), false),
                    "find: {:?}",
                    state(cx)
                );
                key(cx, "shift-enter")?;
                ensure!(state(cx).0 == "3/3", "previous: {:?}", state(cx));
                key(cx, "enter")?;
                ensure!(state(cx).0 == "1/3", "next: {:?}", state(cx));
                key(cx, "ctrl-h")?;
                ensure!(cx.read_entity(&view, |v, _| v.search.as_ref().is_some_and(|s| s.replace)));
                field(cx, true, "거리")?;
                key(cx, "enter")?;
                let first = ORIGINAL.replacen("반지름", "거리", 1);
                ensure!(
                    state(cx).1 == first && state(cx).2,
                    "replace: {:?}",
                    state(cx)
                );
                w.update(cx, |_, win, cx| {
                    view.update(cx, |v, cx| v.replace_matches(true, win, cx));
                })?;
                ensure!(
                    state(cx).1 == ORIGINAL.replace("반지름", "거리"),
                    "all: {:?}",
                    state(cx)
                );
                key(cx, "escape")?;
                ensure!(cx.read_entity(&view, |v, _| v.search.is_none()));
                key(cx, "ctrl-z")?;
                ensure!(state(cx).1 == first, "undo all: {:?}", state(cx));
                key(cx, "ctrl-z")?;
                ensure!(state(cx).1 == ORIGINAL, "undo: {:?}", state(cx));
                ensure!(!hidden.is_visible());
                Ok(())
            };
            *result.borrow_mut() = Some(run());
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    outcome
        .borrow_mut()
        .take()
        .expect("window closed early")
        .unwrap();
}

impl Workspace {
    pub(super) fn open_search(
        &mut self,
        replace: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let selected = if self.search.is_none() || self.editor.focus_handle(cx).is_focused(window) {
            self.editor.read(cx).selected_text().to_string()
        } else {
            String::new()
        };
        if self.search.is_none() {
            let mut field = |label: &'static str| {
                cx.new(|cx| {
                    let mut state = InputState::new(window, cx).placeholder(label);
                    state.set_accessibility(
                        InputAccessibility::new(Some(Role::TextInput))
                            .with_label(Some(label.into())),
                    );
                    state.set_editor_style(self.tokens.editor_style());
                    state
                })
            };
            let query = field("찾을 내용");
            let replacement = field("바꿀 내용");
            let events = [
                cx.subscribe_in(&query, window, |this, _, event, _, cx| match event {
                    InputEvent::Change => this.update_query(cx),
                    InputEvent::PressEnter { shift, .. } => this.find_next(*shift, cx),
                    InputEvent::Focus | InputEvent::Blur => cx.notify(),
                }),
                cx.subscribe_in(
                    &replacement,
                    window,
                    |this, _, event, window, cx| match event {
                        InputEvent::PressEnter { .. } => this.replace_matches(false, window, cx),
                        _ => cx.notify(),
                    },
                ),
            ];
            self.search = Some(Bar {
                query,
                replacement,
                replace,
                _events: events,
            });
        }
        let bar = self.search.as_mut().unwrap();
        bar.replace = replace;
        let query = bar.query.clone();
        let prior = self.editor.read(cx).search_session().query.clone();
        let value = if selected.is_empty() || selected.contains(['\n', '\r']) {
            prior
        } else {
            selected
        };
        query.update(cx, |input, cx| {
            if input.value().as_ref() != value {
                input.set_value(value, window, cx);
            }
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        self.update_query(cx);
        cx.notify();
    }

    pub(super) fn close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search = None;
        self.editor.update(cx, |editor, cx| {
            editor.close_search(cx);
            editor.focus(window, cx);
        });
        cx.notify();
    }

    fn update_query(&mut self, cx: &mut Context<Self>) {
        let Some(bar) = &self.search else { return };
        let query = bar.query.read(cx).value().to_string();
        self.editor.update(cx, |editor, cx| {
            // The case of a variable or a TeX command can change its meaning.
            editor.set_search_query(query, false, cx);
            select_match(editor, cx);
        });
    }

    fn find_next(&mut self, previous: bool, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, cx| {
            let range = if previous {
                editor.previous_search_match(cx)
            } else {
                editor.next_search_match(cx)
            };
            if let Some(range) = range {
                editor.set_selected_range(range, cx);
            }
        });
    }

    fn replace_matches(&mut self, all: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bar) = self.search.as_ref().filter(|bar| bar.replace) else {
            return;
        };
        let replacement = bar.replacement.read(cx).value();
        self.editor.update(cx, |editor, cx| {
            if all {
                editor.replace_all_search_matches(&replacement, window, cx);
            } else {
                editor.replace_current_search_match(&replacement, window, cx);
            }
            select_match(editor, cx);
        });
    }

    fn search_button(&self, id: &'static str, text: &'static str) -> Button {
        let palette = Palette {
            control_height: gpui::rems(1.625),
            font_size: gpui::rems(0.8125),
            ..self.tokens.palette()
        };
        ButtonVariant::Ghost
            .apply(Button::new(id), palette)
            .accessibility_label(text)
            .flex_none()
            .px_1()
            .child(text)
    }

    pub(super) fn find_button(&self, cx: &Context<Self>) -> Button {
        self.search_button("find", "찾기")
            .on_click(cx.listener(|this, _, window, cx| {
                this.open_search(false, window, cx);
            }))
    }

    pub(super) fn render_search(&self, window: &Window, cx: &Context<Self>) -> Option<Div> {
        let bar = self.search.as_ref()?;
        let t = self.tokens;
        let matcher = &self.editor.read(cx).search_session().matcher;
        let empty = matcher.is_empty();
        let field = |input: &Entity<InputState>| {
            let focus = input.focus_handle(cx);
            div()
                .flex_1()
                .min_w(px(70.))
                .h(px(30.))
                .px_2()
                .flex()
                .items_center()
                .rounded(t.radius)
                .bg(t.field)
                .border_1()
                .border_color(if focus.is_focused(window) {
                    t.accent
                } else {
                    t.border
                })
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    focus.focus(window, cx)
                })
                .child(div().min_w_0().flex_1().child(Input::new(input)))
        };
        let row = || div().flex().flex_wrap().items_center().gap_1();
        let label = if empty && !bar.query.read(cx).value().is_empty() {
            "일치 없음".to_owned()
        } else {
            matcher.label()
        };
        let controls = row()
            .child(field(&bar.query))
            .child(div().text_xs().text_color(t.muted).child(label))
            .child(
                self.search_button("find-prev", "이전")
                    .disabled(empty)
                    .on_click(cx.listener(|this, _, _, cx| this.find_next(true, cx))),
            )
            .child(
                self.search_button("find-next", "다음")
                    .disabled(empty)
                    .on_click(cx.listener(|this, _, _, cx| this.find_next(false, cx))),
            )
            .child(
                self.search_button("find-toggle", if bar.replace { "접기" } else { "바꾸기" })
                    .on_click(cx.listener(|this, _, window, cx| {
                        if let Some(bar) = &mut this.search {
                            bar.replace = !bar.replace;
                            let input = if bar.replace {
                                &bar.replacement
                            } else {
                                &bar.query
                            };
                            input.update(cx, |input, cx| input.focus(window, cx));
                            cx.notify();
                        }
                    })),
            )
            .child(
                self.search_button("find-close", "닫기")
                    .on_click(cx.listener(|this, _, window, cx| this.close_search(window, cx))),
            );
        Some(
            div()
                .flex_none()
                .flex()
                .flex_col()
                .gap_1()
                .p_2()
                .border_b_1()
                .border_color(t.border)
                .child(controls)
                .when(bar.replace, |v| {
                    v.child(
                        row()
                            .child(field(&bar.replacement))
                            .child(
                                self.search_button("replace-one", "하나 바꾸기")
                                    .disabled(empty)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.replace_matches(false, window, cx)
                                    })),
                            )
                            .child(
                                self.search_button("replace-all", "모두 바꾸기")
                                    .disabled(empty)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.replace_matches(true, window, cx)
                                    })),
                            ),
                    )
                }),
        )
    }
}
