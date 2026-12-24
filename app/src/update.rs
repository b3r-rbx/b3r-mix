//! Finds newer versions of b3r Mix in its private GitHub repository and installs them.
//!
//! Every build of the main branch that passed all tests leaves its installer there. To
//! read it, b3r Mix needs a key that the person makes on GitHub once.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::Agent;

const API: &str = "https://api.github.com";
const REPOSITORY: &str = "b3r-rbx/b3r-mix";
const BRANCH: &str = "main";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Many times the size of the installer.
const LARGEST: u64 = 200_000_000;

/// What b3r Mix knows about newer versions.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum News {
    /// There's no key to look with.
    #[default]
    NoKey,
    /// It didn't look yet.
    Waiting,
    Newest,
    /// A newer version only has to be installed.
    Ready {
        version: String,
    },
    /// GitHub turned the key down.
    BadKey {
        reason: String,
    },
    Failed {
        reason: String,
    },
}

pub struct Updater {
    agent: Agent,
    api: String,
    current: Version,
    folder: PathBuf,
    /// The installer of a newer version.
    ready: Mutex<Option<PathBuf>>,
}

impl Updater {
    /// Downloads go into `folder`, which belongs to this alone.
    pub fn new(folder: PathBuf) -> Self {
        // The certificates that Windows trusts.
        let tls = TlsConfig::builder()
            .provider(TlsProvider::NativeTls)
            .root_certs(RootCerts::PlatformVerifier)
            .build();
        let config = Agent::config_builder()
            .tls_config(tls)
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_global(Some(Duration::from_secs(300)))
            .build();
        Self {
            agent: config.into(),
            api: API.into(),
            current: Version::parse(VERSION).unwrap_or_default(),
            folder,
            ready: Mutex::new(None),
        }
    }

    /// Looks for a newer version and downloads it.
    pub fn look(&self, key: &str) -> News {
        let mut ready = self.ready.lock().unwrap_or_else(PoisonError::into_inner);
        *ready = None;
        let found = self.artifacts(key).map(|all| newest(all).filter(|(version, _)| *version > self.current));
        let result = match found {
            Ok(Some((version, artifact))) => self.download(key, version, &artifact).map(|file| {
                *ready = Some(file);
                News::Ready { version: version.to_string() }
            }),
            Ok(None) => {
                // Left over from an update that is done.
                let _ = fs::remove_dir_all(&self.folder);
                Ok(News::Newest)
            }
            Err(problem) => Err(problem),
        };
        result.unwrap_or_else(|problem| problem)
    }

    /// Starts the installer, which waits for b3r Mix to close and opens it again after.
    pub fn install(&self) -> Result<(), String> {
        let ready = self.ready.lock().unwrap_or_else(PoisonError::into_inner);
        let file = ready.as_ref().ok_or("There is nothing to install.")?;
        // Only its progress shows, and the cables stay as they are.
        let started = Command::new(file).args(["/P", "/R", "/UPDATE"]).spawn();
        started.map(drop).map_err(|e| format!("The update didn’t start: {e}"))
    }

    fn artifacts(&self, key: &str) -> Result<Vec<Artifact>, News> {
        #[derive(Deserialize)]
        struct Answer {
            artifacts: Vec<Artifact>,
        }
        let address = format!("{}/repos/{REPOSITORY}/actions/artifacts?per_page=100", self.api);
        self.get(&address, key)?.read_json::<Answer>().map(|answer| answer.artifacts).map_err(problem)
    }

    fn get(&self, address: &str, key: &str) -> Result<ureq::Body, News> {
        let request = self.agent.get(address).header("Authorization", format!("Bearer {key}"));
        // It leads on to another address, which doesn't get the key.
        request.call().map(|answer| answer.into_body()).map_err(problem)
    }

    fn download(&self, key: &str, version: Version, artifact: &Artifact) -> Result<PathBuf, News> {
        let failed = |reason: String| News::Failed { reason };
        let file = self.folder.join(installer(version));
        let right = |content: &[u8]| artifact.digest.as_deref() == Some(&digest(content));
        if fs::read(&file).is_ok_and(|content| right(&content)) {
            return Ok(file);
        }
        let address = format!("{}/repos/{REPOSITORY}/actions/artifacts/{}/zip", self.api, artifact.id);
        let mut body = self.get(&address, key)?;
        let content = body.with_config().limit(LARGEST).read_to_vec().map_err(problem)?;
        if !right(&content) {
            return Err(failed("The new version arrived damaged. b3r Mix will try again later.".into()));
        }
        save(&file, &content).map_err(|e| failed(format!("The new version couldn’t be saved: {e}")))?;
        Ok(file)
    }
}

/// Never leaves half a file under the final name.
fn save(file: &Path, content: &[u8]) -> std::io::Result<()> {
    if let Some(folder) = file.parent() {
        let _ = fs::remove_dir_all(folder);
        fs::create_dir_all(folder)?;
    }
    let part = file.with_extension("part");
    fs::write(&part, content)?;
    fs::rename(part, file)
}

fn digest(content: &[u8]) -> String {
    let hex: String = Sha256::digest(content).iter().map(|byte| format!("{byte:02x}")).collect();
    format!("sha256:{hex}")
}

fn problem(error: ureq::Error) -> News {
    match error {
        ureq::Error::StatusCode(401) | ureq::Error::Http(_) => News::BadKey {
            reason: "GitHub doesn’t know this key. Copy it again, or make a new one.".into(),
        },
        ureq::Error::StatusCode(403 | 404) => News::BadKey {
            reason: "This key can’t open b3r-mix. Make a new one, and choose b3r-mix in step 2.".into(),
        },
        ureq::Error::StatusCode(code) => {
            News::Failed { reason: format!("GitHub has a problem right now ({code}). Try again later.") }
        }
        ureq::Error::Json(_) => {
            News::Failed { reason: "GitHub answered something unexpected. Try again later.".into() }
        }
        _ => News::Failed { reason: "GitHub can’t be reached. Check your internet connection.".into() },
    }
}

/// A file that a build left on GitHub.
#[derive(Deserialize)]
struct Artifact {
    id: u64,
    name: String,
    expired: bool,
    created_at: String,
    digest: Option<String>,
    workflow_run: Option<Run>,
}

#[derive(Deserialize)]
struct Run {
    repository_id: u64,
    head_repository_id: u64,
    head_branch: Option<String>,
}

/// The installer with the highest version. Of several with the same one, it's the latest.
fn newest(artifacts: Vec<Artifact>) -> Option<(Version, Artifact)> {
    let ours = |artifact: &Artifact| {
        let Some(run) = &artifact.workflow_run else { return false };
        // Somebody else's copy of the repository can have a branch with the same name.
        run.head_branch.as_deref() == Some(BRANCH) && run.repository_id == run.head_repository_id
    };
    artifacts
        .into_iter()
        .filter(|artifact| !artifact.expired && ours(artifact))
        .filter_map(|artifact| Some((version_in(&artifact.name)?, artifact)))
        .max_by(|(a, first), (b, second)| (a, &first.created_at).cmp(&(b, &second.created_at)))
}

/// The name that Tauri gives to the installer.
fn installer(version: Version) -> String {
    format!("b3r Mix_{version}_x64-setup.exe")
}

fn version_in(name: &str) -> Option<Version> {
    Version::parse(name.strip_prefix("b3r Mix_")?.strip_suffix("_x64-setup.exe")?)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Version(u32, u32, u32);

impl Version {
    fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('.').map(|part| part.parse().ok());
        let version = Self(parts.next()??, parts.next()??, parts.next()??);
        parts.next().is_none().then_some(version)
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// What the person pasted, if it can be a key at all.
pub fn clean_key(pasted: &str) -> Option<&str> {
    let key = pasted.trim();
    (!key.is_empty() && key.bytes().all(|byte| byte.is_ascii_graphic())).then_some(key)
}

/// Keeps the key in the Credential Manager of Windows, which encrypts it for this person.
#[cfg(windows)]
pub mod key {
    use std::io;
    use std::ptr::null_mut;
    use windows_sys::core::{w, PCWSTR};
    use windows_sys::Win32::Security::Credentials::{
        CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE,
        CRED_TYPE_GENERIC,
    };

    const NAME: PCWSTR = w!("b3r Mix updates");

    pub fn read() -> Option<String> {
        let mut found: *mut CREDENTIALW = null_mut();
        // SAFETY: `found` is only used after Windows filled it in, and until it's freed.
        let key = unsafe {
            if CredReadW(NAME, CRED_TYPE_GENERIC, 0, &mut found) == 0 {
                return None;
            }
            let CREDENTIALW { CredentialBlob: start, CredentialBlobSize: size, .. } = *found;
            let key = (size > 0).then(|| std::slice::from_raw_parts(start, size as usize).to_vec());
            CredFree(found.cast());
            key
        };
        String::from_utf8(key?).ok()
    }

    pub fn write(key: &str) -> io::Result<()> {
        let credential = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: NAME.cast_mut(),
            CredentialBlob: key.as_ptr().cast_mut(),
            CredentialBlobSize: key.len() as u32,
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            ..Default::default()
        };
        // SAFETY: Windows only reads what this points to.
        match unsafe { CredWriteW(&credential, 0) } {
            0 => Err(io::Error::last_os_error()),
            _ => Ok(()),
        }
    }

    pub fn delete() {
        // SAFETY: the name is a constant. It's fine if there is no key.
        unsafe { CredDeleteW(NAME, CRED_TYPE_GENERIC, 0) };
    }
}

#[cfg(not(windows))]
pub mod key {
    pub fn read() -> Option<String> {
        None
    }

    pub fn write(_: &str) -> std::io::Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }

    pub fn delete() {}
}

/// Opens GitHub's page for a new key, filled in as far as GitHub allows.
#[cfg(windows)]
pub fn open_key_page() {
    use std::ptr::{null, null_mut};
    use windows_sys::core::w;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let page = w!("https://github.com/settings/personal-access-tokens/new?name=b3r%20Mix%20updates&description=Lets%20b3r%20Mix%20find%20its%20new%20versions&target_name=b3r-rbx&expires_in=none&actions=read");
    // SAFETY: all texts are constants.
    unsafe { ShellExecuteW(null_mut(), w!("open"), page, null(), null(), SW_SHOWNORMAL) };
}

#[cfg(not(windows))]
pub fn open_key_page() {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    fn artifact(id: u64, name: &str, created_at: &str) -> Artifact {
        Artifact {
            id,
            name: name.into(),
            expired: false,
            created_at: created_at.into(),
            digest: None,
            workflow_run: Some(Run {
                repository_id: 1,
                head_repository_id: 1,
                head_branch: Some("main".into()),
            }),
        }
    }

    #[test]
    fn versions_count_up() {
        let parse = |text| Version::parse(text);
        assert!(parse("0.10.0") > parse("0.9.12"));
        assert!(parse("1.0.0") > parse("0.99.99"));
        assert_eq!(parse("1.2.3").unwrap().to_string(), "1.2.3");
        for wrong in ["", "1.2", "1.2.3.4", "1.2.x", "1.-2.3"] {
            assert_eq!(parse(wrong), None, "{wrong}");
        }
        assert!(parse(VERSION).is_some());
    }

    #[test]
    fn finds_the_newest_installer_of_the_main_branch() {
        let mut expired = artifact(1, "b3r Mix_9.0.0_x64-setup.exe", "2026-01-01T00:00:00Z");
        expired.expired = true;
        let mut try_out = artifact(2, "b3r Mix_8.0.0_x64-setup.exe", "2026-01-01T00:00:00Z");
        try_out.workflow_run.as_mut().unwrap().head_branch = Some("try".into());
        let mut foreign = artifact(3, "b3r Mix_7.0.0_x64-setup.exe", "2026-01-01T00:00:00Z");
        foreign.workflow_run.as_mut().unwrap().head_repository_id = 2;
        let all = vec![
            expired,
            try_out,
            foreign,
            artifact(4, "screenshots", "2026-03-01T00:00:00Z"),
            artifact(5, "b3r Mix_0.9.0_x64-setup.exe", "2026-04-01T00:00:00Z"),
            artifact(6, "b3r Mix_0.10.0_x64-setup.exe", "2026-02-02T00:00:00Z"),
            artifact(7, "b3r Mix_0.10.0_x64-setup.exe", "2026-02-01T00:00:00Z"),
        ];
        let (version, found) = newest(all).unwrap();
        assert_eq!((version, found.id), (Version(0, 10, 0), 6));
        assert!(newest(Vec::new()).is_none());
    }

    #[test]
    fn only_something_like_a_key_is_sent() {
        assert_eq!(clean_key("  github_pat_11AB_c \r\n"), Some("github_pat_11AB_c"));
        assert_eq!(clean_key(" "), None);
        assert_eq!(clean_key("two words"), None);
        assert_eq!(clean_key("schlüssel"), None);
    }

    /// Answers like GitHub does, to anyone with the right key.
    fn pretend_github(version: &str, content: &'static [u8], digest: String) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let list = format!(
            r#"{{"total_count":1,"artifacts":[{{"id":42,"name":"b3r Mix_{version}_x64-setup.exe","expired":false,
            "created_at":"2026-12-24T12:00:00Z","digest":"{digest}","workflow_run":{{"id":5,"repository_id":1,
            "head_repository_id":1,"head_branch":"main","head_sha":"abc"}}}}]}}"#
        );
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let lines = BufReader::new(stream.try_clone().unwrap()).lines().map(Result::unwrap);
                let request: Vec<String> = lines.take_while(|line| !line.is_empty()).collect();
                let has_key =
                    request.iter().any(|line| line.eq_ignore_ascii_case("authorization: Bearer right"));
                let path = request[0].split(' ').nth(1).unwrap();
                let (status, extra, body) = match path {
                    "/file" if !has_key => ("200 OK", "", content),
                    "/file" => ("400 The key must not end up here", "", &b""[..]),
                    _ if !has_key => ("401 Unauthorized", "", &b""[..]),
                    "/repos/b3r-rbx/b3r-mix/actions/artifacts?per_page=100" => {
                        ("200 OK", "", list.as_bytes())
                    }
                    "/repos/b3r-rbx/b3r-mix/actions/artifacts/42/zip" => {
                        ("302 Found", "Location: /file\r\n", &b""[..])
                    }
                    _ => ("404 Not Found", "", &b""[..]),
                };
                let head = format!(
                    "HTTP/1.1 {status}\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(body)).unwrap();
            }
        });
        address
    }

    fn updater(name: &str, api: String) -> Updater {
        let folder = std::env::temp_dir().join(format!("b3r-mix-{name}-{}", std::process::id()));
        Updater { api, current: Version(0, 3, 0), ..Updater::new(folder) }
    }

    #[test]
    fn downloads_a_newer_version() {
        let api = pretend_github("0.3.1", b"the installer", digest(b"the installer"));
        let updater = updater("newer", api);
        assert!(updater.install().is_err());
        assert_eq!(updater.look("right"), News::Ready { version: "0.3.1".into() });
        let file = updater.folder.join("b3r Mix_0.3.1_x64-setup.exe");
        assert_eq!(fs::read(&file).unwrap(), b"the installer");
        assert_eq!(updater.ready.lock().unwrap().as_ref(), Some(&file));

        // A later look doesn't need the download again.
        assert_eq!(updater.look("right"), News::Ready { version: "0.3.1".into() });
        assert!(matches!(updater.look("wrong"), News::BadKey { .. }));
        fs::remove_dir_all(&updater.folder).unwrap();
    }

    #[test]
    fn stays_calm_without_a_newer_version() {
        let updater = updater("same", pretend_github("0.3.0", b"", String::new()));
        fs::create_dir_all(&updater.folder).unwrap();
        assert_eq!(updater.look("right"), News::Newest);
        assert!(!updater.folder.exists(), "old downloads are gone");
    }

    #[test]
    fn a_damaged_download_is_never_installed() {
        let updater = updater("damaged", pretend_github("0.3.1", b"the inst", digest(b"the installer")));
        assert!(matches!(updater.look("right"), News::Failed { .. }));
        assert!(!updater.folder.exists());
        assert!(updater.install().is_err());
    }

    #[test]
    fn without_internet_it_says_so() {
        let gone = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        let updater = updater("offline", format!("http://{gone}"));
        let News::Failed { reason } = updater.look("right") else { panic!("it can't work") };
        assert!(reason.contains("internet"), "{reason}");
    }
}
