# 🚀 ASTRIXA Examples - Quick Start

The recommended entry point is now a single, focused workflow: secure and auditable AI-assisted transaction approval.

---

## ✅ Primary Example: ai_transaction_approval.ax

**What it shows:** A compact approval workflow that combines simple scoring logic with an explicit approve/reject decision.

**Validation:** This primary example is covered by the compiler regression suite to ensure the approval flow continues to work as the project evolves.

**Source code:**
```astrixa
fn analyze_reason(reason_code) {
  if reason_code == 1 {
    return 90
  }
  return 40
}

fn should_approve(score) {
  if score > 75 {
    return true
  }
  return false
}

fn main {
  let reason_code = 1
  let score = analyze_reason(reason_code)
  let approved = should_approve(score)

  print("Transaction reason code: 1")
  print("Approval score: 90")

  if approved {
    print("Decision: APPROVE")
  } else {
    print("Decision: REJECT")
  }
}
```

**Run it:**
```bash
cd /workspaces/astrixa-lang
./compiler/target/release/astrixa examples/ai_transaction_approval.ax
```

**Expected output:**
```text
Transaction reason code: 1
Approval score: 90
Decision: APPROVE
```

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