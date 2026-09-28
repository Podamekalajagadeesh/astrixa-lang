//! The README is a claim about the language, and a claim that is not checked is
//! a claim that decays.
//!
//! Two things in it were false while every other test passed. It advertised gas
//! metering, in a repository where no file mentions gas any more because the
//! code was removed. And it presented a smart contract as a working example,
//! when nothing of that shape compiles - no `U256`, no `Address`, no `msg.sender`.
//! Neither showed up as a failure, because a README is not a build artifact.
//!
//! So this reads the README and checks the parts that can be checked: every
//! relative link has to resolve, and every example presented as working has to
//! compile. An example explicitly marked as intended-but-unimplemented is
//! skipped, because documenting the target shape is legitimate - it is presenting
//! it as a working example that is not.

use std::path::{Path, PathBuf};

/// Blocks introduced by a marker on the line above them are aspirational.
///
/// `Intended syntax - not implemented` is the wording used for the contract
/// example. It is skipped deliberately rather than deleted, so the target shape
/// stays on the record.
const ASPIRATIONAL_MARKERS: [&str; 3] = ["intended", "not implemented", "does not compile"];

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the compiler crate has a parent")
        .to_path_buf()
}

/// Every `astrixa` fenced block, with the text immediately above it.
fn readme_blocks(source: &str) -> Vec<(String, String)> {
    let mut blocks = Vec::new();
    let mut lines = source.lines().peekable();
    let mut preceding = String::new();

    while let Some(line) = lines.next() {
        if line.trim_start().starts_with("```astrixa") {
            let mut body = String::new();
            for block_line in lines.by_ref() {
                if block_line.trim_start().starts_with("```") {
                    break;
                }
                body.push_str(block_line);
                body.push('\n');
            }
            blocks.push((preceding.clone(), body));
        }
        preceding = line.to_string();
    }

    blocks
}

#[test]
fn every_example_in_the_readme_that_is_not_marked_aspirational_compiles() {
    let readme = repo_root().join("README.md");
    let source = std::fs::read_to_string(&readme).expect("README.md should be readable");

    let blocks = readme_blocks(&source);
    assert!(
        !blocks.is_empty(),
        "no ```astrixa blocks found; the extractor is broken, not the README"
    );

    let mut checked = 0usize;
    for (preceding, body) in blocks {
        // The marker may sit above the block or be its own first line, which is
        // where it reads best as a comment on the syntax itself.
        let mut header = preceding.to_ascii_lowercase();
        for line in body.lines().take(2) {
            header.push(' ');
            header.push_str(&line.to_ascii_lowercase());
        }
        if ASPIRATIONAL_MARKERS.iter().any(|m| header.contains(m)) {
            continue;
        }

        astrixa::pipeline::compile_to_wat(&body, None).unwrap_or_else(|e| {
            panic!(
                "the README shows this as a working example but it does not compile:\n{body}\n\n{e}\n\
                 Either fix the example or mark the block as intended syntax."
            )
        });
        checked += 1;
    }

    assert!(
        checked > 0,
        "every example was marked aspirational, so this proved nothing"
    );
}

#[test]
fn every_relative_link_in_the_readme_resolves() {
    let root = repo_root();
    let source =
        std::fs::read_to_string(root.join("README.md")).expect("README.md should be readable");

    let mut broken = Vec::new();
    for (label, target) in markdown_links(&source) {
        if target.starts_with("http://")
            || target.starts_with("https://")
            || target.starts_with('#')
        {
            continue;
        }
        let path = target.split('#').next().unwrap_or("");
        if path.is_empty() {
            continue;
        }
        if !root.join(path).exists() {
            broken.push(format!("{label} -> {target}"));
        }
    }

    assert!(
        broken.is_empty(),
        "these README links go nowhere:\n  {}",
        broken.join("\n  ")
    );
}

/// `[label](target)`, skipping images and anything inside a fenced code block.
fn markdown_links(source: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut in_fence = false;

    for line in source.lines() {
        if line.trim_start().starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        for (label, target) in link_pattern(line) {
            out.push((label, target));
        }
    }

    out
}

/// Pull `[label](target)` pairs out of one line, without a regex crate.
fn link_pattern(line: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = line;

    while let Some(open) = rest.find('[') {
        let after = &rest[open + 1..];
        let Some(close) = after.find(']') else { break };
        let label = after[..close].to_string();

        let tail = &after[close + 1..];
        if !tail.starts_with('(') {
            rest = tail;
            continue;
        }
        let Some(end) = tail.find(')') else { break };
        out.push((label, tail[1..end].to_string()));
        rest = &tail[end + 1..];
    }

    out
}
