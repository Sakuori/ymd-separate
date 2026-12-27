//! Offline voice separation for [ymd](https://github.com/galexbh/ymd): reads a song and writes
//! its voice and its instrumental, as `PROTOCOL.md` says. It has no network code.

mod args;
mod audio;
mod best;
mod events;
mod quick;

use std::fs::File;
use std::io::{self, Read, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::process::ExitCode;

use args::{Args, Separate};
use audio::{Mix, Tracks};
use events::{Failure, Kind, Speaker, Told};

fn main() -> ExitCode {
    // What a panic says could carry a path. The protocol tells that something failed.
    std::panic::set_hook(Box::new(|_| {}));
    let mut out = io::stdout().lock();
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.first().is_some_and(|a| a == "--version") {
        let version = concat!(env!("CARGO_PKG_NAME"), " ", env!("CARGO_PKG_VERSION"));
        return match writeln!(out, "{version}") {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::FAILURE,
        };
    }
    let mut speaker = Speaker::new(out);
    let work = || {
        let args = args::parse(args).map_err(|why| Told::new(Kind::Internal, why))?;
        match args {
            Args::Probe => speaker.probe(best::probe()),
            Args::Separate(args) => separate(&args, &mut speaker),
        }
    };
    let done = catch_unwind(AssertUnwindSafe(work))
        .unwrap_or_else(|_| Err(Told::new(Kind::Internal, "it failed").into()));
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure::Unheard) => ExitCode::FAILURE,
        Err(Failure::Told(told)) => {
            // The exit code says it failed even if this can't be read.
            let _ = speaker.error(&told);
            ExitCode::FAILURE
        }
    }
}

fn separate(args: &Separate, speaker: &mut Speaker<impl Write>) -> Result<(), Failure> {
    let mut mix = Mix::open(&args.audio)?;
    let best = is_gguf(&args.model)?;
    let mut tracks = Tracks::create(&args.out)?;
    if best {
        let (model, out) = (&args.model, &args.out);
        best::separate(&mut mix, model, out, args.cpu, &mut tracks, speaker)?;
    } else {
        quick::separate(&mut mix, &args.model, &mut tracks, speaker)?;
    }
    tracks.finish()?;
    speaker.done()
}

/// The model tells which way it is for: the best one is a GGUF file, and the quick one is not.
fn is_gguf(model: &Path) -> Result<bool, Told> {
    let mut start = [0; 4];
    let read = File::open(model).and_then(|mut model| model.read_exact(&mut start));
    read.map_err(|e| Told::file(Kind::Model, &e))?;
    Ok(&start == b"GGUF")
}
