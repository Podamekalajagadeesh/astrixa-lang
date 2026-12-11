# 🚀 ASTRIXA Examples - Quick Start

The recommended entry point is now a single, focused workflow: secure and auditable AI-assisted transaction approval.

---

## ✅ Primary Example: ai_transaction_approval.ax

**What it shows:** A compact approval workflow that combines simple scoring logic, a verdict from the AI classifier, and an explicit approve/reject decision.

**Validation:** This primary example is covered by the compiler regression suite to ensure the approval flow continues to work as the project evolves. One of those tests re-runs the example with a different `reason_code` and requires the reported score and decision to change with it, so the example cannot quietly drift back into printing hardcoded values. Another re-runs it with a different classifier verdict and requires the score and decision to change with that instead — which is what makes the word "AI-assisted" in the title mean something.

**Source code:**
```astrixa
fn analyze_reason(reason_code) {
  if reason_code == 1 {
    return 90
  }
  return 40
}

fn apply_classifier_verdict(score, flagged) {
  if flagged == 0 {
    return score
  }
  return score - 30
}

fn should_approve(score) {
  if score > 75 {
    return true
  }
  return false
}

fn main {
  let reason_code = 1

  let assessment = ai.classify("routine payroll transfer to a known payee")

  let flagged = 0
  if assessment != "positive" {
    flagged = 1
  }

  let base_score = analyze_reason(reason_code)
  let score = apply_classifier_verdict(base_score, flagged)
  let approved = should_approve(score)

  println("Workflow: AI-assisted transaction approval")
  print("Transaction reason code: ")
  println(reason_code)
  print("AI risk assessment: ")
  println(assessment)
  print("Approval score: ")
  println(score)

  if approved {
    println("Decision: APPROVE")
  } else {
    println("Decision: REJECT")
  }
}
```

Note that `reason_code`, `assessment` and `score` are printed as values, not as
text written into the `print` call. The numbers you see are the ones the program
computed.

The classifier's verdict is compared against a string literal with `!=`.
`ai.classify` hands back a string the host wrote, which is a single pointer, so
the compiler asks the host how long it is before comparing the bytes. The
verdict is reduced to a `0`/`1` flag in `main` because this language's user
functions take integer parameters only.

**Run it:**
```bash
./scripts/run_primary_example.sh
```

**Validate it (compile + runtime + counterfactual + classifier checks):**
```bash
./scripts/validate_example.sh
```

**Expected output:**
```text
Workflow: AI-assisted transaction approval
Transaction reason code: 1
AI risk assessment: positive
Approval score: 90
Decision: APPROVE
```

Set `reason_code` to `2` and the same program reports score `40` and
`Decision: REJECT`, because `analyze_reason` only special-cases `1`.

`AI risk assessment` is the verdict the runtime's classifier returned, and the
score follows it: any verdict other than `positive` costs 30 points, which is
enough to turn a reason code that would otherwise approve into `REJECT`. The
program compares the verdict against a string literal with `!=`; because the
verdict is a string the host returned, the compiler asks the host for its length
before comparing the bytes.

---

## 📌 Why This Example Matters

This example is the clearest first proof point for Astrixa’s direction:
- it demonstrates a real workflow pattern
- it keeps the logic readable and auditable
- it highlights how a simple approval flow can be expressed in one place

---

## 📚 More Information

- **Primary examples guide:** [../examples/README.md](../examples/README.md)
- **Language intro:** [intro.md](intro.md)
- **Mission strategy:** [STRATEGY.md](STRATEGY.md)
- **Implementation plan:** [IMPLEMENTATION_PLAN.md](IMPLEMENTATION_PLAN.md)
- **Project guide:** [../README.md](../README.md)

---

The approval example is now the recommended starting point for new users and contributors.\n