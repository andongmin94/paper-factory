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
