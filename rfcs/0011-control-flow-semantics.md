# RFC 0011: Control-Flow and Error-Handling Semantics

- **Start Date:** 2026-10-17
- **Author:** Jagadeesh
- **Status:** Accepted
- **Tracking Issue:** none

> **Decision record — 2026-10-17.** Accepted after every claim in this document was
> checked against the code, a defect fix in §3.3 that shipped during the audit, and
> a repository-wide search for each gate a decision was waiting on. What acceptance
> covers: the "Preserved" table in §7 is binding on later RFCs, and the decisions in
> §1.2, §3.3, §4.3 and §5.1 are settled in this document. What it does not cover:
> **nothing ships with this status change** — §7 states, for each accepted
> decision, the change that implements it — and the items under *Open* in §7 are
> deliberately left undecided here rather than decided by default.
>
> The document moved from `Draft` to `Accepted` in one step: RFC_PROCESS's timed
> `Review` / `Comment` / `FCP` phases were not run as calendar phases, and the
> audit, the defect fix and this review took their place. Anyone who wants the
> documented phases instead has only the status line to change back.

## Summary

Arixa's control-flow constructs — `return`, `if`/`else if`/`else`, `while`, `for`,
`break`, `continue`, `match`, `panic`, `exit`, `try`/`catch` — already exist in the
compiler and are covered by tests. This RFC records what each one *actually does*,
as observed against a built compiler, and then proposes what each one *should* do.

It is an audit RFC, not a feature RFC. **Reading it ships nothing**: accepting
this document does not implement any of the four decisions below that change
behaviour — §7 names the task that implements each one, and until that task runs
the compiler is exactly as it was. Every section is written as Current /
Decision / Alternatives / Compatibility / Tests / Cost, and every Current entry
is marked either **Confirmed** (a probe program was compiled and run while
writing this document) or **Read from code** (no probe; the behaviour is visible
in the implementation and its tests).

The two labels are kept apart on purpose. **Current** is a record of what the
compiler does and is true or false; **Decision** is what this RFC settles and
outlives whatever the compiler does today. A reader looking for "what happens
now" reads the first, and one looking for "what will happen" reads the second.

The audit found four things worth the document's existence:

1. A bare `return` is only bare when the next token cannot start an expression. A
   `return` on its own line followed by a call runs that call. The existing tests
   only exercise `return` followed by `let`.
2. A `match` pattern binding outlives the arm that made it as far as the type
   checker is concerned, and does not as far as lowering is concerned: a read after
   the `match` type-checks and then fails to assemble, and an *assignment* to one
   was accepted and then dropped on the floor. Fixed while this RFC was still in
   Draft (§3.3).
3. `try`/`catch` compiles, but the catch body is unreachable on every path. There is
   no way to catch anything. Since §4.3 was implemented on 2026-10-17 the compiler
   rejects the construct outright instead of compiling it.
4. `exit` and `panic` are the same source under four hosts that behave four
   different ways, and `exit` is not part of the ABI the CLI runner and the
   playground provide at all.

## Motivation

Control flow is the part of a language a reader reasons about without help: there
is no LSP hover for "can control reach here", and no type annotation for "this
loop always returns". When that reasoning is wrong, the failure is either silent
(a fabricated `0` handed to a caller) or inexplicable (a program that compiles and
then fails to assemble).

The reasoning a reader brings is shaped by what the documentation says, and the
documentation and the implementation have drifted apart in both directions — some
documented behaviour is unimplemented, and some implemented behaviour is
undocumented. Settling the semantics on paper, against the code, is a precondition
for changing any of it safely.

**Examples of problems this addresses:**

- Whether a `while` loop can satisfy the all-paths return rule is the single most
  asked question about `-> int` functions, and the answer ("no, even `while true`")
  is only discoverable by compiling.
- `try`/`catch` appears in the v0.1.0 release material as a feature. It parses. A
  reader who writes it gets a program whose `catch` never runs, with no diagnostic
  saying so.
- Which builtins exist is not the same question as which hosts provide them, and
  the gap between the two is a `LinkError` at instantiation rather than a compile
  error.

## Guide-level Explanation

What a programmer should be able to assume after this RFC is accepted.

**`return`.** A function leaves at a `return`. A valued return carries the value; a
bare `return` carries nothing. The two are told apart by *where the value is
written*: **the value begins on the same line as the `return`** (§1.2). A `return`
that reaches the newline first is bare, and whatever begins on the following line
is the next statement — so code written after a bare `return` stays dead whatever
it happens to be. A long value wraps with its *first* token on the `return`'s line
and the continuation below it. A function that declares `-> T` must be able to
reach a `return` on every path, and the value it returns must be a `T`. A function
with no annotation infers its return type from the `return` statements it has.

**Conditions.** `if` and `while` take a `Bool` or an `Int`. Zero is false and
anything else is true. The two are interchangeable *only* in a condition: `let b:
bool = 1` is an error.

**`else if`.** A chain, written as it reads. It behaves exactly as the nested `else
{ if ... }` form it desugars to, and inherits that form's return-path analysis.

**`match`.** An expression. Arms are separated by newlines and their bodies are
expressions, so an arm cannot contain a `return`, a `let`, or an `if`. Every arm
must be able to match, no pattern repeats, no arm follows a catch-all, all arms
agree on type, and a `Bool` needs both of its values while every other type needs a
catch-all.

**`panic`.** Ends the program. It counts as leaving the function, for return-path
analysis, because the code after it traps.

**`exit`.** Ends the process with a status code. It does *not* count as leaving the
function, and it is not available on every host.

**`try`/`catch`.** Parses and compiles. The `catch` body is unreachable. A `panic`
inside `try` ends the program. This is documented, not proposed.

## Detailed Design

### 1. Return semantics

#### 1.1 Valued, bare, and mixed returns

**Current — Confirmed.**

| Program | Result |
|---|---|
| `fn f() { println(1) return } fn main { f() println(0) }` | `1\n0\n` |
| `fn f(c) { if c { return } println(1) }` — `f(1)` | *(nothing)* |
| `fn f() -> int { return 42 } fn main { println(f()) }` | `42\n` |
| `fn f() { return g() }` where `g` is a procedure | accepted |
| `fn f() -> int { return }` | rejected: `'f' is declared to return Int but returns Void` |
| `fn f() { return 1  return }` | rejected: inconsistent return types |

All six are exercised by `compiler/tests/bare_return.rs` (13 tests) except the
mixed-rejection, which that file covers as
`mixing_a_bare_return_with_a_valued_one_in_an_unannotated_function_is_inconsistent`.

The rule is one rule: **the checker records the type of every `return` it walks, and
a declared return type must agree with all of them, and an unannotated function's
inferred type must be the same across all of them.** A bare `return` records
`Void`. This is why `fn f() -> int { return }` is rejected — `Void` is recorded, and
`Void` does not agree with `Int`.

#### 1.2 The bare-return parsing boundary — **the most important finding**

**Current — Confirmed** *(the behaviour before this decision was implemented;
the rows below record what rule 1 replaced, and are how the change is checked
against what it replaced)*.

`return` decides whether it has a value by asking whether the *next token* can begin
an expression (`parser.rs::starts_expression`). The list of tokens that cannot is
structural (`}`, `)`, `]`, `;`, EOF), every keyword that starts a statement
(`let`, `if`, `else`, `while`, `for`, `return`, `break`, `continue`, `panic`, `try`,
`catch`, `fn`, `import`, `export`, `struct`), and two pieces of punctuation
(`:`, `,`).

Newlines are not statement terminators in Astrixa — `docs/STATUS_REFERENCE.md`
says so explicitly ("Statements are otherwise read by looking for the next keyword
or `}`"). So an identifier, a literal, or `(` follows a bare `return` across a
newline, and is taken as the return's value:

```astrixa
fn f() {
  return            // intended: leave here
  println("after")  // intended: unreachable
}
fn main { f() println("done") }
```

Output — **`after`**, then **`done`**. The statement after the `return` runs,
because the parse is `return println("after")`.

The same program with `let` instead of `println` behaves as documented:

```astrixa
fn f() {
  return
  let x = 5
  println(x)
}
fn main { f() println("done") }
```

Output — **`done`** only. `let` is on the blacklist, so this is a real bare return
and everything after it is dead.

`compiler/tests/bare_return.rs::a_bare_return_ends_the_path_so_what_follows_is_unreachable`
uses the second shape and is named for the general case. It passes. The first shape
is not tested.

The declared-type checker still catches the first shape *in an annotated function*,
with a message that names the wrong thing:

```astrixa
fn f() -> int {
  return
  println("swallowed")
}
```

Rejected with `'f' is declared to return Int but returns Void` — correct that `f`
cannot be called, wrong about which `return` the programmer wrote. In an
*unannotated* function there is nothing to catch it: the swallowed statement simply
runs.

**Decision.** Make the newline after `return` significant *for this one decision*.

**The rule, stated exactly.** `return` takes a value only when **both** hold:

1. the next token begins on the same line as the `return` token, and
2. that token can begin an expression (`parser.rs::starts_expression`, unchanged).

Rule 1 is new and rule 2 is today's test, so the rule can only ever *remove* a
parse, never add one — the same direction the existing code comment already calls
"the direction that cannot accept a program wrongly". `return` then continues to
parse its value as it does now.

**Every boundary, specified.**

| Case | Behaviour under the rule |
|---|---|
| `return 42` — value on the `return`'s line | valued return; unchanged |
| `return` alone, expression on the next line | **bare** return; the expression becomes the next statement |
| `return` then a `// comment` then an expression | **bare** — a comment is not a token, so the next *token* is still on a later line |
| `return` then blank lines then an expression | **bare** |
| `return` then `/*` … `*/` containing a newline, then the value | **bare** — the value's first token is genuinely on a later line. A block comment with no newline in it leaves the value on the same line and stays valued |
| `return` then `}` / `)` / `]` / `;` / a statement keyword / `:` / `,` | **bare**, by rule 2 — unchanged, whatever line it is on |
| `return` at end of file, no newline after it | **bare** — rule 2 rejects `EOF`; a trailing newline satisfies rule 1 as well, so both routes agree |
| `return` before `}` on the same line | **bare**, unchanged |
| `return` + value split across lines — `return add(` … | **valued** — only the first token's line is tested; the continuation is unconstrained |

That last row is the answer to how a multiline value is written unambiguously:
**the first token of the value stays on the `return`'s line and wraps from there.**
`return add(`, `return (`, `return match x {` and `return -1` are all still valued,
and their continuations may start anywhere. The only shape the rule takes away is
one where the value's *first* token is on the following line, and that shape is
what the whole finding is about.

**Implementation needs no lexer change.** `Token` is a bare enum with no span, by
design (RFC 0006, so that its 52 variants and 142 parser use sites do not move),
but the parser already reads each token's start position from
`Lexer::token_start`, which is public and set after `skip_whitespace` and before
the token is read. `parser.rs` assigns it 15 times to build spans, so the
convention is established rather than new. The change is one site — the single
`Token::Return` arm at `parser.rs:746` — reading `token_start.line` before
`advance()` and after it, comparing, and conjoining with the existing
`starts_expression` test. The lexer, the token set and the whitespace and comment
skipping are untouched.

**Alternatives considered.**

- *Keep as is, document it.* Costs nothing and is defensible — the language has no
  newline-sensitive parsing anywhere else, and adding it in one place is a wart.
  Rejected because the failure is silent in exactly the function shape that most
  needs a guarantee: an unannotated procedure whose author wrote dead code.
- *Require parentheses for a bare return* (`return()`), or a distinct keyword.
  Rejected as a syntax break for the common case.
- *Leave the parse alone and add a diagnostic* when a `return`'s value is a
  statement that begins on a later line. Cheaper than a grammar change, catches the
  same programs, but reports at parse time what is really a readability problem.

**Compatibility risk.** Low but non-zero. Any program that writes `return` on its
own line and intends the following statement to be its value would change meaning.

**Repository-wide search — complete.** Run 2026-10-17 over every `.ax` file in the
tree and every fenced block in `docs/`, `rfcs/` and `README.md`.

- **51 `.ax` files** — 27 in `tests/`, 13 in `examples/`, 11 in `stdlib/` — and
  none anywhere else in the repository.
- **113 lines** contain `return`; **88** begin with it.
- **Exactly one** is `return` alone on a line: `stdlib/fs.ax:129`, followed by
  `print("never runs")`. That file's own first line says it is a
  *design sketch … written in syntax the language does not have yet … so it does
  not parse and cannot be imported* — it is pasted markdown containing a `return`,
  not a program. It is the only textual hit and it cannot change meaning, because
  it has no meaning today.
- **No** `return // comment` anywhere, so no case where a comment already sits
  between `return` and the newline.
- Five `.md` lines are `return` alone: two are this RFC's own examples; two more
  (`docs/IR_AND_LOWERING.md:376`, `docs/WASM_CODEGEN.md:83`) are WebAssembly `return`
  instructions inside `.wat` listings; the fifth (`docs/stdlib/web3.md:242`) is
  followed by a blank line, `}`, a comment and then `let` — every one of which is
  already on the blacklist, so it is already a bare return.
- **Rust and prose were scanned too, not just Astrixa source.** Every tracked `.rs`,
  `.ax` and `.md` file — 182 files, 23 `return`-then-newline occurrences — was
  checked, and twelve are *not* followed by `let`, `}`, a comment or a blank line.
  All twelve are something other than an Astrixa statement: WebAssembly `return`
  emitted inside `codegen/wasm.rs` string builders, Rust `return` in `lowering.rs`
  and `typechecker.rs`, prose in `docs/CHANGELOG.md`,
  `astrixa-cli/src/templates.rs` and `docs/STATUS_REFERENCE.md` (the last one the
  noun — "a `-> string` return fed to `println`"), the two `.wat` listings named
  above, and `stdlib/fs.ax:129`.
- **`stdlib/fs.ax:129`** is the only `.ax` line carrying the shape, and it is prose
  rather than a program: that file holds Rust and English alongside Astrixa, which
  RFC 0008 already records ("a `.ax` file is not required to be ASTRIXA"), and
  nothing compiles it. Its example is `return`, then `print("never runs")`,
  captioned *"Anything after return is dead"* — the statement this decision makes
  true.

**Result: no program in this repository changes meaning, as of this decision.** The
risk the paragraph above worried about is not realised here; what remains is risk to
programs outside the tree, which cannot be measured from inside it. The "as of this
decision" matters: the five regression tests below deliberately *add*
`return`-then-expression shapes to this repository, and now that §1.2 is
implemented those shapes are rejection tests rather than programs.

**Probe results — all five required shapes, on `4fd5eb4` (before this decision
was implemented).**

| Shape | Behaviour before the change |
|---|---|
| `return` + call on the next line, unannotated `fn f()` | prints `after` — **the call runs** |
| `return` + literal on the next line, `fn f() -> int` | compiles as `return 42`, prints `42` |
| `return 42` on one line | prints `42` — correct, must not change |
| `return` + `let` on the next line | prints nothing after — correct, must not change |
| `return` + call on the next line, `fn f() -> int` | rejected: `'f' is declared to return Int but returns Void` |

**Settled as this rule alone, not a general one.** The ambiguity is real rather
than theoretical, and it is real in the worst available way: the first row runs code
the author wrote as dead, in an *unannotated* function where nothing else can catch
it, and there is no warning mechanism to catch it softly. The fifth row shows the
same parse reaching a declared function and being diagnosed about the wrong
`return`.

The two alternatives lose:

- *Parse-time diagnostic when the value starts on a later line* is **strictly more
  disruptive**, not less. It rejects the same programs outright where the newline
  rule parses them the way they were written; and it needs the same newline
  lookahead to decide, so it costs the same grammar wart without the better
  outcome.
- *Do nothing* leaves both rows above as they are, and the fourth column of the
  table above is the only row that is correct today by accident — it passes
  because `let` happens to be blacklisted, not because the rule is expressed.

Nothing in the tree would break: no `.ax` file depends on it, and the CLI has no
formatter or linter (`add`, `build`, `new`, `run` only) that could ever wrap a
`return`'s value onto the following line.

**Compatibility risk:** nothing in this repository changes meaning — the search
above covers every `.ax`, `.rs` and `.md` line. Two limits are stated rather than
argued away. First, a program *outside* this tree that writes `return` on its own
line intending the next line as its value would change meaning, and no search run
from inside the repository can see such a program. Second, the rule introduces
newline sensitivity in exactly one keyword where the language has none — a wart,
and the one place to defend if the language later decides newline sensitivity is a
non-goal in general.

**Implementation.** Accepted, then **implemented 2026-10-17** in the one site
this document named: `parser.rs::Token::Return` reads `token_start.line` before
`advance()` and after it, compares the two, and conjoins the result with the
existing `starts_expression` test — no `Token`, no `Lexer`, no
`starts_expression` change, so it is one change with one reason to review it.
§7 records it under *Decided — implemented*. The *Current* rows above describe
the compiler before that change landed and are kept as the record of what rule 1
replaced.

**Required regression tests.**

- `return` followed by a call on the next line in an unannotated function — the
  call must *not* run (currently it does).
- `return` followed by a literal on the next line — must be a bare return.
- `return 42` on one line — unchanged.
- `return` followed by `let` — unchanged (already covered).
- `fn f() -> int { return \n println(1) }` — must be rejected as a bare return
  against `int`, with a message about the bare return.

**All five exist, in `compiler/tests/bare_return_newline.rs`,** written with the
implementation rather than before it: the file holds 18 tests — one for every row
of the boundary table above, several rows needing more than one, and all five of
these shapes — and nine of them fail against
the parser as it stood before the change. The two "unchanged" shapes are also
pinned at runtime by `bare_return.rs`.

**Cost:** implementation.

#### 1.3 All-path return analysis

**Current — Read from code, with the conservative cases Confirmed by probe.**

`typechecker.rs::statements_return` answers "can control reach the end of this body
without returning". Its rules:

| Construct | Credit | Confirmed |
|---|---|---|
| `return` | yes, on every path that reaches it | Confirmed |
| `panic(...)` | **yes** — codegen emits `call $panic; unreachable` | Confirmed (`fn f() -> int { panic("no") }` compiles) |
| `exit(...)` | **no** — plain call, no `unreachable` after it | Confirmed (`exit_earns_no_credit`, below) |
| `if` | yes only if both branches return; an `else` is required | Confirmed (`else_if.rs`) |
| `while` / `for` | **never** — a loop may run zero times | Confirmed (`while true { return 1 }` rejected; `for i in 0..3 { return i }` rejected) |
| `try` | credit equals the `try` body's credit | Confirmed (`return_annotations::a_try_catch_credits_only_what_its_try_body_guarantees`) — moot if §4.3's diagnostic ships |
| `catch` | **never** — unreachable today | Confirmed by the same test — moot if §4.3's diagnostic ships |
| nested `fn` | never — its returns are its own | Read from code |
| `break` / `continue` | no — they leave a loop, not a function | Read from code |

An unannotated function is exempt from the whole question; its return type is
inferred from the `return` statements instead.

The `while true` case produces the diagnostic that best explains the rule to a
reader:

> `'a' is declared to return Int but not every path through its body returns: a path
> that falls off the end is given a 0, which is not what this declares`

**Decision.** Keep every rule as written, and write them down. The rules are
already conservative in the right direction, and the code comments explain each
choice; the RFC's job is to make the set discoverable without reading
`typechecker.rs`.

**Alternatives considered.**

- *Credit `while true` with an unbreakable body.* Requires proving a loop infinite
  and unbreakable, which the analysis explicitly declines to claim (`lowering.rs`
  notes that the `for` desugar and `break` produce the same shape). Rejected: a
  wrong "returns on every path" is worse than a false rejection, because the false
  rejection has a message and the wrong answer hands a caller a fabricated `0`.
- *Credit `exit`.* Would need an `unreachable` after the call in codegen, matching
  `panic`. Rejected for now: it changes the host ABI's observable behaviour (a host
  whose `exit` returns would now trap) and is discussed in §5.
- *Credit `panic` only when the host's `panic` is known to abort.* The analysis
  already accepts that the Wasm-level `unreachable` is what earns the credit, not
  the host's behaviour. Keep.

**Compatibility risk:** none. This is documentation of behaviour under test.

**Required regression tests:** the existing `compiler/tests/return_paths_execution.rs`
and `compiler/tests/else_if.rs` cover the table. **The one gap this section listed
— `exit(...)` must *not* satisfy the all-paths rule — is now covered**, by
`return_paths_execution.rs::exit_earns_no_credit` (an `if` whose one arm exits and
whose other returns is still rejected); it moved with the §5.1 implementation. The
row is no longer `Read from code`.

The other gap this section once listed — a `try` body that returns must satisfy the
rule while a `catch` body that returns must not — **is already covered**, by both
halves, in
`return_annotations::a_try_catch_credits_only_what_its_try_body_guarantees`. It is
recorded as already covered rather than deleted so that a second reading of this
section does not ask for a test that exists. If §4.3's diagnostic ships, both rows
stop being reachable by this analysis and the question goes away with them.

**Cost:** documentation-only, plus one test.

#### 1.4 Unreachable code

**Current — Confirmed.** There is no diagnostic for code after a `return`. The
compiler has no warning mechanism at all (`compiler/src/error.rs::ErrorKind` has
five fatal variants and nothing else), so dead code is neither reported nor
suppressible. It is emitted into the module and, where control can still reach it,
runs.

Where control genuinely cannot reach it, it does not run: in

```astrixa
fn f() -> int {
  if true { return 1 } else { return 2 }
  println("after")     // does not print
}
```

both branches return, so `println("after")` is unreachable at run time and nothing
is printed. **Confirmed.**

**Decision.** Document the absence. Adding a warning requires a severity system
(`--deny-warnings`, a lint channel), which is explicitly outside this RFC.

**Cost:** documentation-only.

### 2. Conditional and loop semantics

#### 2.1 Accepted condition types

**Current — Confirmed.**

`if` and `while` accept `Bool`, `Int`, and `Unknown` (an expression whose type is
already reported). Anything else is rejected with a message that names both
accepted types:

```
if condition must be Bool or Int, got Float
while condition must be Bool or Int, got String
```

At run time an `Int` condition is a WebAssembly `i32`, so **0 is false and any other
value is true** — including negative values. Confirmed:

| Program | Output |
|---|---|
| `if 1 { println("if 1 taken") } else { ... }` | `if 1 taken` |
| `if 0 { ... } else { println("if 0 not taken") }` | `if 0 not taken` |
| `while n { ... n = 0 }` with `n = 2` | body runs once |

`Int` is accepted *only* here. `let b: bool = 1`, `b + 1` and `true == 1` are errors
(`docs/STATUS_REFERENCE.md`).

**Decision.** Keep. The asymmetry is deliberate — the `for` desugar needs an integer
condition, and admitting `Int` only in conditions keeps `bool` a real type
everywhere else.

**Alternatives considered.** *Reject `Int` conditions* and make `for` desugar to
`i < end`. Rejected: it would break every existing program that writes `while count`
and gains nothing a reader can see.

**Cost:** documentation-only.

#### 2.2 `else if` desugaring

**Current — Confirmed.** `else if cond { ... }` is parsed in the `Token::Else` arm
as `else { if cond { ... } }` — the AST has no `elif` node. A chain of any length
recurses through the same branch. The malformed form `else 2 {` is a `SyntaxError`
with `Expected '{' or 'if' after else` and a help line naming both spellings.

Because the shape is the nested one, the return-path analysis, lowering and codegen
all answer for it without a second implementation: a chain whose final `else`
returns satisfies the all-paths rule, one without a final `else` does not, and one
with an empty final `else` does not either. All four are tested in
`compiler/tests/else_if.rs`.

**Decision.** Keep. This is the cleanest of the audit's findings: a sugar that
inherits every property of the form it replaces.

**Cost:** documentation-only.

#### 2.3 Loops and return

Covered by §1.3: neither `while` nor `for` ever satisfies the all-paths rule.

**Current — Confirmed** for both, by probe (§1.3).

`break` and `continue` leave the innermost loop, and are rejected outside one:

```
'break' is only valid inside a loop
'continue' is only valid inside a loop
```

Both **Confirmed**. There is no labelled form, so two nested loops cannot be left
from the inner one to a point past the outer.

**Cost:** documentation-only.

#### 2.4 `for` ranges and empty loops

**Current — Confirmed.** `for i in a..b` is half-open: `0..4` runs four times, and
`0..0` runs zero times without complaint. `continue` in a `for` still advances the
variable. Desugared to `let` + `while` + increment, all three given the span of the
whole loop.

#### 2.5 Nested blocks and statement scope

**Current — Confirmed, and it is broader than most readers expect.**

There is no source syntax for a bare block: `{ let x = 1 }` as a statement is
`SyntaxError: Unexpected token 'LBrace' in expression`. `StmtKind::Block` exists,
but only the `for` desugar produces it. Nested scopes in source are `if` bodies,
`while` bodies, and `for` bodies.

The name table is **one flat map per function** — there is no block scope. So a
`let` inside any of those bodies is visible after it:

```astrixa
fn main() {
  if true { let z = 5  println(z) }
  println(z)          // prints 5
}
```

```astrixa
fn main() {
  while false { let w = 1 }
  println(w)          // prints 0 — the local exists, and was never assigned
}
```

```astrixa
fn main() {
  for i in 0..3 { println(i) }
  println(i)          // prints 3 — the desugared counter's terminal value
}
```

All three **Confirmed**. This works because WebAssembly locals are function-scoped:
the `let` allocates a local for the whole function regardless of the block it was
written in.

**Decision.** Document the model as "function-scoped locals, flat name table",
rather than implying block scope that does not exist. Whether to *add* block scope
is a separate decision (§7, *Open*) — it would break every program that relies on
the leak, and no test depends on the leak being absent.

**Alternatives considered.** *Add block scope now.* Rejected as out of scope: it
touches `let`, `if`, `while`, `for`, `match`, and parameter shadowing at once, and
this RFC's job is to record the current semantics first.

**Required regression tests.** The three probes above are worth keeping as tests —
they pin behaviour that is currently only in the code comments.

**Cost:** documentation-only now; implementation if block scope is ever adopted.

### 3. Match semantics

#### 3.1 Shape

**Current — Confirmed.** `match` is an **expression**. Arms are newline-separated
(commas are not part of the grammar — a comma-separated arm list is
`Invalid pattern in match arm`), and each arm's body is an **expression**.

The consequence matters and is undocumented: **an arm cannot contain a `return`,
a `let`, an `if`, or any other statement.**

```astrixa
let y = match x {
  1 => return 5     // SyntaxError: Unexpected token 'Return' in expression
  _ => 0
}
```

**Confirmed.** It also means `match` cannot be used to return early from a
function, which readers coming from Rust will assume it can.

`if` and `while` are likewise statements, not expressions:
`let x = if true { 1 } else { 2 }` is `SyntaxError: Unexpected token 'If' in
expression`, and the same for `while`. **Confirmed.**

**Decision.** Document that `match` is an expression whose arms are expressions,
and that `if`/`while` are statements. Whether to add `if`-expressions or
statement-arm `match` is out of scope here (§7, *Open*).

**Cost:** documentation-only.

#### 3.2 Exhaustiveness, duplicates, dead arms, and type agreement

**Current — Confirmed by probe for all five.**

| Rule | Diagnostic |
|---|---|
| Non-exhaustive over `Int` | `this match is not exhaustive: there is no arm that matches every value, and values of this kind are open-ended. A value can reach the end of the arms with nothing having matched it, and the result is then 0. Add `_` — or a name, which also binds the value — as the last arm` |
| `Bool` missing one value | `this match is not exhaustive: it covers true of the two Bool values` (and `covers false`) |
| Duplicate literal | ``this pattern is the same as the one on line 4: `1` is listed twice, and only the first of the two can ever match`` |
| Arm after a catch-all | ``this arm can never run: `_` on line 4 already matches every value, so nothing is left for this one`` |
| Pattern cannot match the scrutinee | ``pattern `"s"` is String, but the value being matched is Int: this arm can never match`` |
| Arm bodies disagree | `inconsistent types in match arms` |

A `Bool` match needs `true` and `false` written as patterns and needs **no**
catch-all; every other type is open-ended and needs `_` or a name last. `Unknown`
(a scrutinee already reported) suppresses the exhaustiveness check, since there is
nothing honest to say about a value nobody can name.

A catch-all is either `_` or a bare **name**; a name is a catch-all *and* a binding.

**Decision.** Keep all six rules. They are the right rules and each has a test in
`compiler/tests/match_arms.rs`.

**Alternatives considered.** *Exhaustiveness for other finite types* (`enum`) —
there are no enums. *Allow a catch-all anywhere* — the current "no arm after a
catch-all" is stricter than needed but is a one-line rule a reader can hold.

**Cost:** documentation-only.

#### 3.3 Binding scope — **the second finding**

**Current — Confirmed, at both code and behaviour level.**

A variable pattern binds the scrutinee to a fresh slot for the duration of its arm,
and lowering puts the name back afterwards (`ctx.shadow` / `ctx.unshadow`). The type
checker does **not** put it back when the name was introduced rather than shadowed,
and says why:

> a name the pattern introduced is left standing, because a binding outliving the
> arm that made it is what `let` already does — the name map is one flat table per
> function and has no block scope — and taking it away again is what broke lowering.

The two passes therefore disagree about whether the name exists after the `match`.
The result is a program that type-checks and then fails to assemble:

```astrixa
fn main() {
  let x = 1
  let y = match x {
    0 => 0
    v => v + 1
  }
  println(y)
  println(v)      // accepted by the checker, then:
}
```

```
m_leak.wat:90:15: error: undefined local variable "$v"
```

**Confirmed** — compile succeeds, assembly fails, and the message names a
compiler-generated local rather than the programmer's line.

Shadowing an existing name behaves differently, and correctly:

```astrixa
let x = 7
let y = match x { x => x + 1 }   // 8
println(x)                        // 7 — restored
```

**Confirmed.**

**Decision.** Reject a use of an arm-introduced binding outside its own arm, at
type-check time, on the line where it is used:

> `'v' is bound by a match arm and cannot be used after the match`

This makes the checker and lowering agree without changing the shadowing-restore
path, and it converts an assembly failure into a diagnostic. The alternative —
allocating the binding as a function-scoped local like a `let` — would make
`match`-bound names behave like `let`-bound ones and preserve the flat model, but
it also means the binding's local holds a stale value after the `match`, which is
worse than not having the name.

**Second failure, same cause — found while implementing the fix.** An *assignment*
to an arm-introduced binding is worse than the read above: it compiled **and
assembled**, and did nothing. Lowering looks a name up in the same table the arm's
exit had already emptied, and when it finds no entry it emits no store at all — no
diagnostic, no write. `v = 5` after the `match` was accepted and dropped. Only a
read after it (or a `println` of it) surfaced as `undefined local variable "$v"`,
which is why the read is the shape this section was written from.

**Implemented — 2026-10-17, while this document was still `Draft`.** The diagnostic
shipped is:

> `'v' is bound by a match pattern on line 6 and is only in scope inside that arm`
>
> `help: a pattern binding does not outlive its arm; bind the value with \`let\`
> after the match if it has to`

It is reported on the *use*, naming the pattern that bound it, and is raised both
where an expression reads the name and where an assignment writes it.

The mechanism is the one §7's "Flat, function-scoped name table" row allows for:
the name stays in `symbols` — lowering reads that table later to type a call made
*inside* the arm, and deleting it is what once made `match 5 { n => println(n) }`
choose the text import for an integer — and a second map records it as retired
once its arm ends. Retirements are per function, taken and restored with `symbols`
and `locals` at a function boundary, so a name retired in one function reaches the
next as simply undeclared.

One detail is worth keeping: a retirement is distinguished from a real outer
binding by whether the name was in `symbols` **and not already retired**, not by
whether anything was there. Two matches binding the same name are the case that
tells them apart — the second arm rebinds a name the first retired, and answering
"was something already in the table?" would have called the first retirement an
outer binding and let the read past. A later `let` of the same name clears the
retirement, which is the name becoming a real local again.

**Compatibility risk: none**, for the reason the paragraph below gives: the
behaviour it replaces never produced a loadable module. It landed as a defect fix
before acceptance, not as a language change — the status gate in §7 governs design
decisions, and an assembly failure that never shipped as working behaviour could
not have been depended on. No program inside this repository or outside it changes
meaning.

**Alternatives considered.**

- *Make lowering agree with the checker by keeping the binding* (drop
  `ctx.unshadow`). Rejected: that is the behaviour the `unshadow` was added to fix —
  a pattern shadowing an outer `x` would leave `println(x)` reading the pattern's
  slot.
- *Add block scope* (§2.5). Correct in the limit, and out of scope here.
- *Leave it.* Rejected: the failure is an assembly error naming `$v`, which is the
  failure mode `docs/STATUS_REFERENCE.md` already calls out elsewhere as the worst
  kind in this repository.

**Compatibility risk.** None for working programs — the current behaviour is an
assembly failure, so no program depends on it.

**Regression tests — nine, in `compiler/tests/match_arms.rs` (17 → 26).**

- `a_pattern_binding_is_refused_after_its_match` — the diagnostic, naming the
  pattern's line and the line that used it, and the `help`.
- `a_pattern_binding_in_a_nested_match_is_refused_after_that_match` — an inner
  retirement while the outer binding is still live around it.
- `a_pattern_binding_after_a_statement_position_match_is_refused` — not only
  value-position `match`.
- `a_binding_of_the_same_name_used_after_two_matches_is_refused` — the case the
  discriminator above is about.
- `assigning_to_a_pattern_binding_after_its_match_is_refused` — the silent drop,
  and that it is not reported as never having existed.
- `a_pattern_binding_shadowing_an_outer_local_still_reads_after_the_match` — the
  restore path, run rather than inspected: prints `2` then `100`.
- `a_pattern_binding_is_usable_inside_its_arm` — including a second `match` nested
  inside the arm reading the outer binding: prints `14`.
- `a_let_after_a_match_binding_of_the_same_name_is_a_new_binding` — prints `7` then
  `1`.
- `a_pattern_binding_is_not_visible_to_a_later_function` — the retirement does not
  cross a function boundary; the next function says `'n' is not declared`.

**Cost:** implementation — done.

### 4. `panic` and `try`/`catch`

#### 4.1 `panic` today

**Current — Confirmed.**

`panic(expr)` requires a `String` message (`panic() requires a string message, got
Int`). Codegen emits `call $panic` followed by `unreachable`, so at the Wasm level
control never continues past it, whatever the host does.

```
fn main() { println("in try")  panic("boom") }
```

prints `in try`, then `❌ ASTRIXA PANIC: boom`, and terminates with **exit code 1**
under both `runtime/run.js` and `runtime/run_secure.js`. **Confirmed.**

Because of the `unreachable`, `panic` earns return-path credit (§1.3).

#### 4.2 `try`/`catch` today

**Current — Confirmed.**

Syntax: `try { ... } catch { ... }` or `try { ... } catch(e) { ... }` — the binding
is **parenthesised**, `catch(e)`, not `catch e`. (`catch e {` is
`SyntaxError: Expected '{' after catch`.)

Lowering emits the fall-through edge only: an outer block, an inner block, the try
body, `br 1` (branch past the catch), `end`, the catch body, `end`. There is no
instruction that ever transfers *into* the catch body.

Observed:

| Program | Result |
|---|---|
| `try { println("in try body") } catch(e) { println("caught") }` then `println("after try")` | `in try body` / `after try` — catch skipped |
| `try { println("in try")  panic("boom") } catch(e) { println("caught") }` | `in try` then panic — **`caught` never prints**, program ends |
| `try { return 5 } catch(e) { return 6 }` in `fn f() -> int` | returns `5` — `return` inside `try` returns normally |

All three **Confirmed**. The catch body is unreachable code on every path. The
implementation comment says so, `docs/intro.md` says so, and
`docs/STATUS_REFERENCE.md` says so — but the syntax compiles without complaint, and
a reader who has not read those three places has no way to know.

#### 4.3 What to do about it

**Decision — Option A, of four.**

**Option A (chosen): retain the syntax, add a diagnostic.**
Make a `try`/`catch` a compile-time diagnostic that says control transfer is not
implemented, with a help line pointing at this RFC. Nothing is lost — nothing works
today — and the program fails at the line where it was written instead of at run
time with a missing message. This is what `docs/intro.md` already tells a reader in
prose; the compiler should say it too.

- *Current:* parses and compiles; catch unreachable.
- *Decision:* rejected, by a diagnostic that names this RFC (wording below).
- *Alternatives:* see below.
- *Compatibility risk:* a **program** migration of zero and a **test** migration of
  six — the two tables below. The program case is better than this section once
  claimed, the test case worse.
- *Tests:* below.
- *Cost:* one typechecker check, six test migrations, one stale comment.

**The diagnostic, specified.** Raised in the typechecker on `StmtKind::TryCatch`
(`ast.rs:286`), as `ErrorKind::TypeError` with a `help` line, using the
`CompileError::type_error(...).help(...)` construction §3.3's shipped diagnostic
uses so that it renders with file, line and column like every other diagnostic.
Not the parser: the parser keeps `try`/`catch` in its grammar, which is what makes
removing this diagnostic later a change that cannot silently turn `try` into an
identifier.

- message: ``try/catch cannot be used: control transfer into `catch` is unimplemented``
- help: `the catch body is unreachable on every path; see RFC 0011, §4.3`

Settled wording. It replaces the earlier draft's
`try/catch compiles but cannot catch anything — see RFC 0011`, which read like an
observation rather than a message the compiler should print.

**The search, now complete — and corrected.** This section recorded its gate as
"none was found while writing this document, but that search must be run before
accepting". It has been run, and the earlier claim was true of `.ax` files only:

| Where | Result |
|---|---|
| Every `.ax` file in the repository | **none.** The only `catch` in `.ax` source is `stdlib/async.ax` — a Promise method named `catch`, plus a commented-out `try` sketch. No `try` statement exists in any Astrixa program here. |
| Rust tests that embed Astrixa source | **six**, in the migration table below |
| `astrixa-cli/src/commands/run.rs:207` | `try {` is JavaScript for WAT parsing, not Astrixa |
| `docs/` | `language/errors.md` heads its whole section *"Design sketch — not implemented"*, and `intro.md` and `STATUS_REFERENCE.md` both say the catch body cannot run — Option A makes the compiler agree with the docs a reader already trusts |

**Program migration: zero.** Before this decision was implemented,
`try { X } catch(e) { Y }` behaved as just `X` — the try body ran verbatim and
`Y` never ran, in all three
probed shapes of §4.2. Deleting the wrapper therefore changed no program's output;
it only deleted code that was already dead. Rejecting is a repair, not a break.

**Test migration: six.** Each embeds `try`/`catch` as Astrixa source, so a rejection
fails it:

| Test | What it pins today | Under Option A |
|---|---|---|
| `return_paths_execution::a_return_inside_a_try_body_returns` | a `return` inside a try body executes | subsumed — the construct is rejected, and the same `return` property is already pinned without a `try` |
| `return_paths_execution::a_conditional_return_inside_a_try_body_with_a_return_after_the_construct` | the two executed paths print `1`, `2` | subsumed, **with a loss**: once the wrapper is gone the construct it branched on is gone, so this exact two-path shape stops being representable |
| `return_paths_execution::a_return_after_a_try_body_that_also_returns_is_unreachable_but_valid` | dead code after a guaranteed path compiles and does not run | **rewrite without `try`** — the property is about dead code and survives |
| `return_paths_execution::a_return_only_in_the_catch_body_is_not_a_return` | a catch body's `return` does not satisfy the all-paths rule | subsumed — the rejection is a stronger statement of the same fact |
| `return_annotations::a_try_catch_credits_only_what_its_try_body_guarantees` | try body credits, catch body does not | subsumed — both halves |
| `imports::an_imported_call_inside_try_and_catch_bodies_is_qualified` | **both** statement lists of a two-branch construct get import qualification | **rewrite without `try`** — this is a property of import qualification, not of `try`; losing it would be a real regression. An `if`/`else` carrying one qualified call per branch is the replacement |

Two must be rewritten rather than deleted, one loses the shape it pinned, three are
subsumed. One comment goes stale too:
`docs_stale_claims::intro_no_longer_promises_error_handling_that_cannot_catch`
describes the defect in a `//` line ("compiles, but lowering emits `br 1`…"); its
assertion still holds, but that comment must say *rejected* once Option A ships.

**Implementation.** Accepted, then **implemented 2026-10-17** in the one site
this document named: the typechecker's `StmtKind::TryCatch` arm pushes the
diagnostic above — `CompileError::type_error(...).help(...)` at `stmt.span.start`,
the span of the `try` — and then walks both bodies as it did before, so the
rejection does not swallow the diagnostics a body of its own would raise and no
other pass changes. The parser is untouched, which is what keeps this removable.
The *Current* bullet and the *Program migration* paragraph above describe the
compiler before that change landed and are kept as the record of what Option A
replaced. §7 records it under
*Decided — implemented*.

All six migrations landed as the table above predicted: three subsumed (their
sources now assert the rejection — two in `return_paths_execution.rs`, one in
`return_annotations.rs`), two rewritten without `try`
(`a_return_after_a_guaranteed_path_is_unreachable_but_valid`, which keeps the
dead-code property it was written for, and
`an_imported_call_inside_both_branches_of_an_if_else_is_qualified`, which carries
a bare imported call in each branch — one of them nested under a qualified one —
so both statement lists must still be walked for the program to compile), and one
losing the exact shape it pinned. Three subsumed tests were renamed so the name
states what they now assert: `a_return_inside_a_try_body_is_rejected`,
`a_return_only_in_the_catch_body_is_rejected`, and
`a_try_catch_is_rejected_whatever_its_bodies_would_have_credited`. The stale
comment this section names now says *rejected*.

**Option B: reject it silently by removing the syntax.** Cleanest end state if the
language never grows exceptions, but it deletes a parse path that a future
implementation would restore, and it is indistinguishable from "never designed".
Rejected.

**Option C: keep it compiling, document only.** Costs nothing, keeps the status
quo. Rejected because the current state is the one that misleads: a program that
compiles is a program a reader believes works.

**Option D: implement actual error propagation.** Deferred to §6. Not part of this
RFC.

**Required regression tests (for Option A):** one rejection test per spelling
(`catch` and `catch(e)`), each asserting the message, the `help` line naming this
RFC, and that the error is reported at the `try`; a test that `try` is still a
keyword (so removing Option A later does not silently change `try` into an
identifier); and the six migrations in the table above, each rewritten to keep the
property it was written for. **All exist, written with the implementation on
2026-10-17:** the first group is the nine tests of
`compiler/tests/try_catch_rejection.rs` (the two spellings, the keyword, and the
three parser errors this decision must not disturb, plus ordinary statements and
`panic` as the nothing-else-changed pins), and the six migrations are the rows
above, each recorded with its outcome in the Implementation paragraph.

### 5. Runtime portability

This section is about behaviour that is the *same source* running *differently*, and
about source that compiles under one host and fails to load under another.

#### 5.1 `exit`

**Current — Confirmed.**

`exit` is a registered builtin taking one `Int` and returning nothing
(`stdlib.rs`), lowering to a plain `call $exit` with **no `unreachable` after it**,
and declared in codegen as `(import "env" "exit" (func $exit (param i32)))`.

It is an import, so the question is not what the compiler emits but what each host
provides:

| Host | Provides `env.exit`? | Behaviour of `exit(0)` |
|---|---|---|
| `runtime/run.js` | yes | prints `🔚 Program exited with code: 0`, **exit code 0** |
| `runtime/run_secure.js` | yes, **gated** | default capabilities are `io.print` only, so `ASTRIXA_ALLOW_PROCESS_EXIT` is unset and the call throws `SecurityError: Operation denied: process.exit` — **exit code 1** |
| `runtime/run_secure.js` with `ASTRIXA_ALLOW_PROCESS_EXIT=1` | yes | **exit code 0** |
| CLI runner (`astrixa-cli/src/commands/run.rs`) | **no** | `LinkError` at instantiation |
| Playground (`playground/index.html`) | **no** | `LinkError` at instantiation |

All five rows **Confirmed.** The last two were demonstrated directly by
instantiating a module that imports `env.exit` against a host object providing
exactly the `CORE` set:

```
FAILED (LinkError): WebAssembly.instantiate(): Import #0 "env" "exit":
function import requires a callable
```

and instantiating cleanly against a host that also provides `exit`.

The `CORE` set — what the CLI runner and the playground are *asserted* to provide,
by `compiler/tests/host_abi.rs::the_cli_runner_provides_the_core_host_abi` and
`::the_playground_provides_the_core_host_abi` — is `print_text`, `println_text`,
`print_int`, `println_int`, `len`, `string_eq`, `panic`, `ai_generate`,
`ai_classify`, `ai_embed`. `exit` is not in it. Meanwhile
`::the_secure_runtime_provides_exactly_what_codegen_can_emit` asserts that
`run_secure.js` provides exactly what codegen *can* emit, which includes `exit`.

So the repository contains a set of imports codegen can emit that two of the four
hosts deliberately do not provide, and nothing in the test suite compiles a program
that calls `exit` and runs it under those hosts.

**Decision — three parts; parts 1 and 3 are documentation this RFC settles, part 2
is the ABI change §7 records as implemented.**

1. *Document the capability difference as a language guarantee.* `exit` is a
   capability-gated operation: under a default-denied runtime it fails, and the
   failure is a host `SecurityError` with **exit code 1** rather than the requested
   code. Under `run.js` it always succeeds. A program's exit code is therefore not
   a property of the program alone.
2. *Add `exit` to `CORE`, or remove it from the language.* Two of four hosts cannot
   load a program that uses a builtin the compiler accepts. Either the builtin is
   part of the portable surface and both hosts gain it, or it is not portable and
   the compiler should say so. **Decision: add it to `CORE`** — the CLI runner and
   playground are the two hosts a user meets first, and a `LinkError` from an
   unmodified program is the worst of the available failures. Adding it to `CORE`
   changes `host_abi.rs` expectations and both hosts, so this is an ABI change and
   **must ship as one change**: `astrixa-cli/src/commands/run.rs`, the playground's
   import object, and `compiler/tests/host_abi.rs`'s two `CORE` assertions move
   together, exactly as §7 records it under *Decided — implemented*.
   Nothing else in this RFC waits on it.
3. *Record `exit` as not earning return-path credit* (§1.3), because there is no
   `unreachable` after the call.

**Alternatives considered.**

- *Remove `exit` from the language* and let a program end by returning. Rejected:
  a status code is what a CLI needs, and `run.js` already implements it.
- *Give `exit` an `unreachable` in codegen* so it earns return-path credit.
  Rejected for now: it changes what a host sees when its `exit` returns, and the
  capability question above should be settled first.
- *Leave `CORE` as is and document that `exit` needs `run.js`.* Rejected: the
  diagnostic for a missing import is a `LinkError` naming an internal import, not
  anything a user can act on.

**Compatibility risk:** adding `exit` to `CORE` is additive for the hosts (they gain
an import) and changes two test expectations in `host_abi.rs`. No working program
changes meaning.

**Required regression tests.**

- A program calling `exit(0)` instantiates and runs under the CLI runner's import
  set (this test does not exist; writing it is what surfaced the gap).
- The same under the playground's import set.
- `exit` does not satisfy the all-paths return rule.
- `exit(0)` under `run_secure.js` defaults to a denied capability, and succeeds with
  `ASTRIXA_ALLOW_PROCESS_EXIT` set — as a host-side test, not a compiler test.

**Implementation.** Accepted, then **implemented** as the single ABI change part 2
specifies: the CLI runner's host object (`astrixa-cli/src/commands/run.rs`) and the
playground's import object (`playground/index.html`) each gained an `env.exit`
taking one `i32`, and `compiler/tests/host_abi.rs`'s `CORE` table gained the same
entry, in one change, as §7's moved row required. Both new hosts behave like
`run.js`: the requested code is reported and the process (or, in the browser, the
module — a page cannot exit, so the host throws to stop it) ends there. Part 1's
capability difference is untouched: `run_secure.js` still denies the call by
default with a `SecurityError` and exit code 1, and grants it under
`ASTRIXA_ALLOW_PROCESS_EXIT`, pinned by the host-side
`scripts/test_exit_capability.sh` against the real Node processes. Part 3 is
pinned by `return_paths_execution.rs::exit_earns_no_credit`. All four required
tests above exist: the first two and the no-`exit`-program counterpart as
instantiation tests in `host_abi.rs` (`a_program_calling_exit_runs_under_the_cli_
runners_import_set`, `…_the_playgrounds_import_set`,
`…_both_node_runtimes_import_sets`, `a_program_without_exit_runs_under_every_
hosts_import_set`), the third in `return_paths_execution.rs`, and the fourth in
`scripts/test_exit_capability.sh`. The "give `exit` an `unreachable`" alternative
is now unblocked and remains open in §7.

**Cost:** implementation (ABI), plus host changes.

#### 5.2 `panic`

**Current — Confirmed.** Four hosts, four behaviours, all from one source:

| Host | Behaviour | Exit code |
|---|---|---|
| `runtime/run.js` | `console.error("\n❌ ASTRIXA PANIC: <msg>")`, then `console.error("Program terminated.\n")`, then `process.exit(1)` — **two lines** | 1 |
| `runtime/run_secure.js` | bounds-checks the pointer first (may throw `SecurityError`), then `console.error("\n❌ ASTRIXA PANIC: <msg>")` and `process.exit(1)` — **the same panic line and the same exit, but no `Program terminated.` line** | 1 |
| CLI runner | `throw new Error('Panic: <msg>')` — an uncaught JS exception, so Node prints a stack trace | 1, but with a trace |
| Playground | `throw new Error('Panic: <msg>')` — an uncaught browser exception | n/a |

`run_secure.js` differs from `run.js` in **two** observable ways. A `panic` whose
pointer is out of bounds throws `SecurityError("Memory access out of bounds")`
*instead of* printing the message — under `run.js` the same pointer produces the
message or a garbled one. And the well-behaved case prints one line where `run.js`
prints two. Neither difference changes the exit code.

**Decision.** Document that `panic`'s *message* is portable and its *termination
form* is not: the two Node hosts print it to stderr and call `exit(1)` with no
stack trace, while the CLI runner and the playground throw a host-level exception.
Whether the two `throw` hosts should print-and-exit like the Node runtimes is a
host question rather than a language one; it is recorded in §7's *Open* table,
with its next step named, and deliberately **not** decided here.

**Alternatives considered.** *Make all four print-and-exit.* For the browser that
means `console.error` plus a page-level signal, which has no portable form. Rejected
as undecided, not as wrong.

**Compatibility risk:** none — documentation only.

**Required tests:** none new; the behaviour is host-side and the compiler tests do
not cover host termination.

**Cost:** documentation-only.

#### 5.3 Capability-restricted operations generally

**Current — Read from code.** `run_secure.js` defaults to `io.print` alone
(`DEFAULT_CAPABILITIES`). Everything else — `process.exit`, `fs.*`, network,
`crypto.sign`, `web3` — is denied unless an `ASTRIXA_ALLOW_*` variable grants it.
`run.js` grants everything unconditionally. The CLI runner and the playground
implement neither model: they provide `CORE` and nothing else, so a program using
`fs.read` fails at instantiation rather than at the call.

Three different answers to the same question — granted, gated, absent — and only the
third one produces a `LinkError`.

**Decision.** Record the three-way difference as the current model, and name the
gap: a program can compile, fail to instantiate on one host, and fail on another at
the call. Whether to unify on the capability model for all four hosts is out of
scope (§7, *Open*).

**Cost:** documentation-only.

### 6. Future error model

The question: when `try`/`catch` is eventually implemented, what carries the error?

#### 6.1 Status / result convention

A function that cannot fail returns `T`; one that can returns `Result<T, E>` and the
caller matches on it. This is what `design/syntax.md` and `design/runtime.md`
already sketch:

```astrixa
fn divide(a: int, b: int) -> Result<int> {
    if b == 0 { return error("Division by zero") }
    return ok(a / b)
}
```

and what `rfcs/0002-async-model.md` uses in its own examples (`async fn safe_fetch()
-> Result<U256, Error>` with `try { ... } catch (error) { return Err(error) }`).

**Status of that sketch: not implemented.** There is no `Result` type
(`compiler/src/types.rs::Type` has no such variant), no `ok` or `error` builtin (0
hits in `compiler/src/stdlib.rs`), and no `Err`/`Ok` constructor. `design/`'s
examples do not compile. **Confirmed by search.**

| Dimension | Status/result | Wasm exception handling |
|---|---|---|
| **Compatibility** | Purely additive: new types, new builtins, no change to existing functions. Every current program keeps meaning | Requires the exception-handling proposal (`try`/`catch`/`throw` in the *binary*). Not available in all of the runtimes this repository targets |
| **Function ABI** | Every function gains a return shape. Two representations until every caller is converted — the problem RFC 0009 and RFC 0010 solved for text | The Wasm signature is unchanged for non-throwing functions; throwing functions gain an exception type. Lower risk to the ABI |
| **Runtime support** | None needed — it is ordinary control flow compiled to branches | Needs a host/engine with exception support. `wasmtime` in the test harnesses supports it; browsers and Node both do in current versions, but `run.js`, `run_secure.js`, the CLI runner and the playground would each need to handle a thrown exception rather than a trap |
| **Interaction with async (RFC 0002)** | Fits: an async call returns a `Result`, and `await` propagates it by convention. No new mechanism | Fits better in the limit — an exception thrown inside a resumed continuation is the natural form — but it means RFC 0002 and an exception proposal have to land together |
| **Diagnostic quality** | The failure is on the line the caller forgot to handle, at compile time | The failure is wherever the throw unwinds to, which is the same "far from the cause" problem `panic` has |
| **Incremental** | Yes — a function can adopt `Result` without any other change | No — a module either has exception sections or it does not, and a module that throws into a host that cannot catch it traps |

**Decision.** Adopt the **status/result convention** as the direction, for three
reasons: it is additive in an ABI the repository has just spent two RFCs making
portable; it is incremental, so a program can adopt it one function at a time; and
it is what `design/`, RFC 0002, and the roadmap already assume. Treat Wasm exception
handling as the mechanism to revisit only if unwinding — not just `Result` returns —
becomes a requirement, and record that the unchecked
"Add exception handling instructions" item in `docs/IR_AND_LOWERING.md:436` belongs
to that revisit rather than to the `Result` work.

**One dependency stated rather than assumed:** the second and third of those
reasons lean on RFC 0002, which is itself still `Draft`. This decision stands on the
first reason alone if RFC 0002 never lands; nothing here assumes it does.

This RFC does **not** design `Result`. It records the choice of direction and the
reasons, so that a later RFC designing `Result` does not have to re-argue the
alternative.

**Alternatives considered.** Wasm exception handling, per the table. Also *status
codes in a thread-local*, which is how `panic` effectively behaves today and is the
thing a `Result` is meant to replace.

**Compatibility risk:** none to current programs (nothing is implemented here).

**Required tests:** none (no implementation).

**Cost:** documentation-only; the design of `Result` is a separate RFC.

### 7. Compatibility policy

What the audit preserves, what it flags and where each flag lands, what it decided
and what has shipped, and what it deliberately left open.

#### Preserved — binding; no change proposed

| Behaviour | Evidence |
|---|---|
| Valued and bare returns; the `Void`-against-declaration rule | `bare_return.rs`, 13 tests |
| All-path analysis rules (§1.3), including no loop credit | `return_paths_execution.rs`, `else_if.rs` cover the `Confirmed` rows; `nested fn` and `break`/`continue` are `Read from code` (§1.3), and `exit` was confirmed by the test added with the §5.1 implementation |
| `Int` accepted as a condition, `0` false | `diagnostic_quality.rs`, probe |
| `else if` desugars to nested `else` | `else_if.rs`, 12 tests |
| Every `match` rule in §3.2 | `match_arms.rs`, 17 tests |
| A pattern binding lives for its arm and is refused after it (§3.3) | `match_arms.rs`, 9 of its 26 tests |
| `panic` ends the program; earns return-path credit | probe, `return_paths_execution.rs` |
| `break`/`continue` outside a loop rejected | probe |
| `if`/`while` are statements, `match` is an expression | probe |
| Flat, function-scoped name table | probe (§2.5) |

#### Flagged — the four findings, and where each lands

| Finding | Where it lands |
|---|---|
| `try`/`catch` catch body unreachable | *Decided — implemented* — §4.3; implementing propagation is §6 and stays *Open* |
| `exit` differs across four hosts | *Decided — implemented* — §5.1; the ABI change shipped as one, and the host-side denial on `run_secure.js` is its own test |
| `panic` terminates differently on four hosts | *Open* — §5.2, a host question; two of the four have no portable form |
| No unreachable-code diagnostic | *Open* — §1.4, needs the warning infrastructure first |

#### Decided — accepted, not yet implemented

This table now holds nothing, and is kept only because the heading is part of
the document's shape (pinned by `docs_stale_claims.rs`). Every decision it held
has moved to the table below once its tests existed: the `return` newline rule
(§1.2), the `try`/`catch` rejection (§4.3), `exit` in `CORE` (§5.1), and the
§1.3 test gap.

| Item | Decision | What implementing it means |
|---|---|---|

#### Decided — implemented

| Item | Decision | Status |
|---|---|---|
| `try`/`catch` (§4.3) | Reject with `ErrorKind::TypeError` at `StmtKind::TryCatch`, message and `help` naming this RFC | **Implemented 2026-10-17**, after acceptance, exactly as the row that moved here specified: the typechecker's `StmtKind::TryCatch` arm pushes `CompileError::type_error(...).help(...)` with the settled wording at the span of the `try`, then walks both bodies as before, so sibling diagnostics are unaffected. The parser keeps the syntax, so removing the check later cannot turn `try` into an identifier. 9 tests in `try_catch_rejection.rs` — one per spelling of `catch`, each asserting message, `help` and position, plus `try`-still-a-keyword, the three parser errors, ordinary statements and `panic` — and §4.3's six migrations: three subsumed into rejection assertions, two rewritten without `try` (`a_return_after_a_guaranteed_path_is_unreachable_but_valid`, `an_imported_call_inside_both_branches_of_an_if_else_is_qualified`), and one losing the exact shape it pinned |
| Arm-introduced binding used after `match` (§3.3) | Reject at type-check time, naming the pattern that bound it and the line that used it | **Implemented 2026-10-17**, while the document was still `Draft`, as a defect fix: what it replaced was an assembly failure naming `$v` and a silently dropped assignment, so no working program could depend on it. Nine tests in `match_arms.rs` (17 → 26) |
| `exit` in `CORE` (§5.1) | Add it — one ABI change made together: the CLI runner's host object in `astrixa-cli/src/commands/run.rs`, the playground's import object in `playground/index.html`, and `compiler/tests/host_abi.rs`'s `CORE` table | **Implemented**, exactly as the row that moved here specified. Both hosts gained an `env.exit` with the one-`i32` signature codegen has always emitted; the Node runtimes already had it. Part 1 of §5.1 is preserved rather than erased: the import now exists in `CORE` everywhere, but what a host *does* when it is called stays the host's policy — `run_secure.js` still denies by default (a `SecurityError`, exit code 1) and grants under `ASTRIXA_ALLOW_PROCESS_EXIT`, and the playground stops the module by throwing since a browser has no process to exit. Five tests in `host_abi.rs` — the two `CORE` text assertions, and three that instantiate a real `exit(3)` program under each host's parsed import set (CLI runner, playground, both Node runtimes) plus one that runs a program *without* `exit` under all four — and the host-side `scripts/test_exit_capability.sh`, which runs the real Node processes and checks the exit codes, the denial, and the grant. `exit` still earns no all-path credit (§1.3) and codegen still emits no `unreachable` after it — the Open row that revisits that question stands |
| The all-path table's one missing test (§1.3) | Keep the rules as written; add the test they lack | **Implemented**: `exit` does not earn all-path credit, pinned by `return_paths_execution.rs::exit_earns_no_credit` — an `if` whose one arm calls `exit(0)` and whose other returns is still rejected, because the import has no `unreachable` after it. No behaviour change; tests only, as the row specified |

#### Open — not decided here, next step named

Each row below was considered and deliberately left to another document. **None of
them is decided by this RFC's `Accepted` status, and none is implied by it.**

| Item | Why not here | Next step |
|---|---|---|
| Block scope (§2.5) | Adopting it would break every program relying on a name surviving past the block that introduced it; it is a language change, not an audit finding | An RFC deciding function scope *versus* block scope, and what `locals` becomes if the answer is block scope |
| `if`-expressions, statement-arm `match` (§3.1) | Additive sugar, unrelated to the four findings | An RFC adding one or both; nothing in this document is in their way |
| `Result<T, E>` design (§6) | Only the direction was settled — not the type, its ABI, or its builtins | An RFC that designs `Result` on top of §6's convention |
| Should `panic` terminate the same way on all four hosts? (§5.2) | Host-side, and the two `throw` hosts have no portable equivalent of Node's print-and-exit | Decide it with the hosts, as a host change |
| Should the CLI runner and playground adopt the capability model? (§5.3) | All four hosts would have to move together, and that is not a language decision | Set one host capability model for all four, once |
| A diagnostic for unreachable code (§1.4) | Needs a severity system — `--deny-warnings`, a lint channel — that does not exist | Design the warning infrastructure first; this becomes a check inside it |
| An `unreachable` after `exit` in codegen (§1.3, §5.1) | Changes what a host observes when its `exit` returns; the CORE change was sequenced to precede it | **Now unblocked** — `exit` is in `CORE`; a follow-up RFC or decision can give the call an `unreachable` and revisit the return-path credit |

**The compatibility policy this RFC asks for.** The *Preserved* table is binding: no
later RFC may change a row without saying so explicitly. *Decided — not yet
implemented* binds intent, not the compiler: those rows describe a language the
compiler does not have yet, and each names the change that gives it. *Decided —
implemented* binds behaviour. *Open* binds nothing — it is the list of questions
this RFC refused to answer, so that no reader takes a status of `Accepted` for
their resolution.

No row in *Decided — not yet implemented* may be marked `Implemented` in this
document until its tests exist.

## Reference

### Probe programs

All probes live outside the repository, under
`/var/folders/md/k8krslms51g_k7x0xwvv1fym0000gn/T/opencode/t17/`, and were compiled
with `compiler/target/debug/astrixa` built from `4fd5eb4` plus this document.
The §1.2 search and the §3.3 implementation add a second set, `.../t18/`, driven by
`/tmp/probe18.sh` (compile, then assemble the `.wat` through `npx wat2wasm`, so a
program that type-checks but will not assemble is visible as its own outcome).
The third set, `.../t19/`, driven by `/tmp/probe19.sh`, holds the boundary, scope
and `try`/`catch` probes that the decisions in §1.2, §2.5, §4.2 and §4.3 rest on:
each is compiled and assembled the same way, and where it compiles it is **run**
under `runtime/run.js`, so every printed value quoted in §2.5 and §4.2 below is
observed output rather than a prediction.

| Probe | Demonstrates |
|---|---|
| `ret_a` `ret_b` `ret_d` `sw2` | bare `return` followed by an expression statement runs it |
| `sw3` `sw4` | bare `return` followed by `let` is a real bare return |
| `sw1` | annotated form rejected with a message naming `Void` |
| `dead1` `dead2` `unreach` | unreachable code, and where it does not run |
| `loopret` `forret` | loops earn no return credit |
| `panicret` `panicret2` | `panic` earns return credit |
| `ret_loop` `ret_in_for` | `return` inside a loop works |
| `ret_in_match` | `return` inside a match arm is a syntax error |
| `try1` `try2` `try3` | catch unreachable on both paths |
| `cond_int` `while_int` | `Int` conditions, `0` false |
| `ifexpr` `whileexpr` | `if`/`while` are not expressions |
| `m_dup` `m_after` `m_type` `m_unc` `m_agree2` | the five `match` rejections |
| `m_bind` `m_shadow` `m_intbind` | binding and shadowing |
| `m_leak` `mleak2` | arm binding outside the match → assembly failure |
| `ifleak` `ifleak2` `whscope` `forleak` | flat function scope |
| `for1` `forcond` | `for` with `continue`/`break`, empty range |
| `exit1` | `exit` across four hosts |
| `breakout` | `break`/`continue` outside a loop |

From `t18`, on the same commit:

| Probe | Demonstrates |
|---|---|
| `repro` `p_multi` `p_arm_then_outer` | arm binding read after the `match` → now the diagnostic, before it `undefined local variable "$v"` |
| `p_nested` `p_nested_inner_escape` | the same, one `match` inside another |
| `p_stmt_match` | statement-position `match` retires its binding too |
| `p_assign` | assignment to a retired binding: **compiled and assembled, store dropped** |
| `p_assign_read` | the read that follows it → diagnostic |
| `p_rebind` | two matches binding one name — the discriminator case |
| `p_inside` `p_use_in_arm_nested_match` | binding used inside its arm, including from a nested arm — still works |
| `p_shadow` `p_let_after` `p_outer_in_nestedfn` `p_iflet` | what must keep working: shadow restore, a later `let`, a nested function, flat `let` scope |
| `p_innerfunc` | a retirement does not cross a function boundary: `'n' is not declared` |
| `p_call_after` `p_call_in_arm` `p_call_undeclared` | calling a non-function is already rejected; no change needed |
| `b1_call_nextline` | bare `return` + call next line → prints `after` (§1.2, shape 1) |
| `b2_literal_nextline` | bare `return` + literal next line in `-> int` → prints `42` (shape 2) |
| `b3_same_line` | `return 42` → `42`, must not change (shape 3) |
| `b4_let_nextline` | bare `return` + `let` → bare, must not change (shape 4) |
| `b5_annotated_call_nextline` | bare `return` + call next line in `-> int` → `returns Void` (shape 5) |

The `b*` rows are pre-implementation observations: they record what the five
shapes did on that commit, before §1.2's rule existed. The same five shapes are
now the required regression tests in `bare_return_newline.rs`.

From `t19`:

| Probe | Demonstrates |
|---|---|
| `e1_comment` `e2_blank` | §1.2's defect shape — `return`, then a comment or a blank line, then a statement: the statement **ran** (output `ran done`) before the change; `bare_return_newline.rs` now pins that it does not |
| `e5_paren_nextline` | `(g())` written on the line after `return`: before the change `(` could begin an expression, so it was parsed as the value and `g ran done` printed; under §1.2 it is a statement after a bare return and only `done` prints — verified again after the change |
| `e3_multiline_valued` | `return add(` with the continuation on the next line compiles as a **valued** return — the shape §1.2's rule must keep valued, and does |
| `e4_before_brace` | `fn f() { return }` compiles, bare, immediately before `}` |
| `e6_literal_stmt` | a bare literal statement (`42`) compiles — why rule 1 cannot rely on "an expression is not allowed here" |
| `s1_if_leak` `s2_while_leak` `s3_for_leak` | flat scope **at run time**: prints `5`, `0`, and `0 1 2 3` — the values §2.5 quotes |
| `s4_bare_block` | a bare `{ ... }` block is `SyntaxError: Unexpected token 'LBrace' in expression` — there is no block statement to scope in the first place |
| `t1_catch_skipped` | `in try body`, `after try`, and `caught` never prints |
| `t2_panic_in_try` | `in try`, then `PANIC: boom`, and `caught` never prints |
| `t3_return_in_try` | prints `5` — a `return` inside a try body returns |
| `t4_catch_unparenthesised` | `catch e {` → `SyntaxError: Expected '{' after catch`, so the spelling `docs/language/errors.md` sketches does not parse |
| `x1_exit` | `before`, then `Program exited with code: 0` under `run.js` |

### Files read

`compiler/src/{ast,parser,typechecker,lowering,loader,stdlib,types,error}.rs`,
`compiler/src/codegen/wasm.rs`, `compiler/tests/{bare_return,else_if,
diagnostic_quality,match_arms,return_paths_execution,host_abi,docs_claims,
docs_stale_claims}.rs`, `runtime/{run.js,run_secure.js}`,
`astrixa-cli/src/commands/run.rs`, `playground/index.html`,
`docs/{ROADMAP,STATUS_REFERENCE,intro,CHANGELOG,IR_AND_LOWERING}.md`,
`docs/language/errors.md`, `design/{syntax,runtime}.md`,
`rfcs/{0001..0010,RFC_PROCESS}.md`, and the probe drivers `/tmp/probe18.sh` and
`/tmp/probe19.sh`.
