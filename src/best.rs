//! The best way: the Mel-Band RoFormer of Kimberley Jensen, on the graphics card. BSRoformer.cpp
//! runs it, as a program apart that comes in the same package (`engine/`).
//!
//! That program takes a whole WAV file to memory, so it gets the song in segments. They share
//! some audio with their neighbours, and come out the same as if there were only one.

use std::fs::File;
use std::io::{self, BufRead, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::thread::JoinHandle;

use crate::audio::{FRAME, Frame, Mix, RATE, Tracks};
use crate::events::{Failure, Kind, Speaker, Told};

const PROGRAM: &str = if cfg!(windows) {
    "ymd-separate-gpu.exe"
} else {
    "ymd-separate-gpu"
};
/// The files a segment goes and comes in.
const SONG: &str = "segment.wav";
const VOICE: &str = "segment-voice.wav";

/// Frames between a place where the model looks and the next one: it sees eight seconds, and
/// moves four each time.
const STEP: u64 = 176_400;
/// Five minutes. The program takes 1.4 MB more for each second.
const SEGMENT: u64 = 75 * STEP;
/// The last one can be this long, so that a very short one is not left.
const LONGEST: u64 = SEGMENT + 8 * STEP;

/// Whether there is a graphics card that it can use.
pub fn probe() -> bool {
    // Without a model it says what it would use, and ends.
    let engine = Engine::start(&[Path::new(""); 3], None, false);
    let backend = engine.and_then(|mut engine| {
        while let Some(heard) = engine.hear()? {
            if let Heard::Backend { gpu } = heard {
                return Ok(gpu);
            }
        }
        Ok(false)
    });
    backend.unwrap_or(false)
}

pub fn separate(
    mix: &mut Mix,
    model: &Path,
    out: &Path,
    cpu: bool,
    tracks: &mut Tracks,
    speaker: &mut Speaker<impl Write>,
) -> Result<(), Failure> {
    // It runs in the folder of the tracks.
    let model = std::path::absolute(model).map_err(|e| Told::file(Kind::Model, &e))?;
    let disk = |e: io::Error| Told::file(Kind::Disk, &e);
    let mut ready = false;
    for segment in segments(mix.frames()) {
        write_song(mix, &segment, &out.join(SONG))?;
        let files = [&model, Path::new(SONG), Path::new(VOICE)];
        let mut engine = Engine::start(&files, Some(out), cpu)?;
        while let Some(heard) = engine.hear()? {
            match heard {
                Heard::Backend { gpu } => {
                    if !gpu && !cpu {
                        let why = "there is no graphics card that it can use";
                        return Err(Told::new(Kind::Gpu, why).into());
                    }
                    if !ready {
                        speaker.ready(mix.frames())?;
                        ready = true;
                    }
                }
                Heard::Percent(percent) => {
                    let read = (segment.to - segment.from) * percent / 100;
                    let reached = (segment.from + read).clamp(segment.start, segment.end);
                    speaker.progress(reached)?;
                }
            }
        }
        engine.finish()?;
        read_voice(mix, &segment, &out.join(VOICE), tracks)?;
        for file in [SONG, VOICE] {
            std::fs::remove_file(out.join(file)).map_err(disk)?;
        }
        speaker.progress(segment.end)?;
    }
    Ok(())
}

/// The frames from `start` to `end`, which are looked at along with those from `from` to `to`.
#[derive(Debug, PartialEq, Eq)]
struct Segment {
    start: u64,
    end: u64,
    from: u64,
    to: u64,
}

/// A frame depends on the two looks that have it, and these are at the same places in a segment
/// as in the whole song: that takes a step more at each side.
fn segments(frames: u64) -> impl Iterator<Item = Segment> {
    let mut start = 0;
    std::iter::from_fn(move || {
        let left = frames - start;
        let end = match left {
            0 => return None,
            1..=LONGEST => frames,
            _ => start + SEGMENT,
        };
        let segment = Segment {
            start,
            end,
            from: start.saturating_sub(STEP),
            to: frames.min(end + STEP),
        };
        start = end;
        Some(segment)
    })
}

/// Frames that are in memory at once.
const BLOCK: usize = 65_536;

/// Splits so many `frames` in blocks: where each one starts, and its size.
fn blocks(frames: u64) -> impl Iterator<Item = (u64, usize)> {
    (0..frames).step_by(BLOCK).map(move |start| {
        let size = usize::try_from(frames - start).unwrap_or(BLOCK);
        (start, size.min(BLOCK))
    })
}

/// Leaves the song of a segment in a WAV file.
fn write_song(mix: &mut Mix, segment: &Segment, path: &Path) -> Result<(), Told> {
    let disk = |e: io::Error| Told::file(Kind::Disk, &e);
    let frames = segment.to - segment.from;
    let mut file = BufWriter::new(File::create(path).map_err(disk)?);
    file.write_all(&header(frames)).map_err(disk)?;
    for (start, size) in blocks(frames) {
        let bytes = mix.bytes(segment.from + start, size)?;
        file.write_all(&bytes).map_err(disk)?;
    }
    file.flush().map_err(disk)
}

/// What goes before the samples in a WAV file. A segment always fits in one.
fn header(frames: u64) -> Vec<u8> {
    let data = u32::try_from(frames * FRAME as u64).unwrap_or(u32::MAX - 36);
    let rate = RATE as u32;
    let mut header = Vec::with_capacity(44);
    header.extend(b"RIFF");
    header.extend((36 + data).to_le_bytes());
    header.extend(b"WAVEfmt ");
    header.extend(16_u32.to_le_bytes());
    // Plain samples, two of them in a frame.
    header.extend([1, 0, 2, 0]);
    header.extend(rate.to_le_bytes());
    header.extend((rate * FRAME as u32).to_le_bytes());
    // Four bytes a frame, sixteen bits a sample.
    header.extend([4, 0, 16, 0]);
    header.extend(b"data");
    header.extend(data.to_le_bytes());
    header
}

/// Bytes of a frame in the file that comes back.
const VOICE_FRAME: usize = 8;

/// Adds to the tracks the voice that came back for a segment.
fn read_voice(
    mix: &mut Mix,
    segment: &Segment,
    path: &Path,
    tracks: &mut Tracks,
) -> Result<(), Told> {
    let failed = |e: io::Error| match e.kind() {
        io::ErrorKind::NotFound => Told::new(Kind::Internal, "there is no voice"),
        _ => Told::file(Kind::Disk, &e),
    };
    let mut file = File::open(path).map_err(failed)?;
    let bytes = samples(&mut file).map_err(failed)?;
    if bytes != Some((segment.to - segment.from) * VOICE_FRAME as u64) {
        let why = "the voice is not as long as the song";
        return Err(Told::new(Kind::Internal, why));
    }
    let skip = (segment.start - segment.from) * VOICE_FRAME as u64;
    file.seek_relative(skip.cast_signed()).map_err(failed)?;
    for (start, size) in blocks(segment.end - segment.start) {
        let mut bytes = vec![0; size * VOICE_FRAME];
        file.read_exact(&mut bytes).map_err(failed)?;
        let (read, _) = bytes.as_chunks::<4>();
        let read: Vec<f32> = read.iter().map(|s| f32::from_le_bytes(*s)).collect();
        let (voice, _): (&[Frame], _) = read.as_chunks();
        let at = segment.start + start;
        let song = mix.read(at.cast_signed(), size)?;
        tracks.write(&song, voice)?;
    }
    Ok(())
}

/// Moves to the samples of a WAV file, and says how many bytes of them there are. `None` if they
/// are not stereo samples of 32 bits.
fn samples(file: &mut File) -> io::Result<Option<u64>> {
    let mut riff = [0; 12];
    file.read_exact(&mut riff)?;
    if !riff.starts_with(b"RIFF") || !riff.ends_with(b"WAVE") {
        return Ok(None);
    }
    let mut known = false;
    // There are three parts at most before them.
    for _ in 0..8 {
        let mut part = [0; 8];
        file.read_exact(&mut part)?;
        let [name @ .., a, b, c, d] = part;
        let size = u32::from_le_bytes([a, b, c, d]);
        match &name {
            b"data" => return Ok(known.then_some(size.into())),
            b"fmt " if size >= 16 => {
                let mut format = [0; 16];
                file.read_exact(&mut format)?;
                known = format.starts_with(&[3, 0, 2, 0]) && format.ends_with(&[32, 0]);
                file.seek(SeekFrom::Current(i64::from(size - 16)))?;
            }
            _ => {
                file.seek(SeekFrom::Current(size.into()))?;
            }
        }
    }
    Ok(None)
}

/// What matters of what the program says.
#[derive(Debug, PartialEq, Eq)]
enum Heard {
    Backend { gpu: bool },
    Percent(u64),
}

fn heard(line: &str) -> Option<Heard> {
    if let Some(name) = line.strip_prefix("Using backend: ") {
        let gpu = !name.starts_with("CPU") && !name.starts_with("BLAS");
        return Some(Heard::Backend { gpu });
    }
    // Such as `[====>    ] 42 %`.
    let percent = line.strip_prefix('[')?.strip_suffix(" %")?;
    let percent = percent.rsplit(' ').next()?.parse().ok()?;
    (percent <= 100).then_some(Heard::Percent(percent))
}

/// The program at work. It is stopped when this is dropped.
struct Engine {
    child: Child,
    out: BufReader<std::process::ChildStdout>,
    /// The end of what it says of its errors.
    errors: Option<JoinHandle<String>>,
    /// It ends when this closes, so it never outlives this program: see `engine/leash.cpp`.
    _leash: Option<ChildStdin>,
    cpu: bool,
}

/// Bytes of a line that are looked at. No line that matters is longer.
const LINE: usize = 512;
/// Bytes of its errors that are kept.
const ERRORS: usize = 4 * 1024;

impl Engine {
    /// Runs it with a model, a song and the file for the voice.
    fn start(files: &[&Path; 3], folder: Option<&Path>, cpu: bool) -> Result<Self, Told> {
        // The one of the package, and never another that has its name.
        let program = std::env::current_exe().map(|exe| exe.with_file_name(PROGRAM));
        let program: PathBuf = program
            .ok()
            .filter(|program| program.is_file())
            .ok_or_else(|| Told::new(Kind::Internal, "a part of the program is missing"))?;
        if !supported() {
            let kind = if cpu { Kind::Internal } else { Kind::Gpu };
            return Err(Told::new(kind, "this computer is too old"));
        }
        let mut command = Command::new(program);
        command
            .args(files)
            .env("YMD_LEASH", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(folder) = folder {
            command.current_dir(folder);
        }
        if cpu {
            command.env("BSR_FORCE_CPU", "1");
        } else {
            command.env_remove("BSR_FORCE_CPU");
        }
        let failed = |e: io::Error| Told::file(Kind::Gpu, &e);
        let mut child = command.spawn().map_err(failed)?;
        let (Some(out), Some(errors)) = (child.stdout.take(), child.stderr.take()) else {
            return Err(Told::new(Kind::Internal, "it has no output"));
        };
        // Or waiting for it would close it.
        let leash = child.stdin.take();
        Ok(Self {
            child,
            out: BufReader::new(out),
            errors: Some(std::thread::spawn(move || last(errors))),
            _leash: leash,
            cpu,
        })
    }

    /// Waits for the next thing that matters. `None` when it says no more.
    fn hear(&mut self) -> Result<Option<Heard>, Told> {
        let failed = |e: io::Error| Told::file(Kind::Internal, &e);
        while let Some(line) = line(&mut self.out).map_err(failed)? {
            if let Some(heard) = heard(&line) {
                return Ok(Some(heard));
            }
        }
        Ok(None)
    }

    /// Waits for it to end, and says why if it was not well.
    fn finish(mut self) -> Result<(), Told> {
        let status = self.child.wait();
        let status = status.map_err(|e| Told::file(Kind::Internal, &e))?;
        if status.success() {
            return Ok(());
        }
        let errors = self.errors.take().and_then(|errors| errors.join().ok());
        Err(why(&errors.unwrap_or_default(), self.cpu))
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// What there has to be for the program to start, also on the processor. Without it Windows would
/// show a message.
fn supported() -> bool {
    #[cfg(target_arch = "x86_64")]
    if !std::arch::is_x86_feature_detected!("avx2") {
        return false;
    }
    if cfg!(windows) {
        // The drivers of the graphics card bring it.
        let system = std::env::var_os("SystemRoot").map(PathBuf::from);
        return system.is_some_and(|system| system.join("System32/vulkan-1.dll").is_file());
    }
    true
}

/// The next line, or `None` at the end. Those of its progress end in a carriage return.
fn line(out: &mut impl BufRead) -> io::Result<Option<String>> {
    let mut line = Vec::new();
    loop {
        let bytes = out.fill_buf()?;
        if bytes.is_empty() {
            return Ok(None);
        }
        let end = bytes.iter().position(|b| matches!(b, b'\n' | b'\r'));
        let size = end.unwrap_or(bytes.len());
        line.extend(bytes[..size].iter().take(LINE - line.len()));
        out.consume(size + usize::from(end.is_some()));
        if end.is_some() {
            return Ok(Some(String::from_utf8_lossy(&line).into_owned()));
        }
    }
}

/// Reads all of it, and gives the end.
fn last(mut errors: impl Read) -> String {
    let (mut kept, mut block) = (Vec::new(), [0; 1024]);
    while let Ok(size @ 1..) = errors.read(&mut block) {
        kept.extend_from_slice(&block[..size]);
        kept.drain(..kept.len().saturating_sub(ERRORS));
    }
    String::from_utf8_lossy(&kept).into_owned()
}

/// What its errors mean. They can have a path, so they are not repeated.
fn why(errors: &str, cpu: bool) -> Told {
    let says = |words: &[&str]| words.iter().any(|word| errors.contains(word));
    if says(&[
        "OutOfDeviceMemory",
        "OutOfHostMemory",
        "bad_alloc",
        // The same, by Microsoft.
        "bad allocation",
        "allocate",
    ]) {
        Told::new(Kind::Memory, "there is not enough memory")
    } else if says(&["GGUF", "gguf"]) {
        Told::new(Kind::Model, "it is not a model this version knows")
    } else if says(&["for writing", "Failed to write"]) {
        Told::new(Kind::Disk, "the voice could not be written")
    } else if cpu {
        Told::new(Kind::Internal, "the program stopped")
    } else if says(&["DeviceLost"]) {
        Told::new(Kind::Gpu, "the graphics card stopped answering")
    } else {
        Told::new(Kind::Gpu, "the program stopped")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::tests::Folder;

    #[test]
    fn segments_cover_the_song() {
        for frames in [
            1,
            STEP,
            SEGMENT,
            LONGEST,
            LONGEST + 1,
            RATE * 3_600 * 10 + 7,
        ] {
            let mut reached = 0;
            for segment in segments(frames) {
                assert_eq!(segment.start, reached, "{frames}");
                assert!(segment.end > segment.start, "{frames}");
                assert!(segment.end - segment.start <= LONGEST, "{frames}");
                // The looks are at the same places as in the whole song.
                assert_eq!(segment.from % STEP, 0, "{frames}");
                let before = segment.start - segment.from;
                assert!(before == STEP || segment.from == 0, "{frames}");
                let after = segment.to - segment.end;
                assert!(after == STEP || segment.to == frames, "{frames}");
                reached = segment.end;
            }
            assert_eq!(reached, frames);
        }
        assert_eq!(segments(LONGEST).count(), 1);
        assert_eq!(segments(LONGEST + 1).count(), 2);
        assert_eq!(segments(0).count(), 0);
    }

    #[test]
    fn hears_what_matters() {
        for (line, expected) in [
            ("Using backend: Vulkan0", Some(Heard::Backend { gpu: true })),
            ("Using backend: MTL0", Some(Heard::Backend { gpu: true })),
            ("Using backend: CPU", Some(Heard::Backend { gpu: false })),
            ("[=====>      ] 42 %", Some(Heard::Percent(42))),
            ("[============] 100 %", Some(Heard::Percent(100))),
            ("[============] 101 %", None),
            ("[============] -1 %", None),
            ("[ %", None),
            ("Loading model from [a] 42 %", None),
            ("", None),
        ] {
            assert_eq!(heard(line), expected, "{line}");
        }
    }

    #[test]
    fn reads_lines_of_both_kinds() {
        let long = "y".repeat(3 * LINE);
        let said = format!("one\r\n[=> ] 3 %\r{long}\n\u{f1}\nunfinished");
        // However the pieces come.
        for size in [1, 7, 4_096] {
            let mut out = BufReader::with_capacity(size, said.as_bytes());
            let mut lines = Vec::new();
            while let Some(line) = line(&mut out).unwrap() {
                lines.push(line);
            }
            let long = &long[..LINE];
            assert_eq!(lines, ["one", "", "[=> ] 3 %", long, "\u{f1}"], "{size}");
        }
    }

    #[test]
    fn finds_the_samples_of_a_file() {
        let folder = Folder::new("samples");
        let path = folder.0.join("a.wav");
        let part = |name: &[u8], body: &[u8]| {
            let size = u32::try_from(body.len()).unwrap().to_le_bytes();
            [name, &size, body].concat()
        };
        let format = |kind: u8, bits: u8, more: &[u8]| {
            let rest = [0; 10];
            part(
                b"fmt ",
                &[&[kind, 0, 2, 0][..], &rest, &[bits, 0], more].concat(),
            )
        };
        let read = |parts: &[Vec<u8>]| {
            let body = [b"RIFF\0\0\0\0WAVE".to_vec(), parts.concat()].concat();
            std::fs::write(&path, body).unwrap();
            let mut file = File::open(&path).unwrap();
            samples(&mut file).map(|size| (size, file.stream_position().unwrap()))
        };
        let data = part(b"data", &[7; 16]);
        let plain = [format(3, 32, &[]), data.clone()];
        assert_eq!(read(&plain).unwrap(), (Some(16), 44));
        let more = [format(3, 32, &[0, 0]), part(b"fact", &[0; 4]), data.clone()];
        assert_eq!(read(&more).unwrap(), (Some(16), 58));
        for other in [
            vec![format(1, 16, &[]), data.clone()],
            vec![data.clone()],
            vec![part(b"junk", &[]); 9],
        ] {
            assert_eq!(read(&other).unwrap().0, None);
        }
        assert!(read(&[format(3, 32, &[])]).is_err(), "it has no samples");
        std::fs::write(&path, "not a wave file at all").unwrap();
        assert_eq!(samples(&mut File::open(&path).unwrap()).unwrap(), None);
    }

    #[test]
    fn says_why_without_repeating_it() {
        for (errors, cpu, kind) in [
            (
                "Error: vk::Device::allocateMemory: ErrorOutOfDeviceMemory",
                false,
                Kind::Memory,
            ),
            ("Error: bad allocation", false, Kind::Memory),
            (
                "Error: Failed to load GGUF file: C:\\private",
                false,
                Kind::Model,
            ),
            (
                "Error: Failed to open file for writing: /private",
                true,
                Kind::Disk,
            ),
            (
                "vk::Queue::submit: ErrorDeviceLost /private",
                false,
                Kind::Gpu,
            ),
            ("/private", false, Kind::Gpu),
            ("/private", true, Kind::Internal),
        ] {
            let told = why(errors, cpu);
            assert_eq!(told.kind, kind, "{errors}");
            assert!(!told.detail.contains("private"), "{errors}");
        }
    }

    #[test]
    fn keeps_the_end_of_the_errors() {
        let long = "x".repeat(3 * ERRORS) + "the end";
        let kept = last(long.as_bytes());
        assert_eq!(kept.len(), ERRORS);
        assert!(kept.ends_with("the end"));
    }
}
