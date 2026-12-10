# RFC 0012: Should `exit(...)` Be Treated as Non-Returning?

- **Start Date:** 2026-10-19
- **Author:** Jagadeesh
- **Status:** Draft
- **Tracking Issue:** none
- **Depends on:** RFC 0011 §1.3 (all-path return analysis), §5.1 (`exit` in `CORE`), §7 (Open row: "An `unreachable` after `exit` in codegen")

> **This is a Draft.** It proposes and evaluates; it decides nothing. RFC 0011's
> decisions about `exit` are **binding** until a decision in *this* document is
> accepted. Today that means `exit` is an ordinary call, earns no return-path
> credit, and has no `unreachable` after it — and nothing in this Draft changes
> that. §7 of RFC 0011 explicitly parked this question as Open, noting the CORE
> change "was sequenced to precede" it and that "a follow-up RFC or decision can
> give the call an `unreachable` and revisit the return-path credit." This is
> that follow-up RFC.

> **Status: Draft (design review 2026-10-19; made decision-ready 2026-10-19).**
> The design is not yet ready for an explicit decision, because the decisive
> question — whether the language may promise host *behaviour*, not just host
> *signatures* (Unresolved Questions 1–2) — requires an owner who has not acted.
> This revision makes the remaining blockers *actionable* without deciding them:
> the owner for Q1–Q2 is identified by role (Q8: the BDFL, per
> `docs/GOVERNANCE.md:19` — proposed, not required, to consult the Security and
> Compiler Leads; no individual
> is named in the repository, and none is invented here); the discriminating
> test is fully specified, including what it asserts under each option and how it
> attributes a trap to codegen rather than the host stub (Q6); and a concrete,
> layered rollback plan is recorded, separating code rollback from decision
> rollback (Q7). Both options and their trade-offs remain open. RFC 0011's
> decisions stand unchanged. Accepting either option now would still be a rushed
> decision of the kind this process exists to prevent.

## Summary

Astrixa's `exit(code)` ends the program with a status code. The compiler currently
treats it as an ordinary `void` host call: it lowers to `call $exit` with **no**
`unreachable` after it, and the all-path return analysis gives it **no** credit.
The practical consequence is that a declared function cannot use `exit` to satisfy
its return-path obligation:

```astrixa
fn f(c: int) -> int {
  if c {
    exit(0)      // rejected: this arm does not "return"
  } else {
    return 1
  }
}
```

This RFC asks one question: **should the compiler instead treat `exit` as a
guaranteed non-returning operation**, the way it already treats `panic`?

The answer is not obvious, because it is not a compiler question at heart. `panic`
is safe to treat as non-returning because codegen emits `call $panic; unreachable`,
so *whatever the host does* — abort, print, or return — the Wasm `unreachable`
fires and control genuinely cannot continue. `exit` has no such instruction. The
guarantee therefore depends entirely on whether each host's `exit` implementation
terminates the module. This RFC establishes, from the code, that **no current host
returns normally from `exit`** — they all stop the module by ending the process or
by throwing — but that this is a property of the *hosts today*, not a property the
*language* guarantees.

> **Attribution (RFC 0011, binding).** "`panic` is safe to treat as non-returning"
> is not this RFC's own claim; it is the decision RFC 0011 records at §1.3/§5.1 —
> crediting `panic` only when its host aborts was explicitly *Rejected*, and `panic`
> earns its return-path credit from the unconditional `unreachable` in codegen,
> not from any host behaviour. This RFC adopts that established guarantee as
> background; it re-opens only the parallel question for `exit`.

Two options are evaluated:

- **Option A — Preserve current semantics.** `exit` stays an ordinary call; no
  `unreachable`; no return-path credit. Zero risk, zero change, and the
  conservative reading of "a host's `exit` might return."
- **Option B — Treat `exit` as non-returning.** Give the compiler an explicit
  representation (`IRInstr::Exit`), emit `call $exit; unreachable`, and credit
  `exit` in the all-path analysis. This makes `exit` behave like `panic` for
  control-flow purposes, and makes code after an unconditional `exit` provably
  unreachable at the Wasm level.

The RFC does **not** choose. It lays out the consequences — including the one that
matters most: under Option B, a host whose `exit` returns normally would trap
instead of continuing, which is an observable change to the host contract. That is
a decision for a future Accepted status, made with the host owners, not a
simplification to adopt silently.

## Motivation

### The problem, stated precisely

`exit` is the only construct in the language that a reader expects to end the
program but that the compiler does not *treat* as ending the program. Everything
else that cannot be followed is handled:

| Construct | Compiler treatment | Why it is sound |
|---|---|---|
| `return` | credit | it *is* a return |
| `panic(...)` | credit | `call $panic; unreachable` — control cannot continue at the Wasm level |
| `exit(...)` | **no credit** | plain `call $exit`; at the Wasm level the call returns and the fabricated `0` is reachable |

The asymmetry is deliberate and documented (RFC 0011 §1.3), but it is surprising.
A programmer writing `fn main() -> int { exit(1) }` — or the `if/else` shape above
— reasonably expects "the program ends here" to count. Today it does not, and the
rejection message ("not every path returns") does not mention `exit` at all, so the
fix a reader reaches for (add a `return`) is the *wrong* fix for a function whose
only intent was to end.

### Why this was deferred, and why it is ripe now

RFC 0011 considered crediting `exit` and rejected it, for a reason that was about
sequencing, not principle:

> *Credit `exit`.* Would need an `unreachable` after the call in codegen, matching
> `panic`. **Rejected for now**: it changes the host ABI's observable behaviour (a
> host whose `exit` returns would now trap) and is discussed in §5.

§5.1 then settled the prerequisite — `exit` joined the `CORE` host ABI so that the
CLI runner and playground provide it — and §7 recorded the follow-up as an explicit
Open item, "Now unblocked." This RFC is the follow-up. It does not assume its own
answer.

### What makes this hard

The difficulty is that "does `exit` return?" is not a property of the Wasm module.
It is a property of the host function the module imports. The module emits a call;
what happens next is the host's business. So the question "should `exit` be
non-returning?" is really the question "**may the language promise something about
host behaviour, and if so, what happens to a host that breaks the promise?**"

## Current Behavior

Every claim below is read from the code as it stands on `479669f`, and each names
the file and line.

### 1. `exit` is an ordinary `void` builtin

`compiler/src/stdlib.rs:323-328` registers `exit` with `return_type: "void"` and
`param_count: 1`, in `StdlibCategory::Core`. There is no marker distinguishing it
from any other void host call.

### 2. There is no `Exit` instruction in the IR

`compiler/src/ir.rs:84` defines `Panic` — "Panic - abort execution with error" —
as a dedicated `IRInstr` variant. **There is no `Exit` variant.** `exit` reaches
codegen as an ordinary `CallStd("exit")` (see §3).

### 3. Lowering maps `exit` to a plain call

`compiler/src/lowering.rs:815` emits `IRInstr::CallStd(name)` for a stdlib host
call. `exit` takes this path like `print`, `len`, or any other builtin. Contrast
`panic`, which lowering maps to the dedicated `IRInstr::Panic`
(`compiler/src/lowering.rs:518-523`).

### 4. Codegen emits `unreachable` after `panic` but not after `exit`

This is the whole difference, in two adjacent match arms of
`compiler/src/codegen/wasm.rs`:

```rust
// IRInstr::CallStd (lines 748-750) — exit lands here
IRInstr::CallStd(func_name) => {
    body.push_str(&format!("    call ${}\n", func_name));
}

// IRInstr::Panic (lines 779-785) — panic lands here
IRInstr::Panic => {
    body.push_str("    call $panic\n");
    // Panic never returns, but WASM requires unreachable after a call that doesn't return
    body.push_str("    unreachable\n");
}
```

`exit` emits only `call $exit`. At the Wasm level the call returns normally and
the fabricated `0` that lowering appends to a declared function remains reachable.

### 5. Return-path analysis gives `exit` no credit

`compiler/src/typechecker.rs:1364-1372`, in `statement_returns`:

```rust
// `panic` is the one statement that is not a transfer and still
// cannot be followed by anything: codegen emits the call and then
// `unreachable`, so whatever the host's `panic` does — print and
// abort, or return — the trap fires and control leaves the
// function. This is not extended to `exit`, whose host import has
// no `unreachable` after it: at the Wasm level the call returns
// normally and the fabricated `0` is reachable, so `exit` earns no
// credit.
StmtKind::Panic(_) => true,
```

`exit` falls through to the catch-all `_ => false` at
`compiler/src/typechecker.rs:1379`. The comment is explicit that the `panic` rule
is *not* extended to `exit`, and *why*: the `unreachable` is what earns the credit.

### 6. The behaviour is pinned by a test

`compiler/tests/return_paths_execution.rs:261-271`, `exit_earns_no_credit`:

```rust
fn exit_earns_no_credit() {
    let source = "fn f(c: int) -> int {\n  if c {\n    exit(0)\n  } else {\n    return 1\n  }\n}\n...";
    let message = rejection(source);
    assert!(message.contains("not every path"),
        "exit is a host call that returns, not a guarantee: {message}");
}
```

The `if/exit`/`else`/`return` shape is **rejected**. This is the test that Option B
would deliberately invert.

### 7. What each host's `exit` actually does — none returns normally

This is the empirical heart of the question. All four `CORE` hosts provide
`env.exit`; here is what each does when called:

| Host | Source | On a granted `exit(code)` | Returns to the module? |
|---|---|---|---|
| `runtime/run.js` | `runtime/run.js:233-236` | `console.log(...)` then `process.exit(code)` | **No** — process ends |
| `runtime/run_secure.js` (granted) | `runtime/run_secure.js:372-376` | `require(PROCESS_EXIT)` passes, then `process.exit(code)` | **No** — process ends |
| `runtime/run_secure.js` (denied) | `runtime/run_secure.js:88-94` | `require()` **throws** `SecurityError("Operation denied: process.exit")` | **No** — throws |
| CLI runner (`astrixa run`) | `astrixa-cli/src/commands/run.rs:192-195` | `console.log(...)` then `process.exit(code)` | **No** — process ends |
| Playground (browser) | `playground/index.html:272-276` | logs, then **throws** `Error` tagged `astrixaExit` | **No** — throws |
| `host_abi.rs` wasmi stub | `compiler/tests/host_abi.rs:442-452` | records the code, then returns `Err(wasmi::Error)` — a **trap** | **No** — traps |

**No current host returns normally from `exit`.** The Node-family hosts end the
process; the secure runtime's denial path and the playground *throw*; the wasmi
test harness *traps*. This is a real, checkable fact and it is the strongest
argument for Option B: today, adding `unreachable` after `call $exit` would change
nothing observable on any host in this repository, because no host reaches the
next instruction.

**But note what this fact does *not* say.** It does not say a host *cannot* return.
A host is a JavaScript function the module imports; nothing stops a future host —
or an embedder reusing the import object — from registering
`exit: (code) => { lastCode = code; }` and letting the module continue. The
`CORE` ABI fixes the *signature* (`(param i32)`, no result); it says nothing about
whether the call returns. So the fact is "no host returns today," not "no host can
return," and Option B's safety rests on the former, not the latter.

## Guide-level Explanation

What a programmer should understand, whichever way this is decided.

**Today (current semantics, binding):** `exit(code)` ends the program with status
`code`. For *control-flow* purposes the compiler treats it as an ordinary call
that happens to end the world: a function declared `-> int` cannot rely on `exit`
to satisfy "every path returns," and code written after an `exit` is treated as
reachable. If you need a declared function to end, the compiler wants a `return`
(or a `panic`, which it *does* trust).

**Under Option B:** `exit(code)` would end the program *and* the compiler would
believe it. `fn f(c: int) -> int { if c { exit(0) } else { return 1 } }` would be
accepted, and `exit(1)` as the last statement of a `-> int` function would satisfy
the return-path rule. Code after an unconditional `exit` would be recognised as
unreachable. The trade is that the language would now *promise* `exit` does not
return — and a host that let the module continue would trap rather than continue.

**The one thing to hold onto:** "the program ends here" is currently a *host*
promise, not a *language* promise. Option B converts it into a language promise.
Whether that conversion is safe is exactly what this RFC leaves open.

## Reference-level Explanation

### The representation question (Option B)

If `exit` becomes non-returning, the RFC's preferred shape mirrors `panic` exactly,
because that is the one construct the analysis already trusts:

1. **Add `IRInstr::Exit`** to `compiler/src/ir.rs` (beside `Panic` at line 84).
   Lowering (`compiler/src/lowering.rs:815`) routes the `exit` builtin to it
   instead of `CallStd`.
2. **Emit `call $exit; unreachable`** in `compiler/src/codegen/wasm.rs`, in a new
   arm adjacent to `Panic` (lines 779-785). The `unreachable` is what makes the
   claim true at the Wasm level regardless of host behaviour — the same reason
   `panic` gets one.
3. **Credit `Exit` in `statement_returns`** (`compiler/src/typechecker.rs:1309`),
   adding `StmtKind`-level recognition beside `StmtKind::Panic(_) => true`. This
   is the change that makes the `if/exit`/`else`/`return` shape compile.

The reason to prefer a dedicated `IRInstr::Exit` over a flag on `CallStd` is
consistency: `panic` already established the pattern that "a stdlib call that does
not return" is its own IR instruction with its own codegen arm, and the
return-path analysis keys off the IR-level distinction. Scattering a
`if name == "exit"` special case through codegen and lowering would be the fragile
version of the same idea.

### What happens if a host's `exit` returns

This is the crux, and it differs by host:

- **Node-family hosts (`run.js`, `run_secure.js` granted, CLI runner):** the host
  calls `process.exit`, so the module never resumes. Adding `unreachable` is
  invisible — the instruction after `call $exit` is never reached.
- **Secure runtime, denied:** the host throws `SecurityError` before any Wasm
  resumes. The `unreachable` is likewise never reached. **Option B changes nothing
  about the security policy** — a denied `exit` still surfaces as a denial, with
  exit code 1, not as a trap, because the throw happens inside the host function
  and propagates as a host exception, not as a Wasm trap from the `unreachable`.
- **Playground:** the host throws; the `unreachable` is never reached.
- **A host that *returns* (none exists today):** under Option B the module would
  hit `unreachable` and **trap**, instead of continuing to the next statement.
  Under current semantics it would continue. **This is the observable difference
  and the entire risk of Option B.**

So the honest summary is: Option B is a no-op on every host in this repository and
a behaviour change on a host nobody has written. Whether that is "safe" depends on
whether the language is allowed to constrain hosts that do not exist yet.

### Single contract vs per-host contracts

The question of whether host-specific behaviour needs separate contracts has two
defensible answers:

- **Single language-level contract (Option B's premise).** The language says "`exit`
  does not return," every host must honour it, and a host that returns is
  *misbehaving* — the trap is the correct punishment for a contract violation, not
  an accident. This is simple, matches `panic`, and keeps the compiler
  host-agnostic. Its cost is that it silently narrows the host ABI: the `CORE`
  signature is unchanged, but the *behavioural* contract gains a clause that
  existing ABI tests (`host_abi.rs`) do not assert.
- **Per-host contracts (the conservative reading).** The language promises only
  what every host actually does, and since "returns or not" is genuinely a host
  choice, the compiler must not assume it. This keeps the ABI honest but leaves
  `exit` unable to satisfy control flow, which is the status quo this RFC is
  questioning.

A middle path exists and is worth naming: adopt Option B's *compiler* behaviour but
add an explicit **ABI behavioural clause** to the `CORE` definition stating that
`exit` must not return, so the promise is written down where hosts are specified
rather than implied by codegen. That clause would need a test in `host_abi.rs`
asserting it, and it would be a (small) host-ABI documentation change that this
Draft does not make.

### Observable difference: termination vs denial vs return

Three distinct things can happen when a program calls `exit`. Conflating them is
the main way to get this decision wrong, so they are separated here:

1. **Process termination** (`run.js`, granted secure, CLI): the process ends with
   the requested code. No Wasm resumes. `unreachable` is moot.
2. **Policy denial** (secure runtime, default): the host throws `SecurityError`;
   the program ends with exit code 1, not the requested code. This is a *host*
   outcome, happens *before* control returns to Wasm, and is unaffected by whether
   codegen emits `unreachable`. **Option B must not be read as weakening or
   bypassing this** — the denial is thrown inside the import, so the `unreachable`
   is never reached.
3. **A host that returns** (hypothetical): under current semantics the module
   continues; under Option B it traps. This is the only case where the two options
   differ, and it is the case that makes the decision non-trivial.

The trap that Option B would introduce is *not* a security mechanism and must not
be described as one. It is a consistency enforcement: it makes the compiler's
belief ("this does not return") true in the emitted module, at the cost of turning
a returning host into a trap rather than a continuation.

## Drawbacks

### Of Option A (preserve current semantics)

- `exit` cannot satisfy a declared function's return-path rule, which surprises
  readers and has no good diagnostic today — the rejection talks about "paths,"
  not about `exit`.
- The compiler's model ("`exit` returns") contradicts every host's behaviour and
  the plain meaning of the builtin, which is a small, permanent wart.
- Code after an unconditional `exit` is treated as reachable, so the analysis is
  strictly more conservative than reality.

### Of Option B (treat `exit` as non-returning)

- **It changes the host contract.** A host whose `exit` returns would trap instead
  of continuing. No such host exists in this repository, but the ABI's signature
  does not forbid one, and this Draft cannot decide that it does.
- It couples a compiler control-flow rule to a host behavioural promise, which is
  a new kind of dependency for this codebase. `panic` avoided it by emitting
  `unreachable` unconditionally; `exit` can only match that if the language is
  willing to make the same unconditional claim.
- It requires touching `ir.rs`, `lowering.rs`, `codegen/wasm.rs`,
  `typechecker.rs`, and inverting `exit_earns_no_credit` — a coordinated change
  across four compiler layers, with the usual risk of an inconsistent intermediate
  state.
- If the language later wants an `exit` that *can* return (a "soft exit," a
  restartable host, a sandbox that traps rather than terminates), Option B forecloses
  it or requires a second builtin.

## Alternatives

### Alternative 1 — Keep current semantics and improve the diagnostic only

Reject the same programs, but say *why*: when a declared function's only
non-returning statement is `exit`, report "`exit` ends the program but does not
count as a return — add an explicit `return`, or use `panic`." This is Option A
plus communication, needs no ABI or codegen change, and cannot trap anyone. It is
the cheapest way to remove the surprise without touching semantics. Rejected as
*the* answer only if the community decides `exit` genuinely *should* count.

### Alternative 2 — Option B, with an explicit ABI behavioural clause

Emit `unreachable`, credit `exit`, **and** amend the `CORE` ABI documentation (plus
a `host_abi.rs` test) to state that `exit` must not return. This converts the
implicit promise into an explicit one and makes a returning host a documented
contract violation rather than a surprise. Preferred over bare Option B if Option B
is chosen, because it addresses the exact gap that makes Option B risky. Its cost
is that it *is* a (documentation-and-test) ABI change, and it still cannot force an
external embedder to comply.

### Alternative 3 — A second builtin, `exit` vs `soft_exit`

Keep `exit` as-is (returning) and add a distinct non-returning `exit` spelling for
programs that want the credit. No existing program changes meaning, and hosts that
can terminate register both. Rejected for now as scope creep: it grows the ABI and
the stdlib to solve a control-flow ergonomics problem that Alternative 1 may solve
more cheaply.

### Alternative 4 — Do nothing at all

Leave the behaviour and the diagnostic as they are. Rejected as insufficient: even
if Option B is declined, the current rejection message actively misleads the
reader whose function ends in `exit`, and some response is warranted.

## Prior Art

- **Wasm itself** has no "does not return" marker for imports; a host function's
  signature says nothing about termination. Languages targeting Wasm that want
  non-returning calls (Rust's `#[noreturn]`, C's `_Noreturn`) attach the property to
  the *call site in the module* and emit `unreachable` (or a trap) after it — which
  is precisely the shape Option B copies from `panic`.
- **`panic` in this repository** is the closest precedent and the model Option B
  follows: a dedicated IR instruction, `call; unreachable` codegen, and
  return-path credit that rests on the `unreachable`, not on the host's behaviour.
- **RFC 0011 §1.3** is the direct predecessor; this RFC is the follow-up it
  named.

## Unresolved Questions

1. **May the language promise host behaviour?** If yes, Option B (ideally as
   Alternative 2) is sound. If no — if `CORE` may only constrain signatures — then
   Option A plus a better diagnostic (Alternative 1) is the honest choice. This is
   the decision this RFC exists to elicit, and it is a decision for the host owners.
2. **Is the `CORE` ABI allowed a *behavioural* clause, or is it purely a signature
   contract?** Determines whether Alternative 2 is even expressible.
3. **Should the `unreachable`-after-`exit` question be answered together with the
   still-open "`panic` terminates differently on four hosts" question (RFC 0011
   §5.2)?** Both are about what the language may promise of host termination; a
   single decision covering both may be cheaper than two.
4. **If Option B is adopted, must `host_abi.rs` gain a test asserting no `CORE`
   host returns from `exit`?** This Draft believes yes — a compiler guarantee with
   no host-side test is the same unenforced assumption the repository already
   criticises elsewhere.
5. **Does the playground's throw-based `exit` need re-examination under either
   option?** It throws rather than terminating, which is already the "does not
   return" shape, but it is a third pattern (neither `process.exit` nor
   `SecurityError`) and may deserve its own note in whichever RFC is accepted.
6. **Can the required tests actually distinguish all four outcomes?** An
   implementation must be able to tell *process termination*, *a host error that
   throws before Wasm resumes* (secure denial, playground), *a Wasm trap from the
   generated `unreachable`*, and *an ordinary host return that continues*. The
   wasmi harness (`host_abi.rs`) already traps from the `exit` stub itself
   (`:452`, `Err(wasmi::Error::new("host process exited"))`), so a test asserting
   "`exit` traps" is **vacuous** under Option B — the stub traps whether or not
   codegen emits `unreachable`. A discriminating test must drive a host whose
   `exit` *returns normally* and assert the module then traps, which no current
   host does.

   **The discriminating test, spelled out.** It needs a *new* wasmi `exit` stub
   that returns `Ok` — i.e. a host that lets the module continue — because that is
   the only shape that separates "the compiler emitted `unreachable`" from "the
   stub trapped". The design is:

   - **The host.** A second `exit` import, registered under a test-only variant,
     whose body records `exit_code` and then **returns `Ok(())`** — no trap, no
     throw. This is exactly the "hypothetical returning host" the RFC describes;
     it does not exist today and is test-local, so it is not a production runtime
     change.
   - **The program.** `fn f(c: int) -> int { if c { exit(0) } else { return 1 } }`
     — the shape `exit_earns_no_credit` pins.
   - **Under Option A (assert this).** The module is *rejected at compile time*
     ("not every path returns"), so there is no module to run. The assertion is
     the compile-time rejection. If instead a variant without the `-> int`
     obligation runs, it *completes normally* with the host's recorded
     `exit_code` and **no trap**, because there is no `unreachable` after
     `call $exit`.
   - **Under Option B (assert this).** The same program is *accepted*, compiles,
     and at run time the returning host's `Ok` is followed immediately by the
     compiler-emitted `unreachable`, so execution **traps**.
   - **How it proves which layer caused it.** The host stub returns `Ok`, so the
     stub is not the source of the trap. The only thing that can trap is the
     instruction the compiler emitted after the call. A trap that occurs when the
     host returns `Ok` is therefore attributable to codegen, not the stub. That
     attribution is the whole point: it is what makes the test non-vacuous, in
     contrast to the current stub, which traps regardless of what codegen emits.
   - **Harness support.** `host_abi.rs` already tracks `exit_code: Option<i32>`
     (`:336`) and exposes `run_under` / the `(output, exit_code)` accessor
     (`:562`), so recording the code is in place. What is **missing** is (a) a
     way to register a *returning* variant of the `exit` import and (b) an
     assertion that the outcome is a *trap* as distinct from a recorded code plus
     normal completion. Both are wasmi-harness additions, not production-runtime
     changes, so the harness *can* support the test without touching any shipped
     host — but it cannot support it today as written.
   - **Dependency on unresolved decisions.** The exact Option A outcome depends on
     Unresolved Questions 1–2. If the language may not promise host behaviour,
     Option A's compile-time rejection is the *only* correct assertion and the
     returning-host runtime path is unreachable-by-design. If it may, a returning
     host is a contract violation and its handling is itself part of the decision.
     So the Option B half of this test is well-defined regardless (trap vs no
     trap), but the Option A half is contingent on Q1–Q2.
7. **What is the rollback story for Option B?** Because the phases touch four
   compiler layers (`ir.rs`, `lowering.rs`, `codegen/wasm.rs`, `typechecker.rs`)
   and invert the pinned `exit_earns_no_credit` test, rollback is not a single
   revert. Two kinds of rollback must be kept apart, and the ordering below
   avoids a partially applied semantic change.

   **Code rollback (if Option B is implemented and must be undone).** The change
   is one commit-per-layer, so each layer can be reverted in reverse order:

   1. *Discriminating regression test + `exit_earns_no_credit` inversion.* Revert
      first: restore the test to assert compile-time rejection and drop the
      returning-host trap assertion. This must go before the compiler layers, or
      the suite would run Option-B tests against reverted code.
   2. *Return-path analysis (`typechecker.rs`).* Remove the `Exit` credit arm,
      restoring `_ => false` as the terminal behaviour for `exit`.
   3. *Codegen (`codegen/wasm.rs`).* Delete the `Exit` arm that emits
      `call $exit; unreachable`, so `exit` falls back to the plain `CallStd`
      emission.
   4. *Lowering (`lowering.rs`).* Route `exit` back to `IRInstr::CallStd`.
   5. *IR (`ir.rs`).* Remove the `IRInstr::Exit` variant last, since steps 3–4
      reference it.

   Reverting in that order (1→5) never leaves codegen emitting an `unreachable`
   for a call the analysis does not credit, nor an `Exit` variant nothing emits.
   The safe invariant at every intermediate commit is *"codegen's `unreachable`
   and the analysis's credit are added and removed together"*, so there is no
   commit where the compiler promises non-returning but emits a plain call (or
   vice-versa).

   **Host-ABI clause ordering.** The behavioural clause (Alternative 2) must land
   **with** the codegen change, never before it — otherwise there is a window
   where the ABI documents "`exit` does not return" but codegen still emits a
   plain `call $exit`, i.e. a documented promise nothing enforces. On rollback the
   clause is reverted **after** step 3, so codegen stops emitting `unreachable`
   only once the document no longer claims it. Ordering the clause and the
   codegen change as a pair (in one commit, or clause-then-codegen forward and
   codegen-then-clause backward) is what prevents the promise/enforcement gap.

   **Decision rollback (separate concern).** Moving the RFC's status from Draft
   to Accepted is an *editorial* act recorded in the status line and a Decision
   comment; it is reversible by the same editorial means and touches no code.
   Code rollback (above) is what actually restores behaviour. The two are
   decoupled on purpose: a decision can be recorded and later found wrong, and
   the code must be removable without having to re-litigate the RFC text. What
   must *not* happen is a partial application — codegen changed but analysis not,
   or the ABI clause documented but not enforced — because that is exactly the
   inconsistent state the sequencing above is written to make unreachable.
8. **Which role owns the "may the language promise host behaviour" boundary?**
   Questions 1–2 are a host-contract decision, not a purely compiler one, so they
   need an owner before they can close. The repository documents *roles*, not
   individuals: `docs/GOVERNANCE.md:19` names the **BDFL (Core Team Lead)** as
   holding "final decisions on language design" and "RFC approval/rejection",
   with sub-roles including Language Design Lead, Compiler Lead and Security
   Lead; there is no `CODEOWNERS` file and no named individual is attached to any
   role. So the honest statement is: **no specific owner is identified from
    repository evidence, and this RFC does not invent one.** The role that must
    make the call is the BDFL (as the language-design final-decision holder, per
    `docs/GOVERNANCE.md:19-22`). This RFC **proposes — and does not require —**
    that the BDFL consult the Security Lead (because the behavioural clause bears
    on the secure runtime) and the Compiler Lead (because the analysis change is
    compiler-side); that consultation is advisory input only, not delegated
    approval authority. Proposing that assignment, and confirming it, is the
    actionable step: it does not require new governance, only that the current
    BDFL own the Questions 1–2 call in an RFC Decision comment. Until that
    happens, Questions 1–2 are open and this RFC cannot reach Accepted.

## Implementation Plan

**No implementation is proposed by this Draft.** The plan below is what *would*
follow an Accepted decision, and is written so the cost is visible before the
decision is made.

### If Option A is accepted

- Phase 1: diagnostic. Add an `exit`-aware message to the "not every path
  returns" path in `compiler/src/typechecker.rs`, naming `exit` and the two fixes.
- Phase 2: one regression test pinning the improved message; keep
  `exit_earns_no_credit` as the behavioural pin.
- No codegen, IR, ABI, or host change. **Effort: small.**

### If Option B (or Alternative 2) is accepted

- Phase 1: IR. Add `IRInstr::Exit` (`compiler/src/ir.rs`), beside `Panic`.
- Phase 2: lowering. Route the `exit` builtin to `IRInstr::Exit`
  (`compiler/src/lowering.rs`).
- Phase 3: codegen. Emit `call $exit; unreachable` in a new arm
  (`compiler/src/codegen/wasm.rs`).
- Phase 4: analysis. Credit `Exit` in `statement_returns`
  (`compiler/src/typechecker.rs`), beside `StmtKind::Panic(_)`.
- Phase 5: tests. Invert `exit_earns_no_credit`; specify and agree the positive
  test cases **before** this implementation lands (see *Unresolved Questions* Q6
  for the one case already specified — the discriminating returning-host test —
  and the gap below); **and** (if Alternative 2) add a `host_abi.rs` assertion
  that no `CORE` host returns from `exit`.
  - **Unresolved gap (do not invent cases here).** This Draft originally referred
    to "the four positive cases in *Proposed Tests* below", but no such section
    exists and the four cases cannot be recovered from this RFC or RFC 0011. The
    only test content written down is Q6's single discriminating test (one
    program shape, asserted under both Option A and Option B). The remaining
    positive cases for Option B — beyond that one shape and the `host_abi.rs`
    assertion — are **not specified**. They must be enumerated and agreed as part
    of implementation, before Phase 5 ships; this Draft does not supply them.
- Phase 6: docs + RFC status. Update RFC 0011 §1.3/§5.1 pointers, `STATUS_REFERENCE`,
  `ROADMAP`, `CHANGELOG`; move this RFC to `Implemented`.
- **Effort: medium**, four compiler layers plus host-ABI documentation. The
  sequencing matters: land the ABI behavioural clause (Phase 5's host test) *with*
  the codegen change, never before it, so there is no window where the compiler
  promises something no host test backs.

## Backwards Compatibility

- **Option A:** none. No program changes meaning.
- **Option B:** no *currently-runnable* program in this repository changes
  observable behaviour, because no host returns from `exit`. What changes is (a)
  a program the compiler *rejects today* becomes accepted (the `if/exit/else/return`
  shape), which is the intent, and (b) a hypothetical returning host would trap
  where it previously continued. The second is the compatibility risk and is the
  reason this is a Draft.

## Security Considerations

- **Option B does not weaken the secure runtime.** A denied `exit` throws
  `SecurityError` inside the host function (`runtime/run_secure.js:88-94`) before
  any Wasm instruction — including the `unreachable` — executes. The denial, and
  the exit code 1 it produces, are unchanged. Any implementation must be checked
  against this, and a test asserting the denied path still yields a `SecurityError`
  (not a trap) is required.
- **Option B is not a security feature.** The `unreachable` enforces a
  *control-flow* claim; it is not a sandbox, a capability check, or a way to stop a
  misbehaving host. It cannot be relied on to contain anything.
- **No host capability is granted or bypassed** by either option. The `CORE` import
  set, signatures, and the secure runtime's capability gating are untouched.

## Performance Considerations

Adding one `unreachable` after `call $exit` has no measurable runtime cost — it is
a trap instruction that, on every current host, is never reached because the host
terminates or throws first. Compile-time cost of the analysis change is one extra
match arm. Neither option has a performance argument attached to it.

## Tooling Impact

- **LSP:** if Option B is adopted, the editor's return-path reasoning (which
  delegates to the compiler) inherits the change with no separate work; if
  Option A's diagnostic (Alternative 1) is adopted, the LSP surfaces the better
  message automatically. No bespoke LSP change is expected under either option.
- **Playground:** unaffected under either option; its `exit` already throws, which
  is the non-returning shape.
- **Host ABI tests:** only Alternative 2 / Option B with a behavioural clause adds
  a `host_abi.rs` assertion.

## Teaching

Whichever option is accepted, `docs/STATUS_REFERENCE.md` and the control-flow
sections of the docs must state the rule in one sentence a reader can hold:
"`exit` ends the program and [does / does not] count as leaving the function for
the all-paths rule." Today's answer is "does not," and the docs should say so
explicitly even under Option A, because the absence of that sentence is what makes
the current rejection surprising.

## References

- RFC 0011 §1.3 — all-path return analysis, and the rejection of crediting `exit`
- RFC 0011 §5.1 — `exit` in `CORE`, and the rejected "`unreachable` after `exit`" alternative
- RFC 0011 §7 — the Open row this RFC answers
- `compiler/src/stdlib.rs:323-328` — `exit` registered as a `void` builtin
- `compiler/src/ir.rs:84` — `IRInstr::Panic`; no `Exit` variant
- `compiler/src/lowering.rs:518-523`, `:815` — `panic` vs `exit` lowering
- `compiler/src/codegen/wasm.rs:748-750`, `:779-785` — `call $exit` vs `call $panic; unreachable`
- `compiler/src/typechecker.rs:1309-1381` — `statement_returns`, and the `exit` exclusion at `:1368-1371`
- `compiler/tests/return_paths_execution.rs:261-271` — `exit_earns_no_credit`
- `runtime/run.js:233-236`, `runtime/run_secure.js:88-94`/`:372-376`,
  `astrixa-cli/src/commands/run.rs:192-195`, `playground/index.html:272-276`,
  `compiler/tests/host_abi.rs:442-452` — the five `exit` host implementations
