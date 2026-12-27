#!/usr/bin/env bash
# Builds the program that runs the big model, for a target of Rust: build/<target>/
# With `cpu` after the target it can't use the graphics card, and needs no Vulkan SDK. With `sources`
# as the target it only gets the source, in build/.
set -euo pipefail

target=$1
backend=${2:-auto}
here=$(cd "$(dirname "$0")" && pwd)
work=$(dirname "$here")/build
mkdir -p "$work"

# Git checks that what arrives is what the commit names.
get() {
  local folder=$work/$1 url=$2 commit=$3
  if [[ $(git -C "$folder" rev-parse HEAD 2>/dev/null || true) != "$commit" ]]; then
    rm -rf "$folder"
    git init -q "$folder"
    git -C "$folder" fetch -q --depth 1 "$url" "$commit"
    git -C "$folder" -c advice.detachedHead=false checkout -q FETCH_HEAD
  fi
  [[ $(git -C "$folder" rev-parse HEAD) == "$commit" ]]
}
get bsroformer https://github.com/chenmozhijin/BSRoformer.cpp a7b9625f0f4146cacf3c46080d1139833cd4d4c2
get ggml https://github.com/ggml-org/ggml 3af5f5760e19a96427f5f7a93b79cbdf3d4b265b

if [[ $target == sources ]]; then
  exit
fi

options=()
case $target in
  x86_64-pc-windows-msvc) options+=(-A x64 -DGGML_VULKAN=ON) ;;
  x86_64-unknown-linux-gnu) options+=(-DGGML_VULKAN=ON) ;;
  aarch64-apple-darwin)
    options+=(-DGGML_METAL=ON -DCMAKE_OSX_ARCHITECTURES=arm64 -DCMAKE_OSX_DEPLOYMENT_TARGET=13.0)
    ;;
  # Metal doesn't work well on the graphics cards of these, so it only says that there is none.
  x86_64-apple-darwin)
    options+=(-DGGML_METAL=OFF -DCMAKE_OSX_ARCHITECTURES=x86_64 -DCMAKE_OSX_DEPLOYMENT_TARGET=13.0)
    # CMake looks at the computer that builds, and not at the one it is for.
    options+=(-DCMAKE_SYSTEM_NAME=Darwin -DCMAKE_SYSTEM_PROCESSOR=x86_64)
    ;;
  *)
    echo "there is no engine for $target" >&2
    exit 1
    ;;
esac
if [[ $backend == cpu ]]; then
  options+=(-DGGML_VULKAN=OFF -DGGML_METAL=OFF)
fi

build=$work/$target
jobs=$(nproc 2>/dev/null || sysctl -n hw.logicalcpu)
cmake -S "$here" -B "$build" -DCMAKE_BUILD_TYPE=Release "${options[@]}" \
  -DBSR_DIR="$work/bsroformer" -DGGML_DIR="$work/ggml"
cmake --build "$build" --config Release --target ymd-separate-gpu --parallel "$jobs"
# Visual Studio leaves it in a folder of its own.
if [[ -f $build/Release/ymd-separate-gpu.exe ]]; then
  cp "$build/Release/ymd-separate-gpu.exe" "$build/"
fi
ls -l "$build"/ymd-separate-gpu*
