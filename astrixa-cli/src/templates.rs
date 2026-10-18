pub struct Template {
    pub name: &'static str,
    pub description: &'static str,
    pub main_content: &'static str,
    pub additional_files: Vec<(&'static str, &'static str)>,
}

pub fn get_template(name: &str) -> Option<Template> {
    match name {
        "default" => Some(default_template()),
        "lib" => Some(library_template()),
        "web3" => Some(web3_template()),
        "ai" => Some(ai_template()),
        _ => None,
    }
}

fn default_template() -> Template {
    Template {
        name: "default",
        description: "Basic ASTRIXA application",
        main_content: r#"// ASTRIXA Hello World

fn main {
    print("Hello, ASTRIXA!")
    print("Welcome to modern programming!")
}
"#,
        additional_files: vec![],
    }
}

fn library_template() -> Template {
    Template {
        name: "lib",
        description: "ASTRIXA library template",
        main_content: r#"// ASTRIXA Library

export fn add(a, b) {
    return a + b
}

export fn multiply(a, b) {
    return a * b
}

export fn power(base, exp) {
    let result = 1
    let i = 0
    while i < exp {
        result = result * base
        i = i + 1
    }
    return result
}
"#,
        additional_files: vec![(
            "README.md",
            r#"# ASTRIXA Library

A reusable ASTRIXA library.

## Usage

```astrixa
import mylib

fn main {
    let sum = mylib.add(10, 20)
    print(sum)
}
```
"#,
        )],
    }
}

fn web3_template() -> Template {
    Template {
        name: "web3",
        description: "Web3/Blockchain application template",
        // This used to `import crypto`, which is not a module: there is no
        // `crypto.ax`, and crypto functions are called bare. A project created
        // from this template failed to build with
        //
        //     ImportError: Module 'crypto' not found in search paths
        //
        // with nothing in the CLI to notice, because the CLI had no tests.
        //
        // `keccak` is kept because it is what a reader expects here, but it is
        // not Keccak-256 - it returns SHA-256 and the runtime says so. It is
        // flagged in the comment below so the next reader is not misled, and
        // `sha256` is the honest name for what is actually computed.
        main_content: r#"// ASTRIXA Web3 Application
//
// `keccak` is NOT Keccak-256: it returns SHA-256, and the runtime prints
// "using SHA256 approximation" when it does. A hash from it will not match a
// chain's. `web3.keccak` is real Keccak-256 when ASTRIXA_WEB3_RPC_URL points at
// a node, and an approximation when one is not configured.

fn main {
  print("🔐 ASTRIXA Web3 App")

  // The literal goes straight into `keccak` rather than into a `let`. A literal
  // used to be a pointer and a length while a variable held one value, so
  // binding one left the pointer on the stack for the next string operation to
  // pick up - and this printed the hash of whatever had been bound before it.
  let hash = keccak("Hello, Blockchain!")

  print("Data hash:")
  print(hash)
}

// Named `transaction_hash`, but nothing is signed: `keccak` is a hash. A real
// signature is `web3.sign`, which needs a node with an unlocked account.
//
// The parameter is annotated because an unannotated one is `int`, and `keccak`
// takes text: with no annotation this was a type error the moment the builtin
// started checking what it is given.
export fn transaction_hash(tx_data: string) {
  let hash = keccak(tx_data)
  return hash
}

// There is deliberately no `same_hash` here, and there used to be: it compared
// two `keccak` results with `==`, which did not type-check, because a builtin
// that returns host memory gave back one pointer while a literal was a
// `(ptr, len)` pair and there was no way to write down which one you held.
// RFC 0009 made text one representation, so that would compile today.
//
// `same_transaction` compares the inputs instead, which is nearly always what
// was meant. Both parameters are annotated because an unannotated one is `int`:
// without that, `a == b` compares two numbers, and for text that means
// comparing addresses rather than characters.
export fn same_transaction(a: string, b: string) {
  return a == b
}
"#,
        additional_files: vec![(
            "README.md",
            r#"# ASTRIXA Web3 Project

Blockchain-adjacent ASTRIXA application.

## What this actually does

- Hashes text with `keccak`, which returns SHA-256 and is **not** Keccak-256.
  The runtime says so when it runs.

## What it does not do

- It does not sign anything. `transaction_hash` computes a hash, and a signature
  is `web3.sign`, which needs a JSON-RPC node.
- It does not verify anything. `web3.verify` cannot be called from ASTRIXA.
- It does not deploy anything. Nothing emits EVM bytecode.

## Reaching a chain

Set `ASTRIXA_WEB3_RPC_URL` and the `web3.*` builtins make real JSON-RPC calls
instead of returning local constants. The runtime prints which mode is running
before the program starts, and a configured provider never falls back to a local
answer.
"#,
        )],
    }
}

fn ai_template() -> Template {
    Template {
        name: "ai",
        description: "AI/ML application template",
        // Two things used to be wrong here, and both stopped the project
        // building:
        //
        // - `main` called `predict` before it was declared. Functions are
        //   registered as they are walked, so a call to one further down the
        //   file is "no function named 'predict' is declared".
        // - `sum = sum + data` added an array to an integer, and `data` was
        //   indexed by nothing, so it was the whole array every iteration.
        //
        //   Both are the sort of thing a template should never contain, because
        //   a template is the first ASTRIXA a user ever reads, and its job is to
        //   show the language working. There were no CLI tests to catch either.
        //
        // The declared functions come first, and the loop indexes the array.
        main_content: r#"// ASTRIXA AI Application
//
// The functions are declared before `main` uses them. A call to a function
// further down the file does not resolve: functions are registered as they are
// walked, so `main` has to come last here.

/// Mean of the first five values, or 0 if there are none.
///
/// A guard rather than a bare division, because there is no exception to throw
/// and no `Option`: a caller passing an empty array would otherwise divide by
/// zero, and the guard is the whole contract.
///
/// The parameter is annotated because an unannotated one is `int`, and `len`
/// takes text or an array — so `len(data)` without it is a type error.
export fn predict(data: array) {
  let sum = 0
  let count = 0

  while count < 5 {
    if count < len(data) {
      sum = sum + data[count]
    }
    count = count + 1
  }

  if count == 0 {
    return 0
  }
  return sum / count
}

/// The mean of a smaller array, which is the honest way to ask the question the
/// fixed-count loop above cannot.
export fn average(data: array) {
  let n = len(data)
  if n == 0 {
    return 0
  }
  let total = 0
  let i = 0
  while i < n {
    total = total + data[i]
    i = i + 1
  }
  return total / n
}

export fn train_model(training_data: array) {
  print("Training model...")
  print(len(training_data))
  print("examples")
  return "model_v1"
}

fn main {
  print("🤖 ASTRIXA AI App")

  let data = [1, 2, 3, 4, 5]
  print("Mean of the first five:")
  print(predict(data))
  print("Mean of all of it:")
  print(average(data))
}
"#,
        additional_files: vec![(
            "README.md",
            r#"# ASTRIXA AI Project

AI/ML application built with ASTRIXA.

## What this actually does

- Averages an array of integers, with a guard for an empty one
- A `train_model` that prints how many examples it was handed and returns a
  string. It does not train anything

There is no machine learning here. The template is a starting point, and the
honest thing for it to show is the language.

## Calling a model instead

`ai.generate`, `ai.embed` and `ai.classify` are real builtins. They return
constants from the runtime unless `ASTRIXA_AI_API_KEY` is set, in which case they
call an OpenAI-compatible endpoint. The runtime prints which answered before the
program runs, and a configured provider never falls back to a local answer.
"#,
        )],
    }
}

pub fn list_templates() -> Vec<Template> {
    vec![
        default_template(),
        library_template(),
        web3_template(),
        ai_template(),
    ]
}

#[cfg(test)]
mod tests {
    use super::{get_template, list_templates};

    /// Every template name, from the same list `list` prints.
    const NAMES: &[&str] = &["default", "lib", "web3", "ai"];

    #[test]
    fn every_template_a_user_can_choose_compiles() {
        // The test this file did not have, and the reason two of the four
        // templates were broken:
        //
        // - `web3` began `import crypto`. There is no `crypto.ax`; crypto
        //   functions are called bare. A project created from it failed with
        //   `ImportError: Module 'crypto' not found in search paths`.
        // - `ai` called `predict` from `main` before declaring it. Functions are
        //   registered as they are walked, so that is
        //   "no function named 'predict' is declared".
        // - `ai` also did `sum = sum + data`, adding an array to an integer.
        //
        // A template is the first ASTRIXA anyone reads, and its whole job is to
        // show the language working. Shipping two that do not build is not a
        // rough edge.
        for name in NAMES {
            let tmpl = get_template(name).unwrap_or_else(|| panic!("{name} should exist"));
            astrixa::pipeline::compile_to_wat(tmpl.main_content, None).unwrap_or_else(|e| {
                panic!(
                    "the `{name}` template does not compile: {e}\n\n--- source ---\n{}",
                    tmpl.main_content
                )
            });
        }
    }

    #[test]
    fn the_list_is_the_set_that_compiles() {
        // The two can drift: a template added to `list` and not to `get`, or the
        // other way round. A template a user cannot reach is not a template, and
        // one reachable but unlisted is invisible to `astrixa templates`.
        let listed: Vec<&str> = list_templates().iter().map(|t| t.name).collect();
        assert_eq!(
            listed, NAMES,
            "the listed templates should be the real ones"
        );

        for name in NAMES {
            assert!(
                get_template(name).is_some(),
                "`{name}` is listed but get_template does not return it"
            );
        }
    }

    #[test]
    fn an_unknown_template_is_refused() {
        assert!(get_template("blockchain").is_none());
        assert!(get_template("").is_none());
    }

    #[test]
    fn every_template_has_a_description_and_a_main() {
        // `astrixa templates` prints both, so an empty one is a blank line to the
        // user and an empty project to the compiler.
        for name in NAMES {
            let tmpl = get_template(name).unwrap();
            assert!(
                !tmpl.description.trim().is_empty(),
                "`{name}` has no description"
            );
            assert!(
                !tmpl.main_content.trim().is_empty(),
                "`{name}` has no main.ax"
            );
            assert!(
                tmpl.main_content.contains("fn "),
                "`{name}` has no function at all: {}",
                tmpl.main_content
            );
        }
    }

    #[test]
    fn a_template_cannot_import_a_module_that_does_not_exist() {
        // Narrower than "compiles", and it names the mistake. `import crypto` was
        // the failure; the message pointed at the import, and the reason is that
        // crypto functions are bare builtins rather than a module.
        //
        // The compiler check above already covers it, so this exists to keep the
        // diagnosis close to the template rather than in a compiler error.
        for name in NAMES {
            let tmpl = get_template(name).unwrap();
            for line in tmpl.main_content.lines() {
                let line = line.trim();
                if let Some(module) = line.strip_prefix("import ") {
                    let known = ["math", "risk", "ai", "web3", "fs"];
                    assert!(
                        known.contains(&module.trim().trim_matches('"')),
                        "the `{name}` template imports '{module}', which no module provides. \
                         The modules that exist are: {}",
                        known.join(", ")
                    );
                }
            }
        }
    }
}
