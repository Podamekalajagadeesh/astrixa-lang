# RFC 0008: Let a Function Say What It Returns

- **Start Date:** 2026-09-29
- **Author:** Jagadeesh
- **Status:** Implemented
- **Tracking Issue:** none

## Summary

Add `-> type` to a function declaration, and check the body against it:
`fn add(a: int, b: int) -> int { return a + b }`.

This is one grammar production, and it is the *first* error in 13 of the 15 `.ax`
files in this repository that do not compile.

**What it does not do, stated here because the obvious reading of the motivation
below is wrong:** it unblocks one file. `examples/math-package` compiles. Every
other file carrying an annotation is also missing something else — `export type`,
`fn Name::method()`, a tuple return, a `?:` — and stripping the annotations from all
of them leaves **zero** that compile. See "What this does not unblock".

## Motivation

A parameter may be annotated (`name: type`) and a return may not. The asymmetry is
not a design decision anywhere: `Param.ty` is an `Option<Type>` the parser fills
in, and `StmtKind::Function.return_type` is set to `Type::Void` and never
overwritten by the parser at all. The type *system* has types; the syntax for
naming one in return position was never written.

**What it was blocking, before this RFC.** Counted across the repository:

| File | Annotations |
|---|---|
| `stdlib/web.ax` | 63 |
| `stdlib/async.ax` | 31 |
| `stdlib/json.ax` | 28 |
| `stdlib/ai.ax` | 28 |
| `stdlib/net.ax` | 27 |
| `stdlib/web3.ax` | 23 |
| `stdlib/crypto.ax` | 16 |
| `stdlib/fs.ax` | 15 |
| `examples/math-package/src/index.ax` | 12 |
| `stdlib/io.ax` | 10 |
| `examples/wip/smart_contract_token.ax` | 10 |
| `examples/ai-tools-package/src/index.ax` | 5 |
| `examples/wip/defi_portfolio_demo.ax` | 4 |

Nine of the eleven files in `stdlib/` did not parse, which `docs/STATUS_REFERENCE.md`
records as a limitation of the *module system* and this repository has quoted
backwards for several revisions. It was not a module-system limitation. It was this
missing production, reporting itself as `function 'Server' has no body` — a message
that is about neither `Server` nor the arrow.

**What this does not unblock.** One file. Measured rather than assumed, and the
measurement contradicts the reading the table above invites:

- 270 annotations exist, across 13 files.
- **21** of them are in files the parser accepts once the annotation is removed.
- Stripping the annotations from all 13 files leaves **zero** that compile.

The rest are blocked by features this RFC does not touch: `export type X { }`
(`ai.ax`, `io.ax`, `net.ax`, `json.ax`), `fn Server::new()` with no associated
functions (`web.ax`, `web3.ax`), `-> (string, string)` with no tuples
(`crypto.ax`), and one each in `fs.ax` and `async.ax`.

So the honest account of the value is:

1. **`examples/math-package` compiles.** One of two example packages, and the
   first of them to build.
2. **The error messages are now true.** `function 'X' has no body` for a function
   that has a body and an arrow is a message that sends a reader to the wrong
   line. Thirteen files now report the thing that is actually wrong with them.
3. **The footgun is gone for good.** The `i32.const 0; return` failure cannot recur
   through this syntax, because the syntax is read rather than skipped.
4. **A function can state its contract**, which nothing in the language could do
   before, and which is what 270 lines of documentation were written assuming.

That is a real but modest return, and an earlier draft of this RFC claimed nine
stdlib files. The claim was made by counting annotations and reading the first
error, which is not the same as counting what a change unblocks.

**And it caused the worst bug this repository has had.** `wat_validity.rs` carries
a twenty-line comment about it:

> They used to pass this test... The parser read the parameters, found `->` where
> it expected `{`, and fell back to an empty body. The unconsumed `->` and the
> whole block after it were then skipped as unrecognised top-level tokens. The
> result was a module where every one of those functions compiled to `i32.const 0;
> return` - twelve of them in `math-package` - which validated, exported, and
> returned zero for every argument.

Two example packages built cleanly and every function in them returned zero. The
repair was to make the parser *reject* the annotation rather than to *support* it,
which was right — a missing body cannot be defaulted — but it left the syntax
missing with a scar where the feature should have been.

**It is also the most-requested thing in the documentation.** Every one of those
files was written by someone reading a language where this was legal, which is the
strongest available evidence that it should be.

## Guide-level Explanation

**Before.** The annotation is a syntax error, and a misleading one:

```astrixa
fn add(a: int, b: int) -> int {
    return a + b
}
```

```
SyntaxError in math.ax:3
function 'add' has no body
help: a function's return type cannot be written: parameters take `name: type`,
      but there is no `-> type`. Delete the annotation and the body follows the
      parameters
```

The message is at least explicit about what to do. But the advice is to delete the
annotation, and the annotation was in the file because the author was told to write
it.

**After.**

```astrixa
fn add(a: int, b: int) -> int {
    return a + b
}
```

compiles, and the annotation is **checked**:

```astrixa
fn add(a: int, b: int) -> int {
    return "the sum is " + a
}
```

```
TypeError in math.ax:3
'add' is declared to return Int but returns String
```

And a declared return with no `return` in the body is an error too, rather than a
function that silently returns zero:

```astrixa
fn double(n: int) -> int {
    let doubled = n * 2
}
```

```
TypeError in math.ax:3
'add' is declared to return Int but its body never returns a value
```

That last one is the behaviour worth having. It is the same class as the
`i32.const 0; return` bug, caught at the declaration instead of in review.

## Reference-level Explanation

### Syntax

```
fn-declaration := 'fn' IDENT '(' params ')' return-annotation? block
return-annotation := '->' type-name
type-name := 'int' | 'float' | 'bool' | 'string' | 'array' | record-name
```

The arrow is lexed as `Token::Minus` followed by `Token::Greater`, since the lexer
has no `->` token and adding one would collide with `=>` for match arms. Parsing
accepts the two-token form; it is the only two-token operator in the grammar and the
`help` text on a malformed one says so.

**`->` requires a type name.** `fn f() -> { }` is an error, because an arrow with
nothing after it is a typo rather than an intent.

### The representation, and why not `Type::Void`

`StmtKind::Function.return_type` becomes `Option<Type>`, with `None` meaning *not
annotated, infer from the body*.

The alternative is to keep `Type::Void` and treat it as "not annotated", which is
what the field holds today and needs no change to any of the 30 read sites. It is
rejected, and the reason is specific rather than aesthetic: `void` is not a type
name the language has, so no program can write `-> void` today — but the day it
gains one, "no annotation" and "declared to return nothing" become the same value,
and a function that returns nothing would stop being checked. That is a trap laid
for whoever adds `void`, and it would be laid silently.

`Option<Type>` costs 30 mechanical edits: the parser writes it, the type checker
reads and writes it, lowering passes it through, and the loader clones it. It also
makes the inference path explicit at the call site rather than by comparison against
a magic value.

### Checking

`collect_return_types_in_body` already walks every `return` in a body — through
`if`, `while`, `try`/`catch` and `match` — and already reports inconsistent types
within a body. The annotation is checked against that collection:

- **No annotation** (`None`): today's behaviour exactly. The first return type wins,
  inconsistency is an error, no returns means `Void`.
- **Annotated, body returns nothing:** an error naming the declared type.
- **Annotated, every return is the declared type:** fine.
- **Annotated, a return disagrees:** an error naming both, on the line of the
  offending `return`.
- **Annotated `Type::Unknown` in the body:** not an error, consistent with how every
  other rule in the checker treats `Unknown` — it means "this operand was already
  reported".

**A function that panics on one path and returns on another is accepted.** The
checker has no notion of unreachability, and inventing one is a different change
with a different cost. Recorded rather than assumed.

### `if` and `match` are not expressions

Worth stating because it bounds what "the body returns" means. `let x = if c { 1 }
else { 2 }` is a syntax error — `if` and `match` are statements, not expressions —
so the only way a value leaves a function is a `return` statement, and the
annotation is checked against exactly the set of `return`s. A language that later
gives `if` a value would need `if` to participate in return-type inference, which
is a strictly larger piece of work than this.

### Interaction with module functions

`qualified_imported_calls` rewrites the whole expression tree and `qualify_stmt`
rebuilds every statement, carrying `stmt.span`. `return_type` is a `Type` on the
`StmtKind::Function` variant and is cloned through both, so the annotation survives
import resolution unchanged. This is the pass that was hardest to keep spans
through during RFC 0006, and the same care applies.

## Drawbacks

**An annotation is a second place the return type is written.** The body says what
it returns and the declaration says what it returns, and they can disagree. That is
the price of the annotation being checked rather than advisory, and it is the same
trade `name: type` on a parameter already makes. The alternative — advisory — means
`-> int` on a function returning a string compiles, and the annotation is a comment
that lies.

**A wrong annotation in a 271-site codebase is 271 possible new errors.** Nothing in
this repository has been written against checked return annotations, so the first
build of `stdlib/web.ax` may well report disagreements that are the annotation being
wrong rather than the body. That is information rather than noise — but it means
this change surfaces work rather than finishing it, and the honest expectation is
that the stdlib files need editing afterwards, not just this commit.

**`Type::Unknown` propagation means a body with a pre-existing error is not
checked.** `fn f() -> int { return zzz + 1 }` reports `'zzz' is not declared` and
nothing about the return type, because the arithmetic arm returns `Unknown`. That is
deliberate and consistent with the rest of the checker — a second error about a
value already reported is the cascade problem RFC 0007's grouping addresses from
the other direction — but it means a checked annotation is checked only as far as
the rest of the checker is confident.

## Alternatives

### Alternative 1: Advisory annotations — parse and ignore

Accept `-> type`, store it, and never compare it to the body.

*Pros:* trivially implementable, cannot produce a new error, and it is the smallest
change that unblocks the 271 files.
*Cons:* the annotation is a comment. A function declared `-> int` returning a
string compiles and is wrong, and the reader is misled — the exact failure the
repository spent RFC 0004 on records and RFC 0007 on the editor, where a
component claimed something untrue about the language. A declared type that is not
enforced is worse than no declared type, because it is read as a guarantee.

Rejected. This is the same error as the editor recommending `ai.infer`, and the
argument against it has been made twice already.

### Alternative 2: `Type::Void` as the "unannotated" sentinel

Keep the field as `Type` and use `Void` for both "no annotation" and "returns
nothing".

*Pros:* no change to any of the 30 read sites; the field already holds `Void`.
*Cons:* `void` is not currently a writable type name, so this works today and
breaks the day it is added, silently: a function declared `-> void` would become
indistinguishable from an unannotated one and stop being checked. A trap laid for a
future change by an unrelated one.

Rejected. `Option<Type>` is 30 mechanical edits and has no expiry date.

### Alternative 3: Default type parameters, `fn f<T>(...) -> T`

Generic return types, inferring where the annotation is omitted.

*Pros:* a natural way to write the stdlib's `web.ax`, which is mostly untyped data
flow.
*Cons:* generics are a large change — parameter types are all `Int` today and widen
to `Array` by inspecting call sites — and it does not address the 271 annotations,
which are concrete. This would be a language redesign presented as a syntax fix.

Rejected. The ROADMAP lists generics as absent; this is not where they start.

### Alternative 4: Fix the 271 files instead

Delete the annotations, or rewrite the files around their absence.

*Pros:* no language change at all, and the stdlib files would then be honest about
what the language is.
*Cons:* it deletes the record of intent. Those files are design sketches, and
`-> string` on a web handler is the *right* annotation for the language they are
describing. Deleting them because the language is behind makes the sketches worse
documents and the language no better. The README's contract example is marked
aspirational precisely so it can describe a target — the same reasoning applies
here, and this alternative throws it away.

Rejected, though it is the one a smaller project would reasonably choose.

### Alternative 5: Do this without an RFC

`RFC_PROCESS.md` requires an RFC for new syntax. This is new syntax.

Not applicable.

## Prior Art

- Every statically typed language with explicit returns: Rust, Go, TypeScript,
  Kotlin. In all of them the annotation is checked, and in all of them omitting it
  is permitted where inference can be had. The design here is the same.
- `rustc` reports a return-type mismatch with both types and the line of the
  offending `return`, which is what the checker does.
- This repository's `Param.ty: Option<Type>` is the model, already in the AST and
  already handled by `resolve_record_refs` for a record named in a parameter. The
  return position is the same problem one field over.

## Unresolved Questions

**Should a function with a declared return and no `return` be an error?** Proposed:
yes, and it is the more valuable half of the change, because it is the declaration
form of the `i32.const 0; return` bug. The alternative — inferring `Void` and
letting the call site be wrong — is what happens today for a body with no `return`,
and the corpus's `test_step43_arithmetic.ax` is on the uncompilable list partly
because a function with no body compiled to a zero-returning one. Not resolved for
certain; the risk is refusing code that a reader considers obviously correct, and
"obviously it returns via a `panic`" is a real case.

**What about `void`?** Not proposed. `-> void` is not writable until `void` is a type
name, and the `Option<Type>` representation means adding it later is a one-line
change to `known_type_names` plus a check. Declaring it now would be a type-system
change bundled into a syntax change.

**Does a module's `export`ed function need the same check?** It goes through
`check_stmt` like any other, so yes, automatically. Recorded because "exports are
checked" is a claim a reader might otherwise take on trust.

## Implementation Plan

1. `return_type: Option<Type>` on `StmtKind::Function`, and the 30 read sites.
2. `Token::Minus` + `Token::Greater` after the parameter list in `parse_function`,
   with a `help` naming both the arrow and the type name.
3. Check the annotation against `collect_return_types_in_body`'s result, in the
   function arm, next to the existing consistency check.
4. Tests, then the re-triage: `KNOWN_UNCOMPILABLE_EXAMPLES`, the corpus table, and
   the "9 of 11 stdlib files" figure in three documents.

## Acceptance criteria

- `fn f(a: int) -> int { return a }` compiles.
- The same function returning a string is an error naming both types, on the line
  of the `return`.
- A declared return with no `return` in the body is an error.
- **No file fails to parse *because of* a return annotation.** Not "every
  annotated file compiles" — that is false, and thirteen files do not compile for
  other reasons. The claim this makes is narrower and is the one that was true all
  along: the `->` production reads a type name, and nothing else about the
  annotation is missing.
- `compiler/tests/return_annotations.rs` asserts this structurally: it counts
  annotations by *parsing* rather than by grepping, and three text counts were wrong
  before that. `grep -E 'fn .*-> '` gives 271 and misses `pub fn`, because
  `stdlib/fs.ax` contains Rust and a `.ax` file is not required to be ASTRIXA.
  Every `->` in every `.ax` file is 337, the extra 66 being prose in trailing
  comments (`// Mapping: address -> balance`) and match arms. Counting `->` on
  lines beginning `fn` is 270 and misses a declaration written across lines. The
  test parses and counts `return_type.is_some()` instead, which is also the
  strongest form of the claim: a file that parses is a file whose annotations the
  parser read.
- **A declared return type is checked**, so the feature is not a comment. And a
  mismatch is reported at the offending `return` rather than at the declaration,
  because a function with one wrong return out of six is a different problem from
  one where all six are wrong.
- A return annotation survives `import` resolution unchanged.

## Backwards Compatibility

Additive, and compatible in the strict sense: no program that compiles today stops
compiling, because no program can write the annotation today.

`Type::Void` no longer appears as the `return_type` field's value, which is a
breaking change to any external code reading that field. Nothing outside this
repository does.

## Security Considerations

None. A return type is a check on a value the checker has already type-checked, and
the WebAssembly function signature is `() -> i32` either way — the annotation
changes what is *rejected*, not what is emitted.

Worth one note: this makes a *new class* of program fail to compile, so it is a
denial-of-service consideration for a build service that recompiles untrusted
source. It is the same consideration as any added type rule, and this repository is
not a build service.

## Performance Considerations

None. The check is a comparison over a `Vec<Type>` that is already built, once per
function declaration. No codegen change: the emitted signature is `() -> i32`
regardless.

## Tooling Impact

- **Language server** — nothing to change. It reports what the compiler reports, and
  a new error class is a new message.
- **VS Code extension** — nothing to change. The grammar highlights `->` as an
  operator and would now be highlighting something real, which
  `compiler/tests/vscode_grammar.rs` checks against the lexer's operator list.
- **CLI** — nothing to change.
- **Playground, package manager** — no change.

## Teaching

Worth one sentence in the language reference: the annotation is checked, and a
function that declares a return must return one. Not because it needs explaining,
but because `Param.ty` being optional and checked while a return was previously
impossible is the kind of asymmetry a reader has to be told about.

## References

- `compiler/src/parser.rs` — `parse_function`, where `return_type` is hardcoded to
  `Type::Void`, and the comment explaining why a missing body is now an error
- `compiler/src/typechecker.rs` — `collect_return_types_in_body` and the existing
  consistency check this extends
- `compiler/src/ast.rs` — `Param.ty: Option<Type>`, the model
- `compiler/tests/wat_validity.rs` — the `i32.const 0; return` incident
- `docs/ROADMAP.md` — item 2, and the "9 of 11 stdlib files" figure in three
  documents that this changes
