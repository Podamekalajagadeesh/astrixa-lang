#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
COMPILER_BIN="$ROOT_DIR/compiler/target/debug/astrixa"
EXAMPLE_SRC="$ROOT_DIR/examples/ai_transaction_approval.ax"
EXAMPLE_WAT="$ROOT_DIR/examples/ai_transaction_approval.wat"

if [ ! -x "$COMPILER_BIN" ]; then
  echo "Building compiler binary..."
  cargo --manifest-path "$ROOT_DIR/compiler/Cargo.toml" build --bin astrixa
fi

echo "Compiling primary example..."
"$COMPILER_BIN" "$EXAMPLE_SRC"

echo "Primary example workflow compiled successfully"
echo "Generated WAT: $EXAMPLE_WAT"

if command -v node >/dev/null 2>&1; then
  echo "Running example with the ASTRIXA runtime..."
  if command -v wat2wasm >/dev/null 2>&1; then
    node "$ROOT_DIR/runtime/run.js" "$EXAMPLE_WAT"
  else
    echo "wat2wasm is not installed; runtime execution is skipped for now."
    echo "Install WABT to run the generated WAT file directly."
  fi
else
  echo "Node.js is not installed; runtime execution is skipped for now."
fi
