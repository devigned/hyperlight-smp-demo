#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TOOLCHAIN="${RUSTUP_TOOLCHAIN:-1.100.1}"

mkdir -p "${ROOT}/guest/bin"
cd "${ROOT}"

build_one() {
  local arch="$1"
  local target="${arch}-unknown-linux-musl"
  rustc "+${TOOLCHAIN}" \
    --edition=2024 -O -D warnings \
    --target="${target}" \
    --remap-path-prefix "${ROOT}=." \
    -C linker=rust-lld \
    -C link-self-contained=no \
    -C panic=abort \
    -C relocation-model=pie \
    -C link-arg=-pie \
    -C link-arg=--no-dynamic-linker \
    -C link-arg=-z \
    -C link-arg=norelro \
    -C link-arg=-e_start \
    -C strip=symbols \
    guest/smp_showcase_guest.rs -o "guest/bin/smp_showcase_guest-${arch}"
}

if [[ $# -gt 0 ]]; then
  for arch in "$@"; do
    build_one "${arch}"
  done
else
  build_one x86_64
  build_one aarch64
fi
