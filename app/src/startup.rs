//! Has Windows start b3r Mix, without its window.

/// Starts b3r Mix next to the clock only.
pub const IN_BACKGROUND: &str = "--background";

#[cfg(windows)]
mod windows {
    use super::IN_BACKGROUND;
    use std::ffi::c_void;
    use std::io;
    use std::ptr::null_mut;
    use windows_sys::core::{w, PCWSTR};
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY,
    };

    // `installer.nsh` takes these away again.
    const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    /// Where Windows keeps what people switched off in its own list.
    const APPROVED: PCWSTR =
        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");
    const NAME: PCWSTR = w!("b3r Mix");

    pub fn set(on: bool) -> io::Result<()> {
        let result = if on {
            let program = std::env::current_exe()?;
            let command = format!("\"{}\" {IN_BACKGROUND}", program.display());
            let command: Vec<u16> = command.encode_utf16().chain([0]).collect();
            let bytes = (command.len() * 2) as u32;
            // SAFETY: all texts end with a zero, and `bytes` is as long as the command.
            unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, RUN, NAME, REG_SZ, command.as_ptr().cast(), bytes) }
        } else {
            // SAFETY: all texts end with a zero.
            unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME) }
        };
        match result {
            ERROR_SUCCESS => Ok(()),
            ERROR_FILE_NOT_FOUND if !on => Ok(()),
            code => Err(io::Error::from_raw_os_error(code as i32)),
        }
    }

    pub fn is_blocked() -> bool {
        let mut value = [0u8; 12];
        let mut bytes = value.len() as u32;
        let to: *mut c_void = value.as_mut_ptr().cast();
        // SAFETY: Windows writes at most `bytes` into `value`, and all texts end with a zero.
        let result = unsafe {
            RegGetValueW(HKEY_CURRENT_USER, APPROVED, NAME, RRF_RT_REG_BINARY, null_mut(), to, &mut bytes)
        };
        // Its first number is even as long as Windows may start it.
        result == ERROR_SUCCESS && value[0] % 2 == 1
    }
}

/// Has Windows start b3r Mix from now on, or not any more.
pub fn set(on: bool) -> std::io::Result<()> {
    #[cfg(windows)]
    return windows::set(on);
    #[cfg(not(windows))]
    {
        let _ = on;
        Ok(())
    }
}

/// Whether the person switched b3r Mix off in the list of Windows. That counts for more than
/// what b3r Mix asks for.
pub fn is_blocked() -> bool {
    #[cfg(windows)]
    return windows::is_blocked();
    #[cfg(not(windows))]
    false
}
