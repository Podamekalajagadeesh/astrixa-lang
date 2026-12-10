# Decision Brief — RFC 0012: Should `exit(...)` Be Treated as Non-Returning?

- **Companion to:** `rfcs/0012-exit-control-flow-semantics.md` (Status: **Draft**)
- **Date prepared:** 2026-10-19
- **Prepared for:** the Core Team / BDFL (see *Authority* below)
- **Purpose:** present one decision to the documented decision-making authority.
  This brief decides nothing. RFC 0012 remains a Draft; no option is chosen here.

## Authority

Per `rfcs/RFC_PROCESS.md:431-434` ("**Only Core Team Can** — Accept/Reject"),
only the Core Team can accept or reject an RFC. Per `docs/GOVERNANCE.md:19-22`,
Phase 1 governance is a BDFL model in which the **Core Team Lead** holds "final
decisions on language design" and "RFC approval/rejection". No individual is
named in the repository for that role, and none is invented here. This brief
**proposes — and does not require —** that the BDFL consult the Security Lead
(because the behavioural clause bears on the secure runtime) and the Compiler
Lead (because the analysis change is compiler-side); that consultation is
advisory input only, not delegated approval authority
(`docs/GOVERNANCE.md:56-63` lists the role titles but assigns no such decision
authority to them).

## 1. Decision required

**May Astrixa's language contract promise that `exit(code)` cannot return, or
does it specify only the host interface (the signature)?**

Today the compiler treats `exit` as an ordinary `void` host call
(`compiler/src/stdlib.rs:323-328`), emits a bare `call $exit` with no
`unreachable` after it (`compiler/src/codegen/wasm.rs:748-750`), and gives it no
return-path credit (`compiler/src/typechecker.rs:1368-1379`). So a function like
`fn f(c: int) -> int { if c { exit(0) } else { return 1 } }` is rejected. The
question is whether that should change — and changing it requires deciding how
much about host *behaviour* the language is allowed to promise.

RFC 0011 §7 (Open table, `rfcs/0011-control-flow-semantics.md:1255`) parked this
exact question: "An `unreachable` after `exit` in codegen … **Now unblocked** —
`exit` is in `CORE`; a follow-up RFC or decision can give the call an
`unreachable` and revisit the return-path credit." RFC 0012 is that follow-up.

## 2. Option A — Keep `exit` as an ordinary call

No return-path credit, no compiler-generated `unreachable`, no IR/codegen change.
This is the current behaviour and RFC 0011 §1.3's binding decision
(`rfcs/0011-control-flow-semantics.md:393`: "`exit(...)` | **no** — plain call,
no `unreachable` after it"). Trade-off: `exit` cannot satisfy a declared
function's "every path returns" rule, which surprises readers, and the compiler's
model ("`exit` returns") contradicts every host's actual behaviour. A companion
improvement (RFC 0012, Alternative 1) would add a diagnostic that names `exit`
and the two fixes, without changing semantics.

## 3. Option B — Explicit non-returning `exit` semantics

Add `IRInstr::Exit` (beside `Panic`, `compiler/src/ir.rs:84`), lower the `exit`
builtin to it (`compiler/src/lowering.rs:815`), emit `call $exit; unreachable`
in a new codegen arm (`compiler/src/codegen/wasm.rs:779-785` is the `panic`
precedent), and credit `Exit` in `statement_returns` (`compiler/src/typechecker.rs:1309`,
beside `StmtKind::Panic(_) => true`). This is the shape `panic` already uses, and
it is what would make the rejected `if/exit/else/return` program compile. The
trade-off is that the language would now *promise* `exit` does not return, and a
host whose `exit` returns would trap instead of continuing.

## 4. Observable consequences

| Host outcome | Source | Under Option A | Under Option B |
|---|---|---|---|
| **Terminates the process** (`run.js`, CLI runner, granted secure) | `runtime/run.js:233`, `astrixa-cli/src/commands/run.rs:192`, `runtime/run_secure.js:372` | process ends with the code; nothing after the call runs | identical — the `unreachable` is never reached |
| **Throws / denies** (secure runtime, denied) | `runtime/run_secure.js:88-94` | `SecurityError` thrown inside the import; program ends with exit code 1 | identical — the throw happens before control returns to Wasm, so the `unreachable` is never reached |
| **Throws** (playground) | `playground/index.html:272` | module stops via a thrown `Error`; no process to exit in a browser | identical |
| **Returns normally** (hypothetical host; none exists) | — | module continues to the next statement | module hits `unreachable` and **traps** |

The last row is the entire observable difference and the entire risk. Every host
in this repository stops the module by ending the process or throwing, so Option
B would be a no-op on all of them; it only changes behaviour on a host that lets
the module continue — which the `CORE` signature (`(param i32)`, no result) does
not forbid.

## 5. Security

The secure runtime gates `exit` on a capability: `exit` first calls
`securityContext.require(Capabilities.PROCESS_EXIT)` (`runtime/run_secure.js:372`),
and if the capability is not granted, `require` **throws** `SecurityError`
(`runtime/run_secure.js:88-94`). The denial therefore happens *inside the host
import*, before any Wasm instruction after the call runs. Option B's
`unreachable` is emitted *after* the call, so it is never reached on the denied
path: a denied `exit` still surfaces as a `SecurityError` with exit code 1, not as
a trap. Option B does not weaken, bypass, or alter the capability model, and it is
not itself a security mechanism — the `unreachable` enforces a control-flow
claim, not a policy. Any implementation must be checked against the denied path
and must keep it throwing (RFC 0012, *Security Considerations*).

## 6. Testing

The needed regression test must separate a **compiler-generated trap** from a
**host-generated trap**. The current wasmi stub is unsuitable for this on its own:
its `exit` import records the code and then returns `Err(wasmi::Error)` — i.e. the
stub itself traps (`compiler/tests/host_abi.rs:451-452`) — so "the module trapped"
proves nothing about codegen. The discriminating test needs a test-only host whose
`exit` **returns normally (`Ok`)**, drives the `if/exit/else/return` shape, and
then asserts the outcome:

- **Option A:** the program is rejected at compile time (no module to run); if a
  variant without the return-path obligation runs, it completes normally with the
  recorded code and no trap.
- **Option B:** the program is accepted, and because the host returns `Ok`, any
  subsequent trap is attributable to the compiler-emitted `unreachable`, not the
  stub.

The harness already tracks `exit_code` (`compiler/tests/host_abi.rs:336`) and
exposes a `(output, exit_code)` accessor (`:562`); what is missing is a returning
`exit` variant and an assertion that distinguishes trap from normal completion.
Both are test-harness additions, not production-runtime changes. Under Option A
the exact expected runtime outcome is contingent on the unresolved questions in
§8. (Not implemented — this is a design task.)

## 7. Rollback and migration

RFC 0012's plan (§ *Implementation Plan*, *Unresolved Questions* Q7) sequences any
Option B implementation as one commit per compiler layer and reverts in reverse
order — test/analysis → codegen → lowering → IR — so that codegen's `unreachable`
and the analysis's credit are always added and removed together, never leaving a
commit where the compiler promises non-returning but emits a plain call (or the
reverse). The behavioural ABI clause, if adopted, lands **with** the codegen
change forward and is reverted **after** it backward, so there is never a window
where the ABI documents "`exit` does not return" while codegen still emits a plain
`call $exit`. Code rollback (restoring behaviour) is kept separate from decision
rollback (reverting a status line), so a decision can be undone editorially
without leaving the compiler in a partially applied semantic state. Under
Option A there is nothing to roll back beyond the optional diagnostic.

## 8. Recommendation

RFC 0012 supports a **recommendation, not a decision**: if the authority is
willing to let the language promise host *behaviour* — that `exit` must not
return — then **Option B (preferably with the explicit ABI behavioural clause,
Alternative 2)** is the coherent choice, because it makes the compiler's model
match every host that exists today and matches `panic`'s precedent. If the
authority holds that the language may promise only host *signatures*, then
**Option A plus the improved diagnostic (Alternative 1)** is the honest choice.
This brief does not choose between them. The authority must resolve:

1. **May the language contract promise host behaviour, or only host signatures?**
   (Decides Option B vs Option A.)
2. **Is the `CORE` ABI allowed an explicit behavioural clause** ("`exit` must not
   return") backed by a `host_abi.rs` test, or is it purely a signature contract?
   (Decides whether Alternative 2 is expressible.)
3. **Must `host_abi.rs` gain a test asserting no `CORE` host returns from `exit`**
   before any codegen change ships, to avoid an unenforced compiler promise?

## 9. Approval record

*Leave blank. No approval, owner identity, or consensus is asserted here.*

- **Decision:** ☐ Accept (Option A) ☐ Accept (Option B / Alt. 2) ☐ Reject ☐ Defer ☐ Revise
- **Rationale:**
- **Deciding authority (role):**
- **Date:**
- **Conditions / follow-ups:**
- **Signature / reference:**

---

*This brief is a companion to RFC 0012, which remains **Draft**. Neither option has
been chosen. References: RFC 0011 §1.3 (`rfcs/0011-control-flow-semantics.md:393`),
§5.1 (`:1037`), §7 (`:1255`); RFC 0012 §§ Current Behavior, Reference-level
Explanation, Security Considerations, Implementation Plan, Unresolved Questions.*
