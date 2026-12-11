//! The compiler as a browser-loadable module.
//!
//! The playground runs entirely client-side: this module is compiled to
//! WebAssembly, the page hands it source, and it returns a WebAssembly binary
//! the page instantiates. Nothing is uploaded anywhere, and no submitted program
//! is executed on a server.
//!
//! The chain is source → WAT (the compiler's codegen) → binary (`wat`, so the
//! page does not need a copy of wabt). Assembling here rather than in the page
//! also means the playground validates the module the same way the test suite
//! does, so a module that would fail on a real runtime fails here too.

use wasm_bindgen::prelude::*;

/// Compile ASTRIXA source to a WebAssembly binary.
///
/// The binary is returned rather than the text because the page instantiates it
/// directly. Asking for the text separately is [`compile_to_wat`], which is what
/// the page shows.
#[wasm_bindgen]
pub fn compile(source: &str) -> Result<Vec<u8>, JsValue> {
    let wat = compile_wat_text(source)?;

    // `wat` both assembles and validates, so a module that comes back is one a
    // runtime will accept.
    wat::parse_str(&wat)
        .map_err(|e| JsValue::from_str(&format!("generated module is invalid: {e}")))
}

/// Compile to WebAssembly text, for showing in the page.
#[wasm_bindgen]
pub fn compile_to_wat(source: &str) -> Result<String, JsValue> {
    compile_wat_text(source)
}

/// Compile and return contract ABI JSON (empty array when no contracts).
#[wasm_bindgen]
pub fn compile_contract_abi(source: &str) -> Result<String, JsValue> {
    let (_, abis) = crate::pipeline::compile_to_wat_and_abis(source, Some("playground.ax"))
        .map_err(|e| JsValue::from_str(&e.to_string()))?;
    Ok(crate::pipeline::abis_to_json(&abis))
}

fn compile_wat_text(source: &str) -> Result<String, JsValue> {
    crate::pipeline::compile_to_wat(source, Some("playground.ax"))
        .map_err(|e| JsValue::from_str(&e.to_string()))
}

/// The version the page reports, so a stale cached module is obvious.
#[wasm_bindgen]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}
