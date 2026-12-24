//! Decides which running programs belong to which channel.
//!
//! Windows can hand over the sound of one process together with everything it
//! started. Nothing may be in two of those groups, or it would be heard twice.

use crate::mixer::INPUTS;
use crate::model::Input;
use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Process {
    pub pid: u32,
    pub parent: u32,
    pub exe: String,
}

/// The programs behind one channel.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Share {
    /// Whether the chosen app is open. Always true for "all other apps".
    pub open: bool,
    /// Listening to these, each with everything it started, gives the whole sound.
    pub roots: Vec<u32>,
    /// Everyone whose volume belongs to this channel.
    pub members: HashSet<u32>,
}

/// More separate apps than this at once would only cost time.
const MOST_ROOTS: usize = 12;

/// Programs that play a finished mix or your own voice. As "another app" they would
/// send it round in circles.
fn is_audio_tool(exe: &str) -> bool {
    let exe = exe.to_lowercase();
    exe.starts_with("voicemod")
        || ["obs64.exe", "obs32.exe", "streamlabs obs.exe", "streamlabs desktop.exe"].contains(&exe.as_str())
}

/// `playing` are the processes that have sound open, and `own` is b3r Mix itself.
/// Channels that don't listen to apps get nothing.
pub fn divide(
    all: &[Process],
    playing: &HashSet<u32>,
    inputs: &[Input; INPUTS],
    own: u32,
) -> [Option<Share>; INPUTS] {
    let mut shares: [Option<Share>; INPUTS] = Default::default();
    let mut taken = tree(all, own);
    for process in all.iter().filter(|p| is_audio_tool(&p.exe)) {
        taken.extend(tree(all, process.pid));
    }

    for (share, input) in shares.iter_mut().zip(inputs) {
        let Input::App { exe } = input else { continue };
        let new = share.insert(Share::default());
        for root in starters(all, exe) {
            new.open = true;
            if !taken.contains(&root) {
                let members = tree(all, root);
                taken.extend(&members);
                new.members.extend(members);
                new.roots.push(root);
            }
        }
        // An app that was opened several times. Quiet copies aren't worth listening to.
        if new.roots.len() > 1 && new.roots.iter().any(|root| plays(all, *root, playing)) {
            new.roots.retain(|root| plays(all, *root, playing));
        }
        new.roots.truncate(MOST_ROOTS);
    }

    if let Some(share) = inputs.iter().position(|i| *i == Input::Others).map(|i| &mut shares[i]) {
        let free = |pid: u32| tree(all, pid).is_disjoint(&taken);
        let mut each: Vec<u32> = playing.iter().copied().filter(|pid| *pid != 0 && free(*pid)).collect();
        each.sort_unstable();
        // Leaves out whatever another one started already.
        let mut roots: Vec<u32> = Vec::new();
        for pid in each {
            if !roots.iter().any(|root| tree(all, *root).contains(&pid)) {
                let below = tree(all, pid);
                roots.retain(|root| !below.contains(root));
                roots.push(pid);
            }
        }
        roots.truncate(MOST_ROOTS);
        let members = roots.iter().flat_map(|root| tree(all, *root)).collect();
        *share = Some(Share { open: true, roots, members });
    }
    shares
}

fn plays(all: &[Process], root: u32, playing: &HashSet<u32>) -> bool {
    !tree(all, root).is_disjoint(playing)
}

/// A process and everything it started.
fn tree(all: &[Process], root: u32) -> HashSet<u32> {
    let mut found = HashSet::from([root]);
    let mut open = vec![root];
    while let Some(parent) = open.pop() {
        for child in all.iter().filter(|p| p.parent == parent) {
            if found.insert(child.pid) {
                open.push(child.pid);
            }
        }
    }
    found
}

/// Apps such as Discord run as many processes with one name. These are the ones that
/// started the others, with the biggest family first.
pub fn starters(all: &[Process], exe: &str) -> Vec<u32> {
    let same: Vec<&Process> = all.iter().filter(|p| p.exe.eq_ignore_ascii_case(exe)).collect();
    let mut first: Vec<&&Process> = same
        .iter()
        .filter(|p| !same.iter().any(|other| other.pid == p.parent && other.pid != p.pid))
        .collect();
    first.sort_by_key(|p| {
        let children = same.iter().filter(|c| c.parent == p.pid).count();
        (std::cmp::Reverse(children), p.pid)
    });
    first.iter().map(|p| p.pid).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const OWN: u32 = 900;

    fn processes(list: &[(u32, u32, &str)]) -> Vec<Process> {
        let own = [(1, 0, "explorer.exe"), (OWN, 1, "b3r-mix.exe"), (901, OWN, "msedgewebview2.exe")];
        list.iter()
            .chain(&own)
            .map(|(pid, parent, exe)| Process { pid: *pid, parent: *parent, exe: exe.to_string() })
            .collect()
    }

    fn app(exe: &str) -> Input {
        Input::App { exe: exe.into() }
    }

    /// Voicemod, backup, game, Discord and music.
    fn usual() -> [Input; INPUTS] {
        [Input::None, Input::None, Input::Others, app("Discord.exe"), app("Spotify.exe")]
    }

    fn roots(shares: &[Option<Share>; INPUTS], slot: usize) -> Vec<u32> {
        shares[slot].as_ref().map(|s| s.roots.clone()).unwrap_or_default()
    }

    #[test]
    fn every_app_ends_up_in_one_channel() {
        let all = processes(&[
            (10, 1, "Discord.exe"),
            (11, 10, "Discord.exe"),
            (20, 1, "steam.exe"),
            (21, 20, "game.exe"),
            (30, 1, "chrome.exe"),
            (31, 30, "chrome.exe"),
        ]);
        let playing = HashSet::from([0, 11, 21, 31, 901]);
        let shares = divide(&all, &playing, &usual(), OWN);

        assert!(shares[0].is_none() && shares[1].is_none());
        assert_eq!(roots(&shares, 2), [21, 31]);
        assert_eq!(roots(&shares, 3), [10]);
        assert_eq!(shares[3].as_ref().unwrap().members, HashSet::from([10, 11]));
        assert_eq!(shares[4], Some(Share::default()), "Spotify isn't open");
    }

    #[test]
    fn a_game_and_its_launcher_are_heard_once() {
        let all = processes(&[(20, 1, "steam.exe"), (21, 20, "game.exe")]);
        let shares = divide(&all, &HashSet::from([20, 21]), &usual(), OWN);
        assert_eq!(roots(&shares, 2), [20]);
        assert_eq!(shares[2].as_ref().unwrap().members, HashSet::from([20, 21]));
    }

    #[test]
    fn what_started_discord_or_b3r_mix_is_left_out() {
        // Listening to explorer.exe would bring in Discord and b3r Mix as well.
        let all = processes(&[(10, 1, "Discord.exe"), (21, 1, "game.exe")]);
        let shares = divide(&all, &HashSet::from([1, 10, 21]), &usual(), OWN);
        assert_eq!(roots(&shares, 2), [21]);
    }

    #[test]
    fn obs_and_voicemod_never_count_as_another_app() {
        let all = processes(&[(40, 1, "obs64.exe"), (50, 1, "VoicemodV3.exe"), (51, 50, "helper.exe")]);
        let shares = divide(&all, &HashSet::from([40, 50, 51]), &usual(), OWN);
        assert!(roots(&shares, 2).is_empty());
    }

    #[test]
    fn an_app_that_is_open_twice_is_heard_where_it_plays() {
        let all = processes(&[(10, 1, "Discord.exe"), (12, 1, "discord.exe"), (13, 12, "discord.exe")]);
        let quiet = divide(&all, &HashSet::new(), &usual(), OWN);
        assert_eq!(roots(&quiet, 3), [12, 10]);
        let playing = divide(&all, &HashSet::from([10]), &usual(), OWN);
        assert_eq!(roots(&playing, 3), [10]);
    }

    #[test]
    fn an_app_chosen_for_two_channels_only_counts_for_the_first() {
        let all = processes(&[(10, 1, "chrome.exe")]);
        let inputs = [Input::None, Input::None, app("chrome.exe"), app("chrome.exe"), Input::Others];
        let shares = divide(&all, &HashSet::from([10]), &inputs, OWN);
        assert_eq!(roots(&shares, 2), [10]);
        assert!(roots(&shares, 3).is_empty());
        assert!(roots(&shares, 4).is_empty());
        assert!(shares[3].as_ref().unwrap().open);
    }

    #[test]
    fn numbers_that_point_in_a_circle_do_no_harm() {
        let all = processes(&[(10, 11, "a.exe"), (11, 10, "b.exe")]);
        let shares = divide(&all, &HashSet::from([10, 11]), &usual(), OWN);
        assert_eq!(roots(&shares, 2), [10]);
    }
}
