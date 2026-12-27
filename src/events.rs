//! What the program says: one JSON object per line. `PROTOCOL.md` describes them.

use std::io::{self, Write};

use serde::Serialize;

use crate::audio::RATE;

pub const PROTOCOL: u32 = 1;

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Event<'a> {
    Probe { protocol: u32, gpu: bool },
    Ready { protocol: u32, total: u64 },
    Progress { done: u64, total: u64 },
    Done,
    Error(&'a Told),
}

/// Why it could not finish, for whoever runs the program.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Told {
    pub kind: Kind,
    /// For a report, in English. Never a path.
    pub detail: String,
}

impl Told {
    pub fn new(kind: Kind, detail: impl Into<String>) -> Self {
        let detail = detail.into();
        Self { kind, detail }
    }

    /// What the system says of a file is in the language of the person, so only its kind goes.
    pub fn file(kind: Kind, error: &io::Error) -> Self {
        Self::new(kind, error.kind().to_string())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Model,
    Audio,
    /// There is no graphics card that can be used, or it failed.
    Gpu,
    Memory,
    Disk,
    Internal,
}

#[derive(Debug)]
pub enum Failure {
    Told(Told),
    /// Nobody is reading: there is no one to tell.
    Unheard,
}

impl From<Told> for Failure {
    fn from(told: Told) -> Self {
        Self::Told(told)
    }
}

/// The one who tells how it goes.
pub struct Speaker<W> {
    out: W,
    /// Seconds of audio in all, and those already told.
    total: u64,
    told: u64,
}

impl<W: Write> Speaker<W> {
    pub fn new(out: W) -> Self {
        let (total, told) = (0, 0);
        Self { out, total, told }
    }

    pub fn probe(&mut self, gpu: bool) -> Result<(), Failure> {
        let protocol = PROTOCOL;
        self.say(&Event::Probe { protocol, gpu })
    }

    /// It can start, with an audio of so many `frames`.
    pub fn ready(&mut self, frames: u64) -> Result<(), Failure> {
        self.total = frames.div_ceil(RATE);
        let (protocol, total) = (PROTOCOL, self.total);
        self.say(&Event::Ready { protocol, total })
    }

    /// So many `frames` are done. It tells when that is one more second.
    pub fn progress(&mut self, frames: u64) -> Result<(), Failure> {
        let done = (frames / RATE).min(self.total);
        if done <= self.told {
            return Ok(());
        }
        self.told = done;
        let total = self.total;
        self.say(&Event::Progress { done, total })
    }

    pub fn done(&mut self) -> Result<(), Failure> {
        self.say(&Event::Done)
    }

    pub fn error(&mut self, told: &Told) -> Result<(), Failure> {
        self.say(&Event::Error(told))
    }

    /// Writes an event and sends it right away.
    fn say(&mut self, event: &Event) -> Result<(), Failure> {
        let mut line = serde_json::to_vec(event).map_err(|_| Failure::Unheard)?;
        line.push(b'\n');
        let sent = self.out.write_all(&line).and_then(|()| self.out.flush());
        sent.map_err(|_| Failure::Unheard)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speaks_the_protocol() {
        let mut out = Vec::new();
        let mut speaker = Speaker::new(&mut out);
        speaker.probe(true).unwrap();
        speaker.ready(RATE * 9 + 1).unwrap();
        for frames in [0, RATE - 1, RATE, RATE + 5, RATE * 4, RATE * 2, RATE * 900] {
            speaker.progress(frames).unwrap();
        }
        speaker.done().unwrap();
        speaker.error(&Told::new(Kind::Gpu, "lost")).unwrap();
        let said = String::from_utf8(out).unwrap();
        let lines: Vec<_> = said.lines().collect();
        assert_eq!(
            lines,
            [
                r#"{"type":"probe","protocol":1,"gpu":true}"#,
                r#"{"type":"ready","protocol":1,"total":10}"#,
                r#"{"type":"progress","done":1,"total":10}"#,
                // It never goes back, nor past the end.
                r#"{"type":"progress","done":4,"total":10}"#,
                r#"{"type":"progress","done":10,"total":10}"#,
                r#"{"type":"done"}"#,
                r#"{"type":"error","kind":"gpu","detail":"lost"}"#,
            ]
        );
    }

    #[test]
    fn notices_that_nobody_reads() {
        struct Closed;
        impl Write for Closed {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::ErrorKind::BrokenPipe.into())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let said = Speaker::new(Closed).done();
        assert!(matches!(said, Err(Failure::Unheard)));
    }
}
