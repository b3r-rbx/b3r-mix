//! Programs that b3r Mix knows by name.

use serde::Serialize;

/// The ones that take in sound, and that the guide helps with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Program {
    Voicemod,
    Discord,
    Roblox,
    TeamSpeak,
    Steam,
    Obs,
    Nvidia,
}

impl Program {
    pub const ALL: [Program; 7] = [
        Program::Voicemod,
        Program::Discord,
        Program::Roblox,
        Program::TeamSpeak,
        Program::Steam,
        Program::Obs,
        Program::Nvidia,
    ];

    pub fn of(exe: &str) -> Option<Self> {
        let exe = exe.to_lowercase();
        Some(match exe.as_str() {
            "discord.exe" | "discordptb.exe" | "discordcanary.exe" => Program::Discord,
            "robloxplayerbeta.exe" => Program::Roblox,
            "ts3client_win64.exe" | "ts3client_win32.exe" | "teamspeak.exe" => Program::TeamSpeak,
            // Everything in its windows, voice chat included, runs in the second one.
            "steam.exe" | "steamwebhelper.exe" => Program::Steam,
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

    /// Whether friends talk in it, and hear the voice mix as your mic.
    pub fn is_for_friends(self) -> bool {
        matches!(self, Program::Discord | Program::Roblox | Program::TeamSpeak | Program::Steam)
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
        assert_eq!(Program::of("ts3client_win64.exe"), Some(Program::TeamSpeak));
        assert_eq!(Program::of("notepad.exe"), None);
        assert!(is_browser("Chrome.exe") && !is_browser("msedgewebview2.exe"));
    }
}
