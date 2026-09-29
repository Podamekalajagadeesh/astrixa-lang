//! The TextMate grammar, checked against the language it highlights.
//!
//! `astrixa-vscode/syntaxes/astrixa.tmLanguage.json` is a list of keywords,
//! type names and builtins written out by hand, in a different crate, from a
//! different file, with nothing comparing the two. It drifted, and drifted in the
//! direction that is hardest to notice: an editor highlighting a word as a
//! builtin asserts that the word is a builtin.
//!
//! What it listed, before this test existed:
//!
//! - **Functions that do not exist**: `http_get`, `http_post`, `parse`,
//!   `stringify`, `spawn`. The rule also listed `read`, `write`, `sign`,
//!   `generate` and `classify`, which are the *tails* of `fs.read`,
//!   `web3.sign` and `ai.generate`. Those are real, and they are kept: `import ai`
//!   brings a name into scope, so `generate("x")` after that import resolves to
//!   `ai.generate` and is a call the reader can make. Without an import it is a
//!   name error. So the tail is worth colouring, and the direction this test checks
//!   allows a tail on that basis rather than only on the whole name.
//! - **Keywords that do not exist**: `type`, `enum`, `const`, `async`, `await`.
//! - **Types that do not exist**: `Byte`, `List`, `Dict`, `Object`, `Promise`,
//!   `Task`, `Option`, `Result`. The real names are `string`, `int`, `float`,
//!   `bool` and `array`.
//! - **Constants that do not exist**: `null`.
//! - **Operators that do not exist**: `|`, `&`, `^`, `<<`, `>>`.
//!
//! That is the same class as the language server telling users to write
//! `ai.infer(ai.model(...))`, and it was found the same way: by putting the two
//! components side by side and asking whether they agreed.
//!
//! The extension had no CI job either, and it did not compile — it was written
//! against the `vscode-languageclient` 7.x API and the dependency was at `^8.1.0`,
//! where `onReady()` was removed and `start()` returns a promise rather than a
//! disposable. `docs/ROADMAP.md` said "it is not known to work". It was not.

use astrixa::stdlib;
use std::fs;
use std::path::PathBuf;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root")
        .to_path_buf()
}

/// The grammar's rules, parsed.
///
/// Parsed rather than scanned. The first version of this read the file as text
/// and took everything between one rule's `name` and the next, which ran past
/// the end of each rule and so reported words belonging to a *different* one —
/// the test was failing about `print` while claiming to be about types, which
/// makes it worse than no test at all.
fn grammar_rules() -> Vec<(String, String)> {
    let path = repo_root().join("astrixa-vscode/syntaxes/astrixa.tmLanguage.json");
    let text =
        fs::read_to_string(&path).unwrap_or_else(|e| panic!("the grammar should be readable: {e}"));
    let value: serde_json::Value =
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("the grammar should be JSON: {e}"));

    let mut rules = Vec::new();
    if let Some(repository) = value.get("repository").and_then(|r| r.as_object()) {
        for (rule, body) in repository {
            for pattern in body
                .get("patterns")
                .and_then(|p| p.as_array())
                .unwrap_or(&Vec::new())
            {
                if let Some(matcher) = pattern.get("match").and_then(|m| m.as_str()) {
                    rules.push((
                        pattern
                            .get("name")
                            .and_then(|n| n.as_str())
                            .unwrap_or(rule)
                            .to_string(),
                        matcher.to_string(),
                    ));
                }
            }
        }
    }

    assert!(!rules.is_empty(), "the grammar should define some rules");
    rules
}

/// The alternatives inside a `\b(a|b|c)\b` match, as a list of names.
fn words_in(matcher: &str) -> Vec<String> {
    let mut words = Vec::new();
    let chars: Vec<char> = matcher.chars().collect();

    for (i, c) in chars.iter().enumerate() {
        // Only the alternation form, which is the one the keyword, type and
        // builtin rules use. `//.*$` and the bracket expression in the operator
        // rule are not word lists and are skipped rather than guessed at.
        if *c != '(' || i == 0 || chars[i - 1] != 'b' {
            continue;
        }

        let mut depth = 1;
        let mut current = String::new();
        let mut j = i + 1;
        while j < chars.len() && depth > 0 {
            match chars[j] {
                '(' => {
                    depth += 1;
                    current.push('(');
                }
                ')' => {
                    depth -= 1;
                    if depth > 0 {
                        current.push(')');
                    }
                }
                '|' if depth == 1 => {
                    let word = current.trim().trim_start_matches('\\').to_string();
                    if !word.is_empty() {
                        words.push(word);
                    }
                    current.clear();
                }
                '\\' if depth == 1 => {}
                c if depth == 1 => current.push(c),
                _ => {}
            }
            j += 1;
        }

        // The last alternative is still in the buffer: the loop ends when the
        // closing paren is seen, and that consumes the `)` without a `|` to
        // trigger a flush. Missing it drops the final word of every list, which
        // made the type rule look like it listed four types rather than five.
        let word = current.trim().trim_start_matches('\\').to_string();
        if !word.is_empty() {
            words.push(word);
        }
    }

    words
}

/// Every word any rule highlights.
fn every_highlighted_word() -> Vec<String> {
    grammar_rules()
        .iter()
        .flat_map(|(_, matcher)| words_in(matcher))
        .collect()
}

/// The words highlighted by the rule with `name` in its scope name.
fn words_in_rule(scope_suffix: &str) -> Vec<String> {
    grammar_rules()
        .iter()
        .filter(|(name, _)| name.ends_with(scope_suffix))
        .flat_map(|(_, matcher)| words_in(matcher))
        .collect()
}

/// The keyword the lexer actually recognises.
const LEXER_KEYWORDS: &[&str] = &[
    "fn", "let", "return", "if", "else", "while", "for", "break", "continue", "panic", "try",
    "catch", "match", "import", "export", "struct", "true", "false",
];

/// The type names `Type::from_name` accepts.
const TYPE_NAMES: &[&str] = &["int", "float", "bool", "string", "array"];

#[test]
fn every_highlighted_word_is_something_the_language_has() {
    // The whole grammar, every rule, checked against the union of what exists:
    // a lexer keyword, a type name, or a registered builtin. An editor colouring
    // a word asserts that the word means something, and `http_get` or `enum` do
    // not.
    let words = every_highlighted_word();
    assert!(!words.is_empty(), "the grammar should list some words");

    for word in &words {
        let known = LEXER_KEYWORDS.contains(&word.as_str())
            || TYPE_NAMES.contains(&word.as_str())
            || stdlib::is_stdlib(word)
            // The tail of a qualified name, as in `generate` for
            // `ai.generate`, so the second half of a call colours too.
            || stdlib::all_names().any(|n| n.rsplit('.').next() == Some(word.as_str()));

        assert!(
            known,
            "the grammar highlights '{word}', and ASTRIXA has no keyword, type or builtin \
             by that name. A user who types it gets a name error.\n  \
             keywords: {LEXER_KEYWORDS:?}\n  types: {TYPE_NAMES:?}\n  \
             builtins: {:?}",
            stdlib::all_names().collect::<Vec<_>>()
        );
    }
}

#[test]
fn the_type_rule_lists_exactly_the_types_that_exist() {
    // Found by reading the type rule out of the grammar and comparing it with
    // `Type::from_name`. It listed Byte, List, Dict, Object, Promise, Task, Option
    // and Result; none of those is a type, and the five real ones were written in
    // capitals while every example in the repository writes them lower.
    let listed = words_in_rule("entity.name.type.astrixa");

    for name in &listed {
        assert!(
            TYPE_NAMES.contains(&name.as_str()),
            "'{name}' is not a type name. The types are: {TYPE_NAMES:?}"
        );
    }

    for name in TYPE_NAMES {
        assert!(
            listed.iter().any(|w| w == name),
            "the grammar does not highlight the type '{name}'. Listed: {listed:?}"
        );
    }
}

#[test]
fn the_keyword_rules_list_no_keyword_the_lexer_refuses() {
    // The narrower check on the keyword rules, because a keyword is a different
    // kind of claim: the language is *closed*, so anything the lexer does not
    // recognise as one is a word a program cannot use at all.
    for scope in [
        "keyword.control.astrixa",
        "keyword.declaration.astrixa",
        "constant.language.astrixa",
    ] {
        for word in words_in_rule(scope) {
            assert!(
                LEXER_KEYWORDS.contains(&word.as_str()),
                "the '{scope}' rule highlights '{word}', and the lexer does not recognise \
                 it. A program cannot contain it.\n  lexer keywords: {LEXER_KEYWORDS:?}"
            );
        }
    }
}

#[test]
fn every_bare_builtin_is_highlighted() {
    // The other direction. The rule omitted `println`, `panic`, `len`, `exit`,
    // `abs`, `pow`, `sqrt`, `min`, `max`, `rand`, `time` and `hash` — so the most
    // ordinary calls in the language did not colour.
    let listed = words_in_rule("entity.name.function.astrixa");

    let missing: Vec<&str> = stdlib::all_names()
        .filter(|name| !name.contains('.'))
        .filter(|name| !listed.iter().any(|w| w == name))
        .collect();

    assert!(
        missing.is_empty(),
        "the grammar does not highlight these builtins: {missing:?}. Every bare builtin \
         should colour, or the most ordinary calls in the language do not.\n  \
         highlighted: {listed:?}"
    );
}
