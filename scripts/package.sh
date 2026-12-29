#!/usr/bin/env bash
# Packs the program of a target and its engine, already built, with every license they need:
# dist/<name>.<ext>
set -euo pipefail

target=$1
name=ymd-separate-$target
folder=dist/$name
rm -rf "$folder"
mkdir -p "$folder"
cp LICENSE "$folder/"

{
  # The libraries inside the program ask for their license to go with it. `licenses/` has those of
  # the ones that forgot theirs.
  cargo metadata --format-version 1 --locked --filter-platform "$target" |
    jq -r '.packages[] | select(.source) | [.name, .version, .license, .manifest_path] | @tsv' |
    tr -d '\r' |
    while IFS=$'\t' read -r crate version license manifest; do
      printf '\n===== %s %s (%s)\n' "$crate" "$version" "$license"
      printf 'Source: https://crates.io/crates/%s/%s\n\n' "$crate" "$version"
      root=$(dirname "${manifest//\\//}")
      texts=$(find "$root" -maxdepth 1 -type f \
        \( -iname 'license*' -o -iname 'licence*' -o -iname 'copying*' -o -iname 'notice*' \))
      if [[ -z $texts && $crate == rten* ]]; then
        texts=licenses/rten.txt
      fi
      if [[ -z $texts ]]; then
        echo "$crate has no license to pack" >&2
        exit 1
      fi
      while read -r text; do cat "$text"; done <<<"$texts"
    done
  # What the engine has inside.
  for text in licenses/more/*.txt; do
    printf '\n===== %s\n\n' "$(basename "$text" .txt)"
    cat "$text"
  done
} >"$folder/THIRD-PARTY.txt"

# What Rust itself puts in the program.
cp "$(rustc --print sysroot | tr '\\' /)/share/doc/rust/COPYRIGHT-library.html" "$folder/RUST-LIBRARY.html"

if [[ $target == *windows* ]]; then
  cp "target/$target/release/ymd-separate.exe" "build/$target/ymd-separate-gpu.exe" "$folder/"
  # A new Windows does not have it, and a computer where this is built does.
  if grep --text --ignore-case --only-matching --extended-regexp '(vcruntime|msvcp)[0-9_]+\.dll' "$folder"/*.exe; then
    echo "a program needs the Visual C++ runtime to be installed" >&2
    exit 1
  fi
  (cd "$folder" && 7z a -bso0 "../$name.zip" ./*)
else
  cp "target/$target/release/ymd-separate" "build/$target/ymd-separate-gpu" "$folder/"
  # A path of this computer has no place in the ones of others.
  if [[ $target == *linux* ]] && readelf --dynamic "$folder"/ymd-separate* | grep -E 'R(UN)?PATH'; then
    echo "a program looks for its libraries in a folder of its own" >&2
    exit 1
  fi
  tar -czf "dist/$name.tar.gz" -C "$folder" .
fi
