#!/usr/bin/env bash
# Invoke through lightweight MCP using the configured builder.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$PWD/target/coverage-tools/bin:/usr/local/cargo/bin:$PATH"
if [[ -d "$PWD/target/rustup/toolchains" ]]; then
    export RUSTUP_HOME="$PWD/target/rustup"
fi
export TOKIO_WORKER_THREADS=2 CARGO_BUILD_JOBS=1 RUSTC_WRAPPER= CARGO_INCREMENTAL=0
export CARGO_PROFILE_RELEASE_DEBUG=1 CARGO_PROFILE_RELEASE_OPT_LEVEL=0
export CARGO_TARGET_DIR="$PWD/target/coverage-instrumented"
mkdir -p coverage
rustc -Vv > coverage/versions.log
cargo llvm-cov --version >> coverage/versions.log
[[ $(cargo llvm-cov --version) == 'cargo-llvm-cov 0.9.1' ]]
python3 - <<'PYCODE'
from pathlib import Path
import hashlib, json
root = Path.cwd()
hashes = {p.relative_to(root).as_posix(): hashlib.sha256(p.read_bytes()).hexdigest()
          for directory in ['src', 'tests'] for p in sorted((root / directory).rglob('*.rs'))}
Path('coverage/source-hashes.json').write_text(json.dumps(hashes, indent=2) + '\n')
PYCODE
cargo llvm-cov clean --workspace
set +e
cargo llvm-cov --release --locked --workspace --bins --tests \
    --ignore-filename-regex '(^|/)(tests/|([^/]*tests|test_support)\.rs$)' \
    --json --output-path coverage/coverage.json --fail-under-lines 91 \
    -- --test-threads=1 2>&1 | tee coverage/suite.log
suite_exit=${PIPESTATUS[0]}
set -e
printf '%s\n' "$suite_exit" > coverage/suite.exit
# Export the same profiles; never rerun tests to produce a different format.
cargo llvm-cov report --release --ignore-filename-regex '(^|/)(tests/|([^/]*tests|test_support)\.rs$)' \
    --lcov --output-path coverage/coverage.lcov
python3 scripts/coverage_manifest.py coverage/coverage.json
exit "$suite_exit"
