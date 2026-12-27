#!/usr/bin/env bash
# Installs the Vulkan SDK in a computer of GitHub, to build the engine with it. It checks the file
# before running it, and tells the next steps where it is.
set -euo pipefail

if [[ $RUNNER_OS == Windows ]]; then
  version=1.4.313.2
  url=https://sdk.lunarg.com/sdk/download/$version/windows/vulkansdk-windows-X64-$version.exe
  sha256=34a921d951858274ca8e470e9d0a3b7624db41216b3908ccea9f73c8a1b7500e
else
  version=1.4.313.0
  url=https://sdk.lunarg.com/sdk/download/$version/linux/vulkansdk-linux-x86_64-$version.tar.xz
  sha256=4e957b66ade85eeaee95932aa7e3b45aea64db373c58a5eaefc8228cc71445c2
fi
file=$RUNNER_TEMP/$(basename "$url")
curl --fail --silent --show-error --location --retry 3 --output "$file" "$url"
sha256sum --check <<<"$sha256 *$file"

if [[ $RUNNER_OS == Windows ]]; then
  sdk="C:\\VulkanSDK\\$version"
  "$file" --root "$sdk" --accept-licenses --default-answer --confirm-command install
  bin=$sdk\\Bin
else
  tar -xJf "$file" -C "$RUNNER_TEMP"
  sdk=$RUNNER_TEMP/$version/x86_64
  bin=$sdk/bin
fi
{
  echo "VULKAN_SDK=$sdk"
  echo "CMAKE_PREFIX_PATH=$sdk"
} >>"$GITHUB_ENV"
echo "$bin" >>"$GITHUB_PATH"
