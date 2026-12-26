#!/bin/bash
set -e

# ASTRIXA Language Installer
# One-command installation: curl -fsSL https://astrixa.org/install | bash

ASTRIXA_VERSION_WAS_SET=0
if [ "${ASTRIXA_VERSION+x}" = "x" ]; then
    ASTRIXA_VERSION_WAS_SET=1
fi

ASTRIXA_VERSION="${ASTRIXA_VERSION:-main}"
INSTALL_DIR="${ASTRIXA_INSTALL_DIR:-/usr/local/bin}"
ASTRIXA_SOURCE_DIR="${ASTRIXA_SOURCE_DIR:-}"
ASTRIXA_OVERWRITE="${ASTRIXA_OVERWRITE:-0}"
TMP_DIR=""
REPO="Podamekalajagadeesh/astrixa-lang"
REPOSITORY_URL="${ASTRIXA_REPOSITORY_URL:-https://github.com/$REPO.git}"
USE_SUDO=0
TEMP_FILES=()
SKIP_LSP_INSTALL=0

# Colors for output
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
BLUE='\033[0;34m'
NC='\033[0m' # No Color

# Helper functions
info() {
    echo -e "${BLUE}ℹ${NC} $1"
}

success() {
    echo -e "${GREEN}✓${NC} $1"
}

error() {
    echo -e "${RED}✗${NC} $1"
    exit 1
}

warning() {
    echo -e "${YELLOW}⚠${NC} $1"
}

version_is_at_least() {
    local version="$1"
    local minimum_major="$2"
    local minimum_minor="$3"

    if [[ ! "$version" =~ ([0-9]+)\.([0-9]+)\.([0-9]+) ]]; then
        return 1
    fi

    local major="${BASH_REMATCH[1]}"
    local minor="${BASH_REMATCH[2]}"
    ((major > minimum_major || (major == minimum_major && minor >= minimum_minor)))
}

# Check build and runtime prerequisites
check_prerequisites() {
    if ! command -v cargo >/dev/null 2>&1; then
        error "Cargo is required to build ASTRIXA. Install Rust with https://rustup.rs/ and ensure ~/.cargo/bin is on PATH."
    fi

    if ! command -v rustc >/dev/null 2>&1; then
        error "The Rust compiler (rustc) was not found. Reinstall or repair Rust with https://rustup.rs/."
    fi

    RUSTC_VERSION=$(rustc --version 2>/dev/null) \
        || error "Could not determine the Rust compiler version. Reinstall Rust with https://rustup.rs/."
    if ! version_is_at_least "$RUSTC_VERSION" 1 70; then
        error "Rust 1.70 or newer is required. Found '$RUSTC_VERSION'; update Rust with https://rustup.rs/."
    fi

    if [ -z "$ASTRIXA_SOURCE_DIR" ] && ! command -v git >/dev/null 2>&1; then
        error "Git is required to fetch ASTRIXA source. Install Git from https://git-scm.com/."
    fi

    if ! command -v node >/dev/null 2>&1; then
        warning "Node.js is not installed. `astrixa run` requires Node.js; install it from https://nodejs.org/ and ensure node is on PATH."
    else
        NODE_VERSION=$(node --version 2>/dev/null) \
            || warning "Could not determine the Node.js version. `astrixa run` requires Node.js 16 or newer from https://nodejs.org/."
        if [ -n "${NODE_VERSION:-}" ] && ! version_is_at_least "$NODE_VERSION" 16 0; then
            warning "Node.js 16 or newer is required for `astrixa run`. Found '$NODE_VERSION'; update it from https://nodejs.org/."
        fi
    fi

    if [ "$ASTRIXA_OVERWRITE" != "0" ] && [ "$ASTRIXA_OVERWRITE" != "1" ]; then
        error "ASTRIXA_OVERWRITE must be 0 or 1. Set it to 1 only when intentionally replacing existing executables."
    fi
}

# Detect OS and architecture
detect_platform() {
    OS=$(uname -s | tr '[:upper:]' '[:lower:]')
    ARCH=$(uname -m)
    
    case "$OS" in
        linux*)
            OS="linux"
            ;;
        darwin*)
            OS="macos"
            ;;
        msys*|mingw*|cygwin*)
            OS="windows"
            ;;
        *)
            error "Unsupported operating system: $OS"
            ;;
    esac
    
    case "$ARCH" in
        x86_64|amd64)
            ARCH="x86_64"
            ;;
        aarch64|arm64)
            ARCH="aarch64"
            ;;
        *)
            error "Unsupported architecture: $ARCH"
            ;;
    esac
    
    info "Detected platform: $OS-$ARCH"
}

# Run a filesystem operation with elevated permissions only when required.
run_privileged() {
    if [ "$USE_SUDO" -eq 1 ]; then
        sudo "$@"
    else
        "$@"
    fi
}

# Prepare the installation directory and decide whether sudo is required.
check_permissions() {
    if [ ! -d "$INSTALL_DIR" ] && ! mkdir -p "$INSTALL_DIR" 2>/dev/null; then
        if ! command -v sudo >/dev/null 2>&1; then
            error "Cannot create $INSTALL_DIR. Create it or choose a writable ASTRIXA_INSTALL_DIR."
        fi
        USE_SUDO=1
        run_privileged mkdir -p "$INSTALL_DIR" \
            || error "Could not create $INSTALL_DIR, even with sudo."
    fi

    INSTALL_DIR=$(cd "$INSTALL_DIR" && pwd) \
        || error "Cannot access installation directory $INSTALL_DIR."

    if [ ! -w "$INSTALL_DIR" ]; then
        if ! command -v sudo >/dev/null 2>&1; then
            error "No write permission to $INSTALL_DIR. Choose a writable ASTRIXA_INSTALL_DIR or install sudo."
        fi
        USE_SUDO=1
        info "Will use sudo to install into $INSTALL_DIR."
    fi

    if [ ! -x "$INSTALL_DIR" ]; then
        error "The installation directory $INSTALL_DIR is not searchable by this user; choose an accessible prefix."
    fi
}

# Refuse unapproved replacement of the CLI destination.
check_cli_destination() {
    local destination="$INSTALL_DIR/astrixa"

    if [ -d "$destination" ]; then
        error "Cannot install ASTRIXA: $destination is a directory."
    fi

    if { [ -e "$destination" ] || [ -L "$destination" ]; } && [ "$ASTRIXA_OVERWRITE" != "1" ]; then
        error "Refusing to overwrite existing $destination. Set ASTRIXA_OVERWRITE=1 only if you intend to replace it."
    fi
}

# Existing LSPs are optional; leave an unapproved destination untouched.
check_lsp_destination() {
    local destination="$INSTALL_DIR/astrixa-lsp"

    if [ -d "$destination" ]; then
        warning "Cannot install the optional LSP: $destination is a directory; leaving it untouched."
        SKIP_LSP_INSTALL=1
    elif { [ -e "$destination" ] || [ -L "$destination" ]; } && [ "$ASTRIXA_OVERWRITE" != "1" ]; then
        warning "Refusing to overwrite existing $destination; skipping the optional LSP. Set ASTRIXA_OVERWRITE=1 to replace it."
        SKIP_LSP_INSTALL=1
    fi
}

# Select and build the requested ASTRIXA source.
download_astrixa() {
    if [ -n "$ASTRIXA_SOURCE_DIR" ]; then
        if [ ! -f "$ASTRIXA_SOURCE_DIR/astrixa-cli/Cargo.toml" ]; then
            error "ASTRIXA_SOURCE_DIR must point to an ASTRIXA checkout containing astrixa-cli/Cargo.toml."
        fi
        if [ "$ASTRIXA_VERSION_WAS_SET" -eq 1 ]; then
            warning "ASTRIXA_SOURCE_DIR takes precedence; ASTRIXA_VERSION='$ASTRIXA_VERSION' is ignored."
        fi
        SOURCE_DIR=$(cd "$ASTRIXA_SOURCE_DIR" && pwd) \
            || error "Could not access ASTRIXA_SOURCE_DIR: $ASTRIXA_SOURCE_DIR"
        info "Building ASTRIXA from source checkout $SOURCE_DIR..."
    else
        info "Fetching ASTRIXA source version '$ASTRIXA_VERSION'..."
        SOURCE_DIR="$TMP_DIR/astrixa-lang"
        if ! git clone --depth 1 --single-branch --branch "$ASTRIXA_VERSION" \
            "$REPOSITORY_URL" "$SOURCE_DIR"; then
            error "Could not fetch '$ASTRIXA_VERSION'. Set ASTRIXA_VERSION to an existing Git tag or branch (for example: main)."
        fi
    fi

    if [ ! -f "$SOURCE_DIR/astrixa-cli/Cargo.toml" ]; then
        error "Source version '$ASTRIXA_VERSION' does not contain astrixa-cli. Choose main or a tag/branch that includes the project CLI."
    fi

    cd "$SOURCE_DIR"
    cargo build --release --manifest-path astrixa-cli/Cargo.toml \
        || error "Could not build the ASTRIXA CLI. Check the Rust/Cargo error above."

    BINARY_PATH="$SOURCE_DIR/astrixa-cli/target/release/astrixa"
    if [ ! -x "$BINARY_PATH" ]; then
        error "Build finished without an executable at $BINARY_PATH"
    fi

    info "Built the astrixa-cli executable from '$SOURCE_DIR'."
}

# Remove a staged file from the temporary-file cleanup list after it is moved.
forget_temp_file() {
    local candidate="$1"
    local remaining=()
    local path

    for path in "${TEMP_FILES[@]}"; do
        if [ "$path" != "$candidate" ]; then
            remaining+=("$path")
        fi
    done
    TEMP_FILES=("${remaining[@]}")
}

# Verify a staged executable and atomically publish it at its destination.
atomic_install() {
    local source="$1"
    local destination="$2"
    local executable_name="$3"
    local staged
    local version_output

    staged=$(run_privileged mktemp "$INSTALL_DIR/.${executable_name}.install.XXXXXX") \
        || return 1
    TEMP_FILES+=("$staged")

    run_privileged cp "$source" "$staged" || return 1
    run_privileged chmod 755 "$staged" || return 1

    if [ ! -x "$staged" ] || ! cmp -s "$source" "$staged"; then
        return 1
    fi

    if [ "$executable_name" = "astrixa" ]; then
        version_output=$("$staged" --version 2>/dev/null) || return 1
        if [ -z "$version_output" ]; then
            return 1
        fi
    fi

    if [ "$ASTRIXA_OVERWRITE" = "1" ]; then
        run_privileged mv -f "$staged" "$destination" || return 1
    else
        # -n preserves a destination created after preflight as well.
        run_privileged mv -n "$staged" "$destination" || return 1
        if [ -e "$staged" ] || [ -L "$staged" ]; then
            return 1
        fi
    fi

    forget_temp_file "$staged"
}

install_binary() {
    info "Installing the CLI into $INSTALL_DIR..."
    atomic_install "$BINARY_PATH" "$INSTALL_DIR/astrixa" "astrixa" \
        || error "Could not safely install the CLI; the existing executable was left untouched."
    success "Installed astrixa to $INSTALL_DIR"
}

# Install LSP server (optional)
install_lsp() {
    if [ "$SKIP_LSP_INSTALL" -eq 1 ]; then
        return 0
    fi

    if [ ! -f "$SOURCE_DIR/lsp/Cargo.toml" ]; then
        warning "LSP source is missing from '$SOURCE_DIR'; skipping optional LSP installation."
        return 0
    fi

    info "Building the optional ASTRIXA Language Server..."
    if ! cargo build --release --manifest-path "$SOURCE_DIR/lsp/Cargo.toml"; then
        warning "LSP build failed; the CLI remains installed and no LSP binary was copied."
        return 0
    fi

    local lsp_binary="$SOURCE_DIR/lsp/target/release/astrixa-lsp"
    if [ ! -x "$lsp_binary" ]; then
        warning "LSP build completed without an executable; the CLI remains installed."
        return 0
    fi

    if ! atomic_install "$lsp_binary" "$INSTALL_DIR/astrixa-lsp" "astrixa-lsp"; then
        warning "Could not safely install the optional LSP; the CLI remains installed."
        return 0
    fi

    success "Installed astrixa-lsp to $INSTALL_DIR"
}

# Verify installation
verify_installation() {
    info "Verifying installation..."

    if [ -x "$INSTALL_DIR/astrixa" ]; then
        VERSION=$("$INSTALL_DIR/astrixa" --version 2>/dev/null) \
            || error "The installed executable could not run. Check the installation."
        success "ASTRIXA installed successfully!"
        echo
        echo "  Version: $VERSION"
        echo "  Path: $INSTALL_DIR/astrixa"
        echo

        local path_executable
        path_executable=$(type -P astrixa || true)
        if [ -z "$path_executable" ]; then
            warning "$INSTALL_DIR is not on PATH. Add it to use the 'astrixa' command."
        elif [[ ! "$path_executable" -ef "$INSTALL_DIR/astrixa" ]]; then
            warning "$path_executable appears earlier in PATH and will shadow the installed executable. Put $INSTALL_DIR first in PATH."
        fi
    else
        error "Installation failed. Executable not found at $INSTALL_DIR/astrixa"
    fi
}

# Setup shell completion (optional)
setup_completion() {
    info "Setting up shell completion..."
    
    # Completion scripts for bash/zsh/fish can be added in future versions
    # Skipping setup in v0.1.0
}

# Cleanup install working files
cleanup() {
    local original_status=$?
    local cleanup_failed=0
    local path

    trap - EXIT
    for path in "${TEMP_FILES[@]}"; do
        if [ -n "$path" ]; then
            if ! run_privileged rm -f "$path" >/dev/null 2>&1; then
                warning "Could not remove installer temporary file $path."
                cleanup_failed=1
            fi
        fi
    done
    TEMP_FILES=()

    if [ -n "$TMP_DIR" ] && [ -d "$TMP_DIR" ]; then
        if ! rm -rf "$TMP_DIR"; then
            warning "Could not remove installer build directory $TMP_DIR."
            cleanup_failed=1
        fi
        TMP_DIR=""
    fi

    if [ "$original_status" -eq 0 ] && [ "$cleanup_failed" -eq 1 ]; then
        original_status=1
    fi
    exit "$original_status"
}

# Display post-install message
post_install() {
    echo
    echo -e "${GREEN}━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━${NC}"
    echo -e "${GREEN}  ASTRIXA installed successfully!${NC}"
    echo -e "${GREEN}━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━${NC}"
    echo
    echo "  Quick start:"
    echo
    echo "    # Create your first program"
    echo "    echo 'print(\"Hello, ASTRIXA!\")' > hello.ax"
    echo "    astrixa hello.ax"
    echo
    echo "    # Create and run a new project"
    echo "    astrixa new hello"
    echo "    cd hello"
    echo "    astrixa run"
    echo
    echo "  Documentation:"
    echo "    https://github.com/$REPO/blob/main/docs/intro.md"
    echo
    echo "  Need help?"
    echo "    https://github.com/$REPO/discussions"
    echo
    echo -e "${GREEN}━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━${NC}"
    echo
}

# Main installation flow
main() {
    echo
    echo "╔════════════════════════════════════════════════╗"
    echo "║                                                ║"
    echo "║        ASTRIXA Language Installer              ║"
    echo "║        Web, Web3, AI - One Language            ║"
    echo "║                                                ║"
    echo "╚════════════════════════════════════════════════╝"
    echo
    
    check_prerequisites

    # Keep the historical "latest" setting as an alias for the supported
    # source branch. Set ASTRIXA_VERSION to a release tag for a pinned install.
    if [ -z "$ASTRIXA_SOURCE_DIR" ] && [ "$ASTRIXA_VERSION" = "latest" ]; then
        warning "'latest' follows the main source branch, not a release tag. Use an existing tag to pin a release."
        ASTRIXA_VERSION="main"
    fi

    detect_platform
    TMP_DIR=$(mktemp -d)
    check_permissions
    check_cli_destination
    check_lsp_destination
    download_astrixa
    install_binary
    install_lsp
    verify_installation
    post_install
}

# Run installer
trap cleanup EXIT
main "$@"
