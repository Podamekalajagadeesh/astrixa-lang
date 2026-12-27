# RFC 0006: Put a Source Position on Every Node

- **Start Date:** 2026-09-29
- **Author:** Jagadeesh
- **Status:** Implemented
- **Tracking Issue:** none

## Summary

Give every `Expr`, `Stmt` and `Pattern` a `Span`, and use it in the 52 places
the type checker reports an error. Today every one of those 52 pushes line 0 and
column 0, so every type error a user sees in a terminal names the top of the file
rather than the line the mistake is on.

## Motivation

`CompileError` already has `line` and `column` fields. Nothing fills them in for
a type error, because the type checker works on an AST that has no positions at
all: `compiler/src/ast.rs` carries no span, line or column on any node. The
lexer knows where everything is and the information is dropped before it reaches
the tree.

All 52 `CompileError::type_error` sites in `compiler/src/typechecker.rs` pass a
literal `0, 0`. Not most of them — all of them.

```
$ cat demo.ax
fn helper() {
    let n = 10
    println(n)
}

fn main() {
    let flag = true
    if flag == 5 {
        println("unreachable")
    }
    let p = -"a string"
}

$ astrixa demo.ax
TypeError in demo.ax:0
'==' requires two Int, Bool or text operands, got Bool and Int
TypeError in demo.ax:0
'-' expects an Int, got String. A record is an address and negating one would
negate the pointer
```

The first mistake is on line 8 and the second on line 11. Both report line 0.

Three separate things are wrong with that, and they get worse in the order a
person meets them:

**A CLI user is told to look at the wrong place.** The message is good —
`'-' expects an Int, got String` names the mistake precisely — and the location
is useless. This is the least interesting of the three and the one every user
meets first.

**Nothing checks the location, so nothing was wrong with it.** There is no test
anywhere — not in 296 compiler tests, 11 language server tests or the CLI — that
reads `CompileError::line` or `.column`. A test that read them would have failed
the day the first type error was written. The value is permanently 0, nothing
depends on it, and so it stayed 0 through 5 releases and roughly 300 commits.

**The editor cannot ask the compiler where.** `lsp/src/diagnostics.rs` does not
use the type checker. It re-implements a textual approximation of a few checks,
because there is nothing to call that would tell it where a mistake is.
`lsp/tests/differential.rs` says so in its own module comment:

> Positions. The compiler reports most type errors with **line 0**, and the AST
> carries no source positions at all, so there is nowhere for a delegating check
> to put a squiggle. That is the root cause of the whole limitation: the editor
> cannot ask the compiler "where" and so does its own thing instead.

and then names its own exit condition:

> When the compiler grows positions, this test should grow a location check
> beside itself.

So the fix is the compiler's, it is already diagnosed in the place that depends on
it, and the dependency has written down what it needs. `docs/ROADMAP.md` item 7
is this.

## Guide-level Explanation

There is no change to ASTRIXA source syntax, and no program behaves differently.
This is entirely about where a diagnostic points.

**Before:**

```astrixa
fn main() {
    let name = "astrixa"
    let count = 42
    let label = "items"
    println(label)
    let total = count + name
}
```

```
TypeError in totals.ax:0
'+' requires two Int operands or two text operands, got Int and String
```

**After:**

```
TypeError in totals.ax:6
cannot add Int and String (both operands must be Int or both must be String)
```

Line 6 is `let total = count + name`. Note that the CLI prints the line and not
the column: the column is carried for the language server, which needs it to
place a squiggle, and nothing in the terminal output uses it yet.

The column that *is* recorded is where the expression starts rather than where
the operator is — 17, the `count`, not the `+` at 23. That is the "whole
expression or just the operator" question below, settled on the whole
expression, and `compiler/tests/error_positions.rs` pins it so the next reader
who expects 23 finds a test explaining why it is 17.

## Reference-level Explanation

### Syntax

None. This RFC changes no grammar rule, adds no keyword and introduces no
user-visible syntax.

### The data structure

A position and a span, both plain data:

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Pos {
    pub line: usize,
    pub column: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Span {
    pub start: Pos,
    pub end: Pos,
}
```

`Copy`, because a span is attached to every node and cloning one during a tree
walk should be free.

`Expr` becomes a struct wrapping the enum it currently is:

```rust
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

pub enum ExprKind {
    Number(i64),
    // ... the 27 variants currently on Expr, unchanged
}
```

`Stmt` and `Pattern` get the same treatment. `MatchArm`, `Param` and `Module`
get spans only if a diagnostic needs one; they have no current use for it and
adding an unused field is not free.

### Where the position comes from

One field on the lexer, set in `next_token` immediately after `skip_whitespace`
and before the token's first character is read:

```rust
pub fn next_token(&mut self) -> Token {
    self.skip_whitespace();
    self.token_start = Pos { line: self.line, column: self.column };
    // ...
}
```

After `next_token` returns, `token_start` is where the token it just produced
began. That is the whole contract, and it is one assignment.

`Token` stays a bare enum. This is the point worth being explicit about, because
the obvious design — a `Spanned { token, span }` — costs 142 `Token::` sites in
the parser and changes every return in the lexer, to get information the lexer
can hand over in a field.

### Why the parser can read it

`Parser::advance` is `self.current = self.lexer.next_token()`, so at any
decision point `self.lexer.token_start` is the start of the token in `self.current`.
Lookahead does not disturb this: `peek_ahead` clones the lexer rather than
advancing the original, so a two-token lookahead cannot move the real position.

Both facts are worth a test, because both are invariants the design leans on and
neither is enforced by the type system. A parser change that made `peek_ahead`
advance in place would silently corrupt every span, and the symptom would be
columns that are subtly wrong in files that use record literals — a bug a
type-error test would not obviously attribute to lookahead.

The end of a span is the position just after the last token consumed by its
production. `Parser::advance` records the lexer's `line`/`column` before reading
the next token, because after `next_token` returns those fields are already past
the lookahead token. `span_from` uses that saved end, so a span does not include
the delimiter that follows the expression.

### The error sites

51 of the 52 already have a node in scope and become `expr.span` or `stmt.span`:

| Enclosing function | Sites | Node in scope |
|---|---|---|
| `check_expr` | 33 | `Expr` |
| `check_stmt` | 15 | `Stmt` |
| `check_logical` | 1 | two `Expr`s |
| `check_equality` | 1 | two `Expr`s |
| `collect_records` | 1 | `Stmt::Struct` |
| `resolve_record_refs` | 1 | **none** |

There are four more sites, in `loader.rs` rather than the type checker, and all
four were found after this RFC was written:

- A name that looks imported but is exported by more than one module.
- A module that cannot be read.
- A module not found in any search path.
- Two modules defining the same private function.

The last three needed the `Stmt::Import`'s span threaded down three functions,
which is why they were missed: the first pass grepped for `0, 0` on one line and
these are `0,` twice on consecutive lines. The count of 52 was right; the
*coverage* was not, and only the bidirectional editor test in RFC 0007 found it —
on the one corpus program where the editor placed a diagnostic at line 1 and the
compiler at line 0.

One place still reports without a *filename*: `qualify_expr` is a free function
and the file lives on the loader, so passing it would touch about twenty call
sites for one diagnostic. It reports line and column without a filename, which is
the useful half rather than none of it.

The last of the type checker's 52 is a real exception and not an oversight. `pending_record_refs` is a
`Vec<(String, String)>` where the first element is a human-readable description,
`format!("field '{name}.{field}'")`, pushed while checking a `Stmt::Struct`. It
is a deferred check: the set of declared records is not known until every
declaration has been seen, so the field types are collected during checking and
resolved afterwards. By then the node is gone.

It gets a span by changing the tuple to carry one:

```rust
pending_record_refs: Vec<(String, String, Span)>,
```

The span is available at the push site, which is inside `check_stmt` and has the
`Stmt`. So this is a three-field tuple and not a new data structure, but it does
mean the fix is not purely mechanical and the RFC should say so rather than
promise a uniform change.

### Migration cost

About 276 sites, mechanical:

| Node | Variants | `::` sites (parser, typechecker, lowering, loader) |
|---|---|---|
| `Expr` | 27 | 43, 66, 32, 15 |
| `Stmt` | 16 | 22, 40, 21, 27 |
| `Pattern` | 3 | 6, 2, 2, 0 |

`loader.rs` is a separate pass that resolves imports and widens parameter types,
and it walks both `Expr` and `Stmt`. Spans have to survive it; it reconstructs
nothing, so they should, but it is the most likely place for a mistake to hide
because its tests exercise module composition rather than diagnostics.

`MatchArm` and `Pattern` are included because a match arm with a non-exhaustive
pattern is a diagnostic a user will hit, and leaving it at line 0 would make the
fix half-done in a way nobody could detect from outside.

## Drawbacks

**276 sites of churn in a compiler with no span to compare against.** Nothing
about this change is conceptually difficult, and every one of those sites is a
mechanical `Expr::` to `ExprKind::`. The risk is a mistake that compiles, not a
mistake that is invisible — the 296 tests are the check on that.

**`Expr` stops being an enum, which is a real ergonomic cost.** `Expr::Number(1)`
becomes `Expr { kind: ExprKind::Number(1), span: .. }`. Code that pattern-matches
the AST — the typechecker, lowering, the loader, anything downstream — now matches
`expr.kind` and reads `expr.span` separately. This is the standard Rust shape for
a tree node with metadata and there is no good alternative, but it is a
noticeably more verbose AST to read than the one it replaces.

**Columns will be exact, and exactness invites comparison.** Once a column is
right rather than approximate, someone will notice a column that is right by
accident. Multi-line expressions span several lines and a squiggle across them is
the right answer for a human and an odd one for a machine. Worth accepting now
rather than designing around a consumer that does not exist yet.

**A diagnostic that used to say line 0 will start saying a line.** Any output a
user has learned to recognise by "everything says 0" changes. That is the point,
and it also means this is a user-visible change to output format, which is worth
a line in the changelog.

## Alternatives

### Alternative 1: A spanned token — `Spanned { token, span }`

The textbook design: positions travel with the token, so nothing downstream has to
infer them.

*Pros:* the position cannot drift out of step with the token, because they are the
same value. The most obvious design, and the one a reader would guess.
*Cons:* `Token` has 52 variants and 142 use sites in the parser alone; every
`next_token` return and every `Token::X` pattern changes. It buys a guarantee the
one-lexer-field design already provides, at several times the churn.

Rejected, but the rejection is about cost and not about correctness. Both designs
produce the same spans.

### Alternative 2: A side table — `HashMap<ExprId, Span>`

Keep the enum, assign each node an id, and keep positions in a map beside the
tree.

*Pros:* the AST does not change at all.
*Cons:* every consumer now needs the map, so it is threaded through exactly the
same code. It cannot be forgotten, it cannot be checked, and a node whose id was
never recorded silently has no position — which reproduces the bug in a form that
is harder to see. This is strictly worse than the wrapper and was rejected
immediately.

### Alternative 3: The side channel — read `self.lexer.line` where needed

The parser already uses `self.lexer.line` for syntax errors, so the type checker
could be handed a line by a field on the checker set as the walk proceeds.

*Pros:* no AST change, no lexer change, smallest possible diff.
*Cons:* the column is wrong. `skip_whitespace` advances the position too, so the
position after the previous token is the start of the next token *plus its leading
whitespace*. `let total = count + name` puts the `+` a column or two early
depending on the spacing. A diagnostic with a correct line and a drifting column
is worse than one that admits it has no position, because it looks precise. It
also puts the position of one node into the checking of another, so a check that
runs after a subexpression would report the subexpression's line.

Rejected. Recorded because it is the cheapest thing that would fix the *line*, and
the line is the part that embarrasses the compiler in front of a user.

### Alternative 4: Line only, no column

Add `line: usize` to each node and leave the column at 0.

*Pros:* solves the visible problem — `file.ax:9` instead of `file.ax:0` — for a
fraction of the data.
*Cons:* the LSP needs a column to place a squiggle, and would then be in the same
position it is in now, one level down, having gone through a refactor to get
there. Half a field is not half a design.

Rejected. The cost difference between `line` and `line + column` is one `usize`.

### Alternative 5: Do this without an RFC

`RFC_PROCESS.md` lists "internal refactoring" as not requiring one, and this
changes no syntax and no semantics.

That is a fair reading, and it is why this RFC is being written anyway: the
constraint is that `docs/ROADMAP.md` already records the position work as needing
a decision, the LSP has a standing dependency on it, and the shape of the AST is
the kind of thing that is expensive to change twice. A refactor with no user-
visible behaviour change but a user-visible output change, a 276-site diff and a
new public shape on `Expr` is worth ten minutes of writing down.

## Prior Art

- `rustc` attaches a `Span` to every `Expr` and reports every diagnostic against
  it. The shape here is the same, for the same reason.
- `syn` attaches spans through proc-macro input and hands them out via
  `proc_macro2::Span`, which is the same design in a context that has the
  additional problem of surviving a proc-macro boundary.
- This repository's own `CompileError` already has the two fields; only the
  plumbing is missing.

## Unresolved Questions

**Should a span cover the whole expression or just the operator?** **Resolved
while implementing: the whole expression**, from the start of the left operand to
the end of the right. A squiggle under `count + name` says which value is
involved; one under `+` only says the addition is wrong, which the message
already says. The counter-argument — that the messages name the operator, so the
operator is the thing being complained about — has real force, and the wrapper
makes it a one-line change if the language server's squiggles turn out to want
it. `compiler/tests/error_positions.rs` pins the current choice with a comment
explaining it, because a reader checking the implementation would otherwise
reasonably expect the operator's column and go looking for a bug.

**What about the 52nd error site — should `pending_record_refs` carry a span, or
should record resolution move earlier so the node is still in scope?** Carrying a
span is three fields and no restructuring. Moving the check earlier would need
the declared-record set complete before any body is checked, which is a larger
reordering of `TypeChecker::check` for no user-visible gain. The first is
proposed; the second is recorded as the alternative if the first turns out to be
inconvenient.

**Should spans be optional?** `Option<Span>` with `None` for synthesised nodes
would make every consumer handle absence, and absence is precisely the bug being
fixed. `Span::default()` — line 0, column 0 — is the same information with less
type noise, and a node that should have had a span is a bug that shows up as
line 0 rather than as a missing-field error. Accepted as the lesser evil; not
proposed as a design.

## Implementation Plan

1. `Pos` and `Span` in `compiler/src/ast.rs`, plus `Lexer::token_start` and its
   test.
2. `Expr` → `Expr { kind, span }`. Parser, typechecker, lowering, loader.
3. `Stmt` → `Stmt { kind, span }`, and `Pattern` likewise. Same four files.
4. The 52 error sites. `pending_record_refs` becomes
   `Vec<(String, String, Span)>`.
5. The acceptance test, below.

Each step compiles on its own. Steps 2 and 3 are the bulk and are independent of
each other, so they can be reviewed separately if that is easier.

## Acceptance criteria

A test that cannot exist today:

```rust
#[test]
fn a_type_error_reports_the_line_the_mistake_is_on() {
    let err = compile("fn main {\n    let a = 1\n    let b = a + \"x\"\n}")
        .expect_err("adding an int and a string should not compile");
    assert_eq!(err.line, 3, "the mistake is on line 3, got {}", err.line);
}
```

It fails today with `line 0`, and it is the test whose absence let the value stay
0 through five releases.

Two more:

- The lexer invariant: after `next_token` returns, `token_start` is the first
  character of the token returned, checked on a multi-line input and after
  whitespace, so both `skip_whitespace` and the `peek_ahead` clone are covered.
- The location check `lsp/tests/differential.rs` asks for: for a program with a
  known type error, the compiler and the editor agree on the line. The editor
  will not yet, so the first version of this test asserts the compiler's side
  only and names the editor half as the thing it unblocks.

## Backwards Compatibility

No source-level change: no syntax, no semantics, no behaviour change in a
program.

One output change: type errors in the CLI, the LSP and anything else reading
`CompileError::line` will start reporting a real line. Anything parsing that
output as a stable format is affected, and nothing in this repository does.

## Security Considerations

None. Positions are not part of a program's meaning, and a diagnostic is not a
control-flow decision. A malformed span would misplace a squiggle, not admit a
program.

Worth stating because the tempting shortcut — carry a position as an offset and
index into the source to render a message — would make a diagnostic's text depend
on a byte offset into a file, and this compiler has no reason to trust one. The
span is line and column, and messages are already whole strings.

## Performance Considerations

Two `usize`s per node, on a tree this size, in a compiler that is not close to
a bottleneck. `Span` is `Copy` so a tree walk clones one register-width value
rather than allocating.

There is no measurement to report, and none is claimed. If this were on a path
that mattered the number to watch would be `Expr`'s size growing from 16 bytes to
32, which is a cache-line question on a tree walk that already allocates per
node.

## Tooling Impact

- **CLI** — type errors gain a real line. The most visible change in the RFC.
- **Language server** — this is the point. `lsp/src/diagnostics.rs` can stop
  re-implementing checks in order to place them, which is the root cause recorded
  in `lsp/tests/differential.rs` and `docs/ROADMAP.md` item 7. That migration is
  *not* part of this RFC; it becomes possible, and the differential test grows the
  location check it has been asking for.
- **VS Code extension** — nothing to change. It shows what the server sends.
- **Playground, package manager** — no change.

## Teaching

Nothing. No program changes, so there is nothing to teach and nothing to document
in the language reference beyond the fact that diagnostics now carry positions.

## References

- `compiler/src/typechecker.rs` — the 52 sites, all passing `0, 0`
- `compiler/src/ast.rs` — `Expr`, `Stmt` and `Pattern` with no position on any node
- `compiler/src/lexer.rs` — `line` and `column` already tracked, and `token_start`
  does not exist yet
- `compiler/src/parser.rs` — `advance`, and the `peek_ahead` clone that keeps
  lookahead from moving the real position
- `lsp/tests/differential.rs` — the standing dependency, and its own exit condition
- `docs/ROADMAP.md` — item 7, "Type errors carry no line number"
