//! Every markdown file, checked against the language it documents.
//!
//! This is `readme_claims.rs` extended from one file to all of them, and it
//! exists because of a program in the corpus. `tests/ai_test.ax` is written to
//! call `ai.model` and `ai.infer`; neither has ever been a builtin. It compiled
//! against nothing, and it sat in the corpus recorded as uncompilable for
//! several revisions while a user reading `docs/AI_PRIMITIVES.md` would have had
//! no way to know the functions it documents were not real.
//!
//! That file has since been corrected, and it is worth being clear about why it
//! is not evidence that the problem is solved. The correction was manual, found
//! by reading. A doc that grows a phantom function between revisions produces no
//! failure, so it is the same shape of problem as the editor highlighting
//! `http_get` — which took until a test compared the grammar against the stdlib
//! registry to find.
//!
//! So this asks the language rather than keeping a list. `astrixa::stdlib` is the
//! authority on which functions exist, and a documentation file that names one
//! which does not is a defect whether or not it is marked as aspirational.
//!
//! ## What is checked
//!
//! - **Qualified calls in a fenced code block** must name a registered builtin or
//!   a module that exists. This is the `ai.sentiment(text)` case.
//! - **Bare calls to a name in a "looks like a builtin" shape** are not checked,
//!   because a bare name is very often a local variable and telling those apart
//!   from text is the same guess the editor used to make.
//!
//! ## What is not
//!
//! - Prose outside code blocks. A sentence saying "`ai.model` does not exist" is
//!   the documentation working; a test that flagged it would have to be
//!   cleverer than a reader.
//! - A block already marked as not-implemented. Those are the point of a design
//!   document, and the README's contract example is deliberately one.

use std::fs;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the compiler crate has a parent")
        .to_path_buf()
}

/// Every markdown file in the repository, skipping build output.
fn markdown_files() -> Vec<PathBuf> {
    let root = repo_root();
    let mut out = Vec::new();
    let mut stack = vec![root.clone()];

    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name == "target" || name == "node_modules" || name.starts_with('.') {
                continue;
            }
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().and_then(|e| e.to_str()) == Some("md") {
                out.push(path);
            }
        }
    }

    out.sort();
    assert!(
        out.len() >= 20,
        "expected at least 20 markdown files to check, found {}",
        out.len()
    );
    out
}

/// A fenced block, with the text on the line above it and its 1-based line.
struct Block {
    preceding: String,
    body: String,
    line: usize,
    /// Every heading above this block, nearest last.
    section: String,
}

fn fenced_blocks(source: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut lines = source.lines().peekable();
    let mut preceding = String::new();
    let mut lineno = 0usize;
    // Headings seen so far, so a banner part-way down a file covers the section
    // it heads. `docs/SECURITY.md` carries its "design sketch" note under
    // "Security Best Practices" at line 137, not at the top, and a test that only
    // read the first 40 lines would have demanded 300 edits to a section that
    // already says what it is.
    let mut headings: Vec<String> = Vec::new();
    // Prose between the last heading and here, so a banner written as a note
    // under a heading counts. `docs/SECURITY.md` puts its marker in a blockquote
    // under "For ASTRIXA Developers", and checking only the heading text missed
    // it — the heading is ordinary and the note is what carries the meaning.
    let mut prose = String::new();

    while let Some(line) = lines.next() {
        lineno += 1;
        // **Only `astrixa` and `ax` blocks.** The first version of this took every
        // fence, and flagged `console.log` in a JavaScript example, `Date.now`, and
        // `self.skip_whitespace` in a Rust snippet — a check that reports a defect
        // in prose about the runtime is a check nobody can act on, because the
        // fix is to not write JavaScript in a `.md` file about a language that is
        // not JavaScript. A doc that quotes another language is quoting it, and
        // that is not a claim about ASTRIXA.
        if matches!(line.trim(), "```astrixa" | "```ax" | "```ASTRIXA") {
            let open_line = lineno;
            let mut body = String::new();
            for block_line in lines.by_ref() {
                lineno += 1;
                if block_line.trim_start().starts_with("```") {
                    break;
                }
                body.push_str(block_line);
                body.push('\n');
            }
            blocks.push(Block {
                preceding: preceding.clone(),
                body,
                line: open_line,
                section: format!("{}\n{}", headings.join("\n"), prose),
            });
        }
        if line.trim_start().starts_with('#') {
            headings.push(line.to_string());
            prose.clear();
        } else if !line.trim_start().starts_with("```") {
            prose.push_str(line);
            prose.push('\n');
        }
        preceding = line.to_string();
    }

    blocks
}

/// Whether a block has declared itself to be a design sketch.
///
/// The README's contract example is inside a section headed "What the contract
/// language will look like" and opens with `// Intended syntax - not
/// implemented`. A design document is allowed to show functions that do not
/// exist — that is what records the target shape — and the check has to be able
/// to tell the difference between that and a document claiming a function works.
fn is_aspirational(block: &Block, file_header: &str) -> bool {
    // A marker on any heading above the block, so a banner heads the section it
    // describes rather than only the file.
    let section = block.section.to_lowercase();
    const SECTION_MARKERS: [&str; 3] = ["design sketch", "not implemented", "does not compile"];
    if SECTION_MARKERS.iter().any(|m| section.contains(m)) {
        return true;
    }

    // **A file-level banner covers every block in it.** `docs/stdlib/ai.md` is
    // 424 lines documenting an API of which three functions exist; rewriting the
    // examples would be a large change to a document whose purpose is to record
    // the target, and the file already says at the top that it is a sketch. A
    // check that made a reader edit 300 examples to satisfy a banner that is
    // right there would be a check that gets deleted.
    //
    // Checked first and on the whole preamble, so the banner does not have to be
    // repeated above every block.
    let header = file_header.to_lowercase();
    const FILE_MARKERS: [&str; 3] = ["design sketch", "not implemented", "does not compile"];
    if FILE_MARKERS.iter().any(|m| header.contains(m)) {
        return true;
    }

    let opening = block.preceding.to_lowercase();
    const MARKERS: [&str; 6] = [
        "intended",
        "not implemented",
        "does not compile",
        "aspirational",
        "will look like",
        "proposed",
    ];
    if MARKERS.iter().any(|m| opening.contains(m)) {
        return true;
    }
    let first = block.body.lines().next().unwrap_or("").to_lowercase();
    MARKERS.iter().any(|m| first.contains(m))
}

/// Qualified calls written in a block: `ai.sentiment(`, `web3.wallet(`.
///
/// Deliberately only qualified names. A bare call is indistinguishable from a
/// local variable in text, and this file is not going to be the thing that guesses
/// — the same guessing produced the `ai.infer(ai.model(...))` hint that told
/// users to write code which cannot compile.
fn qualified_calls(body: &str) -> Vec<String> {
    let mut names = Vec::new();
    let chars: Vec<char> = body.chars().collect();

    for i in 0..chars.len() {
        if !chars[i].is_alphabetic()
            || (i > 0 && (chars[i - 1].is_alphanumeric() || chars[i - 1] == '_'))
        {
            continue;
        }
        let mut j = i;
        while j < chars.len() && (chars[j].is_alphanumeric() || chars[j] == '_') {
            j += 1;
        }
        let first: String = chars[i..j].iter().collect();

        // `ai.sentiment(`
        if j < chars.len() && chars[j] == '.' {
            let start = j + 1;
            let mut k = start;
            while k < chars.len() && (chars[k].is_alphanumeric() || chars[k] == '_') {
                k += 1;
            }
            let second: String = chars[start..k].iter().collect();
            if !second.is_empty() && k < chars.len() && chars[k] == '(' {
                names.push(format!("{first}.{second}"));
            }
        }
    }

    names.sort();
    names.dedup();
    names
}

#[test]
fn every_qualified_call_in_the_documentation_names_something_that_exists() {
    let mut checked_blocks = 0;
    let mut defects: Vec<String> = Vec::new();

    for path in markdown_files() {
        let relative = path
            .strip_prefix(repo_root())
            .unwrap_or(&path)
            .display()
            .to_string();

        // `rfcs/` is where the target shape is recorded, and an RFC that did not
        // describe functions that do not exist yet would not be a design
        // document. RFC_PROCESS.md asks for alternatives and rejected approaches,
        // which are mostly code that was never written.
        if relative.starts_with("rfcs/") {
            continue;
        }

        let source = fs::read_to_string(&path).expect("a markdown file should be readable");

        // The first 40 lines, which is where a banner goes. Fixed rather than
        // "the whole file", so a design sketch that mentions a real function in
        // its closing prose does not become exempt.
        let header: String = source.lines().take(40).collect::<Vec<_>>().join("\n");

        for block in fenced_blocks(&source) {
            checked_blocks += 1;
            if is_aspirational(&block, &header) {
                continue;
            }
            for name in qualified_calls(&block.body) {
                // **A user module is not a builtin.** `math.add` in
                // `docs/STDLIB_QUICKSTART.md` is a real function in a real module
                // — `stdlib/math.ax` exports it — and the first version of this
                // test flagged it. The check has to distinguish a name the
                // language does not have from a name the *program* defines, and
                // the only reliable way to do that is to ask the stdlib and
                // separately to know which prefixes are module imports rather
                // than language namespaces.
                //
                // So: a call is a defect when its prefix is a language namespace
                // (`ai`, `web3`, `fs`) and the full name is not registered. A
                // call through any other prefix is assumed to be a user module,
                // which is what `import math` and a local module produce.
                let prefix = name.split('.').next().unwrap_or("");
                const LANGUAGE_NAMESPACES: [&str; 3] = ["ai", "web3", "fs"];
                if LANGUAGE_NAMESPACES.contains(&prefix) && !astrixa::stdlib::is_stdlib(&name) {
                    let known: Vec<&str> = ["ai", "web3", "fs"]
                        .iter()
                        .flat_map(|m| {
                            astrixa::stdlib::all_names()
                                .filter(move |n| n.starts_with(&format!("{m}.")))
                                .collect::<Vec<_>>()
                        })
                        .collect();
                    defects.push(format!(
                        "{relative}:{} documents a call to `{name}`, which is not a builtin. \\
                         A program written from this does not compile.\n  \
                         the builtins under the same module: {known:?}",
                        block.line
                    ));
                }
            }
        }
    }

    assert!(
        checked_blocks >= 50,
        "expected at least 50 fenced blocks across the documentation, found \
         {checked_blocks}. If the fence syntax changed, this test is no longer looking."
    );

    assert!(
        defects.is_empty(),
        "documentation describes functions that do not exist:\n\n  {}\n\n\
         Either mark the block as not-implemented — which is legitimate for a \
         design sketch, and the README's contract example does — or use one of the \
         builtins that exist. `astrixa::stdlib` is the authority this test asks, \
         so a new builtin needs no change here.",
        defects.join("\n\n  ")
    );
}
