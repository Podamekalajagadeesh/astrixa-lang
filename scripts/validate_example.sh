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

"$COMPILER_BIN" "$EXAMPLE_SRC" >/tmp/astrixa_validate_compile.txt 2>&1 || {
  cat /tmp/astrixa_validate_compile.txt
  exit 1
}

grep -q "Decision: APPROVE" "$EXAMPLE_WAT"
grep -q "Decision: REJECT" "$EXAMPLE_WAT"

echo "Primary example workflow compiled and contains both decision branches"

if ! command -v node >/dev/null 2>&1; then
  echo "Node.js not found; required for runtime validation."
  exit 1
fi

WAT2WASM=""
if command -v wat2wasm >/dev/null 2>&1; then
  WAT2WASM="wat2wasm"
elif [ -x "$ROOT_DIR/node_modules/.bin/wat2wasm" ]; then
  WAT2WASM="$ROOT_DIR/node_modules/.bin/wat2wasm"
elif npx --no-install wat2wasm --version >/dev/null 2>&1; then
  WAT2WASM="npx --no-install wat2wasm"
else
  echo "WABT (wat2wasm) not found; required for runtime validation."
  echo "Install with: npm install --no-save wabt"
  exit 1
fi

$WAT2WASM "$EXAMPLE_WAT" -o "$EXAMPLE_WASM"
node "$ROOT_DIR/runtime/run.js" "$EXAMPLE_WASM" > /tmp/astrixa_approval_out.txt

for expected in \
  "Workflow: AI-assisted transaction approval" \
  "Transaction reason code: 1" \
  "AI risk assessment: positive" \
  "Approval score: 90" \
  "Decision: APPROVE"
do
  grep -qF "$expected" /tmp/astrixa_approval_out.txt || {
    echo "missing from output: $expected"
    cat /tmp/astrixa_approval_out.txt
    exit 1
  }
done
grep -qF "Decision: REJECT" /tmp/astrixa_approval_out.txt && {
  echo "approved workflow printed REJECT"
  cat /tmp/astrixa_approval_out.txt
  exit 1
}

TMP_DIR="$(mktemp -d /tmp/astrixa_validate.XXXXXX)"
trap 'rm -rf "$TMP_DIR"' EXIT
TMP_SRC="$TMP_DIR/counterfactual.ax"
TMP_WAT="$TMP_DIR/counterfactual.wat"
TMP_WASM="$TMP_DIR/counterfactual.wasm"
sed 's/let reason_code = 1/let reason_code = 2/' "$EXAMPLE_SRC" > "$TMP_SRC"
"$COMPILER_BIN" "$TMP_SRC" >/tmp/astrixa_validate_cf_compile.txt 2>&1 || { cat /tmp/astrixa_validate_cf_compile.txt; exit 1; }
$WAT2WASM "$TMP_WAT" -o "$TMP_WASM"
node "$ROOT_DIR/runtime/run.js" "$TMP_WASM" > /tmp/astrixa_approval_cf.txt

for expected in "Transaction reason code: 2" "Approval score: 40" "Decision: REJECT"; do
  grep -qF "$expected" /tmp/astrixa_approval_cf.txt || {
    echo "missing from counterfactual output: $expected"
    cat /tmp/astrixa_approval_cf.txt
    exit 1
  }
done
grep -qF "Decision: APPROVE" /tmp/astrixa_approval_cf.txt && {
  echo "score 40 was approved; decision is not computed"
  cat /tmp/astrixa_approval_cf.txt
  exit 1
}

ASTRIXA_AI_MOCK_CLASSIFY=suspicious node "$ROOT_DIR/runtime/run.js" "$EXAMPLE_WASM" > /tmp/astrixa_approval_flagged.txt
for expected in "AI risk assessment: suspicious" "Approval score: 60" "Decision: REJECT"; do
  grep -qF "$expected" /tmp/astrixa_approval_flagged.txt || {
    echo "missing from classifier-counterfactual output: $expected"
    cat /tmp/astrixa_approval_flagged.txt
    exit 1
  }
done
grep -qF "Decision: APPROVE" /tmp/astrixa_approval_flagged.txt && {
  echo "flagged verdict was approved; classifier not on decision path"
  cat /tmp/astrixa_approval_flagged.txt
  exit 1
}

node "$ROOT_DIR/runtime/run_secure.js" "$EXAMPLE_WASM" > /tmp/astrixa_approval_secure.txt
for expected in "AI risk assessment: positive" "Approval score: 90" "Decision: APPROVE"; do
  grep -qF "$expected" /tmp/astrixa_approval_secure.txt || {
    echo "missing from secure-runtime output: $expected"
    cat /tmp/astrixa_approval_secure.txt
    exit 1
  }
done
grep -qF "Decision: REJECT" /tmp/astrixa_approval_secure.txt && {
  echo "secure runtime approved workflow printed REJECT"
  cat /tmp/astrixa_approval_secure.txt
  exit 1
}

ASTRIXA_AI_MOCK_CLASSIFY=suspicious node "$ROOT_DIR/runtime/run_secure.js" "$EXAMPLE_WASM" > /tmp/astrixa_approval_flagged_secure.txt
for expected in "AI risk assessment: suspicious" "Approval score: 60" "Decision: REJECT"; do
  grep -qF "$expected" /tmp/astrixa_approval_flagged_secure.txt || {
    echo "missing from secure-runtime classifier output: $expected"
    cat /tmp/astrixa_approval_flagged_secure.txt
    exit 1
  }
done
grep -qF "Decision: APPROVE" /tmp/astrixa_approval_flagged_secure.txt && {
  echo "secure runtime flagged verdict was approved"
  cat /tmp/astrixa_approval_flagged_secure.txt
  exit 1
}

echo "Primary example workflow validated (compile + runtime + counterfactual + classifier + secure runtime)"
