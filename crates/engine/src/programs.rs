//! Programs that b3r Mix knows by name.

use serde::Serialize;

/// The ones that take in sound, and that the setup guide helps with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Program {
    Voicemod,
    Discord,
    Roblox,
    Obs,
    Nvidia,
}

impl Program {
    pub const ALL: [Program; 5] =
        [Program::Voicemod, Program::Discord, Program::Roblox, Program::Obs, Program::Nvidia];

    pub fn of(exe: &str) -> Option<Self> {
        let exe = exe.to_lowercase();
        Some(match exe.as_str() {
            "discord.exe" | "discordptb.exe" | "discordcanary.exe" => Program::Discord,
            "robloxplayerbeta.exe" => Program::Roblox,
            "obs64.exe" | "obs32.exe" | "streamlabs obs.exe" | "streamlabs desktop.exe" => Program::Obs,
            _ if exe.starts_with("voicemod") => Program::Voicemod,
            // Cleans up a mic and doesn't record.
            _ if exe.starts_with("nvidia broadcast") => return None,
            // Which of its programs records changes from version to version.
            _ if ["nvcontainer", "nvidia ", "nvsphelper"].iter().any(|start| exe.starts_with(start)) => {
                Program::Nvidia
            }
            _ => return None,
        })
    }

    /// Whether it plays a finished mix or your own voice. As "another app" it would send
    /// that round in circles.
    pub fn is_audio_tool(self) -> bool {
        matches!(self, Program::Voicemod | Program::Obs)
    }
}

const BROWSERS: [&str; 17] = [
    "arc.exe",
    "brave.exe",
    "browser.exe", // Yandex and Cốc Cốc
    "chrome.exe",
    "chromium.exe",
    "comet.exe",
    "duckduckgo.exe",
    "firefox.exe",
    "floorp.exe",
    "librewolf.exe",
    "msedge.exe",
    "opera.exe", // also Opera GX
    "thorium.exe",
    "vivaldi.exe",
    "waterfox.exe",
    "whale.exe",
    "zen.exe",
];

pub fn is_browser(exe: &str) -> bool {
    BROWSERS.iter().any(|browser| browser.eq_ignore_ascii_case(exe))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_are_known_by_their_files() {
        assert_eq!(Program::of("Discord.exe"), Some(Program::Discord));
        assert_eq!(Program::of("VoicemodV3.exe"), Some(Program::Voicemod));
        assert_eq!(Program::of("NVIDIA Overlay.exe"), Some(Program::Nvidia));
        assert_eq!(Program::of("nvcontainer.exe"), Some(Program::Nvidia));
        assert_eq!(Program::of("NVIDIA Broadcast.exe"), None);
        assert_eq!(Program::of("notepad.exe"), None);
        assert!(is_browser("Chrome.exe") && !is_browser("msedgewebview2.exe"));
    }
}
