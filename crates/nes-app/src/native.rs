//! Features of Windows that no library gives us: fullscreen, dropping files, the Alt key and
//! thread priority. Except for the Alt key, they do nothing on other systems so far.

#[cfg(windows)]
pub use windows::{Native, hurry};

#[cfg(windows)]
mod windows {
    use minifb::Window;
    use std::cell::{Cell, RefCell};
    use std::ffi::OsString;
    use std::mem::{size_of, transmute, zeroed};
    use std::os::windows::ffi::OsStringExt;
    use std::path::PathBuf;
    use std::ptr::null_mut;
    use winapi::shared::minwindef::{LPARAM, LRESULT, UINT, WPARAM};
    use winapi::shared::windef::HWND;
    use winapi::um::processthreadsapi::{GetCurrentThread, SetThreadPriority};
    use winapi::um::shellapi::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
    use winapi::um::winbase::THREAD_PRIORITY_HIGHEST;
    use winapi::um::winuser::*;

    const ALT_SCAN_CODE: isize = 0x38;

    // The window procedure runs on the thread that updates the window, but Windows passes it no
    // data of ours.
    thread_local! {
        static ORIGINAL: Cell<isize> = const { Cell::new(0) };
        static ALT: Cell<bool> = const { Cell::new(false) };
        static DROPPED: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
    }

    /// Lets this thread run before those of programs that keep the computer busy.
    pub fn hurry() {
        // SAFETY: the handle of the current thread is always valid. If this fails, the thread
        // keeps its normal priority.
        unsafe {
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST as i32);
        }
    }

    pub struct Native {
        window: HWND,
        /// The window's style and place before it filled the screen.
        normal: Option<(isize, WINDOWPLACEMENT)>,
    }

    impl Native {
        /// Use only one, and keep the window as long.
        pub fn new(window: &Window) -> Self {
            let window = window.get_window_handle() as HWND;
            // SAFETY: the window exists and belongs to this thread. `procedure` passes on all
            // messages to the original procedure, which is stored before any can arrive.
            unsafe {
                ORIGINAL.set(GetWindowLongPtrW(window, GWLP_WNDPROC));
                SetWindowLongPtrW(window, GWLP_WNDPROC, procedure as *const () as isize);
                DragAcceptFiles(window, 1);
            }
            Native {
                window,
                normal: None,
            }
        }

        /// Whether the left Alt key is down.
        pub fn alt(&self, _: &Window) -> bool {
            ALT.get()
        }

        pub fn dropped(&self) -> Vec<PathBuf> {
            DROPPED.take()
        }

        /// Returns whether the window now fills the screen.
        pub fn toggle_fullscreen(&mut self) -> bool {
            let window = self.window;
            // SAFETY: the window exists, and the structures have their sizes filled in.
            unsafe {
                if let Some((style, placement)) = self.normal.take() {
                    SetWindowLongPtrW(window, GWL_STYLE, style);
                    SetWindowPlacement(window, &placement);
                    let keep = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED;
                    SetWindowPos(window, null_mut(), 0, 0, 0, 0, keep);
                    return false;
                }
                let mut placement: WINDOWPLACEMENT = zeroed();
                placement.length = size_of::<WINDOWPLACEMENT>() as u32;
                let mut monitor: MONITORINFO = zeroed();
                monitor.cbSize = size_of::<MONITORINFO>() as u32;
                let screen = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
                if GetWindowPlacement(window, &mut placement) == 0
                    || GetMonitorInfoW(screen, &mut monitor) == 0
                {
                    return false;
                }
                let style = GetWindowLongPtrW(window, GWL_STYLE);
                self.normal = Some((style, placement));
                let borderless = style & !(WS_OVERLAPPEDWINDOW as isize);
                SetWindowLongPtrW(window, GWL_STYLE, borderless);
                let area = monitor.rcMonitor;
                SetWindowPos(
                    window,
                    HWND_TOP,
                    area.left,
                    area.top,
                    area.right - area.left,
                    area.bottom - area.top,
                    SWP_FRAMECHANGED,
                );
                true
            }
        }
    }

    unsafe extern "system" fn procedure(
        window: HWND,
        message: UINT,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        // SAFETY: this is the procedure that minifb set, and WM_DROPFILES brings a valid HDROP.
        unsafe {
            let original: WNDPROC = transmute(ORIGINAL.get());
            match message {
                WM_DROPFILES => {
                    DROPPED.set(dropped_files(wparam as HDROP));
                    SetForegroundWindow(window);
                    return 0;
                }
                // Bit 24 is set for the right Alt key.
                WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP
                    if lparam >> 16 & 0x1FF == ALT_SCAN_CODE =>
                {
                    ALT.set(matches!(message, WM_KEYDOWN | WM_SYSKEYDOWN));
                }
                // Windows would beep, because there is no menu.
                WM_SYSCHAR => return 0,
                // Keys that are let go in another window would otherwise stay down.
                WM_KILLFOCUS => {
                    ALT.set(false);
                    for scan_code in 0..0x200 {
                        CallWindowProcW(original, window, WM_KEYUP, 0, scan_code << 16);
                    }
                }
                _ => {}
            }
            CallWindowProcW(original, window, message, wparam, lparam)
        }
    }

    unsafe fn dropped_files(drop: HDROP) -> Vec<PathBuf> {
        // SAFETY: each buffer has room for the length asked for, and the final zero.
        unsafe {
            let count = DragQueryFileW(drop, u32::MAX, null_mut(), 0);
            let files = (0..count)
                .map(|i| {
                    let length = DragQueryFileW(drop, i, null_mut(), 0);
                    let mut name = vec![0; length as usize + 1];
                    DragQueryFileW(drop, i, name.as_mut_ptr(), length + 1);
                    OsString::from_wide(&name[..length as usize]).into()
                })
                .collect();
            DragFinish(drop);
            files
        }
    }
}

#[cfg(not(windows))]
pub fn hurry() {}

#[cfg(not(windows))]
pub struct Native;

#[cfg(not(windows))]
impl Native {
    pub fn new(_: &minifb::Window) -> Self {
        Native
    }

    pub fn alt(&self, window: &minifb::Window) -> bool {
        window.is_key_down(minifb::Key::LeftAlt)
    }

    pub fn dropped(&self) -> Vec<std::path::PathBuf> {
        Vec::new()
    }

    pub fn toggle_fullscreen(&mut self) -> bool {
        false
    }
}
