#!/usr/bin/env bash
# Install isolated prerequisites through the configured lightweight MCP.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$PWD/target/coverage-tools/bin:/usr/local/cargo/bin:$PATH"
export TOKIO_WORKER_THREADS=2 CARGO_BUILD_JOBS=1 RUSTC_WRAPPER= CARGO_INCREMENTAL=0
mkdir -p coverage target
exec > >(tee coverage/bootstrap.log) 2>&1
[[ $(rustc --version) == 'rustc 1.94.1 '* ]]
sysroot=$(rustc --print sysroot)
toolchain=$(basename "$sysroot")
if [[ ! -d "$PWD/target/rustup/toolchains/$toolchain" ]]; then
    mkdir -p target/rustup/toolchains
    cp -a "$sysroot" "target/rustup/toolchains/$toolchain"
fi
export RUSTUP_HOME="$PWD/target/rustup" RUSTUP_OFFLINE=0
rustup component add llvm-tools-preview rustfmt --toolchain 1.94.1
if ! command -v cargo-llvm-cov >/dev/null || [[ $(cargo llvm-cov --version) != 'cargo-llvm-cov 0.9.1' ]]; then
    cargo install cargo-llvm-cov --version 0.9.1 --locked --root "$PWD/target/coverage-tools"
fi
rustc -Vv
cargo llvm-cov --version
