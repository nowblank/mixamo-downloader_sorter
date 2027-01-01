//! The progress on the button in Windows' taskbar. Other systems show the percentage in the title of the window.

#[cfg(windows)]
pub struct Taskbar {
    list: Option<windows::Win32::UI::Shell::ITaskbarList3>,
    shown: Option<u32>,
}

#[cfg(windows)]
impl Taskbar {
    pub fn new() -> Taskbar {
        use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
        // SAFETY: the window has already started COM on this thread. Without a taskbar this is only an error.
        let list = unsafe { CoCreateInstance(&windows::Win32::UI::Shell::TaskbarList, None, CLSCTX_INPROC_SERVER) }.ok();
        Taskbar { list, shown: None }
    }

    /// From 0 to 1, or nothing when no job is running.
    pub fn show(&mut self, frame: &eframe::Frame, part: Option<f32>) {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::Shell::{TBPF_NOPROGRESS, TBPF_NORMAL};
        let part = part.map(|p| (p.clamp(0.0, 1.0) * 1000.0) as u32);
        let (Some(list), true, Ok(window)) = (&self.list, part != self.shown, frame.window_handle()) else { return };
        if let RawWindowHandle::Win32(h) = window.as_raw() {
            let window = HWND(h.hwnd.get() as *mut _);
            // SAFETY: the handle belongs to the window that is being drawn right now.
            unsafe {
                let _ = list.SetProgressState(window, if part.is_some() { TBPF_NORMAL } else { TBPF_NOPROGRESS });
                if let Some(p) = part {
                    let _ = list.SetProgressValue(window, p.into(), 1000);
                }
            }
            self.shown = part;
        }
    }
}

#[cfg(not(windows))]
pub struct Taskbar;

#[cfg(not(windows))]
impl Taskbar {
    pub fn new() -> Taskbar {
        Taskbar
    }

    pub fn show(&mut self, _: &eframe::Frame, _: Option<f32>) {}
}
