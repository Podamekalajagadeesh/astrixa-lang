# Astrixa Implementation Plan

## Objective

Translate the mission-first strategy into a practical roadmap that helps Astrixa move from broad vision to focused execution.

## Guiding Principle

Every implementation step should answer one question: does this improve the project’s ability to solve a real developer problem better than existing tools?

## Phase 1 — Clarify the Problem

### Goals
- Identify the most valuable problem Astrixa should solve first.
- Validate whether the current language and runtime direction are the right solution.

### Actions
- Review existing examples, docs, and language features for the clearest user value.
- Compare Astrixa’s current positioning against real developer pain points in AI, web, and secure distributed systems.
- Write a concise problem statement that explains who Astrixa serves and why it matters.

### Deliverables
- A one-paragraph problem statement.
- A short list of the top 3 pain points Astrixa should target.

### Phase 1 Output

**Problem statement:** Developers building AI-enabled Web3 applications are forced to stitch together multiple languages, runtimes, and trust models just to create secure, auditable, and portable logic. Astrixa should make that path simpler by giving them a single language and runtime for building dependable AI-assisted workflows.

**Primary use case:** Secure AI-assisted transaction approvals for Web3 applications. This use case is focused, relevant, and well aligned with Astrixa’s existing strengths in AI, Web3, and WebAssembly.

## Phase 2 — Strengthen the Core Experience

### Goals
- Improve the developer experience around the most promising use case.
- Make the approval workflow easy to understand and try.

### Actions
- Improve the getting-started flow and examples.
- Refine the AI-assisted transaction approval example so it clearly demonstrates the intended problem.
- Make the CLI and runtime outputs more intuitive for first-time users.
- Keep the example small enough to be readable, but realistic enough to feel meaningful.

### Deliverables
- A polished beginner experience.
- At least one example aligned to the chosen problem.

## Phase 3 — Validate with Real Usage

### Goals
- Move beyond theoretical positioning by testing the experience with real workflows.

### Actions
- Add a small set of end-to-end tests around the core workflow.
- Gather feedback from running the example and CLI flow.
- Refine the language and docs based on friction points.

### Deliverables
- A documented validation loop.
- A small but meaningful test suite for the primary workflow.

### Validation loop (current)

1. Run `./scripts/validate_example.sh` (or `npm run validate:example`).
2. Script compiles `examples/ai_transaction_approval.ax`, checks both decision branches in WAT, runs via `runtime/run.js`, verifies expected approve output.
3. Script verifies counterfactual (`reason_code=2` -> `40`/`REJECT`) and classifier-driven rejection (`ASTRIXA_AI_MOCK_CLASSIFY=suspicious`) in both `run.js` and `run_secure.js`.
4. CI runs the same script in the runtime job (`.github/workflows/ci.yml`).

## Phase 4 — Decide What to Build Next

### Goals
- Avoid feature creep and keep the roadmap grounded in real needs.

### Actions
- Review the current roadmap and cut or defer features that do not clearly support the chosen mission.
- Focus upcoming work on the smallest set of capabilities that materially improve the core experience.
- Keep the project architecture aligned with the problem statement.

### Deliverables
- A narrowed roadmap for the next milestone.
- A list of deferred features that do not support the mission yet.

## Astrixcoin Track (Planned, Not Started)

User-stated direction: build an ETH-like blockchain ("Astrixcoin") using Astrixa. This is separate from the current approval-workflow validation phase and requires contract/chain foundations first. See [ASTRIXCOIN_ROADMAP.md](ASTRIXCOIN_ROADMAP.md) for phased prerequisites (contract semantics/types, deterministic execution/gas, state transition, devnet/node).

## Immediate Next Steps

### Milestone Checklist

1. Finalize the problem statement and keep it visible in the main docs.
2. Keep the transaction-approval workflow as the primary example and entry point.
3. Improve the setup and example instructions so a new user can run the workflow quickly.
4. Add a small regression-style validation around the example to prevent drift.
5. Review the roadmap regularly and defer anything that does not directly support this focus.
6. Revisit the example after each iteration and simplify it if it becomes too abstract.

### Validation Checklist

- Rebuild the compiler and run the transaction-approval example after meaningful changes.
- Confirm that the example still produces the expected approval output.
- Keep the example and its documentation in sync whenever the workflow changes.
