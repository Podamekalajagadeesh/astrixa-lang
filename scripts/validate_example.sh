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

"$COMPILER_BIN" "$EXAMPLE_SRC"

grep -q "Decision: APPROVE" "$EXAMPLE_WAT"

grep -q "Decision: REJECT" "$EXAMPLE_WAT"

echo "Primary example workflow validated"
