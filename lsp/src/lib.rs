//! The language server's analysis, as a library.
//!
//! The binary in `src/main.rs` wires this up to a `tower_lsp::Client`. Nothing
//! here knows about that: `DiagnosticsEngine` reads a document and returns
//! diagnostics, `HoverProvider` reads a document and a position, and so on.
//!
//! The split exists so a test can call the analysis directly. Speaking LSP over
//! stdio to ask "what do you think of this file" is possible and is what an
//! integration test would have to do otherwise — hundreds of lines of JSON-RPC
//! framing to reach a function that takes a `&str`.
//!
//! It changes nothing about what the server does, and it is not a step towards
//! making the server depend on the compiler. The analysis here is textual, which
//! is why `tests/differential.rs` exists at all.

pub mod completion;
pub mod diagnostics;
pub mod hover;
pub mod symbols;

pub use completion::CompletionProvider;
pub use diagnostics::DiagnosticsEngine;
pub use hover::HoverProvider;
pub use symbols::SymbolProvider;

/// The LSP types this server speaks.
///
/// Re-exported from `tower-lsp` rather than from the direct `lsp-types`
/// dependency, because those resolve to different versions: a caller comparing a
/// `DiagnosticSeverity` against one of these and naming `lsp_types` directly gets
/// a type error about a type it thought was the same. One name for it, here.
pub use tower_lsp::lsp_types;
