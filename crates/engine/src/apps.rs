//! Decides which running programs belong to which channel.
//!
//! Windows can hand over the sound of one process together with everything it
//! started. Nothing may be in two of those groups, or it would be heard twice.

use crate::model::{Input, INPUTS};
use crate::programs::{is_browser, Program};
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

/// `players` are the processes that play sound or did before, the ones that do now first.
/// `own` is b3r Mix itself. Channels that don't listen to apps get nothing.
pub fn divide(
    all: &[Process],
    players: &[u32],
    inputs: &[Input; INPUTS],
    own: u32,
) -> [Option<Share>; INPUTS] {
    let mut shares: [Option<Share>; INPUTS] = Default::default();
    let mut taken = tree(all, own);
    taken.extend(belonging_to(all, Program::is_audio_tool));
    let chosen: Vec<&str> = inputs
        .iter()
        .filter_map(|input| match input {
            Input::App { exe, .. } => Some(exe.as_str()),
            _ => None,
        })
        .collect();

    let slots = |kind: fn(&Input) -> bool| (0..INPUTS).filter(move |slot| kind(&inputs[*slot]));
    for slot in slots(|input| matches!(input, Input::App { .. })) {
        let Input::App { exe, .. } = &inputs[slot] else { continue };
        let share = shares[slot].insert(Share::default());
        share.add(all, players, exe, &chosen, &mut taken);
    }
    if let Some(slot) = slots(|input| *input == Input::Browsers).next() {
        let share = shares[slot].insert(Share::default());
        let mut open: Vec<&str> = Vec::new();
        for exe in all.iter().map(|p| p.exe.as_str()).filter(|exe| is_browser(exe)) {
            if !open.iter().chain(&chosen).any(|known| known.eq_ignore_ascii_case(exe)) {
                open.push(exe);
            }
        }
        for exe in open {
            share.add(all, players, exe, &chosen, &mut taken);
        }
    }
    if let Some(slot) = slots(|input| *input == Input::Others).next() {
        let free = |pid: &u32| *pid != 0 && tree(all, *pid).is_disjoint(&taken);
        let roots = heads(all, players.iter().copied().filter(free));
        let members = roots.iter().flat_map(|root| tree(all, *root)).collect();
        shares[slot] = Some(Share { open: true, roots, members });
    }
    for share in shares.iter_mut().flatten() {
        share.roots.truncate(MOST_ROOTS);
    }
    shares
}

impl Share {
    /// Adds one app with everything it started, apart from what is an app of its own: a
    /// link in Discord can open a browser, and a browser can start a game.
    fn add(
        &mut self,
        all: &[Process],
        players: &[u32],
        exe: &str,
        chosen: &[&str],
        taken: &mut HashSet<u32>,
    ) {
        let opens_others = is_browser(exe) || Program::of(exe) == Some(Program::Discord);
        let is_other = |p: &Process| {
            opens_others || is_browser(&p.exe) || chosen.iter().any(|c| c.eq_ignore_ascii_case(&p.exe))
        };
        let is_own = |p: &Process| p.exe.eq_ignore_ascii_case(exe) || !is_other(p);
        let mut roots = Vec::new();
        for starter in starters(all, exe) {
            self.open = true;
            if taken.contains(&starter) {
                continue;
            }
            let members = family(all, starter, |p| !taken.contains(&p.pid) && is_own(p));
            let everyone = tree(all, starter);
            let playing = |pid: &u32| players.contains(pid) && everyone.contains(pid);
            if players.iter().filter(|pid| playing(pid)).all(|pid| members.contains(pid)) {
                roots.push(starter);
            } else {
                // Listening to all of it would bring in something that isn't part of it.
                roots.extend(heads(all, players.iter().copied().filter(|pid| members.contains(pid))));
            }
            self.members.extend(&members);
            taken.extend(members);
        }
        // An app that was opened several times. Quiet copies aren't worth listening to.
        let plays = |root: &u32| tree(all, *root).iter().any(|pid| players.contains(pid));
        if roots.len() > 1 && roots.iter().any(plays) {
            roots.retain(plays);
        }
        self.roots.extend(roots);
    }
}

/// Leaves out whatever another one of these started already.
fn heads(all: &[Process], pids: impl Iterator<Item = u32>) -> Vec<u32> {
    let mut heads: Vec<u32> = Vec::new();
    for pid in pids {
        if !heads.iter().any(|head| tree(all, *head).contains(&pid)) {
            let below = tree(all, pid);
            heads.retain(|head| !below.contains(head));
            heads.push(pid);
        }
    }
    heads
}

/// A process and everything it started.
pub fn tree(all: &[Process], root: u32) -> HashSet<u32> {
    family(all, root, |_| true)
}

/// The same, without the ones that don't belong to it and what those started.
fn family(all: &[Process], root: u32, belongs: impl Fn(&Process) -> bool) -> HashSet<u32> {
    let mut found = HashSet::from([root]);
    let mut open = vec![root];
    while let Some(parent) = open.pop() {
        for child in all.iter().filter(|p| p.parent == parent && belongs(p)) {
            if found.insert(child.pid) {
                open.push(child.pid);
            }
        }
    }
    found
}

/// The processes of these programs. A browser that one of them opened, for example to sign
/// in, isn't a part of it.
pub fn belonging_to(all: &[Process], wanted: impl Fn(Program) -> bool) -> HashSet<u32> {
    let wanted = all.iter().filter(|p| Program::of(&p.exe).is_some_and(&wanted));
    wanted.flat_map(|p| family(all, p.pid, |p| !is_browser(&p.exe))).collect()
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
        Input::app(exe, "")
    }

    /// After the two mics, which aren't apps.
    fn channels<const N: usize>(each: [Input; N]) -> [Input; INPUTS] {
        let mut inputs: [Input; INPUTS] = Default::default();
        inputs[2..].iter_mut().zip(each).for_each(|(input, channel)| *input = channel);
        inputs
    }

    /// Game, Discord, music and browser.
    fn usual() -> [Input; INPUTS] {
        channels([Input::Others, app("Discord.exe"), app("Spotify.exe"), Input::Browsers])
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
        let shares = divide(&all, &[0, 11, 21, 31, 901], &usual(), OWN);

        assert!(shares[0].is_none() && shares[1].is_none());
        assert_eq!(roots(&shares, 2), [21]);
        assert_eq!(roots(&shares, 3), [10]);
        assert_eq!(shares[3].as_ref().unwrap().members, HashSet::from([10, 11]));
        assert_eq!(shares[4], Some(Share::default()), "Spotify isn't open");
        assert_eq!(roots(&shares, 5), [30]);

        let mut inputs = usual();
        inputs[5] = Input::None;
        assert_eq!(
            roots(&divide(&all, &[21, 31], &inputs, OWN), 2),
            [21, 31],
            "browsers are other apps, too"
        );
    }

    #[test]
    fn a_game_started_from_a_website_is_no_browser() {
        let all = processes(&[
            (30, 1, "chrome.exe"),
            (31, 30, "chrome.exe"),
            (32, 30, "chrome.exe"),
            (40, 30, "RobloxPlayerBeta.exe"),
        ]);
        let shares = divide(&all, &[31, 40], &usual(), OWN);
        assert_eq!(roots(&shares, 5), [31], "listening to all of Chrome would bring in the game");
        assert_eq!(shares[5].as_ref().unwrap().members, HashSet::from([30, 31, 32]));
        assert_eq!(roots(&shares, 2), [40]);
    }

    #[test]
    fn what_discord_opens_is_not_discord() {
        let all = processes(&[
            (10, 1, "Discord.exe"),
            (11, 10, "Discord.exe"),
            (30, 10, "firefox.exe"),
            (40, 10, "RobloxPlayerBeta.exe"),
        ]);
        let shares = divide(&all, &[11, 30, 40], &usual(), OWN);
        assert_eq!((roots(&shares, 2), roots(&shares, 3), roots(&shares, 5)), (vec![40], vec![11], vec![30]));
    }

    #[test]
    fn a_browser_chosen_for_the_music_is_only_heard_there() {
        let all = processes(&[(30, 1, "chrome.exe"), (31, 30, "chrome.exe"), (35, 1, "msedge.exe")]);
        let mut inputs = usual();
        inputs[4] = app("chrome.exe");
        let shares = divide(&all, &[31, 35], &inputs, OWN);
        assert_eq!((roots(&shares, 4), roots(&shares, 5)), (vec![30], vec![35]));
    }

    #[test]
    fn a_game_and_its_launcher_are_heard_once() {
        let all = processes(&[(20, 1, "steam.exe"), (21, 20, "game.exe")]);
        let shares = divide(&all, &[20, 21], &usual(), OWN);
        assert_eq!(roots(&shares, 2), [20]);
        assert_eq!(shares[2].as_ref().unwrap().members, HashSet::from([20, 21]));
    }

    #[test]
    fn what_started_discord_or_b3r_mix_is_left_out() {
        // Listening to explorer.exe would bring in Discord and b3r Mix as well.
        let all = processes(&[(10, 1, "Discord.exe"), (21, 1, "game.exe")]);
        let shares = divide(&all, &[1, 10, 21], &usual(), OWN);
        assert_eq!(roots(&shares, 2), [21]);
    }

    #[test]
    fn obs_and_voicemod_never_count_as_another_app() {
        let all = processes(&[
            (40, 1, "obs64.exe"),
            (50, 1, "VoicemodV3.exe"),
            (51, 50, "helper.exe"),
            (52, 50, "chrome.exe"),
        ]);
        let shares = divide(&all, &[40, 50, 51, 52], &usual(), OWN);
        assert!(roots(&shares, 2).is_empty());
        assert_eq!(roots(&shares, 5), [52], "the browser it opened to sign in is still one");
    }

    #[test]
    fn an_app_that_is_open_twice_is_heard_where_it_plays() {
        let all = processes(&[(10, 1, "Discord.exe"), (12, 1, "discord.exe"), (13, 12, "discord.exe")]);
        let quiet = divide(&all, &[], &usual(), OWN);
        assert_eq!(roots(&quiet, 3), [12, 10]);
        let playing = divide(&all, &[10], &usual(), OWN);
        assert_eq!(roots(&playing, 3), [10]);
    }

    #[test]
    fn an_app_chosen_for_two_channels_only_counts_for_the_first() {
        let all = processes(&[(10, 1, "chrome.exe")]);
        let chrome = || app("chrome.exe");
        let inputs = channels([chrome(), chrome(), Input::Others, Input::Browsers]);
        let shares = divide(&all, &[10], &inputs, OWN);
        assert_eq!(roots(&shares, 2), [10]);
        assert!((3..6).all(|slot| roots(&shares, slot).is_empty()));
        assert!(shares[3].as_ref().unwrap().open);
    }

    #[test]
    fn numbers_that_point_in_a_circle_do_no_harm() {
        let all = processes(&[(10, 11, "a.exe"), (11, 10, "b.exe")]);
        let shares = divide(&all, &[10, 11], &usual(), OWN);
        assert_eq!(roots(&shares, 2), [10]);
    }
}
