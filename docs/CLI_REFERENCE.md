# ASTRIXA CLI Reference

The CLI is a thin project wrapper around `pipeline::compile_to_wat` — the same
entry point the `astrixa` binary, the tests and the browser playground use. It
compiles `src/main.ax` to WebAssembly text and can execute it.

There is **no package registry**. `add` and `remove` work against the local
filesystem, and `--version` is recorded in the manifest and then ignored, because
there is nothing to resolve it against. Everything below says what the command
actually does.

---

## Commands

```
Usage: astrixa <COMMAND>

Commands:
  new        Create a new ASTRIXA project
  build      Build the current project
  run        Build and run the current project
  add        Add a package dependency
  remove     Remove a package dependency
  list       List the project's package dependencies
  templates  List the available project templates
  init       Initialize ASTRIXA project in current directory
  check      Check the project for errors without building
  clean      Remove build artifacts
  help       Print this message or the help of the given subcommand(s)

Options:
  -h, --help     Print help
  -V, --version  Print version
```

A subcommand is required. The project root is found by walking up from the
working directory until an `astrixa.toml` appears; a command that needs one
fails with `Not in an ASTRIXA project (no astrixa.toml found)` if there is
none.

---

## Project commands

### `astrixa new <name>`

Create a project directory named `<name>`, with `astrixa.toml`, `src/main.ax`
and a `.gitignore`.

```bash
astrixa new demo
astrixa new demo --template ai     # or -t ai
```

`--template` is one of `default` (the default), `lib`, `web3`, `ai` — see
`astrixa templates` for their descriptions.

```text
✨ Creating new ASTRIXA project 'demo'
   Template: Basic ASTRIXA application
   Created astrixa.toml
   Created src/main.ax
   Created .gitignore

✅ Project created successfully!

Next steps:
  cd demo
  astrixa run
```

**All four templates compile.** `templates::tests::every_template_a_user_can_choose_compiles`
compiles every one, and it is the first test in the file because a project generator
is cheapest to keep honest by building its output.

That test is not decorative. `web3` bound a string literal to a variable, and
`let` of a literal was a compile error until RFC 0009 — so a user who picked the
`web3` template got a project that did not build. Before that it was worse: the same
test reports that two of the four templates did not compile at all.

### `astrixa init`

The same thing, in the current directory, with no name argument.

```bash
astrixa init
```

`init` takes **no positional argument**. `astrixa init my-project` is an error;
use `new` for that.

### `astrixa build`

Compile `src/main.ax` to `build/<name>.wat`.

```bash
astrixa build
astrixa build --release          # -r
astrixa build --output /tmp/x.wat  # -o
```

```text
Compiling demo 0.1.0 (debug)
   Parsing src/main.ax
   Compiled /path/to/demo/build/demo.wat (1 functions)
   Next Use 'astrixa run' to execute the workflow or run it with Node.js

Finished debug in 0.00s
```

`--release` changes only the label. The compiler's constant folding, dead-code
elimination and inlining passes always run and there is no flag to turn them
off, so there is nothing else for a release build to do.

### `astrixa check`

Compile without writing output. It runs the same pipeline as `build` and stops
before writing the file, so a `check` that passes cannot coexist with a `build`
that emits an invalid module.

```text
Checking demo
   Checked Syntax and types

✅ No errors found
```

### `astrixa run`

Build the project, then execute the result with Node.

```bash
astrixa run
```

`run` takes no file argument and no mode flag. It always runs the current
project's `src/main.ax`; to run a single file, use the compiler directly and
then `runtime/run.js`.

It needs the `wabt` npm package, because the compiler emits WebAssembly *text*
and Node executes *binary*:

```text
Error: Running a program needs the `wabt` package, and Node cannot find it.
Install it in this project:

    npm install --save-dev wabt

(Node resolves it from the project directory, so installing it globally is not enough.)
```

The embedded runner provides the six print forms, `len`, `string_eq`, `panic`,
`exit` and the three `ai.*` functions, and nothing else — no math, time,
crypto, web3 or `fs`. `ai.classify` always answers `positive` there, with no
environment variable to change it. A program needing more fails with a message
naming the missing import. For the full host, use `node runtime/run.js`.

### `astrixa clean`

Remove `build/`.

---

## Package commands

These three exist and work. They are not a package manager in the usual sense,
and they are the part of this CLI most likely to change.

### `astrixa add <package>`

Record the dependency in `astrixa.toml`, then look for `<package>.ax` in three
places:

1. `../stdlib/`
2. the project's `modules/`
3. `/usr/local/lib/astrixa/modules`

Found, it is copied into `modules/`. Not found, a skeleton module is written
instead and the command says so:

```bash
astrixa add math --version 1.0.0
```

```text
Adding package 'math'
   Added math = "1.0.0"
   Warning: Package not found locally
   Creating module skeleton...
   Created Skeleton created at modules/math.ax

   Note: Package registry support is planned.
   Add your module implementation at modules/math.ax.

✅ Added math v1.0.0
```

`--version` is written to the manifest and otherwise discarded. Nothing reads
`modules/` during a build, so an added module is inert until the compiler is
taught to load it — `import` resolution currently searches beside the source
file, its `stdlib/`, and three parent directories, and not `modules/`.

### `astrixa remove <package>`

Remove the dependency from the manifest and delete its file from `modules/`.

### `astrixa list`

Print the manifest's dependencies. Takes no flags.

```text
Dependencies:
  math = 1.0.0
```

---

## Configuration

### `astrixa.toml`

```toml
[package]
name = "my-project"
version = "0.1.0"
authors = []
license = "MIT"

[dependencies]
math = "1.0.0"

[dev-dependencies]
```

`[package]` is **required**, and `name` and `version` are required within it.
`description`, `authors` and `license` are optional. A manifest that puts
`name` and `version` at the top level instead will not load — which is the shape
the two directories under `examples/` still use.

There is no `astrixa.lock`. Nothing in this repository writes one.

### Module resolution

`import "math"` resolves beside the file being compiled, in its `stdlib/`, and
in up to three parent directories — so `astrixa src/app.ax` and
`astrixa ../src/app.ax` find the same modules regardless of the shell's working
directory. It does not search `modules/`.

---

## Exit codes

`0` on success, `1` on any error: no arguments, no project, a compile failure,
a missing `wabt`, or a runtime error from the program. The CLI does not
distinguish them.

---

## Troubleshooting

**`Command not found: astrixa`**

```bash
cd compiler && cargo build --release
cp target/release/astrixa /usr/local/bin/
```

There is also `scripts/install.sh`, which does this and optionally installs the
language server. It is not covered by CI and its closing banner advertises
`astrixa init my-project`, which does not work — `init` takes no argument.

**`Not in an ASTRIXA project (no astrixa.toml found)`**

`cd` into the project first. Every command except `new` and `templates` resolves
the project root by walking up from the working directory.

**`Module 'x' not found in search paths`**

The error lists the directories searched. `x.ax` has to be in one of them —
usually beside the source file or in a `stdlib/`. If you used `astrixa add`, note
that it writes to `modules/`, which is not searched.

**A template project does not build**

`lib`, `web3` and `ai` are written against a language larger than this one.
Replace `src/main.ax` with an example from `examples/`, which all compile.

---

## See also

- [Status reference](STATUS_REFERENCE.md) — what the package manager can and
  cannot do
- [Roadmap](ROADMAP.md) — step 5, deciding the Web3 story
- [Package manager design](PACKAGE_MANAGER.md)
