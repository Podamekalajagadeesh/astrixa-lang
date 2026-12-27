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

    #[path = "wasm.rs"]
    mod wasm_impl;

    /// WASM code generation with internal string helpers included at the
    /// shared public boundary.
    pub mod wasm {
        pub use super::wasm_impl::*;

        use crate::abi::CompileOptions;
        use crate::error::CompileError;
        use crate::ir::IRModule;

        pub fn generate_wasm_module(module: &IRModule) -> String {
            let wat = super::wasm_impl::generate_wasm_module(module);
            super::string_helpers::inject_string_helpers(wat, module)
        }

        pub fn generate_wasm_module_with_options(
            module: &IRModule,
            options: CompileOptions,
        ) -> String {
            let wat = super::wasm_impl::generate_wasm_module_with_options(module, options);
            super::string_helpers::inject_string_helpers(wat, module)
        }

        pub fn generate_wasm_module_with_options_result(
            module: &IRModule,
            options: CompileOptions,
        ) -> Result<String, CompileError> {
            let wat = super::wasm_impl::generate_wasm_module_with_options_result(module, options)?;
            Ok(super::string_helpers::inject_string_helpers(wat, module))
        }
    }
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
