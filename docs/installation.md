# Installation

Get ASTRIXA running on your machine in 5-10 minutes.

## Quick Start Options

### ⚡ Option 1: Try in Browser (No Installation)

The fastest way to run a real ASTRIXA program:

```bash
npm install
cargo build --release --manifest-path compiler/Cargo.toml
./scripts/run_primary_example.sh
```

Or, without a terminal at all, the browser playground. It runs the real
compiler as WebAssembly inside the page, so nothing is uploaded:

```bash
./scripts/build_playground.sh
cd playground && python3 -m http.server 8731
# open http://127.0.0.1:8731/
```

---

## Install from a release archive

Version-tagged releases provide archives for macOS ARM64 and x86_64, Linux
ARM64 and x86_64, and Windows x86_64. Each archive contains the `astrixa`
executable (or `astrixa.exe`), the license, and the CLI and installation
documentation. The source-build installer below remains available as an
alternative.

1. Open the [ASTRIXA releases](https://github.com/Podamekalajagadeesh/astrixa-lang/releases)
   page and download the archive for your operating system and architecture,
   along with `SHA256SUMS` and `release-manifest.json`.
2. Verify the archive before extracting it. On Linux, replace the filename
   below with the archive you downloaded:

   ```bash
   ARCHIVE=astrixa-<version>-linux-x86_64.tar.gz
   CHECKSUM="$(grep -F "  $ARCHIVE" SHA256SUMS)" \
     || { echo "No checksum entry found for $ARCHIVE" >&2; exit 1; }
   printf '%s\n' "$CHECKSUM" | sha256sum --check -
   ```

   On macOS, use `shasum -a 256 --check -` instead of `sha256sum --check -`
   in the last line.
   On Windows PowerShell, compare the selected archive with its
   `sha256` entry in `release-manifest.json`:

   ```powershell
   $archive = "astrixa-<version>-windows-x86_64.zip"
   $manifest = Get-Content .\release-manifest.json -Raw | ConvertFrom-Json
   $expected = ($manifest.archives | Where-Object filename -eq $archive).sha256
   $actual = (Get-FileHash $archive -Algorithm SHA256).Hash.ToLowerInvariant()
   if ($actual -ne $expected) { throw "SHA-256 verification failed" }
   ```

3. Extract the archive. For example, on Linux or macOS:

   ```bash
   tar -xzf "$ARCHIVE"
   ./astrixa --version
   ```

   On Windows, extract the ZIP in File Explorer and run `.\astrixa.exe
   --version` in PowerShell. Add the executable's directory to `PATH` to use
   `astrixa` from other directories. Check that the destination does not
   already contain an unrelated executable before copying the downloaded
   binary there.

The CLI is a native executable; `astrixa run` still requires Node.js 16 or
newer. The archive does not bundle Node.js.

---

## Build from Source (Recommended)

### Prerequisites

- **Rust 1.70+** - [Install Rust](https://rustup.rs/)
- **Git** - [Install Git](https://git-scm.com/)
- **Node.js 16+** - [Install Node.js](https://nodejs.org/) (needed to run compiled WASM)

### Installation Steps

1. **Clone the repository:**
```bash
git clone https://github.com/Podamekalajagadeesh/astrixa-lang.git
cd astrixa-lang
```

2. **Build the CLI toolchain:**
```bash
cargo build --release --manifest-path astrixa-cli/Cargo.toml
```

⏱️ *This takes 3-5 minutes on first build.*

3. **Verify installation:**
```bash
./astrixa-cli/target/release/astrixa --version
# Output: astrixa 0.2.0-dev
```

4. **Create and run a project:**
```bash
ASTRIXA="$PWD/astrixa-cli/target/release/astrixa"
"$ASTRIXA" new hello
cd hello
"$ASTRIXA" run
```

The project CLI uses the compiler library and its bundled WAT assembler for
`astrixa run`; Node.js 16 or newer is the runtime prerequisite. The separate compiler
binary still compiles source files to WAT. The script below compiles
`examples/ai_transaction_approval.ax` to
`examples/ai_transaction_approval.wat` and, if WABT is installed, runs it
through the Node runtime. To do the same by hand:

### Versioned source installation

The installer builds the project CLI from the selected Git ref. By default it
uses the `main` source branch; set `ASTRIXA_VERSION` to an existing release tag
or branch containing `astrixa-cli` to select a different version. The
historical `v0.1.0` tag predates the project CLI and is not installable by this
installer.

```bash
mkdir -p "$HOME/.local/bin"
ASTRIXA_VERSION=main \
ASTRIXA_INSTALL_DIR="$HOME/.local/bin" \
bash scripts/install.sh
```

Add the install directory to `PATH` if it is not already there. The legacy
`ASTRIXA_VERSION=latest` value remains an alias for `main`, not a promise of a
tagged release. Without `ASTRIXA_OVERWRITE=1`, the installer refuses to replace
an existing `astrixa` executable and skips an existing `astrixa-lsp`; set that
option only when intentionally replacing those exact files. The optional LSP
is skipped with a warning if its source is missing, its build fails, or an
existing destination is protected. CLI builds and staged executables are
verified before atomic installation, so a failed CLI build does not replace
the installed executable.

The installer requires Rust 1.70 or newer. It warns if Node.js is missing or
older than 16; the CLI then gives an actionable error when `astrixa run` is
invoked without a supported Node version. If another `astrixa` appears earlier
in `PATH`, the installer reports the shadowing path; prepend the install
directory to use the newly installed binary:

```bash
export PATH="$HOME/.local/bin:$PATH"
```

For development, `ASTRIXA_SOURCE_DIR=/path/to/checkout` builds that local
checkout instead of fetching a ref. When both source settings are present,
`ASTRIXA_SOURCE_DIR` takes precedence and the installer reports that
`ASTRIXA_VERSION` is ignored.

```bash
./compiler/target/release/astrixa examples/ai_transaction_approval.ax
npx wat2wasm examples/ai_transaction_approval.wat -o /tmp/approval.wasm
node runtime/run.js /tmp/approval.wasm
```

Note the intermediate step: the compiler emits WebAssembly **text** (`.wat`),
and `runtime/run.js` only executes binary `.wasm`, so the file has to be
assembled in between. `run.js` will do that for you if you hand it the `.wat`
directly, provided `wat2wasm` is on your PATH.

**Expected Output:**
```
Workflow: AI-assisted transaction approval
Transaction reason code: 1
AI risk assessment: positive
Approval score: 90
Decision: APPROVE
```

The score and the decision are computed at runtime, not baked into the
example. Change `reason_code` to `2` in `main` and it reports score `40` and
`Decision: REJECT`.

`AI risk assessment` is the verdict the runtime's classifier returned, and the
score follows it: any verdict other than `positive` costs 30 points, which is
enough to turn a reason code that would otherwise approve into `REJECT`. The
program compares the verdict against a string literal with `!=`; because the
verdict is a string the host returned, the compiler asks the host for its length
before comparing the bytes.

### ⚡ Quick Start Snippet

If you just want the shortest path to the focused example after building the compiler:

```bash
./scripts/run_primary_example.sh
```

To validate the same workflow (compile + runtime + counterfactual/classifier checks):

```bash
./scripts/validate_example.sh
```

---

## IDE Support

### Visual Studio Code

Install the official ASTRIXA VS Code extension for syntax highlighting and code completion:

1. Open VS Code
2. Go to Extensions (Ctrl+Shift+X / Cmd+Shift+X)
3. Search for "ASTRIXA"
4. Click Install

**Features:**
- Syntax highlighting
- Code completion  
- Error diagnostics
- Hover documentation

### Language Server Protocol (LSP)

For other LSP-compatible editors, build the language server:

```bash
cd lsp
cargo build --release
```

Then configure your editor to use the LSP binary at `lsp/target/release/astrixa-lsp`.

---

## Creating Your First Project

Initialize a new ASTRIXA project:

```bash
mkdir my-first-app
cd my-first-app
```

Create `main.ax`:
```astrixa
fn main {
  print("Hello from ASTRIXA!")
}
```

Compile and run:
```bash
../astrixa main.ax -o main.wasm
node ../runtime/run.js main.wasm
```
