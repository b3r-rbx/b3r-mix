//! What apps are called, and which ones are on this PC.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::sync::{Mutex, PoisonError};
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};

/// Reading a name takes a look at the disk, and it never changes while an app is open.
static KNOWN: Mutex<Option<HashMap<String, Option<String>>>> = Mutex::new(None);

/// What its maker calls a running app, such as "Google Chrome". Task Manager shows the same.
pub fn app_name(pid: u32) -> Option<String> {
    let file = file_of(pid)?;
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    let known = known.get_or_insert_default();
    known.entry(file).or_insert_with_key(|file| name_in(file)).clone()
}

fn file_of(pid: u32) -> Option<String> {
    let mut path = [0; 1024];
    let mut length = path.len() as u32;
    // SAFETY: Windows writes at most `length` letters.
    let worked = unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let worked = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut length);
        CloseHandle(process);
        worked
    };
    (worked != 0).then(|| String::from_utf16_lossy(&path[..length as usize]))
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// The name that is written into a program's file.
fn name_in(file: &str) -> Option<String> {
    let path = wide(file);
    // SAFETY: `info` is as big as Windows asked for, and what `read` finds is a part of it.
    let info = unsafe {
        let size = GetFileVersionInfoSizeW(path.as_ptr(), null_mut());
        // In pieces of four bytes, because everything in it starts at one of those.
        let mut info = vec![0u32; (size as usize).div_ceil(4)];
        if size == 0 || GetFileVersionInfoW(path.as_ptr(), 0, size, info.as_mut_ptr().cast()) == 0 {
            return None;
        }
        info
    };
    let read = |what: &str, letter: usize| unsafe {
        let (what, mut start, mut length) = (wide(what), null_mut(), 0);
        let found = VerQueryValueW(info.as_ptr().cast(), what.as_ptr(), &mut start, &mut length) != 0;
        let found = found && !start.is_null() && length > 0;
        // The length counts letters in a text, and otherwise bytes.
        found.then(|| std::slice::from_raw_parts(start as *const u16, length as usize / letter).to_vec())
    };
    // Languages that the file has texts in, each with the letters it uses.
    let languages = read(r"\VarFileInfo\Translation", 2)?;
    let texts = languages.chunks_exact(2).flat_map(|language| {
        let texts = format!(r"\StringFileInfo\{:04x}{:04x}", language[0], language[1]);
        ["FileDescription", "ProductName"].map(|name| format!(r"{texts}\{name}"))
    });
    texts.filter_map(|text| read(&text, 1)).find_map(|text| {
        let text = String::from_utf16_lossy(&text);
        Some(text.trim_matches(['\0', ' ']).to_string()).filter(|text| !text.is_empty())
    })
}

/// The names in the Start menu, and the files that apps from the Microsoft Store can be
/// opened with.
pub fn installed() -> Vec<String> {
    let folder = |variable, rest: &str| Some(PathBuf::from(std::env::var_os(variable)?).join(rest));
    let mut found = Vec::new();
    for start in ["ProgramData", "APPDATA"] {
        if let Some(menu) = folder(start, r"Microsoft\Windows\Start Menu\Programs") {
            collect(&menu, 3, &mut found);
        }
    }
    if let Some(store) = folder("LOCALAPPDATA", r"Microsoft\WindowsApps") {
        collect(&store, 0, &mut found);
    }
    found.sort_unstable();
    found.dedup();
    found
}

fn collect(folder: &Path, deeper: usize, found: &mut Vec<String>) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            if deeper > 0 {
                collect(&path, deeper - 1, found);
            }
            continue;
        }
        let ending = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let name = match ending.as_str() {
            "lnk" | "url" | "appref-ms" => path.file_stem(),
            "exe" => path.file_name(),
            _ => None,
        };
        found.extend(name.map(|name| name.to_string_lossy().into_owned()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_says_what_its_own_programs_are_called() {
        let folder = std::env::var("SystemRoot").unwrap();
        assert_eq!(name_in(&format!(r"{folder}\System32\notepad.exe")).as_deref(), Some("Notepad"));
        assert_eq!(name_in(&format!(r"{folder}\win.ini")), None);
        assert!(file_of(std::process::id()).unwrap().ends_with(".exe"));
    }

    #[test]
    fn finds_programs_in_the_start_menu() {
        let found = installed();
        assert!(found.iter().any(|name| name.contains("PowerShell")), "{found:?}");
    }
}
