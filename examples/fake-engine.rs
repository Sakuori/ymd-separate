//! Stands for the program that runs the big model, for `tests/cli.rs`. What the model has after
//! `GGUF` tells how it behaves; `ok` gives as voice a half of the song.

use std::io::{self, Read, Write};
use std::time::Duration;

fn main() -> io::Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [model, song, voice] = args.as_slice() else {
        std::process::exit(2);
    };
    let cpu = std::env::var_os("BSR_FORCE_CPU").is_some();
    let mut start = [0; 32];
    std::fs::File::open(model)?.read_exact(&mut start)?;
    let start = String::from_utf8_lossy(&start);
    let start = start.trim_end_matches('\0');
    let behavior = start.strip_prefix("GGUF").unwrap_or_default();
    let backend = if cpu || behavior == "no card" {
        "CPU"
    } else {
        "Vulkan0"
    };
    println!("Initializing BSRoformer...\nUsing backend: {backend}");
    match behavior {
        "" => fail("Error: Failed to load GGUF file: "),
        "no card" => std::thread::sleep(Duration::from_secs(60)),
        "memory" => fail("Error: vk::Device::allocateMemory: ErrorOutOfDeviceMemory"),
        "talks" => {
            let line = "x".repeat(1 << 20);
            for _ in 0..8 {
                println!("{line}");
                eprintln!("{line}");
            }
            fail("ErrorDeviceLost");
        }
        "silent" => return Ok(()),
        "wants the processor" if !cpu => fail("Error: it was not asked for"),
        "wants the card" if cpu => fail("Error: it was not asked for"),
        "held" => {
            // As `engine/leash.cpp` does. The test looks for this file, and for its end.
            assert!(std::env::var_os("YMD_LEASH").is_some());
            let alive = std::path::Path::new(song).with_file_name("alive");
            std::fs::write(&alive, "")?;
            let _ = io::stdin().read(&mut [0]);
            return std::fs::remove_file(alive);
        }
        _ => {}
    }

    let song = std::fs::read(song)?;
    assert!(song.starts_with(b"RIFF") && song[36..].starts_with(b"data"));
    let (samples, rest) = song[44..].as_chunks();
    assert!(rest.is_empty());
    let mut out: Vec<u8> = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x03\0\x02\0".to_vec();
    out.extend([0x44, 0xac, 0, 0, 0x20, 0x62, 5, 0, 8, 0, 32, 0]);
    out.extend(b"data");
    let count = samples.len() - if behavior == "short" { 2 } else { 0 };
    let size = u32::try_from(count * 4).map_err(io::Error::other)?;
    out.extend(size.to_le_bytes());
    for sample in &samples[..count] {
        let half = f32::from(i16::from_le_bytes(*sample)) / 65_536.0;
        let half = if behavior == "broken" { f32::NAN } else { half };
        out.extend(half.to_le_bytes());
    }
    for percent in [0, 50, 100] {
        print!("[====>     ] {percent} %\r");
        io::stdout().flush()?;
    }
    println!("Processed in 1 seconds.");
    std::fs::write(voice, out)
}

fn fail(why: &str) {
    eprintln!("{why}");
    std::process::exit(1);
}
