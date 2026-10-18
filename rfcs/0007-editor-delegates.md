# RFC 0007: The Editor Stops Guessing and the Compiler Speaks

- **Start Date:** 2026-09-29
- **Author:** Jagadeesh
- **Status:** Implemented
- **Tracking Issue:** none

## Summary

Give the language server a run-time dependency on the compiler and use it as the
authority on whether a program is valid and where the mistake is. The editor
keeps the checks the compiler does not have — style advice, a division by zero, an
explanation of why an ambient name is tempting — and drops the ones that duplicate
it, sometimes with a better message.

This reverses a deliberate, documented choice. `lsp/Cargo.toml` keeps the compiler
out of the server on purpose, and the reason it gave has now expired.

## Motivation

The language server does not use the compiler. `lsp/src/diagnostics.rs` is 452
lines that re-implement, textually, a fraction of what the type checker does, and
`lsp/tests/differential.rs` exists to measure how far the two drift apart.

The reason for the separation is written down in the manifest:

> `lsp/` deliberately does not depend on the compiler at run time: its analysis is
> textual, and that is a real limitation rather than a design preference, so making
> it a hard dependency would be hiding the thing worth measuring.

**That reason has expired.** The limitation was that there was nowhere to put a
squiggle. Every type error pushed a literal `0, 0` and the AST had no position on
any node, so a delegating check could have produced a diagnostic but not a
location. RFC 0006 fixed that: all 53 sites read a real span, `compiler/tests/
error_positions.rs` pins the positions, and the differential test has grown the
one-sided location check it promised.

So the editor is now free to delegate, and does not. The cost of that is concrete
and measured:

**The editor cannot see most type errors.** A program with a genuine type mistake
the editor's textual rules do not happen to cover gets *no* squiggle — the user
sees a clean file and finds out at `astrixa build`. The differential test has been
asserting this gap is real by testing around it rather than closing it.

**Two checks are now strict duplicates, and the compiler's is better.**

| Editor | Compiler |
|---|---|
| `Cannot mix strings and numbers. Convert one to match the other` | `cannot add Int and String (both operands must be Int or both must be String)` |
| `ai.classify() takes one argument. For a model, use ai.generate() or ai.embed()` | `'ai.classify' expects 1 argument, got 2` |

Both sit on a line the editor found by splitting text. Both would be reported at
a real position once delegated.

**And the duplication is not harmless, it is a hazard.** An editor check that
duplicates a compiler rule is a rule that can *disagree* with the compiler, in the
one direction a user pays for: a false positive teaches them to ignore squiggles.
`lsp/tests/differential.rs` exists because four such bugs were found this way — the
editor highlighting `fn main {` as an error, recommending `ai.infer(ai.model(...))`,
treating a quote in a trailing comment as a type error, and treating `msg` as
defined.

## Guide-level Explanation

A user with a type error in front of them.

**Before.** The editor reports what its text rules happen to recognise, at a
position found by splitting a line of text. The rules are: a literal `" + "` with
a quote on one side, a literal `" / 0"`, a literal `" var "`, a literal
`": string"`, a literal `"ai.classify("`, and a dotted `msg.`, `tx.` or `chain.`.
Anything else produces nothing at all.

```astrixa
fn main {
    let count = 42
    let flag = count == "text"
    println(flag)
}
```

No squiggle anywhere. This program has none of the six literals. The user runs the
build and is told `TypeError in totals.ax:3` — `'==' requires two Int, Bool or
text operands, got Int and String`.

**After.** The squiggle is on line 3, from the compiler, with the compiler's
message, and it appears while the program is being typed rather than at build time.

Where the editor explains better, it still does:

```astrixa
fn main {
    var count = 42
    println(count)
}
```

The compiler says `'var' is not declared`, which is true and unhelpful. The editor
says `Use 'let' instead of 'var' in ASTRIXA`, and that is the one the user sees —
the compiler's version of the same line is suppressed rather than shown alongside.

## Reference-level Explanation

### The dependency

`astrixa` moves from `[dev-dependencies]` to `[dependencies]` in `lsp/Cargo.toml`.

**This is nearly free, and worth stating plainly because "add a dependency" sounds
expensive.** The compiler has no run-time dependencies at all on non-wasm targets —
its `[dependencies]` section is empty, with a comment saying `toml`, `sha256`,
`dirs` and `walkdir` were removed for exactly that reason. So the server gains no
new transitive dependencies, and the only cost is the compiler's own code in the
binary.

It is a `cdylib`/`rlib` pair, and the `rlib` is what the tests already link in dev.
The playground's `wasm32` build is a separate target and does not include `lsp/`,
so it is unaffected.

### The layering

Two layers, and the rule for which is which:

**The compiler is authoritative on verdict and position.** Whether the program is
valid, and where. It has a real parser, a real scope analysis and now real spans.
Nothing in the editor can improve on it, only restate it.

**The editor is authoritative on explanation and advice.** What the compiler's
message does not say: that `var` is spelled `let` here, that a 60-line function is
worth splitting, that `msg` is not merely undeclared but *designed and not built*,
and that dividing by zero will trap at run time rather than fail to compile.

The editor stops being a second opinion and becomes an explainer. That is a smaller
claim than "a checker", it is the claim the remaining code can actually support,
and it is checkable.

### Combining them

Given the compiler's diagnostics and the editor's own, in this order:

1. **If the compiler says the program is valid, drop every editor ERROR.** A
   compiler-clean program has no errors in it, and an editor error on one is a
   false positive — the one direction that teaches a user to ignore squiggles.
   Editor HINTs survive, because a hint about a valid program is advice rather
   than a claim, and the ambient and style checks are hints by design.
2. **For each editor ERROR, suppress the compiler's diagnostic on the same line.**
   One diagnostic per line, carrying the better wording. This is why the layer above
   can be a *replacement* rather than a doubling.
3. **Add the compiler's remaining diagnostics.** These are the type errors the
   editor could not see, and they are the point of the whole RFC.
4. **Keep every editor HINT unconditionally.**

The verdict is the only thing taken from the compiler, never its message text. That
matters: the messages do not correspond one-to-one — the compiler reports a *type*
error for `var`, the editor a *syntax* one — so matching them by text would need a
translation table that is wrong the first time either side rewords. Matching on
"the compiler also has something on this line" needs no correspondence at all.

### Per-check decisions

| Check | Lines | Decision | Why |
|---|---|---|---|
| `check_syntax` | 137 | **Gated, kept** | Better wording than the compiler on most inputs, so it earns its place as an overlay. Gated by rule 1. |
| ambient `msg`/`tx`/`chain` hint | 24 | **Kept** | The compiler says "not declared". This says *designed but not implemented*, which is the useful half and cannot be inferred from the verdict. |
| `+` mixed types error | 30 | **Deleted** | Strict duplicate; the compiler's message is more precise and its position is real. |
| `ai.classify` arity error | 28 | **Downgraded to a HINT** | The arity claim is the compiler's — it reports `'ai.classify' expects 1 argument, got 2`. But the message also offered an *alternative*: "for a model, use ai.generate() or ai.embed()", which the compiler has no opinion about. Deleting the check wholesale lost that, and a test caught it. The severity is what makes a text rule fail safe: a miscount on a call split across two lines now costs a missing suggestion rather than a wrong error. |
| `/ 0` warning | 11 | **Kept** | **The compiler does not catch this.** `let b = a / 0` type-checks and traps at run time. Deleting it would lose a real warning. |
| `check_best_practices` | 62 | **Kept unchanged** | Long functions and naming. The compiler has no style opinions and should not. |

The two deletions are 58 lines. The RFC does not promise a line count reduction in
`diagnostics.rs`, because the 137 gated lines are the ones worth keeping, and
claiming a smaller file would be claiming a worse editor.

### Two of the editor's three better messages were dead code

The argument above is that the editor explains several things better than the
compiler, and implementing it found that **two of those three could not fire.**

`Use 'let' instead of 'var' in ASTRIXA` was guarded by a literal `" var "` search,
which needs a space *before* the `var`. It therefore matched `let y = 1 var z = 2`
and not `var count = 42` — the only way anyone writes `var`, and not a mistake
anyone makes. The message existed for years and could not fire on the thing it was
written for.

`Unclosed string literal. Missing closing quote` was correct code, and it turned
out to be suppressed by the *first* version of rule 1, which was written
backwards: it kept editor errors when the program was valid and dropped them when
it was invalid — exactly the two cases reversed. The bug is recorded because a
one-character change in a `retain` predicate is invisible to every test that does
not check the interaction, and the existing suite did not.

So RFC 0007's premise needed checking rather than assuming, and the layer it
describes is now load-bearing in a way it was not: the editor's `var` rule works,
and its wording survives. `lsp/tests/differential.rs` has a test for the second and
a test for the third, because "delegation is a floor, not a replacement" is a
claim that fails silently.

### The one place the editor is right and the compiler is wrong

```astrixa
fn main() {
    println("unclosed)
}
```

The compiler says `Expected '}' to close the function body`. The editor says
`Unclosed string literal. Missing closing quote`. The compiler's message is
actively misleading: nothing is wrong with the brace, and a user who trusted it
would go looking for a missing `}` that is not missing.

This is why rule 1 is a rule about the *verdict* and not about agreement. Both
agree the program does not compile; the editor's message is the useful one; rule 2
keeps the editor's and drops the compiler's. A design that suppressed editor
diagnostics wherever the compiler's *message* differed would have deleted the
better of the two.

**It also names a compiler bug.** "Unclosed string literal" should be what the
parser says, and RFC 0007 does not fix it — that is a separate change, because the
lexer reports a string that runs to end-of-input as if it were terminated, and
fixing it means the lexer distinguishing the two cases. Recorded rather than
silently benefited from.

## Drawbacks

**The server no longer runs without the compiler.** A packaging change: the LSP
binary grows by the compiler, and anyone building the server standalone now builds
the compiler too. That is the cost of a correct answer rather than a second
opinion, and it was the arrangement the manifest comment chose against.

**Rule 2 can hide a compiler diagnostic the user would rather see.** If the editor
has *any* ERROR on a line, the compiler's message for that line is suppressed. The
editor's rules are narrower than the compiler's, so a line can carry two distinct
problems and only one is shown. The alternative — showing both — puts two
squiggles on one line with overlapping ranges, which is worse to read than one
good message. Recorded as a known loss rather than assumed away.

**Gating `check_syntax` on a compile means the editor now compiles the program on
every keystroke.** It already did not, deliberately: a full parse and type check
per keystroke is the reason an LSP usually has a debounce and an incremental mode,
and neither exists here. This RFC does not add them, and does not make it worse —
the compile is in-process and the corpus programs are small — but a large file will
notice. A debounce belongs with the migration if it turns out to matter.

**Two checks become *more* visible in a way that is new.** Every type error in
every open file becomes a squiggle, including in files that were previously quiet
because the editor did not understand them. For a user mid-project on a
work-in-progress module, that is more red than before. It is also the truth, and
the truth is the reason for the change.

## Alternatives

### Alternative 1: Keep the server independent, and grow its textual analysis

The status quo. Extend `diagnostics.rs` to cover more of what the compiler does.

*Pros:* no dependency, no binary growth, no architecture change.
*Cons:* every rule added is a rule that can disagree with the compiler, and the
repository has already collected four such bugs. It also cannot reach a type error
at all without reimplementing type inference over text, which is the thing that
produced the four bugs in the first place.

Rejected. It optimises for a property — independence — that was valued only
because delegation was impossible, and that is no longer true.

### Alternative 2: A shared crate both depend on

Extract the diagnostics into a third crate, so the compiler and the editor
compromise rather than one deferring to the other.

*Pros:* neither owns the rules; a third party could depend on the crate alone.
*Cons:* it has to be a dependency of both, so the LSP gains the compiler's code
anyway by a longer route. And it requires the compiler to take a dependency on
something that knows about `lsp-types`, which is a worse coupling than the one
being proposed.

Rejected. The problem is a direction of authority, not a shared library.

### Alternative 3: The compiler emits LSP-shaped diagnostics

Add an output mode to the compiler that produces `lsp_types::Diagnostic` directly.

*Pros:* one implementation, and the compiler owns the whole story.
*Cons:* `lsp-types` becomes a dependency of the compiler, including in the browser
playground's `wasm32` build, for the benefit of an editor. The compiler would
grow a type it has no use for, in a build that cannot use it.

Rejected. Inverting it costs the editor its explanatory messages too, since the
compiler has none.

### Alternative 4: Delegate only the checks the compiler is strictly better at

Keep every editor check, and *additionally* surface compiler diagnostics, with no
suppression in either direction.

*Pros:* the smallest change. Nothing is ever hidden, and the user sees both.
*Cons:* a user writing `var x = 1` gets two squiggles on one line saying
different things about the same token, from two sources that both claim to be
right about it. This is the version that optimises for the implementer's comfort
rather than the reader's.

Rejected, but it is the fallback if rule 2 is judged too aggressive — deleting rule
2 leaves a working, if noisier, editor.

### Alternative 5: Do this without an RFC

`RFC_PROCESS.md` lists "tooling improvements (LSP, build tools)" as not requiring
one.

That reading was available and was set aside, for the same reason RFC 0006 was
written. This changes a dependency the manifest comment calls deliberate, changes
every diagnostic a user sees in an editor, and deletes checks. None of that is a
refactor, whatever the process document says about refactoring.

## Prior Art

- `rust-analyzer` parses and type-checks in the editor process and shares the
  compiler's crates directly. The dependency is the design, not a compromise.
- `gopls` and `pyright` both treat the real compiler's diagnostics as the base
  layer and add their own on top. Neither attempts to out-parse the compiler.
- This repository's own `lsp/tests/differential.rs` is the measurement that made
  the option space visible, and it stays either way.

## Unresolved Questions

**Should the editor's syntax overlay be matched by line, or by span overlap?**
Line, as proposed. A span comparison would be stricter and would need the editor's
character offsets to be right, which they are computed from `str::find` on a
trimmed line and so are approximate when a line has leading whitespace. A stricter
match on approximate offsets would drop useful messages for no gain. If the
overlay's character positions are tightened later, revisit.

**What about a program the compiler cannot parse at all?** The compiler's verdict
is "invalid" with a parse error, and the editor's syntax overlay is exactly the
thing that describes a beginner's mistake most clearly. Rules 1 and 2 both work
without special-casing it, which is a point in their favour.

**Should the ambient `msg`/`tx`/`chain` hint become an ERROR?** No — the compiler
calls it a name error, and this is a hint, so promoting it would create a
disagreement the layering is designed to prevent. Noted because it is the one place
where the editor's severity and the compiler's differ, deliberately.

## Implementation Plan

1. Move `astrixa` to `[dependencies]` in `lsp/Cargo.toml`, and rewrite the manifest
   comment — leaving the old justification in place next to the thing that
   invalidated it would be worse than deleting it.
2. A function that runs the compiler and converts `CompileError` to
   `lsp_types::Diagnostic`, with the base conversion documented: LSP `Position` is
   0-based and `CompileError` is 1-based, so both are decremented.
3. Apply the four rules in `analyse`.
4. Delete the `+` mixed-types and `ai.classify` arity checks.
5. Leave `check_syntax`, the ambient hint, `/ 0` and `check_best_practices` alone.
6. The differential test, bidirectionally.

## Acceptance criteria

The check that has been impossible, and is the reason for the RFC:

**For every program in `tests/`, the editor and the compiler agree on whether an
error exists, and on which line it is.** Both directions:

- a program the compiler accepts produces no editor ERROR
- a program the compiler rejects produces an editor ERROR, and on a line the
  compiler also named

The second half is the new one. `lsp/tests/differential.rs` has asserted the first
since it existed and has explicitly documented that it cannot do the second, in a
comment quoting this limitation as the reason the whole arrangement exists. The
comment goes when the test does.

And a check that the layering did not cost the editor its voice:

**A program the editor explains better still gets the editor's wording.** `var`
rather than `'var' is not declared`. Delegation is a floor, not a replacement, and
a test that only counted diagnostics would not notice losing it.

## Backwards Compatibility

No source change and no change to a compiled program.

Editor diagnostics change: type errors the editor could not see now appear, two
duplicate checks disappear, and one line carries one message rather than two.
Nothing outside an editor is affected.

## Security Considerations

None. Both layers are already trusted: the compiler runs in the server process and
the textual rules are being deleted, not added.

Worth one note: the server now runs the compiler on every keystroke over whatever
is in the buffer, so a very large file is a very large parse. That is a
availability question rather than a safety one, and the mitigation — a debounce —
is named in the drawbacks rather than assumed unnecessary.

## Performance Considerations

An in-process parse and type check per keystroke, over a file that this repository's
programs are far smaller than. No measurement is offered and none is claimed; the
corpus programs compile in single-digit milliseconds, which is the only evidence
available and it is not evidence about a large file.

The `pos`-based spans added 16 bytes per AST node, and the tree is already
allocated per node, so the parse allocates somewhat more. No figure is offered for
this either.

## Tooling Impact

- **Language server** — the subject of this RFC.
- **VS Code extension** — nothing to change. It renders what the server sends, and
  the extension is the only consumer.
- **Compiler** — one new consumer of `CompileError`, and one new diagnostic
  recorded in the ROADMAP: the unclosed-string message, which this RFC notes and
  does not fix.
- **CLI, playground, package manager** — no change.

## Teaching

Nothing about the language changes. The one thing worth a sentence in the
contributor docs is the layering rule, because it is the kind of thing that
invites "I'll just add a check" — and the answer is that a new check is either
something the compiler does not say, or it is a bug waiting to happen.

## References

- `lsp/Cargo.toml` — the dependency comment this RFC supersedes
- `lsp/src/diagnostics.rs` — 452 lines, the subject of the per-check table
- `lsp/tests/differential.rs` — the measurement, and the comment naming this
  limitation as the reason for the arrangement
- `rfcs/0006-source-spans.md` — the positions this RFC uses
- `compiler/tests/error_positions.rs` — the spans, pinned
- `docs/ROADMAP.md` — item 7
