//! Puts the sign for the mic on the screen, above whatever game is there.
//!
//! It's an ordinary small window that stays on top and lets every click through. It never
//! touches the game itself.

use tauri::AppHandle;

#[cfg(windows)]
pub fn start(app: AppHandle) {
    std::thread::spawn(move || windows::run(&app));
}

#[cfg(not(windows))]
pub fn start(_: AppHandle) {}

#[cfg(windows)]
mod windows {
    use crate::{problems, Shared};
    use b3rmix_engine::model::Corner;
    use b3rmix_engine::sign::{paint, Face, Watcher, SIZE};
    use std::mem::{size_of, zeroed};
    use std::ptr::{null, null_mut};
    use std::time::{Duration, Instant};
    use tauri::{AppHandle, Manager};
    use windows_sys::core::w;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE as Extent, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetMonitorInfoW, MonitorFromWindow,
        SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION,
        DIB_RGB_COLORS, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::HiDpi::{
        GetDpiForMonitor, SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        MDT_EFFECTIVE_DPI,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetForegroundWindow, GetShellWindow,
        GetWindowRect, PeekMessageW, RegisterClassW, SetWindowPos, ShowWindow, UpdateLayeredWindow,
        HWND_TOPMOST, PM_REMOVE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE,
        ULW_ALPHA, WM_CLOSE, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
        WS_EX_TRANSPARENT, WS_POPUP,
    };

    /// How often to look whether there should be a sign.
    const LOOK: Duration = Duration::from_millis(50);
    /// How often to follow the game to another screen, and to get above it again.
    const FOLLOW: Duration = Duration::from_millis(500);
    /// How far it is from the edges, at the usual size of things in Windows.
    const GAP: u32 = 20;
    const USUAL_DPI: u32 = 96;

    pub fn run(app: &AppHandle) {
        let Some(window) = make_window() else {
            problems::note("there is no window for the mute sign");
            return;
        };
        let mut watcher = Watcher::default();
        let mut shown = None;
        let mut followed = Instant::now();
        loop {
            handle_messages();
            let wanted = app.state::<Shared>().lock().sign(&mut watcher);
            if wanted != shown || (wanted.is_some() && followed.elapsed() > FOLLOW) {
                followed = Instant::now();
                match wanted {
                    Some((face, corner)) => put(window, face, place(corner)),
                    // SAFETY: the window belongs to this thread and is never closed.
                    None => unsafe { _ = ShowWindow(window, SW_HIDE) },
                }
                shown = wanted;
            }
            std::thread::sleep(LOOK);
        }
    }

    unsafe extern "system" fn answer(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        // Whoever closes all windows of b3r Mix means the one with the mixer.
        if message == WM_CLOSE {
            return 0;
        }
        DefWindowProcW(window, message, w, l)
    }

    fn make_window() -> Option<HWND> {
        let look = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
        let name = w!("b3r Mix sign");
        // SAFETY: all texts end with a zero, and the class has what Windows needs of it.
        let window = unsafe {
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let program = GetModuleHandleW(null());
            let class =
                WNDCLASSW { lpfnWndProc: Some(answer), hInstance: program, lpszClassName: name, ..zeroed() };
            RegisterClassW(&class);
            let make = |look, name, owner| {
                CreateWindowExW(
                    look,
                    class.lpszClassName,
                    name,
                    WS_POPUP,
                    0,
                    0,
                    0,
                    0,
                    owner,
                    null_mut(),
                    program,
                    null(),
                )
            };
            // Programs that close another one look for its first window without an owner. So
            // the sign has one, which never shows, and they find the window of b3r Mix.
            let owner = make(WS_EX_NOACTIVATE, w!(""), null_mut());
            make(look, name, owner)
        };
        (!window.is_null()).then_some(window)
    }

    fn handle_messages() {
        // SAFETY: Windows fills in the message before it's used.
        unsafe {
            let mut message = zeroed();
            while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&message);
            }
        }
    }

    /// Where the sign goes, and how wide and high it is.
    #[derive(Clone, Copy)]
    struct Place {
        x: i32,
        y: i32,
        size: u32,
    }

    /// The corner of the screen with the game or whatever else is in front.
    fn place(corner: Corner) -> Place {
        // SAFETY: Windows fills in the structures, and it takes a window that is gone or null.
        let (area, dpi) = unsafe {
            let front = GetForegroundWindow();
            let screen = MonitorFromWindow(front, MONITOR_DEFAULTTOPRIMARY);
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..zeroed() };
            GetMonitorInfoW(screen, &mut info);
            let mut size: RECT = zeroed();
            let all = info.rcMonitor;
            let is_full = front != GetShellWindow()
                && GetWindowRect(front, &mut size) != 0
                && size.left <= all.left
                && size.top <= all.top
                && size.right >= all.right
                && size.bottom >= all.bottom;
            let (mut dpi, mut same) = (USUAL_DPI, 0);
            GetDpiForMonitor(screen, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
            // Not on the taskbar, if that can be seen.
            (if is_full { all } else { info.rcWork }, dpi)
        };
        let [size, gap] = [SIZE, GAP].map(|length| length * dpi / USUAL_DPI);
        let far = (size + gap) as i32;
        let (left, right) = (area.left + gap as i32, area.right - far);
        let (top, bottom) = (area.top + gap as i32, area.bottom - far);
        let (x, y) = match corner {
            Corner::TopLeft => (left, top),
            Corner::TopRight => (right, top),
            Corner::BottomLeft => (left, bottom),
            Corner::BottomRight => (right, bottom),
        };
        Place { x, y, size }
    }

    fn put(window: HWND, face: Face, Place { x, y, size }: Place) {
        let picture = paint(face, size);
        let about = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size as i32,
                // Below zero, the first line is at the top.
                biHeight: -(size as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                // SAFETY: all of it is numbers, for which zero is fine.
                ..unsafe { zeroed() }
            },
            // SAFETY: as above.
            ..unsafe { zeroed() }
        };
        // SAFETY: the bitmap has room for exactly the picture, and everything that is made
        // here is also taken away here.
        unsafe {
            let canvas = CreateCompatibleDC(null_mut());
            let mut pixels = null_mut();
            let bitmap = CreateDIBSection(canvas, &about, DIB_RGB_COLORS, &mut pixels, null_mut(), 0);
            if !bitmap.is_null() && !pixels.is_null() {
                std::ptr::copy_nonoverlapping(picture.as_ptr(), pixels.cast(), picture.len());
                let before = SelectObject(canvas, bitmap);
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                let (to, from) = (POINT { x, y }, POINT { x: 0, y: 0 });
                let extent = Extent { cx: size as i32, cy: size as i32 };
                UpdateLayeredWindow(window, null_mut(), &to, &extent, canvas, &from, 0, &blend, ULW_ALPHA);
                SelectObject(canvas, before);
            }
            DeleteObject(bitmap);
            DeleteDC(canvas);
            ShowWindow(window, SW_SHOWNOACTIVATE);
            // Games also like to be on top.
            SetWindowPos(window, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}
