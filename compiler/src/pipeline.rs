//! The compilation pipeline, as a single reusable entry point.
//!
//! Every consumer - the `astrixa` binary, the LSP, and the integration tests -
//! needs the same sequence, so it lives here rather than being reimplemented.
//! Keeping one definition also means a stage cannot be silently skipped by one
//! caller and applied by another.

// Keep the public structured diagnostic type by value for API compatibility.
#![allow(clippy::result_large_err)]

use crate::abi::CompileOptions;
use crate::codegen::abi_marker;
use crate::error::CompileError;
use crate::lexer::Lexer;
use crate::loader::ModuleLoader;
use crate::lowering::lower_with_types_and_options;
use crate::opt::optimize_module;
use crate::parser::Parser;
use crate::typechecker::TypeChecker;

/// A failed compilation. Parse failures are a single error; type failures are
/// a batch, because the checker reports every problem it finds.
#[derive(Debug, Clone)]
pub enum CompileError_ {
    Parse(CompileError),
    Type(Vec<CompileError>),
    /// Lowering-stage structured diagnostic (e.g. ABI/backend gating). Preserves
    /// the original CompileError (kind/code/stage/span/help) unchanged.
    Lowering(CompileError),
    /// Codegen-stage structured diagnostic.
    Codegen(CompileError),
}

impl std::fmt::Display for CompileError_ {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CompileError_::Parse(e) | CompileError_::Lowering(e) | CompileError_::Codegen(e) => {
                write!(f, "{e}")
            }
            CompileError_::Type(errors) => {
                // Grouped, so twelve copies of two messages read as two errors
                // with the lines named rather than as twelve lines of output.
                //
                // The grouping adds a continuation to a *repeated* message and
                // changes nothing for a message that occurs once, so a program
                // with one error prints exactly what it printed before.
                let joined = crate::error::group_by_message(errors)
                    .iter()
                    .map(|group| {
                        let mut text = group.first.to_string();
                        text.push_str(&group.continuation());
                        text
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                write!(f, "{joined}")
            }
        }
    }
}

impl From<CompileError> for CompileError_ {
    fn from(e: CompileError) -> Self {
        CompileError_::Parse(e)
    }
}

/// Run source through the full pipeline and return generated WAT.
///
/// `file` is only used to label diagnostics; it does not need to exist.
pub fn compile_to_wat(source: &str, file: Option<&str>) -> Result<String, CompileError_> {
    let (wat, _) = compile_to_wat_with_search_paths(source, file, &[])?;
    Ok(wat)
}

/// Same as [`compile_to_wat`] with explicit compile options (ABI target selection).
pub fn compile_to_wat_with_options(
    source: &str,
    file: Option<&str>,
    options: CompileOptions,
) -> Result<String, CompileError_> {
    let (wat, _) = compile_to_wat_with_search_paths_and_options(source, file, &[], options)?;
    Ok(wat)
}

#[derive(Debug, Clone)]
pub struct ContractAbi {
    pub name: String,
    pub state: Vec<AbiField>,
    pub methods: Vec<AbiMethod>,
    pub events: Vec<AbiEvent>,
}
#[derive(Debug, Clone)]
pub struct AbiField {
    pub name: String,
    pub ty: String,
    pub slot: Option<usize>,
}
#[derive(Debug, Clone)]
pub struct AbiMethod {
    pub name: String,
    pub wasm_name: String,
    pub params: Vec<AbiField>,
    pub returns: Option<String>,
    pub exported: bool,
    pub signature: String,
    pub selector: String,
}
#[derive(Debug, Clone)]
pub struct AbiEvent {
    pub name: String,
    pub fields: Vec<AbiField>,
    pub signature: String,
    pub selector: String,
}

impl ContractAbi {
    pub fn to_json(&self) -> String {
        fn esc(s: &str) -> String {
            s.replace('\\', "\\\\").replace('"', "\\\"")
        }
        let state = self
            .state
            .iter()
            .map(|f| {
                let slot = f
                    .slot
                    .map(|n| format!(",\"slot\":{}", n))
                    .unwrap_or_default();
                format!(
                    "{{\"name\":\"{}\",\"type\":\"{}\"{} }}",
                    esc(&f.name),
                    esc(&f.ty),
                    slot
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let methods = self.methods.iter().map(|m| {
            let params = m.params.iter().map(|f| format!("{{\"name\":\"{}\",\"type\":\"{}\"}}", esc(&f.name), esc(&f.ty))).collect::<Vec<_>>().join(",");
            let ret = m.returns.as_ref().map(|r| format!(",\"returns\":\"{}\"", esc(r))).unwrap_or_default();
            let exp = if m.exported { ",\"exported\":true" } else { "" };
            format!("{{\"name\":\"{}\",\"wasm\":\"{}\",\"signature\":\"{}\",\"selector\":\"{}\",\"params\":[{}]{}{} }}", esc(&m.name), esc(&m.wasm_name), esc(&m.signature), esc(&m.selector), params, ret, exp)
        }).collect::<Vec<_>>().join(",");
        let events = self
            .events
            .iter()
            .map(|e| {
                let fields = e
                    .fields
                    .iter()
                    .map(|f| {
                        format!(
                            "{{\"name\":\"{}\",\"type\":\"{}\"}}",
                            esc(&f.name),
                            esc(&f.ty)
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(",");
                format!(
                    "{{\"name\":\"{}\",\"signature\":\"{}\",\"selector\":\"{}\",\"fields\":[{}]}}",
                    esc(&e.name),
                    esc(&e.signature),
                    esc(&e.selector),
                    fields
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "{{\"name\":\"{}\",\"state\":[{}],\"methods\":[{}],\"events\":[{}]}}",
            esc(&self.name),
            state,
            methods,
            events
        )
    }
}

pub fn abis_to_json(abis: &[ContractAbi]) -> String {
    let inner = abis
        .iter()
        .map(|a| a.to_json())
        .collect::<Vec<_>>()
        .join(",");
    format!("[{}]", inner)
}

fn type_name(t: &crate::types::Type) -> String {
    t.name().unwrap_or("unknown").to_string()
}

fn abi_signature(name: &str, params: &[AbiField]) -> String {
    let tys = params
        .iter()
        .map(|p| p.ty.as_str())
        .collect::<Vec<_>>()
        .join(",");
    format!("{}({})", name, tys)
}

fn selector_hex(sig: &str) -> String {
    // MVP deterministic selector (not EVM keccak). FNV-1a 32-bit.
    let mut h: u32 = 0x811c9dc5;
    for b in sig.as_bytes() {
        h ^= *b as u32;
        h = h.wrapping_mul(0x01000193);
    }
    format!("0x{:08x}", h)
}

/// Extract a minimal ABI from desugared contract declarations.
pub fn extract_contract_abis(program: &[crate::ast::Stmt]) -> Vec<ContractAbi> {
    use crate::ast::StmtKind;
    let mut contracts: std::collections::BTreeMap<String, ContractAbi> =
        std::collections::BTreeMap::new();
    for stmt in program {
        if let StmtKind::Struct { name, fields } = &stmt.kind {
            if let Some(base) = name.strip_suffix("__State") {
                contracts
                    .entry(base.to_string())
                    .or_insert(ContractAbi {
                        name: base.to_string(),
                        state: vec![],
                        methods: vec![],
                        events: vec![],
                    })
                    .state = fields
                    .iter()
                    .enumerate()
                    .map(|(i, (n, t))| AbiField {
                        name: n.clone(),
                        ty: type_name(t),
                        slot: Some(i),
                    })
                    .collect();
            } else if let Some((contract, ev)) = name.split_once("__Event__") {
                let abi = contracts
                    .entry(contract.to_string())
                    .or_insert(ContractAbi {
                        name: contract.to_string(),
                        state: vec![],
                        methods: vec![],
                        events: vec![],
                    });
                let fields = fields
                    .iter()
                    .map(|(n, t)| AbiField {
                        name: n.clone(),
                        ty: type_name(t),
                        slot: None,
                    })
                    .collect::<Vec<_>>();
                let signature = abi_signature(ev, &fields);
                let selector = selector_hex(&signature);
                abi.events.push(AbiEvent {
                    name: ev.to_string(),
                    fields,
                    signature,
                    selector,
                });
            }
        }
    }
    for stmt in program {
        if let StmtKind::Function {
            name,
            params,
            return_type,
            exported,
            ..
        } = &stmt.kind
        {
            if let Some((contract, method)) = name.split_once("__") {
                if method == "State" || method.contains("__Event__") {
                    continue;
                }
                if let Some(abi) = contracts.get_mut(contract) {
                    // skip injected context params (state,msg_sender,msg_value,tx_origin,tx_gas_price,block_number,block_timestamp,block_coinbase)
                    let user_params = params
                        .iter()
                        .skip(8)
                        .map(|p| AbiField {
                            name: p.name.clone(),
                            ty: p
                                .ty
                                .as_ref()
                                .map(type_name)
                                .unwrap_or_else(|| "unknown".into()),
                            slot: None,
                        })
                        .collect::<Vec<_>>();
                    let signature = abi_signature(method, &user_params);
                    let selector = selector_hex(&signature);
                    abi.methods.push(AbiMethod {
                        name: method.to_string(),
                        wasm_name: name.clone(),
                        params: user_params,
                        returns: return_type.as_ref().map(type_name),
                        exported: *exported,
                        signature,
                        selector,
                    });
                }
            }
        }
    }
    contracts.into_values().collect()
}

/// Assemble WAT to WASM bytes and append ABI marker for ABI v1 targets only.
/// ABI v0 returns assembled bytes with no marker.
pub fn assemble_wasm_bytes(wat: &str, options: CompileOptions) -> Result<Vec<u8>, CompileError_> {
    let bytes = wat::parse_str(wat).map_err(|e| {
        CompileError_::Codegen(
            CompileError::new(
                crate::error::ErrorKind::Other,
                &format!("WAT assembly failed: {e}"),
                None,
                0,
                0,
            )
            .with_code("AX-CG-0100")
            .with_stage(crate::error::DiagnosticStage::Codegen),
        )
    })?;
    match abi_marker::profile_for_target(options.abi_target) {
        Ok(None) => Ok(bytes),
        Ok(Some(profile)) => abi_marker::append_abi_v1_marker(bytes, &profile).map_err(|e| {
            CompileError_::Codegen(
                CompileError::new(
                    crate::error::ErrorKind::Other,
                    &format!("ABI v1 marker encoding failed: {e}"),
                    None,
                    0,
                    0,
                )
                .with_code("AX-CG-0101")
                .with_stage(crate::error::DiagnosticStage::Codegen),
            )
        }),
        Err(e) => Err(CompileError_::Codegen(
            CompileError::new(
                crate::error::ErrorKind::Other,
                &format!("ABI v1 marker profile selection failed: {e}"),
                None,
                0,
                0,
            )
            .with_code("AX-CG-0101")
            .with_stage(crate::error::DiagnosticStage::Codegen),
        )),
    }
}

/// Compile source to WAT and assembled WASM bytes (ABI marker appended for ABI v1 only).
pub fn compile_to_wasm_bytes_with_options(
    source: &str,
    file: Option<&str>,
    options: CompileOptions,
) -> Result<(String, Vec<u8>), CompileError_> {
    let wat = compile_to_wat_with_options(source, file, options)?;
    let bytes = assemble_wasm_bytes(&wat, options)?;
    Ok((wat, bytes))
}

/// As [`compile_to_wat`], and also report where each imported module was found.
///
/// `extra_search_paths` are tried after the working directory and `./stdlib`, so
/// a caller - a test, or a project with its own `modules/` directory - can put a
/// module somewhere specific without the loader guessing.
pub fn compile_to_wat_with_search_paths(
    source: &str,
    file: Option<&str>,
    extra_search_paths: &[std::path::PathBuf],
) -> Result<(String, Vec<String>), CompileError_> {
    compile_to_wat_with_search_paths_and_options(
        source,
        file,
        extra_search_paths,
        CompileOptions::default(),
    )
}

pub fn compile_to_wat_with_search_paths_and_options(
    source: &str,
    file: Option<&str>,
    extra_search_paths: &[std::path::PathBuf],
    options: CompileOptions,
) -> Result<(String, Vec<String>), CompileError_> {
    let (wat, imported, _) = compile_to_wat_abis_with_search_paths_and_options(
        source,
        file,
        extra_search_paths,
        options,
    )?;
    Ok((wat, imported))
}

pub fn compile_to_wat_and_abis(
    source: &str,
    file: Option<&str>,
) -> Result<(String, Vec<ContractAbi>), CompileError_> {
    compile_to_wat_and_abis_with_options(source, file, CompileOptions::default())
}

pub fn compile_to_wat_and_abis_with_options(
    source: &str,
    file: Option<&str>,
    options: CompileOptions,
) -> Result<(String, Vec<ContractAbi>), CompileError_> {
    let (wat, _, abis) =
        compile_to_wat_abis_with_search_paths_and_options(source, file, &[], options)?;
    Ok((wat, abis))
}

pub fn compile_to_wat_abis_with_search_paths(
    source: &str,
    file: Option<&str>,
    extra_search_paths: &[std::path::PathBuf],
) -> Result<(String, Vec<String>, Vec<ContractAbi>), CompileError_> {
    compile_to_wat_abis_with_search_paths_and_options(
        source,
        file,
        extra_search_paths,
        CompileOptions::default(),
    )
}

pub fn compile_to_wat_abis_with_search_paths_and_options(
    source: &str,
    file: Option<&str>,
    extra_search_paths: &[std::path::PathBuf],
    options: CompileOptions,
) -> Result<(String, Vec<String>, Vec<ContractAbi>), CompileError_> {
    let lexer = Lexer::new(source);
    let mut parser = Parser::new(lexer, file.map(|f| f.to_string()));
    let ast = parser.parse()?;

    // `import` is resolved before type checking, so an imported function is
    // registered and inferred like any other. Resolving afterwards would mean
    // type checking a call whose target does not exist yet.
    let mut loader = ModuleLoader::new();

    // A module next to the source file, and in a `stdlib/` beside it or above
    // it. `import` resolves relative to the file being compiled, not to the
    // shell's working directory: `astrixa src/app.ax` from the project root and
    // `astrixa ../src/app.ax` from elsewhere have to find the same modules.
    //
    // The ancestors are walked because a project's layout puts its modules at the
    // root while the program sits in `src/`, and relying on the working
    // directory meant the same program resolved differently depending on where
    // the command was run from.
    if let Some(file) = file {
        let mut dir = std::path::Path::new(file).parent();
        let mut hops = 0;
        while let Some(candidate) = dir {
            if !candidate.as_os_str().is_empty() {
                loader.add_search_path_first(candidate.to_path_buf());

                let stdlib = candidate.join("stdlib");
                if stdlib.is_dir() {
                    loader.add_search_path_first(stdlib);
                }
            }
            // A few levels is enough for `src/app.ax`; going to the filesystem
            // root would start picking up unrelated directories.
            hops += 1;
            if hops >= 4 {
                break;
            }
            dir = candidate.parent();
        }
    }

    for path in extra_search_paths {
        loader.add_search_path(path.clone());
    }
    let imports = loader.resolve_imports(&ast).map_err(CompileError_::Parse)?;
    // Sorted, not hash order: the loader keeps modules in a `HashMap`, and its
    // key order is seeded per process, so two compilations of the same source
    // would report the same modules in different orders.
    let mut imported_files = loader.get_all_modules().keys().cloned().collect::<Vec<_>>();
    imported_files.sort();

    // A call to an imported function is written without the module name, so it
    // is qualified here - after the imports are known and before anything reads
    // the names. Done on the program only: an imported function's body is already
    // written in terms of names the loader has arranged.
    let ast =
        crate::loader::qualify_imported_calls(&ast, &imports).map_err(CompileError_::Parse)?;

    // Imported functions go in ahead of the program's own, so a module is
    // checked before the code that calls it.
    let mut program = imports.functions.clone();
    program.extend(ast.iter().cloned());
    let abis = extract_contract_abis(&program);

    let mut checker =
        TypeChecker::new_with_abi_target(file.map(|f| f.to_string()), options.abi_target);
    checker.set_private_imports(imports.private);
    if let Err(errors) = checker.check(&program) {
        return Err(CompileError_::Type(errors));
    }

    // The symbol table lets lowering choose between the string and integer
    // host imports for `print`/`println`.
    let ir = lower_with_types_and_options(&program, checker.type_env(), options)
        .map_err(CompileError_::Lowering)?;
    let optimized = optimize_module(&ir);
    let wat = crate::codegen::wasm::generate_wasm_module_with_options_result(&optimized, options)
        .map_err(CompileError_::Codegen)?;
    let wat = crate::codegen::string_helpers::inject_string_helpers(wat, &optimized);
    Ok((wat, imported_files, abis))
}
