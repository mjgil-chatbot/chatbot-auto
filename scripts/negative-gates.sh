#!/usr/bin/env bash
# Run after a native dataset exists, before its final clean recollection.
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
# A real native threshold failure against the existing production dataset.
if cargo llvm-cov report --release --fail-under-lines 100 \
    --ignore-filename-regex '(^|/)(tests/|([^/]*tests|test_support)\.rs$)' > coverage/negative-threshold.log 2>&1; then
    echo '100% negative threshold unexpectedly passed' >&2
    exit 1
fi
if python3 scripts/coverage_manifest.py coverage/intentionally-missing-report.json \
    > coverage/negative-missing.log 2>&1; then
    echo 'missing native report unexpectedly passed' >&2
    exit 1
fi
# Generated integration-test fixture belongs to this repository, not a new project.
fixture=tests/coverage_gate_negative.rs
[[ ! -e "$fixture" ]] || { echo 'negative fixture already exists; reconcile first' >&2; exit 1; }
mkdir -p tests
trap 'rm -f "$fixture"; rmdir tests 2>/dev/null || true' EXIT
cat > "$fixture" <<'RS'
#[test]
fn deliberate_measurement_failure() {
    panic!("intentional coverage-gate failure fixture");
}
RS
if cargo llvm-cov --release --locked --test coverage_gate_negative --no-report \
    -- --test-threads=1 > coverage/negative-suite.log 2>&1; then
    echo 'deliberately failing test unexpectedly passed' >&2
    exit 1
fi
# A compile/setup failure must not masquerade as the intended failing-test check.
python3 - <<'PY'
from pathlib import Path
s = Path('coverage/negative-suite.log').read_text()
assert 'intentional coverage-gate failure fixture' in s and 'test result: FAILED' in s
PY
printf 'native low threshold, missing report and deliberate test failure rejected\n' \
    > coverage/negative-gates.log
