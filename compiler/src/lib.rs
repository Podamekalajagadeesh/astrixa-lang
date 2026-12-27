pub mod ast;
pub mod diagnostics;
pub mod error;
pub mod ir;
pub mod lexer;
pub mod lowering;
pub mod opt;
pub mod parser;
pub mod token;
pub mod typechecker;
pub mod types;
pub mod codegen {
    pub mod abi_marker;
    pub mod string_helpers;
    pub mod wasm;
}
pub mod abi;
pub mod loader;
pub mod pipeline;
pub mod stdlib;

/// The browser playground's entry points.
///
/// Gated to `wasm32`: on a native build the `wasm-bindgen` attributes expand to
/// nothing useful and nothing calls these, so including the module would only
/// add a dependency the CLI does not need.
#[cfg(target_arch = "wasm32")]
pub mod web;
