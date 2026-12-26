//! Finds newer versions of b3r Mix and installs them.
//!
//! Finished versions are on the public page of b3r Mix on GitHub, which needs no account.
//! Each one is signed together with its version, and b3r Mix only ever starts what has the
//! right signature. So nobody else can put something there, or an old version with a new number.

use minisign_verify::{PublicKey, Signature};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::Agent;

const PLACE: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/releases");
/// The part of the page around it that says how to get help.
pub const HELP: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "#something-isnt-right");
/// Where it says what the newest version changes.
pub const NEWEST: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/releases/latest");
/// What it's called there. That stays the same, so that a link can go to the newest one.
const INSTALLER: &str = "b3r-mix-setup.exe";
/// The other half signs new versions. Only the maker of b3r Mix has it.
const KEY: &str = include_str!("../update.pub");
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Many times the size of the installer.
const LARGEST: u64 = 200_000_000;

/// What b3r Mix knows about newer versions.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum News {
    /// It didn't look yet.
    #[default]
    Waiting,
    Newest,
    /// A newer version only has to be installed.
    Ready {
        version: String,
    },
    Failed {
        reason: String,
    },
}

/// What the newest version is, as the public page says it.
#[derive(Clone, Deserialize)]
struct Latest {
    version: String,
    signature: String,
}

/// A download that is ready to be installed.
struct Ready {
    file: PathBuf,
    version: Version,
    signature: String,
}

pub struct Updater {
    agent: Agent,
    place: String,
    key: String,
    current: Version,
    folder: PathBuf,
    ready: Mutex<Option<Ready>>,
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
            place: PLACE.into(),
            key: KEY.into(),
            current: Version::parse(VERSION).unwrap_or_default(),
            folder,
            ready: Mutex::new(None),
        }
    }

    /// Looks for a newer version and downloads it.
    pub fn look(&self) -> News {
        let mut ready = self.ready.lock().unwrap_or_else(PoisonError::into_inner);
        *ready = None;
        match self.find() {
            Ok(Some(found)) => {
                let version = found.version.to_string();
                *ready = Some(found);
                News::Ready { version }
            }
            Ok(None) => {
                // Left over from an update that is done.
                let _ = fs::remove_dir_all(&self.folder);
                News::Newest
            }
            Err(reason) => News::Failed { reason },
        }
    }

    /// Starts the installer, which waits for b3r Mix to close and opens it again after.
    pub fn install(&self) -> Result<(), String> {
        let ready = self.ready.lock().unwrap_or_else(PoisonError::into_inner);
        let Ready { file, version, signature } = ready.as_ref().ok_or("There is nothing to install.")?;
        // It was on the disk for a while.
        let content = fs::read(file).map_err(|e| format!("The update can’t be read: {e}"))?;
        self.check(&content, *version, signature)?;
        // Only its progress shows, and the cables stay as they are.
        let started = Command::new(file).args(["/P", "/R", "/UPDATE"]).spawn();
        started.map(drop).map_err(|e| format!("The update didn’t start: {e}"))
    }

    fn find(&self) -> Result<Option<Ready>, String> {
        let latest = self.get(&format!("{}/latest/download/latest.json", self.place))?;
        let Latest { version, signature } = latest.into_body().read_json().map_err(problem)?;
        let version = Version::parse(&version).ok_or_else(|| problem(ureq::Error::BadUri(version)))?;
        if version <= self.current {
            return Ok(None);
        }
        let file = self.folder.join(format!("b3r-mix-{version}-setup.exe"));
        if !fs::read(&file).is_ok_and(|content| self.check(&content, version, &signature).is_ok()) {
            let mut answer = self.get(&format!("{}/download/v{version}/{INSTALLER}", self.place))?;
            let content = answer.body_mut().with_config().limit(LARGEST).read_to_vec().map_err(problem)?;
            self.check(&content, version, &signature)?;
            save(&file, &content).map_err(|e| format!("The new version couldn’t be saved: {e}"))?;
        }
        Ok(Some(Ready { file, version, signature }))
    }

    fn get(&self, address: &str) -> Result<ureq::http::Response<ureq::Body>, String> {
        self.agent.get(address).call().map_err(problem)
    }

    /// Whether this is what the maker of b3r Mix signed as this version.
    fn check(&self, content: &[u8], version: Version, signature: &str) -> Result<(), String> {
        let is_right = || {
            let key = PublicKey::decode(&self.key).ok()?;
            let signature = Signature::decode(signature).ok()?;
            key.verify(content, &signature, false).ok()?;
            // The signature covers this, too.
            let wanted = format!("version:{version}");
            signature.trusted_comment().split('\t').any(|part| part == wanted).then_some(())
        };
        is_right().ok_or_else(|| "The new version is damaged or isn’t from b3r, so it stays out.".into())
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

fn problem(error: ureq::Error) -> String {
    match error {
        ureq::Error::StatusCode(404) => {
            "The downloads of b3r Mix can’t be found right now. Try again later.".into()
        }
        ureq::Error::StatusCode(code) => {
            format!("GitHub has a problem right now ({code}). Try again later.")
        }
        ureq::Error::Json(_) | ureq::Error::BadUri(_) => {
            "GitHub answered something unexpected. Try again later.".into()
        }
        _ => "GitHub can’t be reached. Check your internet connection.".into(),
    }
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

/// Takes away the key that versions before 1.0 needed to find updates.
#[cfg(windows)]
pub fn forget_old_key() {
    use windows_sys::core::w;
    use windows_sys::Win32::Security::Credentials::{CredDeleteW, CRED_TYPE_GENERIC};
    // SAFETY: the name is a constant. It's fine if there is no key.
    unsafe { CredDeleteW(w!("b3r Mix updates"), CRED_TYPE_GENERIC, 0) };
}

#[cfg(not(windows))]
pub fn forget_old_key() {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    /// Made for these tests alone, with `tauri signer`. The text "the installer" is signed
    /// as version 1.0.1.
    const TEST_KEY: &str = "untrusted comment: minisign public key: 07F43A3840EDED05\n\
        RWQF7e1AODr0B+HuBdLNbipY+AUcV40sM7V0Ay8vhZbBOn1kL0znbQre";
    const TEST_SIGNATURE: &str = "untrusted comment: signature from tauri secret key\n\
        RUQF7e1AODr0B8bvfVk7J3GGaJ47OukQFZSu/XL5R+3RdXJfKqKnxaeMvZBR6qBGwoZJVL+4ZNXEKGwSN3Tb6Gfy9fKRzVTE4gc=\n\
        trusted comment: timestamp:1798144064\tfile:b3r-mix-1.0.1-setup.exe\tversion:1.0.1\n\
        4AkyePC34OXf0yTKj7Q24Y26b+3q4IA1BkvHaICk2tzRmAG3PX+D1STbgohABr7PDxbA4IxPWQrBAm6Mi4OECg==";

    const OTHER_KEY: &str = "untrusted comment: from the documentation of Minisign\n\
        RWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3";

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
    fn the_real_key_can_be_read() {
        assert!(PublicKey::decode(KEY).is_ok());
    }

    /// Answers like the public page does.
    fn pretend_github(version: &str, content: &'static [u8]) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/releases", listener.local_addr().unwrap());
        let latest = serde_json::json!({ "version": version, "signature": TEST_SIGNATURE }).to_string();
        let (installer, moved) = (
            format!("/releases/download/v{version}/{INSTALLER}"),
            format!("Location: /releases/download/v{version}/latest.json\r\n"),
        );
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let lines = BufReader::new(stream.try_clone().unwrap()).lines().map(Result::unwrap);
                let request: Vec<String> = lines.take_while(|line| !line.is_empty()).collect();
                let (status, extra, body) = match request[0].split(' ').nth(1).unwrap() {
                    "/releases/latest/download/latest.json" => ("302 Found", moved.as_str(), &b""[..]),
                    path if path == installer => ("200 OK", "", content),
                    path if path.ends_with("/latest.json") => ("200 OK", "", latest.as_bytes()),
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

    fn updater(name: &str, place: String) -> Updater {
        let folder = std::env::temp_dir().join(format!("b3r-mix-{name}-{}", std::process::id()));
        Updater { place, key: TEST_KEY.into(), current: Version(1, 0, 0), ..Updater::new(folder) }
    }

    #[test]
    fn downloads_a_newer_version() {
        let updater = updater("newer", pretend_github("1.0.1", b"the installer"));
        assert!(updater.install().is_err());
        assert_eq!(updater.look(), News::Ready { version: "1.0.1".into() });
        let file = updater.folder.join("b3r-mix-1.0.1-setup.exe");
        assert_eq!(fs::read(&file).unwrap(), b"the installer");
        assert_eq!(updater.look(), News::Ready { version: "1.0.1".into() });

        // Somebody changes it before it's installed.
        fs::write(&file, "something else").unwrap();
        assert!(updater.install().unwrap_err().contains("isn’t from b3r"));
        assert_eq!(updater.look(), News::Ready { version: "1.0.1".into() });
        assert_eq!(fs::read(&file).unwrap(), b"the installer", "it's right again");
        fs::remove_dir_all(&updater.folder).unwrap();
    }

    #[test]
    fn stays_calm_without_a_newer_version() {
        let updater = Updater {
            current: Version(1, 0, 1),
            ..updater("same", pretend_github("1.0.1", b"the installer"))
        };
        fs::create_dir_all(&updater.folder).unwrap();
        assert_eq!(updater.look(), News::Newest);
        assert!(!updater.folder.exists(), "old downloads are gone");
    }

    #[test]
    fn only_what_was_signed_as_this_version_is_kept() {
        for (name, version, content) in
            [("damaged", "1.0.1", &b"the inst"[..]), ("renamed", "1.0.2", b"the installer")]
        {
            let updater = updater(name, pretend_github(version, content));
            let News::Failed { reason } = updater.look() else { panic!("{name} can't work") };
            assert!(reason.contains("isn’t from b3r"), "{reason}");
            assert!(!updater.folder.exists());
            assert!(updater.install().is_err());
        }
        let updater =
            Updater { key: OTHER_KEY.into(), ..updater("other", pretend_github("1.0.1", b"the installer")) };
        assert!(matches!(updater.look(), News::Failed { .. }), "somebody else signed it");
    }

    #[test]
    fn without_internet_it_says_so() {
        let gone = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        let updater = updater("offline", format!("http://{gone}/releases"));
        let News::Failed { reason } = updater.look() else { panic!("it can't work") };
        assert!(reason.contains("internet"), "{reason}");
    }
}
