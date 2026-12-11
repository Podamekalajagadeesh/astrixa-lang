#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
COMPILER_BIN="$ROOT_DIR/compiler/target/debug/astrixa"
EXAMPLE_SRC="$ROOT_DIR/examples/ai_transaction_approval.ax"
EXAMPLE_WAT="$ROOT_DIR/examples/ai_transaction_approval.wat"
EXAMPLE_WASM="$ROOT_DIR/examples/ai_transaction_approval.wasm"

if [ ! -x "$COMPILER_BIN" ]; then
  echo "Building compiler binary..."
  cargo --manifest-path "$ROOT_DIR/compiler/Cargo.toml" build --bin astrixa
fi

echo "Compiling primary example..."
"$COMPILER_BIN" "$EXAMPLE_SRC" >/dev/null

echo "Primary example workflow compiled successfully"
echo "Generated WAT: $EXAMPLE_WAT"

if ! command -v node >/dev/null 2>&1; then
  echo
  echo "Node.js was not found, so the example was not executed."
  echo "Install Node.js 16+ and re-run this script to see the output."
  exit 0
fi

# The compiler emits WebAssembly text, and the runtime executes binary. The
# conversion is done here rather than by handing run.js the .wat, because
# run.js's own .wat path shells out to a bare `wat2wasm`, which is not on PATH
# for anyone who installed WABT the way the docs suggest (`npm install --no-save
# wabt`). Doing it here means that install is enough to get a real run.
WAT2WASM=""
if command -v wat2wasm >/dev/null 2>&1; then
  WAT2WASM="wat2wasm"
elif [ -x "$ROOT_DIR/node_modules/.bin/wat2wasm" ]; then
  WAT2WASM="$ROOT_DIR/node_modules/.bin/wat2wasm"
elif npx --no-install wat2wasm --version >/dev/null 2>&1; then
  WAT2WASM="npx --no-install wat2wasm"
else
  echo
  echo "WABT was not found, so the example was compiled but not executed."
  echo "To run it, install WABT and re-run this script:"
  echo
  echo "    npm install --no-save wabt"
  echo
  exit 0
fi

echo "Encoding to WASM..."
$WAT2WASM "$EXAMPLE_WAT" -o "$EXAMPLE_WASM"

echo
echo "Running example with the ASTRIXA runtime..."
echo
node "$ROOT_DIR/runtime/run.js" "$EXAMPLE_WASM"

echo
echo "Tip: run ./scripts/validate_example.sh for compile+runtime regression checks."
