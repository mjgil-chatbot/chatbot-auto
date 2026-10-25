#!/usr/bin/env bash
# Invoke through the configured lightweight MCP, as in the workflow.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$PWD/target/coverage-tools/bin:/usr/local/cargo/bin:$PATH"
if [[ -d "$PWD/target/rustup/toolchains" ]]; then
    export RUSTUP_HOME="$PWD/target/rustup"
fi
export TOKIO_WORKER_THREADS=2 CARGO_BUILD_JOBS=1 RUSTC_WRAPPER= CARGO_INCREMENTAL=0
export CARGO_TARGET_DIR="$PWD/target/coverage"
mkdir -p coverage
exec > >(tee coverage/checks.log) 2>&1
cargo fmt --all --check
bash -n scripts/coverage.sh scripts/checks.sh scripts/negative-gates.sh scripts/bootstrap.sh
python3 -m unittest discover -s scripts -p 'test_*.py'
python3 - <<'PY'
from pathlib import Path
for p in Path('src').rglob('*.rs'):
    assert len(p.read_text().splitlines()) < 800, f'oversized source: {p}'
for p in Path('scripts').glob('*.sh'):
    assert p.stat().st_mode & 0o111, f'non-executable shell: {p}'
PY
cargo check --release --locked --all-targets
cargo test --release --locked --all-targets --no-default-features -- --test-threads=1
# Required stability repetitions cover process fixtures and background lifecycle.
for pass in 1 2 3; do
    cargo test --release --locked --all-targets -- --test-threads=1 \
        2>&1 | tee "coverage/stability-$pass.log"
done
