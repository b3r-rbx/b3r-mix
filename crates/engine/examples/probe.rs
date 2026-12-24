//! Tries the engine on real devices from the command line.
//!
//!     probe list
//!     probe tone <playback device> <hz> <volume 0-1> <seconds>
//!     probe beep <playback device> <seconds>
//!     probe listen <recording|playback|app> <device or exe> <seconds> <hz>...
//!     probe delay <recording|playback|app> <first> <recording|playback|app> <second> <seconds>
//!     probe run <settings.json> <seconds>
//!     probe volume <exe>
//!     probe cables <create|find|remove>
//!
//! `listen` prints how strong each tone is, in how many 20 ms pieces the first one
//! broke up, and how much noise there is beside it. `delay` hears the beeps in two places and prints how many
//! milliseconds later they reach the second one. `volume` prints how loud Windows
//! plays an app. `cables` needs Steam, and administrator rights to change anything.

use b3rmix_engine::apps;
use b3rmix_engine::backend::{self, Failure, Run, Sessions};
use b3rmix_engine::cables::{self, Cable, CableError};
use b3rmix_engine::engine::{self, Engine};
use b3rmix_engine::model::{DeviceRef, Input, Settings};
use b3rmix_engine::puller::Puller;
use b3rmix_engine::ring::Ring;
use b3rmix_engine::{Frame, SAMPLE_RATE};
use std::f64::consts::TAU;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["list"] => {
            let list = engine::list_devices()?;
            println!("{}", serde_json::to_string_pretty(&list).unwrap());
            Ok(())
        }
        ["tone", name, hz, volume, seconds] => {
            let (hz, volume) = (number(hz)?, number(volume)?);
            play(name, number(seconds)?, move |time| (time * hz * TAU).sin() * volume)
        }
        ["beep", name, seconds] => play(name, number(seconds)?, |time| {
            if time % 0.5 < 0.05 {
                (time * 1000.0 * TAU).sin() * 0.5
            } else {
                0.0
            }
        }),
        ["listen", kind, name, seconds, ref tones @ ..] => {
            let tones = tones.iter().map(|t| number(t)).collect::<Result<Vec<_>, _>>()?;
            listen(&source(kind, name)?, number(seconds)?, &tones)
        }
        ["delay", kind_a, a, kind_b, b, seconds] => {
            delay(&source(kind_a, a)?, &source(kind_b, b)?, number(seconds)?)
        }
        ["run", file, seconds] => run(file, number(seconds)?),
        ["volume", exe] => volume(exe),
        ["cables", what] => {
            match what {
                "create" => cables::create().map_err(CableError::text)?,
                "remove" => cables::remove().map_err(CableError::text)?,
                _ => {}
            }
            println!("{:#?}", Cable::ALL.map(cables::find));
            Ok(())
        }
        _ => Err("use: probe list | tone | beep | listen | delay | run | volume | cables".into()),
    }
}

fn source(kind: &str, name: &str) -> Result<Input, String> {
    let device = DeviceRef { id: String::new(), name: name.into() };
    Ok(match kind {
        "recording" => Input::Recording(device),
        "playback" => Input::Playback(device),
        "app" => Input::App { exe: name.into() },
        _ => return Err(format!("can't listen to a {kind}")),
    })
}

fn number(text: &str) -> Result<f64, String> {
    text.parse().map_err(|_| format!("{text} is not a number"))
}

fn explain(failure: Failure) -> String {
    match failure {
        Failure::Missing => "not found or gone".into(),
        Failure::Failed(reason) => reason,
    }
}

fn play(name: &str, seconds: f64, wave: impl Fn(f64) -> f64 + Send + 'static) -> Result<(), String> {
    let ring = Arc::new(Ring::default());
    let stop = Arc::new(AtomicBool::new(false));
    {
        let (ring, stop) = (ring.clone(), stop.clone());
        std::thread::spawn(move || {
            let start = Instant::now();
            let mut made = 0u64;
            while start.elapsed().as_secs_f64() < seconds {
                let due = (start.elapsed().as_secs_f64() * SAMPLE_RATE as f64) as u64 + 480;
                let frames: Vec<Frame> =
                    (made..due).map(|n| [wave(n as f64 / SAMPLE_RATE as f64) as f32; 2]).collect();
                ring.push(&frames);
                made = due;
                std::thread::sleep(Duration::from_millis(5));
            }
            stop.store(true, Ordering::Relaxed);
        });
    }
    backend::prepare_audio_thread();
    let device = DeviceRef { id: String::new(), name: name.into() };
    backend::render(&device, &mut Puller::new(ring), &Run { stop: &stop, started: &|| {} }).map_err(explain)
}

/// Records for a while. Also gives the time of the first frame, in seconds after
/// `start`, worked out from the packets that arrived with the least delay.
fn record(input: &Input, start: Instant, seconds: f64) -> Result<(Vec<Frame>, f64), String> {
    let ring = Ring::default();
    let stop = AtomicBool::new(false);
    let mut frames = Vec::new();
    let mut began = f64::MAX;
    std::thread::scope(|scope| {
        let stream = scope.spawn(|| {
            backend::prepare_audio_thread();
            let run = Run { stop: &stop, started: &|| {} };
            match input {
                Input::App { exe } => match apps::starters(&backend::processes(), exe).first() {
                    Some(pid) => backend::listen(*pid, &run, |frames, _| ring.push(frames)),
                    None => Err(Failure::Missing),
                },
                device => backend::capture(device, &ring, &run),
            }
            .map_err(explain)
        });
        while start.elapsed().as_secs_f64() < seconds && !stream.is_finished() {
            std::thread::sleep(Duration::from_millis(1));
            let before = frames.len();
            ring.pop_into(&mut frames, usize::MAX);
            if frames.len() > before {
                let length = frames.len() as f64 / SAMPLE_RATE as f64;
                began = began.min(start.elapsed().as_secs_f64() - length);
            }
        }
        stop.store(true, Ordering::Relaxed);
        stream.join().expect("the stream thread ends")
    })?;
    Ok((frames, began))
}

fn delay(first: &Input, second: &Input, seconds: f64) -> Result<(), String> {
    let start = Instant::now();
    let beeps = |input| -> Result<Vec<f64>, String> {
        let (frames, began) = record(input, start, seconds)?;
        let mut found = Vec::new();
        let mut quiet = 0;
        for (n, frame) in frames.iter().enumerate() {
            if frame[0].abs() < 0.02 {
                quiet += 1;
            } else {
                if quiet > SAMPLE_RATE / 5 {
                    found.push(began + n as f64 / SAMPLE_RATE as f64);
                }
                quiet = 0;
            }
        }
        Ok(found)
    };
    let (a, b) = std::thread::scope(|scope| {
        let a = scope.spawn(|| beeps(first));
        let b = beeps(second);
        (a.join().expect("the first recording ends"), b)
    });
    let (a, b) = (a?, b?);
    let mut delays: Vec<f64> =
        a.iter().filter_map(|a| b.iter().map(|b| b - a).find(|d| (-0.02..0.4).contains(d))).collect();
    delays.sort_by(f64::total_cmp);
    let middle = delays.get(delays.len() / 2).ok_or(format!(
        "heard {} and {} beeps, none together",
        a.len(),
        b.len()
    ))?;
    println!("{}", serde_json::json!({ "ms": round(middle * 1000.0), "beeps": delays.len() }));
    Ok(())
}

fn listen(input: &Input, seconds: f64, tones: &[f64]) -> Result<(), String> {
    let (frames, _) = record(input, Instant::now(), seconds)?;

    // Leave out the start, where fades are still settling.
    let frames = &frames[frames.len().min(SAMPLE_RATE as usize / 2)..];
    let mut report = serde_json::Map::new();
    report.insert("frames".into(), frames.len().into());
    let peak = frames.iter().flatten().fold(0.0f32, |peak, s| peak.max(s.abs()));
    report.insert("peak".into(), round(peak as f64).into());
    for (n, &hz) in tones.iter().enumerate() {
        // Short pieces, because the clocks of two devices drift apart over time.
        let pieces: Vec<f64> = frames.chunks_exact(PIECE).map(|p| strength(p, hz)).collect();
        let average = pieces.iter().sum::<f64>() / pieces.len().max(1) as f64;
        report.insert(format!("{hz}"), round(average).into());
        if n == 0 {
            let broken = pieces.iter().filter(|p| **p < average * 0.8).count();
            report.insert("broken".into(), broken.into());
            let mut noise: Vec<f64> = frames.chunks_exact(PIECE).map(|p| noise(p, hz)).collect();
            noise.sort_by(f64::total_cmp);
            report.insert("noiseDb".into(), round(noise.get(noise.len() / 2).copied().unwrap_or(0.0)).into());
        }
    }
    println!("{}", serde_json::Value::Object(report));
    Ok(())
}

/// 20 ms, in which every multiple of 50 Hz can be told apart.
const PIECE: usize = 960;

/// The amplitude of one frequency.
fn strength(frames: &[Frame], hz: f64) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    for (n, frame) in frames.iter().enumerate() {
        let angle = n as f64 * hz / SAMPLE_RATE as f64 * TAU;
        re += frame[0] as f64 * angle.cos();
        im += frame[0] as f64 * angle.sin();
    }
    2.0 * (re * re + im * im).sqrt() / frames.len() as f64
}

/// How far everything else is below that frequency.
fn noise(frames: &[Frame], hz: f64) -> f64 {
    let all = frames.iter().map(|f| (f[0] as f64).powi(2)).sum::<f64>() / frames.len() as f64;
    let tone = strength(frames, hz).powi(2) / 2.0;
    10.0 * ((all - tone).max(1e-20) / tone.max(1e-20)).log10()
}

fn round(value: f64) -> f64 {
    (value * 10_000.0).round() / 10_000.0
}

fn run(file: &str, seconds: f64) -> Result<(), String> {
    let text = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
    let settings = Settings::from_json(&text).map_err(|e| e.to_string())?;
    let engine = Engine::start(&settings, std::env::temp_dir().join("b3r-mix-probe-volumes.json"));
    let start = Instant::now();
    while start.elapsed().as_secs_f64() < seconds {
        std::thread::sleep(Duration::from_secs(1));
        println!(
            "{} {}",
            serde_json::to_string(&engine.status()).unwrap(),
            serde_json::to_string(&engine.meters()).unwrap()
        );
    }
    Ok(())
}

fn volume(exe: &str) -> Result<(), String> {
    backend::prepare_audio_thread();
    let processes = backend::processes();
    let ours = |pid| processes.iter().any(|p| p.pid == pid && p.exe.eq_ignore_ascii_case(exe));
    let sessions = Sessions::new(Arc::default())?.list();
    let volumes: Vec<f32> = sessions.iter().filter(|s| ours(s.pid)).filter_map(|s| s.volume()).collect();
    println!("{}", serde_json::json!({ "volumes": volumes }));
    Ok(())
}
