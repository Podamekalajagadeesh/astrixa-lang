#!/bin/bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
INSTALLER="$REPO_ROOT/scripts/install.sh"
TEST_ROOT="$(mktemp -d "${TMPDIR:-/tmp}/astrixa-install-safety.XXXXXX")"
trap 'rm -rf "$TEST_ROOT"' EXIT

FAKE_BIN="$TEST_ROOT/fake-bin"
SOURCE_DIR="$TEST_ROOT/source"
INSTALL_DIR="$TEST_ROOT/prefix"
mkdir -p "$FAKE_BIN" "$SOURCE_DIR/astrixa-cli" "$SOURCE_DIR/lsp" "$INSTALL_DIR"
touch "$SOURCE_DIR/astrixa-cli/Cargo.toml" "$SOURCE_DIR/lsp/Cargo.toml"

cat > "$FAKE_BIN/rustc" <<'SH'
#!/bin/sh
echo "rustc ${FAKE_RUST_VERSION:-1.85.0}"
SH

cat > "$FAKE_BIN/cargo" <<'SH'
#!/bin/bash
if [ "${1:-}" = "--version" ]; then
    echo "cargo 1.85.0"
    exit 0
fi

if [[ "$*" == *"lsp/Cargo.toml"* ]]; then
    if [ "${FAKE_LSP_FAIL:-0}" = "1" ]; then
        echo "mock LSP build failure" >&2
        exit 1
    fi
    mkdir -p "$FAKE_SOURCE/lsp/target/release"
    cat > "$FAKE_SOURCE/lsp/target/release/astrixa-lsp" <<'BIN'
#!/bin/sh
echo "mock lsp"
BIN
    chmod +x "$FAKE_SOURCE/lsp/target/release/astrixa-lsp"
    exit 0
fi

if [ "${FAKE_CLI_FAIL:-0}" = "1" ]; then
    echo "mock CLI build failure" >&2
    exit 1
fi

mkdir -p "$FAKE_SOURCE/astrixa-cli/target/release"
cat > "$FAKE_SOURCE/astrixa-cli/target/release/astrixa" <<'BIN'
#!/bin/sh
if [ "${1:-}" = "--version" ]; then
    if [ "${FAKE_CLI_VERSION_FAIL:-0}" = "1" ]; then
        exit 9
    fi
    echo "astrixa mock-1"
else
    echo "mock cli"
fi
BIN
chmod +x "$FAKE_SOURCE/astrixa-cli/target/release/astrixa"
SH

cat > "$FAKE_BIN/node" <<'SH'
#!/bin/sh
echo "${FAKE_NODE_VERSION:-v20.0.0}"
SH

chmod +x "$FAKE_BIN/rustc" "$FAKE_BIN/cargo" "$FAKE_BIN/node"
export FAKE_SOURCE="$SOURCE_DIR"
ORIGINAL_PATH="$PATH"
export PATH="$FAKE_BIN:$ORIGINAL_PATH"
unset ASTRIXA_VERSION ASTRIXA_OVERWRITE ASTRIXA_REPOSITORY_URL

run_installer() {
    local log="$1"
    shift
    env \
        ASTRIXA_SOURCE_DIR="$SOURCE_DIR" \
        ASTRIXA_INSTALL_DIR="$INSTALL_DIR" \
        PATH="$PATH" \
        "$@" \
        bash "$INSTALLER" >"$log" 2>&1
}

assert_no_staged_binaries() {
    if find "$INSTALL_DIR" -maxdepth 1 -name '.*.install.*' -print | grep -q .; then
        echo "installer left staged executables behind" >&2
        find "$INSTALL_DIR" -maxdepth 1 -name '.*.install.*' -print >&2
        exit 1
    fi
}

test_missing_rust_version_is_actionable() {
    local log="$TEST_ROOT/rust-version.log"
    if run_installer "$log" FAKE_RUST_VERSION=1.69.0; then
        echo "installer accepted Rust older than 1.70" >&2
        exit 1
    fi
    grep -q "Rust 1.70 or newer is required" "$log"
    test ! -e "$INSTALL_DIR/astrixa"
}

test_missing_cargo_is_actionable() {
    local empty_path="$TEST_ROOT/empty-path"
    local log="$TEST_ROOT/missing-cargo.log"
    mkdir -p "$empty_path"
    if ASTRIXA_SOURCE_DIR="$SOURCE_DIR" \
        ASTRIXA_INSTALL_DIR="$INSTALL_DIR" \
        PATH="$empty_path" \
        /bin/bash "$INSTALLER" >"$log" 2>&1; then
        echo "installer accepted a missing Cargo executable" >&2
        exit 1
    fi
    grep -q "Cargo is required to build ASTRIXA" "$log"
    grep -q "https://rustup.rs/" "$log"
}

test_existing_cli_is_refused() {
    local log="$TEST_ROOT/existing-cli.log"
    printf 'unrelated executable\n' > "$INSTALL_DIR/astrixa"
    if run_installer "$log"; then
        echo "installer replaced an existing CLI without authorization" >&2
        exit 1
    fi
    grep -q "Refusing to overwrite existing" "$log"
    test "$(cat "$INSTALL_DIR/astrixa")" = "unrelated executable"
    rm "$INSTALL_DIR/astrixa"
}

test_build_failure_preserves_existing_cli() {
    local log="$TEST_ROOT/build-failure.log"
    printf 'previous cli\n' > "$INSTALL_DIR/astrixa"
    if run_installer "$log" ASTRIXA_OVERWRITE=1 FAKE_CLI_FAIL=1; then
        echo "installer reported success after a CLI build failure" >&2
        exit 1
    fi
    grep -q "Could not build the ASTRIXA CLI" "$log"
    test "$(cat "$INSTALL_DIR/astrixa")" = "previous cli"
    assert_no_staged_binaries
    rm "$INSTALL_DIR/astrixa"
}

test_staged_cli_verification_failure_preserves_existing_cli() {
    local log="$TEST_ROOT/staged-verification.log"
    printf 'previous cli\n' > "$INSTALL_DIR/astrixa"
    if run_installer "$log" ASTRIXA_OVERWRITE=1 FAKE_CLI_VERSION_FAIL=1; then
        echo "installer accepted a staged CLI that failed --version" >&2
        exit 1
    fi
    grep -q "Could not safely install the CLI" "$log"
    test "$(cat "$INSTALL_DIR/astrixa")" = "previous cli"
    assert_no_staged_binaries
    rm "$INSTALL_DIR/astrixa"
}

test_optional_lsp_failure_does_not_copy_stale_binary() {
    local log="$TEST_ROOT/lsp-failure.log"
    mkdir -p "$SOURCE_DIR/lsp/target/release"
    printf 'stale lsp\n' > "$SOURCE_DIR/lsp/target/release/astrixa-lsp"
    chmod +x "$SOURCE_DIR/lsp/target/release/astrixa-lsp"
    printf 'previous lsp\n' > "$INSTALL_DIR/astrixa-lsp"

    run_installer "$log" ASTRIXA_OVERWRITE=1 FAKE_LSP_FAIL=1

    grep -q "LSP build failed" "$log"
    test "$("$INSTALL_DIR/astrixa" --version)" = "astrixa mock-1"
    test "$(cat "$INSTALL_DIR/astrixa-lsp")" = "previous lsp"
    assert_no_staged_binaries
}

test_optional_lsp_respects_overwrite_and_missing_source() {
    local log="$TEST_ROOT/lsp-refusal.log"
    rm "$INSTALL_DIR/astrixa"
    printf 'unrelated lsp\n' > "$INSTALL_DIR/astrixa-lsp"
    run_installer "$log"
    grep -q "Refusing to overwrite existing .*astrixa-lsp" "$log"
    test "$(cat "$INSTALL_DIR/astrixa-lsp")" = "unrelated lsp"
    rm "$INSTALL_DIR/astrixa-lsp"
    rm "$INSTALL_DIR/astrixa"
    rm "$SOURCE_DIR/lsp/Cargo.toml"
    log="$TEST_ROOT/lsp-missing.log"
    run_installer "$log"
    grep -q "LSP source is missing" "$log"
    test -x "$INSTALL_DIR/astrixa"
    assert_no_staged_binaries
}

test_authorized_atomic_replacement_and_path_warning() {
    local shadow="$TEST_ROOT/shadow"
    local log="$TEST_ROOT/authorized-overwrite.log"
    mkdir -p "$shadow"
    touch "$SOURCE_DIR/lsp/Cargo.toml"
    printf '#!/bin/sh\\necho shadow\\n' > "$shadow/astrixa"
    chmod +x "$shadow/astrixa"
    printf 'previous cli\n' > "$INSTALL_DIR/astrixa"
    printf 'previous lsp\n' > "$INSTALL_DIR/astrixa-lsp"

    env \
        ASTRIXA_SOURCE_DIR="$SOURCE_DIR" \
        ASTRIXA_VERSION=release-tag \
        ASTRIXA_INSTALL_DIR="$INSTALL_DIR" \
        ASTRIXA_OVERWRITE=1 \
        FAKE_NODE_VERSION=v14.21.3 \
        PATH="$shadow:$INSTALL_DIR:$FAKE_BIN:$ORIGINAL_PATH" \
        bash "$INSTALLER" >"$log" 2>&1

    test "$("$INSTALL_DIR/astrixa" --version)" = "astrixa mock-1"
    test "$("$INSTALL_DIR/astrixa-lsp")" = "mock lsp"
    grep -q "ASTRIXA_SOURCE_DIR takes precedence" "$log"
    grep -q "Node.js 16 or newer is required" "$log"
    grep -q "appears earlier in PATH and will shadow" "$log"
    assert_no_staged_binaries
}

test_missing_rust_version_is_actionable
test_missing_cargo_is_actionable
test_existing_cli_is_refused
test_build_failure_preserves_existing_cli
test_staged_cli_verification_failure_preserves_existing_cli
test_optional_lsp_failure_does_not_copy_stale_binary
test_optional_lsp_respects_overwrite_and_missing_source
test_authorized_atomic_replacement_and_path_warning

echo "installer safety tests passed"
