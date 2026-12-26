//! Lets another run of this program, or the installer, ask b3r Mix to close. Closing its
//! window isn't enough for that, because it can go on without one.

#[cfg(windows)]
mod windows {
    use std::ptr::null;
    use windows_sys::core::w;
    use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Threading::{
        CreateEventW, OpenEventW, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE, INFINITE,
    };

    // `installer.nsh` uses this name too.
    const NAME: windows_sys::core::PCWSTR = w!("Local\\b3r-mix-quit");

    pub fn wait() -> bool {
        // SAFETY: the name ends with a zero, and nobody else closes the event.
        unsafe {
            let event = CreateEventW(null(), 0, 0, NAME);
            !event.is_null() && WaitForSingleObject(event, INFINITE) == WAIT_OBJECT_0
        }
    }

    pub fn ask() -> bool {
        // SAFETY: the name ends with a zero, and the event is closed only once.
        unsafe {
            let event = OpenEventW(EVENT_MODIFY_STATE, 0, NAME);
            if event.is_null() {
                return false;
            }
            let asked = SetEvent(event) != 0;
            CloseHandle(event);
            asked
        }
    }
}

/// Runs `quit` as soon as somebody asks for it.
pub fn when_asked(quit: impl FnOnce() + Send + 'static) {
    #[cfg(windows)]
    std::thread::spawn(move || {
        if windows::wait() {
            quit();
        }
    });
    #[cfg(not(windows))]
    drop(quit);
}

/// Asks b3r Mix to close, and returns whether there was one that listens. Versions before
/// 1.2 don't.
pub fn ask() -> bool {
    #[cfg(windows)]
    return windows::ask();
    #[cfg(not(windows))]
    false
}
