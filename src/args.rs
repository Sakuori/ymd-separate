//! The command line. Paths are kept as the system gives them, so any name works.

use std::ffi::OsString;
use std::path::PathBuf;

use crate::events::PROTOCOL;

#[derive(Debug, PartialEq, Eq)]
pub enum Args {
    /// Says whether this computer has a graphics card that can be used.
    Probe,
    Separate(Separate),
}

#[derive(Debug, PartialEq, Eq)]
pub struct Separate {
    pub audio: PathBuf,
    pub model: PathBuf,
    /// The folder for the two tracks.
    pub out: PathBuf,
    /// Runs the big model without a graphics card. It takes ten times as long.
    pub cpu: bool,
}

/// Reads the arguments that follow the name of the program. What it says of a wrong one never
/// repeats it, since it could be a path.
pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Args, String> {
    let (mut audio, mut model, mut out, mut protocol) = (None, None, None, None);
    let (mut cpu, mut probe) = (false, false);
    let mut args = args.into_iter();
    while let Some(name) = args.next() {
        let name = name.to_string_lossy();
        if name == "--probe" {
            probe = true;
            continue;
        }
        let value = args.next().ok_or("an argument has no value")?;
        match name.as_ref() {
            "--protocol" => protocol = Some(value),
            "--audio" => audio = Some(PathBuf::from(value)),
            "--model" => model = Some(PathBuf::from(value)),
            "--out" => out = Some(PathBuf::from(value)),
            "--backend" => {
                cpu = match value.to_string_lossy().as_ref() {
                    "auto" => false,
                    "cpu" => true,
                    _ => return Err("--backend is auto or cpu".into()),
                }
            }
            _ => return Err("there is an unknown argument".into()),
        }
    }
    if protocol.is_none_or(|p| p != PROTOCOL.to_string().as_str()) {
        return Err(format!("this version speaks --protocol {PROTOCOL}"));
    }
    if probe {
        return Ok(Args::Probe);
    }
    Ok(Args::Separate(Separate {
        audio: audio.ok_or("--audio is missing")?,
        model: model.ok_or("--model is missing")?,
        out: out.ok_or("--out is missing")?,
        cpu,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(line: &str) -> Result<Args, String> {
        parse(line.split_whitespace().map(OsString::from))
    }

    #[test]
    fn reads_what_ymd_sends() {
        let args = |cpu| {
            Args::Separate(Separate {
                audio: "a.pcm".into(),
                model: "m.onnx".into(),
                out: "o".into(),
                cpu,
            })
        };
        let line = "--protocol 1 --audio a.pcm --model m.onnx --out o";
        assert_eq!(read(line).unwrap(), args(false));
        assert_eq!(
            read(&format!("{line} --backend auto")).unwrap(),
            args(false)
        );
        assert_eq!(read(&format!("--backend cpu {line}")).unwrap(), args(true));
        assert_eq!(read("--protocol 1 --probe").unwrap(), Args::Probe);
    }

    #[test]
    fn says_what_is_wrong() {
        for (line, why) in [
            ("--audio a --model m --out o", "--protocol 1"),
            ("--protocol 2 --audio a --model m --out o", "--protocol 1"),
            ("--probe", "--protocol 1"),
            ("--protocol 1 --model m --out o", "--audio is missing"),
            ("--protocol 1 --audio a --out o", "--model is missing"),
            ("--protocol 1 --audio a --model m", "--out is missing"),
            ("--protocol 1 --audio", "has no value"),
            ("--protocol 1 --backend /private/a.pcm", "auto or cpu"),
            ("--protocol 1 /private/a.pcm v", "unknown argument"),
        ] {
            let error = read(line).unwrap_err();
            assert!(error.contains(why), "{line}: {error}");
            assert!(!error.contains("private"), "{line}: {error}");
        }
    }
}
