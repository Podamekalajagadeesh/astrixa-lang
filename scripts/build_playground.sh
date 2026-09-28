#!/usr/bin/env bash
# Build the browser playground.
#
# The compiler is compiled to WebAssembly and run through wasm-bindgen, so the
# page holds a real compiler and needs no server. The page then assembles and
# instantiates the program itself; nothing is uploaded.
#
# `wasm-bindgen-cli` has to be the same version as the `wasm-bindgen` crate in
# compiler/Cargo.lock, or it refuses the module. The version is read from the
# lockfile rather than hard-coded so the two cannot drift.

set -euo pipefail

cd "$(dirname "$0")/.."

TARGET=wasm32-unknown-unknown
OUT=playground/static

# The version the lockfile pins, so this fails loudly on a mismatch rather than
# producing a module the browser cannot load.
want=$(awk '/^name = "wasm-bindgen"$/ { getline; gsub(/version = "|"/, ""); print }' \
  compiler/Cargo.lock)
have=$(wasm-bindgen --version 2>/dev/null | sed 's/wasm-bindgen //' || true)

if [ "$have" != "$want" ]; then
  echo "wasm-bindgen-cli is ${have:-not installed}, but compiler/Cargo.lock pins wasm-bindgen $want" >&2
  echo "install it with: cargo install wasm-bindgen-cli --version \"^$want\"" >&2
  exit 1
fi

rustup target add "$TARGET" >/dev/null

# `--lib` only: the `astrixa` binary would write astrixa.wasm to the same path.
cargo build --manifest-path compiler/Cargo.toml --lib --target "$TARGET" --release

rm -rf "$OUT"
mkdir -p "$OUT"
wasm-bindgen \
  --target web \
  --out-dir "$OUT" \
  --out-name astrixa_compiler \
  "compiler/target/$TARGET/release/astrixa.wasm"

echo
echo "playground/static/:"
ls -la "$OUT" | sed 's/^/  /'
echo
echo "Serve it with any static file server, for example:"
echo "  cd playground && python3 -m http.server 8731"
echo "then open http://127.0.0.1:8731/"
