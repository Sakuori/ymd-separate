<div align="center">

<h1>ymd-separate</h1>

<p><strong>Splits a song into voice and instrumental, on your own computer.</strong><br>Offline, with the processor or the graphics card.</p>

[![Release](https://img.shields.io/github/v/release/Sakuori/ymd-separate?display_name=tag&sort=semver)](https://github.com/Sakuori/ymd-separate/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![Platforms: Windows, macOS and Linux](https://img.shields.io/badge/platforms-Windows%20%7C%20macOS%20%7C%20Linux-lightgrey)

[**Download**](https://github.com/Sakuori/ymd-separate/releases/latest) ·
[Separator](https://ymd.galexbh.dev/en/add-ons/separador/) ·
[Usage](#usage) ·
[Protocol](PROTOCOL.md) ·
[ymd](https://github.com/Sakuori/ymd)

<p><img src=".github/cover.webp" alt="A sound wave that splits into two" width="560"></p>

</div>

`ymd-separate` is the program behind the [Separator](https://ymd.galexbh.dev/en/add-ons/separador/), an add-on of [ymd](https://github.com/Sakuori/ymd). It reads raw audio, writes one track with the voice and another with the music, and reports its progress as JSON lines.

> [!TIP]
> To separate songs without a terminal, [install ymd](https://ymd.galexbh.dev/en/descargar/) and add the Separator from its **Add-ons** section.

## Highlights

- **Offline by design.** It has no network code, and CI separates a song on Linux with the network cut off.
- **Two models.** A small one that runs on any processor, and a large one that uses the graphics card.
- **Steady memory use.** The song goes through in chunks, so a longer one doesn't need more.
- **A graphics failure stays contained.** The large model runs in a process of its own: if it fails, the program says so and keeps standing.
- **Rust without `unsafe`** in its own code.

## Models

|               | Small                                                            | Large                                                                                        |
| ------------- | ---------------------------------------------------------------- | -------------------------------------------------------------------------------------------- |
| Model         | [KUIELab MDX-Net](https://github.com/kuielab/mdx-net-submission) | [Mel-Band RoFormer by Kimberley Jensen](https://huggingface.co/KimberleyJSN/melbandroformer) |
| File          | `kuielab-vocals.onnx`, 30 MB                                     | `kim-vocals-q8_0.gguf`, 252 MB, with 8-bit weights                                           |
| Engine        | [rten](https://github.com/robertknight/rten), in Rust            | [BSRoformer.cpp](https://github.com/chenmozhijin/BSRoformer.cpp), in C++                     |
| Runs on       | Processor                                                        | Graphics card: Vulkan on Windows and Linux, Metal on Apple Silicon                           |
| 4-minute song | 45 s and 0.8 GB of memory                                        | 3 min 30 s and 1 GB of memory                                                                |
| License       | MIT                                                              | MIT                                                                                          |

Times measured on a laptop with a Ryzen 7 8845HS and its integrated Radeon 780M graphics.

The models are published apart, in the [`models-1`](https://github.com/Sakuori/ymd-separate/releases/tag/models-1) release. [`models.lock.json`](models.lock.json) records where each file comes from and its SHA-256, and [`licenses/models.md`](licenses/models.md) their licenses.

The authors publish the large one in the PyTorch format, which can run code when it is opened. The **Models** workflow converts it on an isolated machine and only reads data; ymd never touches that file.

## Download

Get the package for your system from the [latest release](https://github.com/Sakuori/ymd-separate/releases/latest) and check it against `SHA256SUMS`.

| System                | Package                                        | Graphics      |
| --------------------- | ---------------------------------------------- | ------------- |
| Windows (x64)         | `ymd-separate-x86_64-pc-windows-msvc.zip`      | Vulkan        |
| Linux (x64)           | `ymd-separate-x86_64-unknown-linux-gnu.tar.gz` | Vulkan        |
| macOS (Apple Silicon) | `ymd-separate-aarch64-apple-darwin.tar.gz`     | Metal         |
| macOS (Intel)         | `ymd-separate-x86_64-apple-darwin.tar.gz`      | Not supported |

## Usage

The input is stereo, 16-bit, 44.1 kHz audio without a header, which [FFmpeg](https://ffmpeg.org/) can make from any file:

```sh
ffmpeg -i song.flac -f s16le -ac 2 -ar 44100 song.pcm

mkdir tracks
ymd-separate --protocol 1 --audio song.pcm --model kuielab-vocals.onnx --out tracks

ffmpeg -f s16le -ac 2 -ar 44100 -i tracks/instrumental.pcm instrumental.flac
```

It leaves `voice.pcm` and `instrumental.pcm` in `tracks`, and prints one JSON object per line:

```json
{"type":"ready","protocol":1,"total":11}
{"type":"progress","done":11,"total":11}
{"type":"done"}
```

`ymd-separate --protocol 1 --probe` says whether this computer has a graphics card for the large model. [PROTOCOL.md](PROTOCOL.md) (in Spanish) describes every argument, message and error.

## Building from source

You need stable Rust and Python. The engine of the large model also needs CMake and the Vulkan SDK.

```sh
cargo test                                     # without models or a graphics card
python scripts/models.py get                   # leaves the models in ./models
engine/build.sh x86_64-pc-windows-msvc         # the engine, for the target you name
cargo test --release -- --include-ignored      # separates for real
```

The engine is the unmodified command line of BSRoformer.cpp, built here from a pinned commit as `ymd-separate-gpu`; see [`engine/`](engine).

## License

[MIT](LICENSE). Each package includes the licenses of the libraries it carries.
