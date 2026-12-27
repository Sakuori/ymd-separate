//! The program as ymd runs it. The tests that separate need the models, so they are ignored
//! unless asked for:
//!
//! `scripts/models.py get && cargo test --release -- --include-ignored`
//!
//! `YMD_SEPARATE_BIN` tests another copy of the program, such as the one of a package. The best
//! model runs on the processor, unless `YMD_SEPARATE_GPU` is there.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const RATE: usize = 44_100;
const QUICK: &str = "kuielab-vocals.onnx";
const BEST: &str = "kim-vocals-q8_0.gguf";

/// Eleven seconds of a speech by John F. Kennedy, which is of everybody, at 16 kHz.
const VOICE: &[u8] = include_bytes!("voice.pcm");

fn program() -> PathBuf {
    let built = env!("CARGO_BIN_EXE_ymd-separate");
    std::env::var_os("YMD_SEPARATE_BIN").map_or_else(|| built.into(), PathBuf::from)
}

/// A folder of a test, gone when it ends.
struct Folder(PathBuf);

impl Folder {
    /// The name has a space, quotes and letters of others, as those of the people do.
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("ymd {} «{n}» ñ 歌", std::process::id());
        // On the same disk as the programs, so that they can be linked.
        let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn file(&self, name: &str, body: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, body).unwrap();
        path
    }

    /// The program next to the engine that pretends.
    fn with_fake_engine(&self) -> PathBuf {
        let built = Path::new(env!("CARGO_BIN_EXE_ymd-separate"));
        let extension = std::env::consts::EXE_SUFFIX;
        let fake = format!("examples/fake-engine{extension}");
        let engine = format!("ymd-separate-gpu{extension}");
        place(&built.with_file_name(fake), &self.0.join(engine));
        let program = self.0.join(format!("ymd-separate{extension}"));
        place(built, &program);
        program
    }

    /// A model of the right size, that tells the engine that pretends what to do.
    fn model(&self, behavior: &str) -> PathBuf {
        let path = self.file("model.gguf", format!("GGUF{behavior}").as_bytes());
        whole(&path, BEST);
        path
    }

    /// A folder like that of Windows, with the driver of a graphics card.
    fn windows(&self) -> PathBuf {
        let windows = self.0.join("Windows");
        std::fs::create_dir_all(windows.join("System32")).unwrap();
        std::fs::write(windows.join("System32/vulkan-1.dll"), "").unwrap();
        windows
    }

    fn out(&self) -> PathBuf {
        let out = self.0.join("tracks");
        std::fs::create_dir(&out).unwrap();
        out
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Puts a program in another place. Linux doesn't run one that somebody has open to write, and what
/// another test starts at that moment has it for an instant: there, nothing is written.
fn place(program: &Path, to: &Path) {
    if cfg!(unix) {
        std::fs::hard_link(program, to).unwrap();
    } else {
        std::fs::copy(program, to).unwrap();
    }
}

/// Makes a file as large as one of the models. What is missing is zeros, which take no space.
fn whole(file: &Path, model: &str) {
    let known: Value = serde_json::from_str(include_str!("../models.lock.json")).unwrap();
    let file = std::fs::File::options().write(true).open(file).unwrap();
    file.set_len(known[model]["size"].as_u64().unwrap())
        .unwrap();
}

/// Whether it ended well, and what it said.
fn run(command: &mut Command) -> (bool, Vec<Value>) {
    let output = command.stderr(Stdio::piped()).output().unwrap();
    let said = String::from_utf8(output.stdout).unwrap();
    let said = said.lines().map(|line| serde_json::from_str(line).unwrap());
    let said = said.collect();
    let errors = String::from_utf8_lossy(&output.stderr);
    assert_eq!(errors, "", "it says everything through the protocol");
    (output.status.success(), said)
}

fn separate(program: &Path, audio: &Path, model: &Path, out: &Path) -> Command {
    let mut command = Command::new(program);
    command.args(["--protocol", "1", "--audio"]).arg(audio);
    command.arg("--model").arg(model).arg("--out").arg(out);
    command
}

/// The kind of error it ends with.
fn error((ok, said): &(bool, Vec<Value>)) -> &str {
    assert!(!ok);
    let last = said.last().unwrap();
    assert_eq!(last["type"], "error", "{said:?}");
    assert!(
        last["detail"]
            .as_str()
            .is_some_and(|detail| !detail.is_empty())
    );
    last["kind"].as_str().unwrap()
}

fn to_bytes(samples: &[i16]) -> Vec<u8> {
    samples.iter().flat_map(|s| s.to_le_bytes()).collect()
}

fn to_samples(bytes: &[u8]) -> Vec<i16> {
    let (samples, rest) = bytes.as_chunks();
    assert!(rest.is_empty());
    samples.iter().map(|s| i16::from_le_bytes(*s)).collect()
}

fn track(out: &Path, name: &str) -> Vec<i16> {
    to_samples(&std::fs::read(out.join(name)).unwrap())
}

/// Noise, so that a frame out of its place is noticed.
fn noise(frames: usize) -> Vec<i16> {
    let mut seed = 7_u32;
    let mut next = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 17) as i16 - 16_384
    };
    (0..frames * 2).map(|_| next()).collect()
}

#[test]
fn says_its_version() {
    let output = Command::new(program()).arg("--version").output().unwrap();
    let said = String::from_utf8(output.stdout).unwrap();
    assert_eq!(
        said,
        concat!("ymd-separate ", env!("CARGO_PKG_VERSION"), "\n")
    );
}

#[test]
fn says_what_it_does_not_understand() {
    let (ok, said) = run(Command::new(program()).args(["--protocol", "7"]));
    assert!(!ok);
    let detail = "this version speaks --protocol 1";
    assert_eq!(
        said,
        [json!({ "type": "error", "kind": "internal", "detail": detail })]
    );
}

#[test]
fn refuses_what_it_cannot_read() {
    let folder = Folder::new();
    let song = folder.file("song.pcm", &[0; 400]);
    let odd = folder.file("odd.pcm", &[0; 401]);
    let other = folder.file("other.onnx", b"this is not a model of anything");
    let cut = folder.file("cut.gguf", b"GGUFok");
    whole(&other, QUICK);
    let empty = folder.file("empty.onnx", b"");
    let missing = folder.0.join("missing");
    let out = folder.out();
    let refuse = |audio: &Path, model: &Path, out: &Path| {
        let said = run(&mut separate(&program(), audio, model, out));
        for name in ["voice.pcm", "instrumental.pcm"] {
            let _ = std::fs::remove_file(out.join(name));
        }
        error(&said).to_string()
    };
    assert_eq!(refuse(&missing, &other, &out), "audio");
    assert_eq!(refuse(&odd, &other, &out), "audio");
    assert_eq!(refuse(&song, &missing, &out), "model");
    assert_eq!(refuse(&song, &empty, &out), "model");
    assert_eq!(refuse(&song, &cut, &out), "model");
    assert_eq!(refuse(&song, &other, &out), "model");
    assert_eq!(refuse(&song, &other, &missing), "disk");
}

#[test]
fn a_long_song_comes_back_whole() {
    let folder = Folder::new();
    let program = folder.with_fake_engine();
    // Two segments and a bit.
    let song = noise(RATE * 700 + 13);
    let audio = folder.file("song.pcm", &to_bytes(&song));
    let model = folder.model("ok");
    let out = folder.out();
    let mut command = separate(&program, &audio, &model, &out);
    let (ok, said) = run(command.env("SystemRoot", folder.windows()));
    assert!(ok, "{said:?}");
    assert_eq!(
        said[0],
        json!({ "type": "ready", "protocol": 1, "total": 701 })
    );
    assert_eq!(said[said.len() - 1], json!({ "type": "done" }));
    let progress: Vec<_> = said[1..said.len() - 1]
        .iter()
        .map(|event| {
            assert_eq!(event["type"], "progress");
            event["done"].as_u64().unwrap()
        })
        .collect();
    assert!(progress.is_sorted_by(|a, b| a < b), "{progress:?}");
    assert_eq!(progress.last(), Some(&700));

    let (voice, rest) = (track(&out, "voice.pcm"), track(&out, "instrumental.pcm"));
    assert!(voice.len() == song.len() && rest.len() == song.len());
    for (i, song) in song.iter().enumerate() {
        let off = |track: &[i16]| (i32::from(track[i]) * 2 - i32::from(*song)).abs();
        assert!(off(&voice) <= 1 && off(&rest) <= 1, "sample {i}");
    }
    let left: Vec<_> = std::fs::read_dir(&out).unwrap().collect();
    assert_eq!(left.len(), 2, "{left:?}");
}

#[test]
fn says_what_happened_to_the_engine() {
    let folder = Folder::new();
    let program = folder.with_fake_engine();
    let audio = folder.file("song.pcm", &to_bytes(&noise(RATE)));
    for (behavior, kind) in [
        ("no card", "gpu"),
        ("", "model"),
        ("memory", "memory"),
        ("talks", "gpu"),
        ("silent", "internal"),
        ("short", "internal"),
        ("broken", "internal"),
    ] {
        let model = folder.model(behavior);
        let out = folder.out();
        let started = Instant::now();
        let mut command = separate(&program, &audio, &model, &out);
        let said = run(command.env("SystemRoot", folder.windows()));
        assert_eq!(error(&said), kind, "{behavior}");
        // It doesn't wait for one that is of no use.
        assert!(started.elapsed() < Duration::from_secs(30), "{behavior}");
        std::fs::remove_dir_all(out).unwrap();
    }
}

#[test]
fn the_processor_is_only_used_if_asked_for() {
    let folder = Folder::new();
    let program = folder.with_fake_engine();
    let audio = folder.file("song.pcm", &to_bytes(&noise(RATE)));
    for (behavior, more, works) in [
        ("wants the processor", &["--backend", "cpu"][..], true),
        ("wants the processor", &[], false),
        ("wants the card", &["--backend", "cpu"], false),
        ("wants the card", &[], true),
    ] {
        let (model, out) = (folder.model(behavior), folder.out());
        let mut command = separate(&program, &audio, &model, &out);
        // As if the person had it for something else.
        command
            .env("SystemRoot", folder.windows())
            .env("BSR_FORCE_CPU", "1");
        let (ok, said) = run(command.args(more));
        assert_eq!(ok, works, "{behavior} {more:?}: {said:?}");
        std::fs::remove_dir_all(out).unwrap();
    }
}

/// However it ends, the engine ends with it.
#[test]
fn the_engine_does_not_outlive_it() {
    let folder = Folder::new();
    let program = folder.with_fake_engine();
    let audio = folder.file("song.pcm", &to_bytes(&noise(RATE)));
    let (model, out) = (folder.model("held"), folder.out());
    let mut command = separate(&program, &audio, &model, &out);
    command.env("SystemRoot", folder.windows());
    let mut child = command.stdout(Stdio::null()).spawn().unwrap();
    let alive = out.join("alive");
    let wait = |there: bool| {
        let started = Instant::now();
        while alive.exists() != there {
            assert!(started.elapsed() < Duration::from_secs(20), "{there}");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    wait(true);
    // Without a chance to do anything about it.
    child.kill().unwrap();
    child.wait().unwrap();
    wait(false);
}

#[test]
fn needs_its_engine() {
    let folder = Folder::new();
    // Alone, without the other half of the package.
    let alone = folder
        .0
        .join(format!("ymd-separate{}", std::env::consts::EXE_SUFFIX));
    place(Path::new(env!("CARGO_BIN_EXE_ymd-separate")), &alone);
    let probe = run(Command::new(&alone).args(["--protocol", "1", "--probe"]));
    let answer = json!({ "type": "probe", "protocol": 1, "gpu": false });
    assert_eq!(probe, (true, vec![answer]));
    let audio = folder.file("song.pcm", &[0; 400]);
    let model = folder.model("ok");
    let said = run(&mut separate(&alone, &audio, &model, &folder.out()));
    assert_eq!(error(&said), "internal");
}

/// The voice of a speech over some chords: what a model has to take apart.
struct Song {
    voice: Vec<f32>,
    music: Vec<f32>,
}

impl Song {
    fn new(seconds: usize) -> Self {
        let speech = to_samples(VOICE);
        let voice = (0..seconds * RATE).map(|i| {
            let at = i as f32 * 16_000.0 / RATE as f32;
            let (i, part) = (at as usize, at.fract());
            let sample = |i: usize| f32::from(speech[i % speech.len()]) / 32_768.0;
            sample(i) * (1.0 - part) + sample(i + 1) * part
        });
        let music = (0..seconds * RATE).map(|i| {
            let time = i as f32 / RATE as f32;
            let chord = [[220.0, 277.2, 329.6], [174.6, 220.0, 261.6]][(time as usize / 2) % 2];
            // Each beat is a pluck that fades away.
            let beat = (time * 2.0).fract();
            let note = |hertz: f32| {
                let wave = |n: f32| (std::f32::consts::TAU * hertz * n * time).sin() / n;
                wave(1.0) + wave(2.0) + wave(3.0)
            };
            chord.iter().map(|hertz| note(*hertz)).sum::<f32>() * 0.06 * (-3.0 * beat).exp()
        });
        Self {
            voice: voice.collect(),
            music: music.collect(),
        }
    }

    fn bytes(&self) -> Vec<u8> {
        let both = self.voice.iter().zip(&self.music);
        let both = both.map(|(v, m)| ((v + m) * 32_768.0) as i16);
        to_bytes(&both.flat_map(|sample| [sample; 2]).collect::<Vec<_>>())
    }
}

/// How much of a track is what it has to be, in decibels.
fn likeness(expected: &[f32], track: &[i16]) -> f32 {
    let (mut signal, mut noise) = (0.0, 0.0);
    let (frames, _) = track.as_chunks();
    for (expected, [left, _]) in expected.iter().zip(frames) {
        signal += expected * expected;
        noise += (f32::from(*left) / 32_768.0 - expected).powi(2);
    }
    10.0 * (signal / noise).log10()
}

/// Decibels of the voice and of the music, which is much quieter in the song.
fn takes_the_voice_out(model: &str, seconds: usize, more: &[&str]) -> (f32, f32) {
    let folder = Folder::new();
    let song = Song::new(seconds);
    let audio = folder.file("song.pcm", &song.bytes());
    let models = Path::new(env!("CARGO_MANIFEST_DIR")).join("models");
    // With letters of others in its path too.
    let there = folder.0.join(model);
    std::fs::hard_link(models.join(model), &there)
        .or_else(|_| std::fs::copy(models.join(model), &there).map(|_| ()))
        .expect("run scripts/models.py get");
    let out = folder.out();
    let started = Instant::now();
    let (ok, said) = run(separate(&program(), &audio, &there, &out).args(more));
    let took = started.elapsed();
    assert!(ok, "{said:?}");
    let voice = likeness(&song.voice, &track(&out, "voice.pcm"));
    let music = likeness(&song.music, &track(&out, "instrumental.pcm"));
    println!("{model}: voice {voice:.1} dB, music {music:.1} dB, {seconds} s in {took:.1?}");
    (voice, music)
}

/// A song as the engine reads it.
fn wav(samples: &[u8]) -> Vec<u8> {
    let size = samples.len() as u32;
    let mut file = b"RIFF".to_vec();
    file.extend((36 + size).to_le_bytes());
    file.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
    file.extend((RATE as u32).to_le_bytes());
    file.extend((RATE as u32 * 4).to_le_bytes());
    file.extend(b"\x04\0\x10\0data");
    file.extend(size.to_le_bytes());
    file.extend(samples);
    file
}

/// The engine people get, and not the one that pretends to be it: it ends when its input closes.
#[test]
#[ignore = "needs the models"]
fn the_engine_of_the_package_lets_go() {
    let folder = Folder::new();
    let song = folder.file("song.wav", &wav(&Song::new(20).bytes()));
    let name = format!("ymd-separate-gpu{}", std::env::consts::EXE_SUFFIX);
    // On a processor it has work for minutes.
    let mut engine = Command::new(program().with_file_name(name))
        .arg(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("models")
                .join(BEST),
        )
        .args([&song, &folder.0.join("voice.wav")])
        .envs([("YMD_LEASH", "1"), ("BSR_FORCE_CPU", "1")])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut said = BufReader::new(engine.stdout.take().unwrap()).lines();
    let working = said.any(|line| line.unwrap().starts_with("Using backend"));
    assert!(working);
    std::thread::sleep(Duration::from_secs(2));
    assert!(engine.try_wait().unwrap().is_none(), "it ended alone");
    drop(engine.stdin.take());
    let started = Instant::now();
    while engine.try_wait().unwrap().is_none() {
        if started.elapsed() > Duration::from_secs(20) {
            engine.kill().unwrap();
            panic!("it goes on without the program");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
#[ignore = "needs the models"]
fn the_quick_model_takes_the_voice_out() {
    let (voice, music) = takes_the_voice_out(QUICK, 20, &[]);
    // What ONNX Runtime gets from the same song with the same model.
    assert!((voice - 19.45).abs() < 0.2, "voice {voice} dB");
    assert!((music - 7.16).abs() < 0.2, "music {music} dB");
}

#[test]
#[ignore = "needs the models"]
fn the_best_model_takes_the_voice_out() {
    let (voice, music) = if std::env::var_os("YMD_SEPARATE_GPU").is_some() {
        let probe = run(Command::new(program()).args(["--protocol", "1", "--probe"]));
        assert_eq!(probe.1[0]["gpu"], true);
        takes_the_voice_out(BEST, 20, &[])
    } else {
        // Only one look of the model, which on a processor takes about a minute.
        takes_the_voice_out(BEST, 4, &["--backend", "cpu"])
    };
    // Cards round in their own way, so this only asks for more than the quick model gets.
    assert!(voice > 22.0, "voice {voice} dB");
    assert!(music > 9.0, "music {music} dB");
}
