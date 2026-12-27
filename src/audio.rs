//! The audio: stereo samples of 16 bits at 44.1 kHz, little-endian and without a header. It is
//! read and written piece by piece, so an hour takes as much memory as a minute.

use std::fs::File;
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

use crate::events::{Kind, Told};

/// Frames in a second.
pub const RATE: u64 = 44_100;
/// Bytes of a frame.
pub const FRAME: usize = 4;
/// The names of the tracks.
pub const VOICE: &str = "voice.pcm";
pub const INSTRUMENTAL: &str = "instrumental.pcm";

/// What the left and the right play at a moment, from -1 to 1.
pub type Frame = [f32; 2];

/// The song.
pub struct Mix {
    file: File,
    frames: u64,
}

impl Mix {
    pub fn open(path: &Path) -> Result<Self, Told> {
        let unreadable = |e: io::Error| Told::file(Kind::Audio, &e);
        let file = File::open(path).map_err(unreadable)?;
        let bytes = file.metadata().map_err(unreadable)?.len();
        if bytes == 0 || bytes % FRAME as u64 != 0 {
            let why = format!("{bytes} bytes are not 16-bit stereo");
            return Err(Told::new(Kind::Audio, why));
        }
        let frames = bytes / FRAME as u64;
        Ok(Self { file, frames })
    }

    pub fn frames(&self) -> u64 {
        self.frames
    }

    /// The bytes of `count` frames from `start`, which have to be there.
    pub fn bytes(&mut self, start: u64, count: usize) -> Result<Vec<u8>, Told> {
        let mut bytes = vec![0; count * FRAME];
        let at = SeekFrom::Start(start * FRAME as u64);
        let read = self.file.seek(at);
        read.and_then(|_| self.file.read_exact(&mut bytes))
            .map_err(|e| Told::file(Kind::Audio, &e))?;
        Ok(bytes)
    }

    /// `count` frames from `start`. Before the song and after it there is silence.
    pub fn read(&mut self, start: i64, count: usize) -> Result<Vec<Frame>, Told> {
        let mut frames = vec![[0.0; 2]; count];
        let before = usize::try_from(start.min(0).unsigned_abs()).unwrap_or(count);
        let from = u64::try_from(start).unwrap_or(0);
        let left = usize::try_from(self.frames.saturating_sub(from)).unwrap_or(count);
        let there = count.saturating_sub(before).min(left);
        if there > 0 {
            let bytes = self.bytes(from, there)?;
            let (read, _) = bytes.as_chunks::<FRAME>();
            for (frame, [a, b, c, d]) in frames.iter_mut().skip(before).zip(read) {
                *frame = [[*a, *b], [*c, *d]].map(|s| f32::from(i16::from_le_bytes(s)) / 32_768.0);
            }
        }
        Ok(frames)
    }
}

/// The voice, and what is left of the song without it.
pub struct Tracks {
    voice: BufWriter<File>,
    instrumental: BufWriter<File>,
}

impl Tracks {
    /// The folder has to be there, and the tracks not.
    pub fn create(folder: &Path) -> Result<Self, Told> {
        let create = |name| {
            let file = File::create_new(folder.join(name));
            file.map(BufWriter::new)
                .map_err(|e| Told::file(Kind::Disk, &e))
        };
        Ok(Self {
            voice: create(VOICE)?,
            instrumental: create(INSTRUMENTAL)?,
        })
    }

    /// The next frames of the song, and the voice in them.
    pub fn write(&mut self, mix: &[Frame], voice: &[Frame]) -> Result<(), Told> {
        if voice
            .as_flattened()
            .iter()
            .any(|sample| !sample.is_finite())
        {
            return Err(Told::new(Kind::Internal, "the voice came out broken"));
        }
        let mut write = || {
            for (mix, voice) in mix.iter().zip(voice) {
                self.voice.write_all(&bytes(*voice))?;
                let rest = [mix[0] - voice[0], mix[1] - voice[1]];
                self.instrumental.write_all(&bytes(rest))?;
            }
            Ok(())
        };
        write().map_err(|e: io::Error| Told::file(Kind::Disk, &e))
    }

    pub fn finish(mut self) -> Result<(), Told> {
        let flushed = self.voice.flush().and_then(|()| self.instrumental.flush());
        flushed.map_err(|e| Told::file(Kind::Disk, &e))
    }
}

/// A frame as 16-bit samples. What is too loud stays at the top.
fn bytes(frame: Frame) -> [u8; FRAME] {
    let [left, right] = frame.map(|sample| ((sample * 32_768.0).round() as i16).to_le_bytes());
    [left[0], left[1], right[0], right[1]]
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A file of a test, gone when it ends.
    pub struct Folder(pub std::path::PathBuf);

    impl Folder {
        pub fn new(name: &str) -> Self {
            let name = format!("ymd-separate-{}-{name}", std::process::id());
            let path = std::env::temp_dir().join(name);
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }

        pub fn mix(&self, frames: &[[i16; 2]]) -> Mix {
            let bytes = frames.as_flattened().iter().flat_map(|s| s.to_le_bytes());
            let path = self.0.join("mix.pcm");
            std::fs::write(&path, bytes.collect::<Vec<u8>>()).unwrap();
            Mix::open(&path).unwrap()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn there_is_silence_around_the_song() {
        let folder = Folder::new("silence");
        let mut mix = folder.mix(&[[16_384, -16_384], [32_767, -32_768]]);
        assert_eq!(mix.frames(), 2);
        let (first, last) = ([0.5, -0.5], [32_767.0 / 32_768.0, -1.0]);
        let quiet = [0.0; 2];
        for (start, count, expected) in [
            (0, 2, vec![first, last]),
            (-2, 5, vec![quiet, quiet, first, last, quiet]),
            (1, 2, vec![last, quiet]),
            (-3, 2, vec![quiet, quiet]),
            (2, 1, vec![quiet]),
            (9, 2, vec![quiet, quiet]),
            (-1, 2, vec![quiet, first]),
        ] {
            let read = mix.read(start, count).unwrap();
            assert_eq!(read, expected, "{count} from {start}");
        }
    }

    #[test]
    fn the_tracks_add_up_to_the_song() {
        let folder = Folder::new("tracks");
        let mut mix = folder.mix(&[[1_000, -7], [32_767, -32_768], [-20_000, 0]]);
        let song = mix.read(0, 3).unwrap();
        // The last one is louder than a sample can be.
        let voice = [[0.01, 0.0], [0.5, -0.5], [1.5, -3.0]];
        let mut tracks = Tracks::create(&folder.0).unwrap();
        tracks.write(&song, &voice).unwrap();
        tracks.finish().unwrap();
        let read = |name| {
            let bytes = std::fs::read(folder.0.join(name)).unwrap();
            let (samples, _) = bytes.as_chunks();
            samples
                .iter()
                .map(|s| i16::from_le_bytes(*s))
                .collect::<Vec<_>>()
        };
        assert_eq!(read(VOICE), [328, 0, 16_384, -16_384, 32_767, -32_768]);
        assert_eq!(
            read(INSTRUMENTAL),
            [672, -7, 16_383, -16_384, -32_768, 32_767]
        );
        assert!(Tracks::create(&folder.0).is_err(), "they are there already");
    }

    #[test]
    fn a_broken_voice_is_an_error() {
        let folder = Folder::new("broken");
        let mut tracks = Tracks::create(&folder.0).unwrap();
        for sample in [f32::NAN, f32::INFINITY] {
            assert!(tracks.write(&[[0.0; 2]], &[[0.0, sample]]).is_err());
        }
    }

    #[test]
    fn refuses_what_is_not_audio() {
        let folder = Folder::new("refuses");
        let path = folder.0.join("a.pcm");
        for bytes in [&[][..], &[1, 2, 3], &[1, 2, 3, 4, 5, 6]] {
            std::fs::write(&path, bytes).unwrap();
            assert_eq!(Mix::open(&path).err().unwrap().kind, Kind::Audio);
        }
        let missing = Mix::open(&folder.0.join("missing")).err().unwrap();
        assert_eq!(missing, Told::new(Kind::Audio, "entity not found"));
    }
}
