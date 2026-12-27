#!/usr/bin/env bash
set -euo pipefail

REPOSITORY="Podamekalajagadeesh/astrixa-lang"
VERSION="${ASTRIXA_VERSION:-0.2.0-dev}"
INSTALL_DIR="${ASTRIXA_INSTALL_DIR:-${HOME:-}/.local/bin}"
OVERWRITE="${ASTRIXA_OVERWRITE:-0}"
RELEASE_BASE_URL="${ASTRIXA_RELEASE_BASE_URL:-https://github.com/${REPOSITORY}/releases/download/v${VERSION}}"
TMP_DIR=""
STAGED=""
BACKUP=""
BACKUP_VALID=0
NEW_INSTALL=0
INSTALL_VERIFIED=0

fail() {
    printf 'ASTRIXA installer: %s\n' "$1" >&2
    exit 1
}

cleanup() {
    local status=$?
    trap - EXIT

    if [ "$BACKUP_VALID" = "1" ] && [ -n "$BACKUP" ]; then
        if mv -f "$BACKUP" "$DESTINATION"; then
            printf 'Restored the previous executable at %s after installation failed.\n' "$DESTINATION" >&2
            BACKUP=""
            BACKUP_VALID=0
        else
            printf 'ERROR: could not restore the previous executable. Recovery copy remains at %s\n' "$BACKUP" >&2
        fi
    elif [ "$NEW_INSTALL" = "1" ] && [ "$INSTALL_VERIFIED" != "1" ]; then
        rm -f "$DESTINATION" || printf 'Warning: could not remove failed installation at %s\n' "$DESTINATION" >&2
    fi

    if [ -n "$STAGED" ] && { [ -e "$STAGED" ] || [ -L "$STAGED" ]; }; then
        rm -f "$STAGED" || printf 'Warning: could not remove staged file %s\n' "$STAGED" >&2
    fi
    if [ "$BACKUP_VALID" != "1" ] && [ -n "$BACKUP" ] && [ -e "$BACKUP" ]; then
        rm -f "$BACKUP" || printf 'Warning: could not remove backup file %s\n' "$BACKUP" >&2
    fi

    if [ -n "$TMP_DIR" ] && [ -d "$TMP_DIR" ]; then
        rm -f \
            "$TMP_DIR/SHA256SUMS" \
            "$TMP_DIR/$ARCHIVE" \
            "$TMP_DIR/astrixa" || printf 'Warning: could not remove installer temporary files in %s\n' "$TMP_DIR" >&2
        rmdir "$TMP_DIR" 2>/dev/null || printf 'Warning: could not remove installer temporary directory %s\n' "$TMP_DIR" >&2
    fi

    exit "$status"
}
trap cleanup EXIT

if [[ ! "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?(\+[0-9A-Za-z.-]+)?$ ]]; then
    fail "ASTRIXA_VERSION must be a semantic version without the leading v (for example 0.2.0-dev)."
fi

if [ "$OVERWRITE" != "0" ] && [ "$OVERWRITE" != "1" ]; then
    fail "ASTRIXA_OVERWRITE must be 0 or 1. Use 1 only when intentionally replacing an existing ASTRIXA executable."
fi

for command_name in curl tar uname awk cmp chmod mv mktemp; do
    command -v "$command_name" >/dev/null 2>&1 \
        || fail "Required command '$command_name' is missing."
done

case "$(uname -s | tr '[:upper:]' '[:lower:]')" in
    darwin*) PLATFORM="macos" ;;
    linux*) PLATFORM="linux" ;;
    *) fail "Unsupported operating system. Binary installers support macOS and Linux only." ;;
esac

case "$(uname -m)" in
    arm64|aarch64) ARCHITECTURE="aarch64" ;;
    x86_64|amd64) ARCHITECTURE="x86_64" ;;
    *) fail "Unsupported CPU architecture. Supported architectures are ARM64 and x86_64." ;;
esac

if [ -z "${HOME:-}" ]; then
    fail "HOME is not set; choose a user-owned ASTRIXA_INSTALL_DIR."
fi

if command -v sha256sum >/dev/null 2>&1; then
    hash_file() { sha256sum "$1" | awk '{ print tolower($1) }'; }
elif command -v shasum >/dev/null 2>&1; then
    hash_file() { shasum -a 256 "$1" | awk '{ print tolower($1) }'; }
else
    fail "SHA-256 utility not found. Install sha256sum or shasum and retry."
fi

ARCHIVE="astrixa-${VERSION}-${PLATFORM}-${ARCHITECTURE}.tar.gz"
DESTINATION="${INSTALL_DIR%/}/astrixa"

mkdir -p "$INSTALL_DIR" || fail "Cannot create install directory '$INSTALL_DIR'. Choose a writable user-owned directory."
INSTALL_DIR="$(cd "$INSTALL_DIR" && pwd -P)" || fail "Cannot access install directory."
DESTINATION="$INSTALL_DIR/astrixa"

if [ -d "$DESTINATION" ]; then
    fail "Installation destination '$DESTINATION' is a directory."
fi
if [ -L "$DESTINATION" ]; then
    fail "Installation destination '$DESTINATION' is a symbolic link. Resolve it before installing."
fi
if { [ -e "$DESTINATION" ] || [ -L "$DESTINATION" ]; } && [ "$OVERWRITE" != "1" ]; then
    fail "Refusing to overwrite '$DESTINATION'. Set ASTRIXA_OVERWRITE=1 only if you intend to replace it."
fi
if { [ -e "$DESTINATION" ] || [ -L "$DESTINATION" ]; } && [ ! -f "$DESTINATION" ]; then
    fail "Installation destination '$DESTINATION' is not a regular file."
fi

TMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/astrixa-install.XXXXXX")" \
    || fail "Could not create an installer temporary directory."

download_asset() {
    local filename="$1"
    local destination="$2"
    if ! curl --fail --location --silent --show-error --retry 2 \
        "${RELEASE_BASE_URL%/}/$filename" --output "$destination"; then
        fail "Could not download '$filename'. Check the network and confirm release v${VERSION} publishes this asset."
    fi
    if [ ! -s "$destination" ]; then
        fail "Downloaded '$filename' is empty or incomplete."
    fi
}

printf 'Installing ASTRIXA %s for %s-%s\n' "$VERSION" "$PLATFORM" "$ARCHITECTURE"
download_asset "SHA256SUMS" "$TMP_DIR/SHA256SUMS"
download_asset "$ARCHIVE" "$TMP_DIR/$ARCHIVE"

if ! EXPECTED_HASH="$(awk -v asset="$ARCHIVE" '
    $2 == asset && length($1) == 64 && $1 ~ /^[[:xdigit:]]+$/ {
        hash = tolower($1)
        matches++
    }
    END {
        if (matches != 1) exit 1
        print hash
    }
' "$TMP_DIR/SHA256SUMS")"; then
    fail "SHA256SUMS must contain exactly one valid checksum for '$ARCHIVE'."
fi

ACTUAL_HASH="$(hash_file "$TMP_DIR/$ARCHIVE")" \
    || fail "Could not calculate the downloaded archive's SHA-256."
if [ "$ACTUAL_HASH" != "$EXPECTED_HASH" ]; then
    fail "SHA-256 mismatch for '$ARCHIVE'; refusing to install."
fi

if ! MEMBERS="$(tar -tzf "$TMP_DIR/$ARCHIVE")"; then
    fail "Downloaded archive '$ARCHIVE' is corrupt or incomplete."
fi
for required_member in astrixa README.md LICENSE docs/CLI_REFERENCE.md docs/installation.md; do
    member_count="$(printf '%s\n' "$MEMBERS" | awk -v expected="$required_member" '$0 == expected { count++ } END { print count + 0 }')"
    if [ "$member_count" != "1" ]; then
        fail "Archive '$ARCHIVE' must contain exactly one '$required_member' member."
    fi
done

if ! tar -xzf "$TMP_DIR/$ARCHIVE" -C "$TMP_DIR" astrixa; then
    fail "Could not extract the CLI executable from '$ARCHIVE'."
fi
if [ ! -f "$TMP_DIR/astrixa" ] || [ -L "$TMP_DIR/astrixa" ]; then
    fail "Archive member 'astrixa' is not a regular executable file."
fi
chmod 755 "$TMP_DIR/astrixa" || fail "Could not mark the extracted CLI executable."

VERSION_OUTPUT="$("$TMP_DIR/astrixa" --version 2>&1)" \
    || fail "The downloaded CLI could not run its --version check."
if [ "$VERSION_OUTPUT" != "astrixa $VERSION" ]; then
    fail "Downloaded CLI reported '$VERSION_OUTPUT'; expected 'astrixa $VERSION'."
fi

STAGED="$(mktemp "$INSTALL_DIR/.astrixa.install.XXXXXX")" \
    || fail "Cannot create a temporary executable in '$INSTALL_DIR'."
cp "$TMP_DIR/astrixa" "$STAGED" || fail "Could not stage the verified CLI."
chmod 755 "$STAGED" || fail "Could not set executable permissions on the staged CLI."
if [ ! -x "$STAGED" ] || ! cmp -s "$TMP_DIR/astrixa" "$STAGED"; then
    fail "Staged executable verification failed; the existing installation was not changed."
fi
STAGED_VERSION="$("$STAGED" --version 2>&1)" \
    || fail "The staged executable failed its --version check; the existing installation was not changed."
if [ "$STAGED_VERSION" != "astrixa $VERSION" ]; then
    fail "Staged executable reported '$STAGED_VERSION'; the existing installation was not changed."
fi

if [ "$OVERWRITE" = "1" ]; then
    if [ -e "$DESTINATION" ]; then
        BACKUP="$(mktemp "$INSTALL_DIR/.astrixa.backup.XXXXXX")" \
            || fail "Could not create a recovery copy; the existing installation was not changed."
        cp -p "$DESTINATION" "$BACKUP" || fail "Could not back up the existing installation; it was not changed."
        if ! cmp -s "$DESTINATION" "$BACKUP"; then
            fail "Backup verification failed; the existing installation was not changed."
        fi
        BACKUP_VALID=1
    fi
    mv -f "$STAGED" "$DESTINATION" || fail "Could not atomically replace '$DESTINATION'."
else
    mv -n "$STAGED" "$DESTINATION" || fail "Could not install '$DESTINATION'."
    if [ -e "$STAGED" ] || [ -L "$STAGED" ]; then
        fail "Another file appeared at '$DESTINATION'; it was not overwritten."
    fi
fi
STAGED=""
if [ "$BACKUP_VALID" != "1" ]; then
    NEW_INSTALL=1
fi

if ! INSTALLED_VERSION="$("$DESTINATION" --version 2>&1)"; then
    fail "Installed executable could not run; the previous installation will be restored if present."
fi
if [ "$INSTALLED_VERSION" != "astrixa $VERSION" ]; then
    fail "Installed executable reported '$INSTALLED_VERSION'; the previous installation will be restored if present."
fi
INSTALL_VERIFIED=1
NEW_INSTALL=0
if [ "$BACKUP_VALID" = "1" ]; then
    rm -f "$BACKUP" || printf 'Warning: installed successfully, but could not remove recovery copy %s\n' "$BACKUP" >&2
    BACKUP=""
    BACKUP_VALID=0
fi

printf 'Installed %s at %s\n' "$INSTALLED_VERSION" "$DESTINATION"
if case ":${PATH:-}:" in *":$INSTALL_DIR:"*) false ;; *) true ;; esac; then
    printf 'Add this to your shell profile to use astrixa from any directory:\n  export PATH="%s:$PATH"\n' "$INSTALL_DIR"
fi
if ! command -v node >/dev/null 2>&1; then
    printf 'Note: Node.js 16 or newer is required for `astrixa run`; install it from https://nodejs.org/.\n'
elif ! NODE_VERSION="$(node --version 2>/dev/null)"; then
    printf 'Warning: could not determine the installed Node.js version; `astrixa run` requires Node.js 16 or newer.\n'
elif [[ "$NODE_VERSION" =~ ^v?([0-9]+)\. ]]; then
    if [ "${BASH_REMATCH[1]}" -lt 16 ]; then
        printf 'Warning: Node.js %s detected; `astrixa run` requires version 16 or newer.\n' "$NODE_VERSION"
    fi
else
    printf 'Warning: could not parse Node.js version %s; `astrixa run` requires Node.js 16 or newer.\n' "$NODE_VERSION"
fi
