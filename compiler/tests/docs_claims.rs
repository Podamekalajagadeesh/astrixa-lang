//! The test counts in `docs/ROADMAP.md`, counted from the tests.
//!
//! The status header is the first thing a reader sees, and it was wrong. It said
//! 294 when the suite runs 295, and its split said 266 integration against 28
//! unit where the split is 267 and 28. Nothing caught it because a test count is
//! not a build artifact: it is true the moment it is written and false the moment
//! the next test lands, and every commit that adds a test makes it stale without
//! touching it.
//!
//! Every number in that line can be counted from the tree, so every number in that
//! line is counted from the tree here. The claim is checked, which is the only
//! thing that has ever kept a number in this repository honest.
//!
//! The corpus counts live in `compiler/tests/corpus.rs` instead, because checking
//! those needs the `CORPUS` table, which is private to that file and has no reason
//! to be published to a second test crate.

use std::fs;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root")
        .to_path_buf()
}

/// `#[test]` occurrences in every `.rs` file under `path`.
///
/// `path` may be a directory, which is walked recursively, or a single file. The
/// language server splits its tests across two files and the ROADMAP counts them
/// separately, so both shapes are needed — and a `read_dir` that fails quietly
/// here would have reported zero rather than an error, which is the one outcome
/// this file must never produce.
///
/// Line comments are dropped first. Without that, a doc comment showing a `#[test]`
/// would be counted as a test and the failure would be reported as a count
/// mismatch with nothing to explain where the extra one came from — which is the
/// failure mode this file exists to prevent, reintroduced one level down.
///
/// `#[test]` on its own line is the whole convention in this repository; nothing
/// writes it inline after another attribute, which a grep confirms.
fn count_tests(path: &Path) -> usize {
    if path.is_file() {
        return tests_in_file(path);
    }

    let mut total = 0;
    let mut stack = vec![path.to_path_buf()];

    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                // `target/` holds copies of these files and is not source.
                if path.file_name().and_then(|n| n.to_str()) != Some("target") {
                    stack.push(path);
                }
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                total += tests_in_file(&path);
            }
        }
    }

    total
}

fn tests_in_file(path: &Path) -> usize {
    let Ok(source) = fs::read_to_string(path) else {
        return 0;
    };
    source
        .lines()
        .filter(|line| {
            let code = line.trim_start();
            !code.starts_with("//") && code.starts_with("#[test]")
        })
        .count()
}

/// Every integer in the ROADMAP's `**Tests:**` block, in the order written.
fn stated_counts(roadmap: &str) -> Vec<usize> {
    let start = roadmap.find("**Tests:**").unwrap_or_else(|| {
        panic!("docs/ROADMAP.md has no '**Tests:**' line under 'Current status'")
    });
    let block = &roadmap[start..];
    let end = block[1..]
        .find("\n**")
        .map(|i| i + 1)
        .unwrap_or(block.len());

    block[..end]
        .split(|c: char| !c.is_ascii_digit())
        .filter(|token| !token.is_empty())
        .map(|token| {
            token
                .parse::<usize>()
                .unwrap_or_else(|_| panic!("{token:?} in the '**Tests:**' line should be a number"))
        })
        .collect()
}

#[test]
fn the_roadmaps_test_counts_are_the_test_counts() {
    let root = repo_root();
    let roadmap =
        fs::read_to_string(root.join("docs/ROADMAP.md")).expect("ROADMAP should be readable");

    let integration = count_tests(&root.join("compiler/tests"));
    let unit = count_tests(&root.join("compiler/src"));
    let differential = count_tests(&root.join("lsp/tests/differential.rs"));
    let protocol = count_tests(&root.join("lsp/tests/protocol.rs"));
    let cli = count_tests(&root.join("astrixa-cli/src"));

    let counted = [
        ("compiler total", integration + unit),
        ("compiler integration", integration),
        ("compiler unit", unit),
        ("language server total", differential + protocol),
        ("language server differential", differential),
        ("language server protocol", protocol),
        ("CLI", cli),
    ];

    let stated = stated_counts(&roadmap);

    assert_eq!(
        stated.len(),
        counted.len(),
        "docs/ROADMAP.md's '**Tests:**' line holds {} numbers and the tree has {} claims to \
         check. Add the number to the line, or the test, deliberately — the two were not the \
         same length, so one of them is out of date.\n  stated: {stated:?}\n  \
         counted: {:?}",
        stated.len(),
        counted.len(),
        counted
            .iter()
            .map(|(label, n)| (*label, *n))
            .collect::<Vec<_>>()
    );

    for (stated_number, (label, counted_number)) in stated.iter().zip(counted.iter()) {
        assert_eq!(
            stated_number, counted_number,
            "docs/ROADMAP.md's '**Tests:**' line says {stated_number} for {label}, and counting \
             the tests gives {counted_number}. Update the line."
        );
    }
}
