//! Size our hidden Windows test windows without activating them or stealing focus.
use anyhow::{Result, ensure};

#[link(name = "user32")]
unsafe extern "system" {
    fn FindWindowW(class: *const u16, title: *const u16) -> isize;
    fn IsWindowVisible(window: isize) -> i32;
    fn SetWindowPos(
        window: isize,
        after: isize,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        flags: u32,
    ) -> i32;
}

pub struct HiddenHandle(isize);

impl HiddenHandle {
    pub fn find(title: &str) -> Result<Self> {
        let wide: Vec<u16> = title.encode_utf16().chain([0]).collect();
        // SAFETY: the title ends with zero and outlives the call.
        let handle = unsafe { FindWindowW(std::ptr::null(), wide.as_ptr()) };
        ensure!(handle != 0, "the hidden window was not created");
        let found = Self(handle);
        ensure!(!found.is_visible(), "the test window must be hidden");
        Ok(found)
    }

    pub fn size(&self, scale: f32, width: f32, height: f32) -> Result<()> {
        const KEEP_PLACE_ORDER_AND_FOCUS: u32 = 0x2 | 0x4 | 0x10;
        let [w, h] = [width, height].map(|length| (length * scale) as i32);
        // SAFETY: this test window is still open.
        let sized = unsafe { SetWindowPos(self.0, 0, 0, 0, w, h, KEEP_PLACE_ORDER_AND_FOCUS) };
        ensure!(sized != 0, "the hidden window was not resized");
        Ok(())
    }

    pub fn is_visible(&self) -> bool {
        // SAFETY: the function only reads the state of a window handle.
        unsafe { IsWindowVisible(self.0) != 0 }
    }
}

pub fn manuscript(
    source: crate::workspace::Manuscript,
    test: impl AsyncFnOnce(
        gpui::AnyWindowHandle,
        gpui::Entity<crate::workspace::Workspace>,
        &mut gpui::AsyncApp,
    ) -> Result<()>
    + 'static,
) {
    use anyhow::Context as _;
    use gpui::{AppContext as _, Styled as _, WindowBounds, WindowOptions, px, size};
    use gpui_deck::Root;
    use std::{cell::RefCell, rc::Rc};
    let title = format!(
        "Paper Factory test {} {:?}",
        std::process::id(),
        std::thread::current().id()
    );
    let outcome = Rc::new(RefCell::new(None));
    let result = outcome.clone();
    gpui_platform::application().run(move |cx| {
        gpui_deck::init(cx);
        crate::ui::preset::register_fonts(cx);
        let tokens = crate::ui::preset::selected().tokens(false);
        let handle = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::centered(None, size(px(1200.), px(730.)), cx)),
                show: false,
                focus: false,
                ..Default::default()
            },
            move |window, cx| {
                let view =
                    cx.new(|cx| crate::workspace::Workspace::new(source, tokens, window, cx));
                cx.new(|cx| Root::new(view, window, cx).font_family(tokens.font))
            },
        );
        cx.spawn(async move |cx| {
            let run = async {
                let handle = handle.await?;
                let view = handle
                    .read_with(cx, |root, _| root.view().clone())?
                    .downcast::<crate::workspace::Workspace>()
                    .ok()
                    .context("workspace")?;
                let w: gpui::AnyWindowHandle = handle.into();
                let scale = w.update(cx, |_, win, _| {
                    win.set_window_title(&title);
                    win.scale_factor()
                })?;
                let hidden = HiddenHandle::find(&title)?;
                hidden.size(scale, 1200., 730.)?;
                test(w, view, cx).await?;
                ensure!(!hidden.is_visible());
                Ok(())
            };
            *result.borrow_mut() = Some(run.await);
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
