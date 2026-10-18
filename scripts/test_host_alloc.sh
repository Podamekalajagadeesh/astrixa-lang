#!/bin/bash
# Regression smoke test for the shared heap allocator (H1), through the two
# Node runtimes' real host allocator implementations.
#
# The bug: the host kept a bump cursor starting at the end of the module's
# linear memory while the module's own `$__alloc` started after the static
# data and grew upward through the same memory. `ai.generate` wrote a host
# string at the end of memory, enough array allocations walked the module heap
# past that point, and the string printed as empty text. The fix is one
# authority: the module exports `__alloc` and the hosts allocate through it.
#
# The Rust suite covers the same sequence under `wasmi`; this script covers
# the two JavaScript hosts, whose allocHostString functions nothing in the
# Rust suite can reach. It compiles the reproduction program, runs it through
# `runtime/run.js` and `runtime/run_secure.js`, and requires the host string
# to come back intact after the module's 12000 array allocations.
#
# Usage: ./scripts/test_host_alloc.sh   (from anywhere; needs node + npm deps)

set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

echo "Building the compiler..."
cargo build --manifest-path "$ROOT/compiler/Cargo.toml" --bin astrixa

cat > "$WORK/host_alloc_repro.ax" <<'EOF'
fn main {
    let h = ai.generate("hello")
    let keep = [0]
    for i in 0..12000 {
        let v = [i, i + 1, i + 2]
        keep[0] = v[0]
    }
    println(h)
    println(keep[0])
}
EOF

echo "Compiling the reproduction program..."
"$ROOT/compiler/target/debug/astrixa" "$WORK/host_alloc_repro.ax" > /dev/null

echo "Assembling to binary..."
(cd "$ROOT" && npx wat2wasm "$WORK/host_alloc_repro.wat" -o "$WORK/host_alloc_repro.wasm")

# The mock provider quotes the prompt back; the assertion below is on that
# exact text so a silent empty string cannot pass.
HOST_STRING='[AI Generated] Response to: "hello"'

for RUNTIME in run.js run_secure.js; do
    echo "Running through runtime/$RUNTIME..."
    node "$ROOT/runtime/$RUNTIME" "$WORK/host_alloc_repro.wasm" > "$WORK/out_$RUNTIME.txt"

    grep -qF "$HOST_STRING" "$WORK/out_$RUNTIME.txt" || {
        echo "FAIL: runtime/$RUNTIME lost the host string after module allocations:"
        cat "$WORK/out_$RUNTIME.txt"
        exit 1
    }
    grep -qF "11999" "$WORK/out_$RUNTIME.txt" || {
        echo "FAIL: runtime/$RUNTIME did not finish the module's own allocations:"
        cat "$WORK/out_$RUNTIME.txt"
        exit 1
    }
    echo "  ok: host string intact, module allocations intact"
done

echo "PASS: both Node runtimes keep host strings across module heap growth"
