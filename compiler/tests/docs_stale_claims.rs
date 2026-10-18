//! The stale claims in `docs/STATUS_REFERENCE.md` and `README.md`, checked in
//! both directions.
//!
//! `docs_claims.rs` counts tests against the ROADMAP because a number decays the
//! moment the next test lands. These are the prose equivalent: eight claims in
//! the status reference and one in the README that were false while every test
//! passed, because a sentence is not a build artifact either.
//!
//! Each item is asserted twice — the old wording must be gone, and a replacement
//! must be there. Asserting only the absence would let a future edit silence the
//! test by deleting the sentence; asserting only the presence would let the old
//! sentence come back next to it. The pair is what makes the claim checkable.
//!
//! The CI steps are checked here too, for the same reason the status reference
//! claims "CI runs that test": if a workflow step is removed, the sentence that
//! promises it has to fail somewhere.

use std::fs;
use std::path::PathBuf;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root")
        .to_path_buf()
}

fn status_reference() -> String {
    fs::read_to_string(repo_root().join("docs/STATUS_REFERENCE.md"))
        .expect("docs/STATUS_REFERENCE.md should be readable")
}

fn readme() -> String {
    fs::read_to_string(repo_root().join("README.md")).expect("README.md should be readable")
}

fn intro() -> String {
    fs::read_to_string(repo_root().join("docs/intro.md")).expect("docs/intro.md should be readable")
}

fn changelog() -> String {
    fs::read_to_string(repo_root().join("docs/CHANGELOG.md"))
        .expect("docs/CHANGELOG.md should be readable")
}

fn runtime_file(name: &str) -> String {
    fs::read_to_string(repo_root().join("runtime").join(name))
        .unwrap_or_else(|e| panic!("runtime/{name} should be readable: {e}"))
}

fn rfc(number: &str) -> String {
    let dir = repo_root().join("rfcs");
    let entry = fs::read_dir(&dir)
        .expect("rfcs/ should be readable")
        .flatten()
        .find(|e| e.file_name().to_string_lossy().starts_with(number))
        .unwrap_or_else(|| panic!("rfcs/ should hold a file starting with {number}"));
    fs::read_to_string(entry.path())
        .unwrap_or_else(|e| panic!("{} should be readable: {e}", entry.path().display()))
}

/// `text` must be gone and `replacement` must be present, in that order of
/// importance: a doc that says nothing is at worst incomplete, and a doc that
/// says the opposite is a lie.
#[track_caller]
fn corrected(stale: &str, replacement: &str, doc: &str, label: &str) {
    assert!(
        !doc.contains(stale),
        "docs still carry the stale claim {label:?}: {stale:?}. It was checked \
         against the code and found false."
    );
    assert!(
        doc.contains(replacement),
        "the corrected claim {label:?} is missing: {replacement:?}. Deleting the \
         old sentence silences the test; it does not replace the claim."
    );
}

#[test]
fn records_are_documented_as_working() {
    // The overview table said the type system has "no generics, no structs", and
    // `compiler/tests/records.rs` runs 35 tests over `struct`, field reads,
    // field writes, nesting by value, and a record crossing a function boundary.
    let doc = status_reference();
    corrected(
        "no generics, no structs",
        "**Records**",
        &doc,
        "type system has no structs",
    );
    corrected(
        "❌ No objects. `a.b` is module access",
        "A **record** is a value",
        &doc,
        "no way to read a field",
    );
}

#[test]
fn return_annotations_are_documented_as_working() {
    // RFC 0008 added `-> type` and it is checked. The status reference still
    // opened a paragraph with "A function written with a return type annotation
    // does not compile", and the Known Limitations list still called it
    // non-syntax, for several revisions after the FAQ above them had been
    // corrected.
    let doc = status_reference();
    corrected(
        "**A function written with a return type annotation does not compile.**",
        "RFC 0008 added the syntax",
        &doc,
        "return annotations do not compile",
    );
    corrected(
        "a `-> type` return annotation is not\n   syntax",
        "A `-> type`\n   return annotation *is* syntax",
        &doc,
        "return annotation is not syntax",
    );
}

#[test]
fn determinism_names_the_builtins_that_break_it() {
    // "Same input, same output, unless a live AI provider is configured" named
    // only the AI case. `rand` is `Math.random` and `time` is `Date.now`, in
    // both `runtime/run.js` and `runtime/run_secure.js`, and neither is affected
    // by an AI key.
    let doc = status_reference();
    corrected(
        "same input, same output, *unless* a live AI",
        "`rand` is",
        &doc,
        "determinism ignores rand and time",
    );
}

#[test]
fn the_package_manager_section_is_not_duplicated() {
    // Two `### Package Manager` headings, one a shorter copy of the other. A
    // reader who found the first would miss the lockfile and the import caveat
    // that only the second carried.
    let doc = status_reference();
    let count = doc.matches("\n### Package Manager").count();
    assert_eq!(
        count, 1,
        "docs/STATUS_REFERENCE.md has {count} '### Package Manager' sections; \
         there should be one"
    );
}

#[test]
fn import_is_documented_as_working() {
    // "`import` is parsed and dropped" was true before the loader was connected.
    // `compiler/tests/imports.rs` now drives 44 cases through it. The real
    // limitation is narrower and is the one that replaced it: `add` writes to
    // `modules/`, which the loader does not search.
    let doc = status_reference();
    corrected(
        "`import` is parsed and dropped",
        "compiler/tests/imports.rs",
        &doc,
        "import is parsed and dropped",
    );
}

#[test]
fn the_language_server_is_documented_as_using_the_compiler() {
    // "`lsp/` does not depend on the compiler crate" was the headline limitation
    // of the whole section. `lsp/Cargo.toml` depends on `astrixa`, and
    // `lsp/src/diagnostics.rs` calls `astrixa::pipeline::compile_to_wat`, so the
    // server's diagnostics come from the compiler.
    let doc = status_reference();
    corrected(
        "`lsp/` does not depend on\nthe compiler crate",
        "lsp/`\ndepends on the `astrixa` crate",
        &doc,
        "lsp does not depend on the compiler",
    );
}

#[test]
fn the_cli_is_documented_as_tested() {
    // The CLI has argument-parsing tests, and CI runs them. What it does not
    // have is a Rust test of `build` or `run`, which is the narrower claim that
    // replaced the blanket one.
    let doc = status_reference();
    corrected(
        "the CLI has no tests",
        "nothing in Rust drives `build`",
        &doc,
        "the CLI has no tests",
    );
}

#[test]
fn the_contract_faq_no_longer_says_it_compiles() {
    // `contract C { fn f() {} }` is rejected — `compiler/tests/
    // top_level_declarations.rs` asserts the diagnostic names `contract` and
    // says the language is absent. The FAQ said it compiled.
    let doc = status_reference();
    corrected(
        "`contract C { fn f() {} }` compiles, but only because the parser skips",
        "`contract C { fn f() {} }` does not compile",
        &doc,
        "contract compiles",
    );
}

#[test]
fn the_readme_stops_saying_the_extension_is_unbuilt() {
    // The `vscode` job installs the extension's dependencies and runs `tsc`
    // over it, and `compiler/tests/vscode_grammar.rs` checks the grammar against
    // the compiler. "No CI job builds or tests it" was false in both halves.
    let doc = readme();
    corrected(
        "No CI job builds or tests it",
        "CI installs its dependencies and runs `tsc` over it",
        &doc,
        "vscode extension is unbuilt",
    );
}

#[test]
fn the_ci_steps_the_docs_promise_exist() {
    // The status reference says a test's being in the tree means CI runs it, and
    // the README says CI builds the extension. Those are claims about
    // `.github/workflows/ci.yml`, so they are checked against it.
    let ci = fs::read_to_string(repo_root().join(".github/workflows/ci.yml"))
        .expect(".github/workflows/ci.yml should be readable");

    for step in [
        "cargo test --manifest-path compiler/Cargo.toml",
        "cargo test --manifest-path lsp/Cargo.toml",
        "cargo test --manifest-path astrixa-cli/Cargo.toml",
        "./scripts/test_host_alloc.sh",
        "./scripts/build_playground.sh",
    ] {
        assert!(
            ci.contains(step),
            "CI no longer runs {step:?}, which the documentation promises. Put it \
             back, or correct the sentence that promises it."
        );
    }

    assert!(
        ci.contains("working-directory: astrixa-vscode") && ci.contains("npm run compile"),
        "CI no longer compiles the VS Code extension, which README.md says it does"
    );
}

// ------------------------------------------------- docs/intro.md (Task 16)

#[test]
fn intro_no_longer_promises_determinism_of_every_operation() {
    // "Every operation has deterministic behavior" was false the moment `rand`
    // and `time` were registered: both are `Math.random`/`Date.now` in each
    // runtime, and neither is affected by an AI key. A reader landing on the
    // introduction was told the opposite of what the status reference now says.
    let doc = intro();
    corrected(
        "Every operation has deterministic behavior",
        "The exceptions are the two builtins",
        &doc,
        "every operation is deterministic",
    );
}

#[test]
fn intro_no_longer_promises_error_handling_that_cannot_catch() {
    // Before RFC 0011 §4.3 shipped, `try { } catch(e) { }` compiled, but
    // lowering emitted `br 1` after the try body, so the catch body was
    // unreachable in both directions — a panic ended the program. The compiler
    // now rejects the construct outright with §4.3's diagnostic, so intro.md's
    // "control transfer into `catch` is unimplemented" agrees with it for a
    // stronger reason than the prose alone: the claim's subject cannot be
    // written at all. Claiming "built-in error handling prevent common bugs"
    // for a construct the compiler refuses is still the worst version of a
    // stale claim: it names a safety property the reader may rely on.
    let doc = intro();
    corrected(
        "built-in error handling prevent common bugs",
        "control transfer into `catch` is unimplemented",
        &doc,
        "built-in error handling works",
    );
}

#[test]
fn intro_no_longer_promises_async_and_json() {
    // Neither `async`/`await` nor first-class JSON exists in the compiler. The
    // introduction listed both as shipped while the Core Concepts block further
    // down was already disclaiming them.
    let doc = intro();
    corrected(
        "Native async/await, first-class JSON, blockchain primitives",
        "Not** async/await and not first-class JSON",
        &doc,
        "native async/await and first-class JSON",
    );
}

#[test]
fn intro_no_longer_denies_the_return_annotation_that_shipped() {
    // The mirror image of the claim above: this one understated the language.
    // RFC 0008 landed — `return_annotations.rs` runs 13 tests — so denying the
    // syntax sent a reader to the status reference for a feature they already
    // had.
    let doc = intro();
    corrected(
        "neither does a `-> type` return annotation",
        "One thing here *did* land",
        &doc,
        "`-> type` annotation does not exist",
    );
}

// ------------------------------------------------- docs/CHANGELOG.md

#[test]
fn the_v0_1_0_changelog_no_longer_claims_else_if_shipped() {
    // `else` demanded `{`, so `else if cond { }` was a syntax error and
    // STATUS_REFERENCE listed the sugar as missing — while the changelog listed
    // it under "Added". Two documents, opposite answers, nothing checking
    // either.
    let doc = changelog();
    corrected(
        "- `if`/`else if`/`else` statements",
        "were *not* part of v0.1.0",
        &doc,
        "else if shipped in v0.1.0",
    );
}

#[test]
fn the_v0_1_0_section_distinguishes_announced_from_shipped() {
    // The interpreter, bytecode compiler, stack VM, gas model, `Address`,
    // `U256`, Maps, JSON and the contract language are described as released
    // and none of them exist. The section is kept as history, so the check is
    // for the note that says what kind of document it is — deleting entries
    // would erase the gap, and leaving the entries unmarked keeps the lie.
    let doc = changelog();
    assert!(
        doc.contains("> **Read this section as what was *announced*, not as what *shipped*.**"),
        "docs/CHANGELOG.md's v0.1.0 section needs its announced-vs-shipped note"
    );
    assert!(
        doc.contains("No interpreter, no bytecode compiler, no stack VM, no gas model"),
        "the note must name the specific claims that were never shipped"
    );
    assert!(
        doc.contains("](STATUS_REFERENCE.md)** is the record of what actually"),
        "the note must point at the document that is authoritative"
    );
}

// ------------------------------------------------- runtime comments

#[test]
fn neither_runtime_calls_time_a_unix_timestamp() {
    // `Date.now() | 0` is ToInt32 of the millisecond clock: a signed i32 of its
    // low 32 bits, negative once bit 31 is set, wrapping every ~49.7 days. The
    // comment in `run.js` promised a Unix timestamp in milliseconds, which is
    // not what the expression produces. Correcting it is documentation only —
    // the value is deliberately left alone pending an RFC.
    for name in ["run.js", "run_secure.js"] {
        let doc = runtime_file(name);
        corrected(
            "Current Unix timestamp in milliseconds",
            "Not a Unix timestamp",
            &doc,
            &format!("runtime/{name} time() is a Unix timestamp"),
        );
    }
}

// ------------------------------------------------- docs/STATUS_REFERENCE.md

#[test]
fn else_if_is_documented_as_working() {
    // The mirror of the changelog claim: STATUS_REFERENCE said "No `else if`
    // chain sugar", which was true when written and false once the parser
    // gained it. A status reference whose "NOT Implemented" list contains
    // something the compiler accepts is as wrong as one that omits it.
    let doc = status_reference();
    corrected(
        "No `else if` chain sugar",
        "`else if` chains,",
        &doc,
        "else if chain sugar is missing",
    );
}

// ------------------------------------------------- RFC statuses

#[test]
fn the_implemented_rfcs_no_longer_call_themselves_draft() {
    // RFCs 0004-0008 each landed with a test suite that still passes — records
    // (35), operators (16), spans (error_positions + lexer_positions),
    // editor delegation (lsp differential, 11) and return annotations (13) —
    // while their own status line said Draft. `docs/STATUS_REFERENCE.md` cites
    // these same RFCs as the authority for shipped behaviour, so a reader
    // following the link arrived at a status contradicting the sentence that
    // sent them.
    //
    // Only the status line is checked. The design rationale, the alternatives
    // and the history inside each document are deliberately untouched.
    for number in ["0004", "0005", "0006", "0007", "0008"] {
        let doc = rfc(number);
        assert!(
            doc.contains("- **Status:** Implemented"),
            "rfcs/{number} is implemented with tests but does not say so"
        );
        assert!(
            !doc.contains("- **Status:** Draft"),
            "rfcs/{number} still says Draft, which contradicts the tests over it"
        );
    }
}

#[test]
fn the_rfc_processes_own_status_vocabulary_includes_implemented() {
    // Guards the other direction: `rfcs/RFC_PROCESS.md` defines the allowed
    // status values, so "Implemented" has to be one of them or the five edits
    // above are not a legal state to be in.
    let doc = rfc("RFC_PROCESS");
    assert!(
        doc.contains("Draft | Review | Accepted | Rejected | Implemented"),
        "RFC_PROCESS.md no longer defines 'Implemented' as a status value"
    );
}

/// The status word an RFC's own header claims, read from the document rather than
/// written into a test: `Accepted — aspirational, not a specification` reads as
/// `Accepted`, and a status that changes again fails every citation at once
/// instead of one of them.
fn rfc_status(number: &str) -> String {
    let doc = rfc(number);
    let line = doc
        .lines()
        .find_map(|l| l.strip_prefix("- **Status:** "))
        .unwrap_or_else(|| panic!("rfcs/{number} has no '- **Status:** ' line"));
    line.split(" —").next().unwrap_or(line).trim().to_string()
}

#[test]
fn every_doc_citing_rfc_0011_agrees_with_its_status() {
    // RFC 0011 moved from `Draft` to `Accepted`, and two documents cite it by
    // status: `docs/STATUS_REFERENCE.md` beside the `try`/`catch` ❌ row, and
    // `docs/ROADMAP.md` in its governance list. Both said `Draft` before it did —
    // the same failure `the_implemented_rfcs_no_longer_call_themselves_draft`
    // covers for 0004-0008, in the other direction: a reader sent to the RFC as
    // authority arrived at a status that contradicted the sentence sending them.
    //
    // Only the words near the citation are read, so a long document that merely
    // mentions the status somewhere else cannot satisfy this.
    let status = rfc_status("0011");
    let roadmap = fs::read_to_string(repo_root().join("docs/ROADMAP.md"))
        .expect("docs/ROADMAP.md should be readable");
    let path = "rfcs/0011-control-flow-semantics.md";

    for (label, doc) in [
        ("docs/STATUS_REFERENCE.md", status_reference()),
        ("docs/ROADMAP.md", roadmap),
    ] {
        let at = doc
            .find(path)
            .unwrap_or_else(|| panic!("{label} no longer cites {path}"));
        let window = &doc[at..doc.len().min(at + path.len() + 200)];
        assert!(
            window.contains(&status),
            "{label} cites {path} without calling it {status:?}, which is what the \
             RFC's own status line says. The citation window was: {window:?}"
        );
    }
}

#[test]
fn rfc_0011_still_writes_down_what_it_refused_to_decide() {
    // Marking an audit `Accepted` is hollow if the questions it declined go with
    // it. The status only covers what §7 settles; what it leaves open is the
    // reason a reader can trust the rest, so the three tables are the document.
    let doc = rfc("0011");
    for heading in [
        "#### Preserved — binding; no change proposed",
        "#### Decided — accepted, not yet implemented",
        "#### Decided — implemented",
        "#### Open — not decided here, next step named",
    ] {
        assert!(
            doc.contains(heading),
            "rfcs/0011 §7 no longer contains {heading:?}. Deleting an open question \
             is a design decision; renaming a table is not a way to make it quietly."
        );
    }
}
