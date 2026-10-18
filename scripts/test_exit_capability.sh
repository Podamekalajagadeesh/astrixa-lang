#!/bin/bash
# Host-side test for RFC 0011 §5.1: what each Node runtime does when a program
# calls `exit`.
#
# The Rust suite covers the compiler's side — the import exists, the hosts
# register it with the signature codegen emits, and a module using it
# instantiates (compiler/tests/host_abi.rs). What it cannot cover is the hosts'
# own behaviour: the exit code a process leaves with, the fact that nothing
# after the call runs, and the capability gate in run_secure.js that denies the
# call by default. Those are properties of the Node processes, so this script
# runs the real runtimes and inspects the real process statuses.
#
# Usage: ./scripts/test_exit_capability.sh   (from anywhere; needs node + npm deps)

set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

echo "Building the compiler..."
cargo build --manifest-path "$ROOT/compiler/Cargo.toml" --bin astrixa

# The third line is the termination half of the semantics: every Node host
# ends the process inside the import, so `after` must never appear in any
# transcript below. A host that merely returned from `exit` would print it.
cat > "$WORK/exit_program.ax" <<'EOF'
fn main {
    println("before")
    exit(0)
    println("after")
}
EOF

echo "Compiling the exit program..."
"$ROOT/compiler/target/debug/astrixa" "$WORK/exit_program.ax" > /dev/null

echo "Assembling to binary..."
(cd "$ROOT" && npx wat2wasm "$WORK/exit_program.wat" -o "$WORK/exit_program.wasm")

# ---------------------------------------------------------------- run.js
# Always grants process exit: the exit code the program asked for is the
# process's exit code, and the process ends there.

echo "run.js: exit(0) succeeds with the requested code..."
node "$ROOT/runtime/run.js" "$WORK/exit_program.wasm" > "$WORK/run_js_out.txt"
status=$?
if [ "$status" -ne 0 ]; then
    echo "FAIL: run.js should leave with the requested code 0, got $status"
    cat "$WORK/run_js_out.txt"
    exit 1
fi
grep -qF "before" "$WORK/run_js_out.txt" || { echo "FAIL: run.js lost the output before the exit"; cat "$WORK/run_js_out.txt"; exit 1; }
grep -qF "Program exited with code: 0" "$WORK/run_js_out.txt" || { echo "FAIL: run.js did not report the exit code"; cat "$WORK/run_js_out.txt"; exit 1; }
if grep -qF "after" "$WORK/run_js_out.txt"; then
    echo "FAIL: run.js continued past exit — the module's code after the call ran"
    cat "$WORK/run_js_out.txt"
    exit 1
fi
echo "  ok: exit code 0, output stops at the exit"

# A non-zero code must pass through unchanged: a program's exit code is what
# a shell script would branch on.

echo "run.js: exit(7) leaves with 7..."
sed 's/exit(0)/exit(7)/' "$WORK/exit_program.ax" > "$WORK/exit_program_7.ax"
"$ROOT/compiler/target/debug/astrixa" "$WORK/exit_program_7.ax" > /dev/null
(cd "$ROOT" && npx wat2wasm "$WORK/exit_program_7.wat" -o "$WORK/exit_program_7.wasm")
set +e
node "$ROOT/runtime/run.js" "$WORK/exit_program_7.wasm" > "$WORK/run_js_out_7.txt"
status=$?
set -e
if [ "$status" -ne 7 ]; then
    echo "FAIL: run.js should leave with the requested code 7, got $status"
    cat "$WORK/run_js_out_7.txt"
    exit 1
fi
echo "  ok: exit code 7 passes through"

# ------------------------------------------------------- run_secure.js, denied
# Default capabilities are io.print alone. `exit` is provided — it is a real
# import — but the capability gate refuses the call, and the refusal is a
# SecurityError with process exit status 1, not the requested code. This is
# part 1 of §5.1's decision: exit is a capability-gated operation, and a
# program's exit code is not a property of the program alone.

echo "run_secure.js (default): exit is denied..."
set +e
node "$ROOT/runtime/run_secure.js" "$WORK/exit_program.wasm" > "$WORK/secure_denied_out.txt" 2> "$WORK/secure_denied_err.txt"
status=$?
set -e
if [ "$status" -ne 1 ]; then
    echo "FAIL: a denied exit should end with status 1, got $status"
    cat "$WORK/secure_denied_out.txt" "$WORK/secure_denied_err.txt"
    exit 1
fi
grep -qF "SecurityError" "$WORK/secure_denied_err.txt" || { echo "FAIL: the denial did not name SecurityError"; cat "$WORK/secure_denied_err.txt"; exit 1; }
grep -qF "process.exit" "$WORK/secure_denied_err.txt" || { echo "FAIL: the denial did not name the capability"; cat "$WORK/secure_denied_err.txt"; exit 1; }
if grep -qF "Program exited with code" "$WORK/secure_denied_out.txt"; then
    echo "FAIL: a denied exit reported a code as if it had run"
    cat "$WORK/secure_denied_out.txt"
    exit 1
fi
echo "  ok: denied by default — SecurityError, status 1, no exit line"

# ---------------------------------------------------- run_secure.js, granted

echo "run_secure.js (ASTRIXA_ALLOW_PROCESS_EXIT=1): exit is allowed..."
set +e
ASTRIXA_ALLOW_PROCESS_EXIT=1 node "$ROOT/runtime/run_secure.js" "$WORK/exit_program.wasm" > "$WORK/secure_granted_out.txt"
status=$?
set -e
if [ "$status" -ne 0 ]; then
    echo "FAIL: a granted exit(0) should leave with 0, got $status"
    cat "$WORK/secure_granted_out.txt"
    exit 1
fi
grep -qF "before" "$WORK/secure_granted_out.txt" || { echo "FAIL: the granted run lost the output before the exit"; cat "$WORK/secure_granted_out.txt"; exit 1; }
grep -qF "Program exited with code: 0" "$WORK/secure_granted_out.txt" || { echo "FAIL: the granted run did not report the exit code"; cat "$WORK/secure_granted_out.txt"; exit 1; }
if grep -qF "after" "$WORK/secure_granted_out.txt"; then
    echo "FAIL: the granted run continued past exit"
    cat "$WORK/secure_granted_out.txt"
    exit 1
fi
echo "  ok: granted — exit code 0, output stops at the exit"

echo "PASS: exit behaves per RFC 0011 §5.1 on both Node runtimes"
