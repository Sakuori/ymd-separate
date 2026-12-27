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
use serde_json::Value;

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

/// Size and SHA-256 of the models. Whoever downloads them compares the second one.
const MODELS: &str = include_str!("../models.lock.json");

/// The model tells which way it is for: the best one is a GGUF file, and the quick one is not.
/// The engine doesn't notice when a part of it is missing, so its size is looked at here.
fn is_gguf(model: &Path) -> Result<bool, Told> {
    let failed = |e: io::Error| Told::file(Kind::Model, &e);
    let mut file = File::open(model).map_err(failed)?;
    let mut start = [0; 4];
    file.read_exact(&mut start).map_err(failed)?;
    let best = &start == b"GGUF";
    let known: Value = serde_json::from_str(MODELS).unwrap_or_default();
    let extension = if best { ".gguf" } else { ".onnx" };
    let mut known = known.as_object().into_iter().flatten();
    let known = known.find(|(name, _)| name.ends_with(extension));
    let size = known.and_then(|(_, model)| model["size"].as_u64());
    if size != Some(file.metadata().map_err(failed)?.len()) {
        return Err(Told::new(
            Kind::Model,
            "it is not whole, or not a model this version knows",
        ));
    }
    Ok(best)
}
