// Keep the public structured diagnostic type by value for API compatibility.
#![allow(clippy::result_large_err)]

use crate::ast::{Expr, ExprKind, MatchArm, Module, Param, Span, Stmt, StmtKind};
use crate::error::{CompileError, ErrorKind};
use crate::lexer::Lexer;
use crate::parser::Parser;
use crate::types::Type;
use std::collections::HashMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

pub struct ModuleLoader {
    loaded_modules: HashMap<String, Module>,
    search_paths: Vec<PathBuf>,
}

impl ModuleLoader {
    pub fn new() -> Self {
        Self {
            loaded_modules: HashMap::new(),
            search_paths: vec![PathBuf::from("."), PathBuf::from("./stdlib")],
        }
    }

    pub fn add_search_path(&mut self, path: PathBuf) {
        // Keep the order, but do not search the same place twice, so a caller
        // adding "." does not get a second miss for every module.
        if !self.search_paths.contains(&path) {
            self.search_paths.push(path);
        }
    }

    /// Search a directory containing modules, ahead of the defaults.
    ///
    /// `import` resolves relative to the file being compiled, not to the shell's
    /// working directory: `astrixa src/app.ax` from the project root and
    /// `astrixa ../src/app.ax` from elsewhere have to find the same modules.
    /// The source file's own directory comes first for that reason, then its
    /// `stdlib/`, then the defaults.
    pub fn add_search_path_first(&mut self, path: PathBuf) {
        if !self.search_paths.contains(&path) {
            self.search_paths.insert(0, path);
        }
    }

    /// Load a module by name (e.g., "math" loads "math.ax")
    /// The span of the `import` that asked for this module, threaded in.
    ///
    /// Passed rather than looked up, because the two errors below happen while
    /// resolving a name the user wrote, and the only position that identifies it
    /// is the statement naming it. Before RFC 0006 these reported line 0, and an
    /// unresolvable import is exactly the error where a line matters: a file may
    /// import several modules and the message does not say which one it could not
    /// find. `lsp/tests/differential.rs` found this — it is the one corpus
    /// program where the editor and the compiler disagreed about a line, because
    /// the editor said 1 and the compiler said 0.
    pub fn load_module(&mut self, name: &str, span: Span) -> Result<&Module, CompileError> {
        if self.loaded_modules.contains_key(name) {
            return Ok(&self.loaded_modules[name]);
        }

        let module_file = self.find_module_file(name, span)?;

        let source = fs::read_to_string(&module_file).map_err(|e| {
            CompileError::new(
                ErrorKind::ImportError,
                &format!("Failed to read module '{}': {}", name, e),
                None,
                span.start.line,
                span.start.column,
            )
        })?;

        let module = self.parse_module(name, &source)?;

        self.loaded_modules.insert(name.to_string(), module);

        Ok(&self.loaded_modules[name])
    }

    /// Find the module file in search paths
    fn find_module_file(&self, name: &str, span: Span) -> Result<PathBuf, CompileError> {
        let module_path = Path::new(name);
        if name.is_empty()
            || name.contains('\0')
            || module_path.is_absolute()
            || module_path.components().any(|component| {
                matches!(
                    component,
                    Component::ParentDir | Component::RootDir | Component::Prefix(_)
                )
            })
        {
            return Err(CompileError::new(
                ErrorKind::ImportError,
                &format!("Invalid module path '{name}'"),
                None,
                span.start.line,
                span.start.column,
            )
            .help("Use a module name or a relative subdirectory path within the search paths."));
        }

        let filename = format!("{}.ax", name);

        for search_path in &self.search_paths {
            let candidate = search_path.join(&filename);
            if candidate.is_file() {
                return Ok(candidate);
            }
        }

        Err(CompileError::new(
            ErrorKind::ImportError,
            &format!("Module '{}' not found in search paths", name),
            None,
            span.start.line,
            span.start.column,
        )
        .help(&format!(
            "Searched for '{}' in: {:?}",
            filename, self.search_paths
        )))
    }

    /// Parse module source into Module AST
    fn parse_module(&mut self, name: &str, source: &str) -> Result<Module, CompileError> {
        let lexer = Lexer::new(source);
        let mut parser = Parser::new(lexer, Some(name.to_string()));

        let statements = parser.parse()?;

        let mut imports = Vec::new();
        for stmt in &statements {
            if let StmtKind::Import(module) = &stmt.kind {
                imports.push(module.clone());
            }
        }

        Ok(Module {
            name: name.to_string(),
            imports,
            statements,
        })
    }

    /// Get a loaded module
    pub fn get_module(&self, name: &str) -> Option<&Module> {
        self.loaded_modules.get(name)
    }

    /// Get all loaded modules
    pub fn get_all_modules(&self) -> &HashMap<String, Module> {
        &self.loaded_modules
    }

    /// Turn every `import` in a program into qualified function declarations.
    ///
    /// An imported `export fn digest(text)` in `crypto.ax` becomes a top-level
    /// function named `crypto.digest`, so the call site already in the tree as
    /// `ExprKind::ModuleCall("crypto", "digest", ..)` matches it and nothing
    /// downstream needs to know modules exist. The type checker registers it
    /// like any other function - including inferring its return type from its
    /// `return` statements - and codegen emits it as `$crypto_digest`.
    ///
    /// A module's *private* functions are included too, so that an exported one
    /// can call a helper, but their names are recorded in
    /// [`ResolvedImports::private`] and the type checker refuses a call to them
    /// from outside the module. Without that, `export` would mean nothing: a
    /// helper would have to be exported to be usable at all.
    ///
    /// Imports may nest, so a module can import another; `seen` breaks the cycle
    /// that a mutual import would otherwise loop on.
    pub fn resolve_imports(&mut self, stmts: &[Stmt]) -> Result<ResolvedImports, CompileError> {
        let mut exported = Vec::new();
        let mut private = Vec::new();
        let mut private_owners: std::collections::HashMap<String, String> =
            std::collections::HashMap::new();
        let mut names = Vec::new();
        let mut completed: Vec<String> = Vec::new();
        let mut active: Vec<String> = Vec::new();

        // Every struct a module declares, under its own bare name, so the
        // importing program can be told which of its annotations name one.
        let mut structs: std::collections::HashMap<String, Vec<String>> =
            std::collections::HashMap::new();

        for stmt in stmts {
            if let StmtKind::Import(name) = &stmt.kind {
                // The entry point's own import, at the line it is written on. A
                // module that cannot be found is the most common first error a
                // person writing an import meets, and "Module 'x' not found" with
                // no line is a message that has to be matched to a statement by
                // eye.
                self.resolve_one(
                    name,
                    stmt.span,
                    &mut exported,
                    &mut private,
                    &mut private_owners,
                    &mut completed,
                    &mut active,
                    &mut structs,
                )?;
                names.push(name.clone());
            }
        }

        // The private names are collected from the statements as they are built,
        // so the set cannot drift from what was actually injected.
        let mut functions = private;
        functions.extend(exported);

        Ok(ResolvedImports {
            functions,
            private: private_owners,
            modules: names,
            structs,
        })
    }

    /// Build the exported interface visible from one module's own imports.
    ///
    /// The top-level program is qualified after all its imports are collected,
    /// but imported module bodies also need their own imports resolved. Walk
    /// that module's transitive dependency graph separately so sibling imports
    /// from the entry point cannot leak into its scope.
    fn module_import_interface(&self, module: &Module) -> Result<ResolvedImports, CompileError> {
        let mut visited = vec![module.name.clone()];
        let mut dependencies = Vec::new();
        let mut pending = module
            .statements
            .iter()
            .rev()
            .filter_map(|stmt| match &stmt.kind {
                StmtKind::Import(name) => Some((name.clone(), stmt.span)),
                _ => None,
            })
            .collect::<Vec<_>>();

        while let Some((name, span)) = pending.pop() {
            if visited.iter().any(|visited| visited == &name) {
                continue;
            }
            let dependency = self.loaded_modules.get(&name).ok_or_else(|| {
                CompileError::new(
                    ErrorKind::ImportError,
                    &format!("Module '{name}' was not loaded during import resolution"),
                    None,
                    span.start.line,
                    span.start.column,
                )
            })?;
            visited.push(name.clone());
            dependencies.push((name, dependency.clone()));
            for stmt in dependency.statements.iter().rev() {
                if let StmtKind::Import(nested) = &stmt.kind {
                    pending.push((nested.clone(), stmt.span));
                }
            }
        }

        let mut imports = ResolvedImports::default();
        for (module_name, dependency) in dependencies {
            imports.modules.push(module_name.clone());
            for stmt in &dependency.statements {
                match &stmt.kind {
                    StmtKind::Struct {
                        name: struct_name, ..
                    } => {
                        imports
                            .structs
                            .entry(module_name.clone())
                            .or_default()
                            .push(struct_name.clone());
                    }
                    StmtKind::Function {
                        name: function_name,
                        exported: true,
                        ..
                    } => {
                        let mut declaration = stmt.clone();
                        if let StmtKind::Function { name, .. } = &mut declaration.kind {
                            *name = format!("{module_name}.{function_name}");
                        }
                        imports.functions.push(declaration);
                    }
                    _ => {}
                }
            }
        }

        Ok(imports)
    }

    /// Load one module and append its functions, prefixed.
    #[allow(clippy::too_many_arguments)]
    fn resolve_one(
        &mut self,
        name: &str,
        span: Span,
        exported: &mut Vec<Stmt>,
        private: &mut Vec<Stmt>,
        private_owners: &mut std::collections::HashMap<String, String>,
        completed: &mut Vec<String>,
        active: &mut Vec<String>,
        structs: &mut std::collections::HashMap<String, Vec<String>>,
    ) -> Result<(), CompileError> {
        if let Some(start) = active.iter().position(|active| active == name) {
            let mut cycle = active[start..].to_vec();
            cycle.push(name.to_string());
            return Err(CompileError::new(
                ErrorKind::ImportError,
                &format!("Circular module import: {}", cycle.join(" -> ")),
                None,
                span.start.line,
                span.start.column,
            )
            .help("Restructure the modules to remove the circular import."));
        }
        if completed.iter().any(|completed| completed == name) {
            // A completed module is only expanded once, which makes a diamond
            // import share one set of declarations.
            return Ok(());
        }
        active.push(name.to_string());

        let module = self.load_module(name, span)?.clone();

        // A module's own source is written in its own world: `Point` in a
        // signature, an annotation, or a record literal means the `Point` this
        // module declares. The checker only has the qualified `shapes.Point`,
        // so the rewrite belongs to the module rather than to whoever imports
        // it. Walking the whole statement list at once — rather than patching
        // params and returns where they are read below — is what reaches a
        // record literal inside a body, a `let` annotation, and every nested
        // expression, with one rule and one place for it.
        let module = rewrite_local_struct_names_in_module(module)?;

        // A module may import further modules, and they are prefixed with their
        // own name so `a.b.fn` is reachable from the importing file.
        //
        // A nested import is reported at its *own* statement, not at the import
        // that led here. A file whose module `a` imports a missing `b` should
        // point at the `import b` inside `a.ax` — a different file, and a
        // different line from the `import a` in the entry point.
        for stmt in &module.statements {
            if let StmtKind::Import(nested) = &stmt.kind {
                self.resolve_one(
                    nested,
                    stmt.span,
                    exported,
                    private,
                    private_owners,
                    completed,
                    active,
                    structs,
                )?;
            }
        }

        let nested_imports = self.module_import_interface(&module)?;
        let statements = qualify_imported_calls(&module.statements, &nested_imports)?;
        let module = Module {
            statements,
            ..module
        };

        // A struct a module declares is a fact about that module, so it is
        // registered under the module's own name here rather than being left for
        // the importing program to find. The name is recorded as written: the
        // importing file has to ask for it as `module.Struct`, and that is the
        // only spelling that reaches it, which is what keeps two modules
        // declaring `Point` from colliding.
        for stmt in &module.statements {
            if let StmtKind::Struct {
                name: struct_name,
                fields,
            } = &stmt.kind
            {
                structs
                    .entry(name.to_string())
                    .or_default()
                    .push(struct_name.clone());

                // A field that names another record keeps the name it was
                // written with, and a record declared in the same module is
                // rewritten to the module's own qualified form so that the
                // importing program's records table sees one name for it. A
                // field naming a primitive, or a record the module does not
                // declare, is left alone.
                let fields = fields
                    .iter()
                    .map(|(field_name, ty)| {
                        let rewritten = qualify_module_type(ty, &module, name);
                        (field_name.clone(), rewritten)
                    })
                    .collect();

                let declaration = Stmt::new(
                    StmtKind::Struct {
                        name: format!("{name}.{struct_name}"),
                        fields,
                    },
                    stmt.span,
                );
                exported.push(declaration);
            }
        }

        for stmt in &module.statements {
            if let StmtKind::Function {
                name: fn_name,
                params,
                body,
                return_type,
                exported: is_exported,
                ..
            } = &stmt.kind
            {
                // Carries the declared function's own span. The declaration is
                // synthesised - only the name is rewritten - so a diagnostic about
                // it should point at the function in the module file, which is where
                // the user wrote it.
                //
                // The annotation is rewritten here rather than left to
                // `qualify_stmt` on the importing program: a module's own body is
                // written in its own world, where `Point` means `shapes.Point`, and
                // that rewrite belongs to the module, not to whoever imports it. It
                // is the same reason a field that names another record is rewritten
                // in the declaration above.
                let rewritten_params = params
                    .iter()
                    .map(|param| Param {
                        name: param.name.clone(),
                        ty: param
                            .ty
                            .as_ref()
                            .map(|ty| qualify_module_type(ty, &module, name)),
                    })
                    .collect();
                let rewritten_return = return_type
                    .as_ref()
                    .map(|ty| qualify_module_type(ty, &module, name));

                let declaration = Stmt::new(
                    StmtKind::Function {
                        name: format!("{name}.{fn_name}"),
                        params: rewritten_params,
                        return_type: rewritten_return,
                        body: body.clone(),
                        exported: *is_exported,
                    },
                    stmt.span,
                );

                if *is_exported {
                    exported.push(declaration);
                } else {
                    // A private helper keeps its bare name. Its own module calls
                    // it as `floor(n)`, and rewriting that call to a qualified
                    // name would mean walking and rewriting the module's whole
                    // expression tree. Keeping the bare name means the call
                    // resolves as it stands, and the type checker refuses it
                    // from outside the module - which is the only thing that
                    // distinguishes the two cases.
                    if let Some(owner) = private.iter().find_map(|existing| match &existing.kind {
                        StmtKind::Function { name, .. } if name == fn_name => Some(name.clone()),
                        _ => None,
                    }) {
                        return Err(CompileError::new(
                            ErrorKind::Other,
                            &format!(
                                "modules '{}' and '{}' both define a private function '{}'. Private functions share one namespace, so they need distinct names",
                                owner, name, fn_name
                            ),
                            None,
                            span.start.line,
                            span.start.column,
                        )
                        .help("rename one of them, or mark it 'export' and call it as module.name"));
                    }

                    private_owners.insert(fn_name.clone(), name.to_string());
                    // Rewritten the same way an exported one is: a private
                    // helper's annotation names a record of its own module too,
                    // and leaving it bare would make the helper's own body a
                    // type error the moment it used one.
                    let private_params = params
                        .iter()
                        .map(|param| Param {
                            name: param.name.clone(),
                            ty: param
                                .ty
                                .as_ref()
                                .map(|ty| qualify_module_type(ty, &module, name)),
                        })
                        .collect();
                    let private_return = return_type
                        .as_ref()
                        .map(|ty| qualify_module_type(ty, &module, name));
                    private.push(Stmt::new(
                        StmtKind::Function {
                            name: fn_name.clone(),
                            params: private_params,
                            return_type: private_return,
                            body: body.clone(),
                            exported: false,
                        },
                        stmt.span,
                    ));
                }
            }
        }

        active.pop();
        completed.push(name.to_string());
        Ok(())
    }
}

/// The functions an `import` brought in.
#[derive(Debug, Default)]
pub struct ResolvedImports {
    /// Every function to lower, exported and private alike, already renamed to
    /// their qualified `module.function` form.
    pub functions: Vec<Stmt>,
    /// Private function names, mapped to the module that owns them. Only the
    /// owning module may call one.
    pub private: std::collections::HashMap<String, String>,
    /// The module names that were imported, for diagnostics.
    pub modules: Vec<String>,
    /// Each imported module's structs, under their own bare names.
    ///
    /// Used only to tell an annotation that names an imported record from one
    /// that names nothing at all, so the two can be reported differently. The
    /// declarations themselves are in `functions`, under `module.Struct`.
    pub structs: std::collections::HashMap<String, Vec<String>>,
}

/// Whether `module` declares a struct called `name`.
///
/// Asked of the module rather than of the program, because a field's type is
/// written in the module's own world: `Point` inside `shapes.ax` means
/// `shapes.Point`, and the rewrite in `resolve_one` is what makes that true for
/// the file that imports it.
fn module_declares_struct(module: &Module, name: &str) -> bool {
    module.statements.iter().any(
        |stmt| matches!(&stmt.kind, StmtKind::Struct { name: declared, .. } if declared == name),
    )
}

fn qualify_module_type(ty: &Type, module: &Module, module_name: &str) -> Type {
    match ty {
        Type::Record(target) if module_declares_struct(module, target) => {
            Type::Record(format!("{module_name}.{target}"))
        }
        Type::Array(element) => {
            Type::Array(Box::new(qualify_module_type(element, module, module_name)))
        }
        _ => ty.clone(),
    }
}

/// Rewrite a module's own bare struct names to their qualified form.
///
/// A module's source says `Point`, and the records table the checker runs
/// against has only `shapes.Point`. Every name the module wrote — a field
/// type, a parameter, a return type, a `let` annotation, a record literal —
/// is rewritten here, once, so nothing downstream has to know that the two
/// spellings are one record. A name that already carries a dot, or that the
/// module does not declare, is left alone: the first is already qualified,
/// and the second is either a primitive or a record from an imported module,
/// which is the importing file's business and not this pass's.
fn rewrite_local_struct_names_in_module(module: Module) -> Result<Module, CompileError> {
    let mut own: Vec<&str> = Vec::new();
    for stmt in &module.statements {
        if let StmtKind::Struct { name, .. } = &stmt.kind {
            own.push(name);
        }
    }
    if own.is_empty() {
        return Ok(module);
    }

    // The map `resolve_struct_name` reads: one candidate per bare name, and
    // the qualified form is `module.bare`. The module's own structs are the
    // only entries, so a bare name this module does not declare stays as
    // written and reaches the checker unchanged.
    let mut local_map: HashMap<&str, Vec<String>> = HashMap::new();
    for bare in &own {
        local_map
            .entry(*bare)
            .or_default()
            .push(format!("{}.{}", module.name, bare));
    }

    // The empty `exported` and `local` lists mean this pass rewrites nothing
    // but types: a call to another function in the same module is written bare
    // and must stay bare (private helpers are registered under their bare
    // names, and exported ones the checker resolves by the module's own
    // context), and a `let` binding is a value name, not a type. The empty
    // `local_structs` is the shadow list, not a rewrite target — a module
    // declaring `Point` wants its own bare `Point` rewritten, not preserved.
    let empty_fns: HashMap<&str, Vec<String>> = HashMap::new();
    let empty_local: Vec<&str> = Vec::new();
    let no_shadow: &[&str] = &[];

    let mut out = Vec::with_capacity(module.statements.len());
    for stmt in &module.statements {
        qualify_stmt(
            stmt,
            &empty_fns,
            &empty_local,
            &local_map,
            no_shadow,
            &mut out,
        )?;
    }

    Ok(Module {
        statements: out,
        ..module
    })
}

impl Default for ModuleLoader {
    /// Uses the same search paths as [`ModuleLoader::new`]: the working
    /// directory and `./stdlib`, which is where a project's own modules and the
    /// bundled ones live.
    fn default() -> Self {
        Self::new()
    }
}

/// Rewrite calls to imported functions so they carry the module name.
///
/// `import "math"` followed by `floor(n)` reads as though the function were
/// local, and the loader has already renamed that function to `math.floor`, so
/// the call as written resolves to nothing. This turns it into `math.floor(n)`
/// before the type checker sees it.
///
/// Two rules keep it from guessing wrongly. A function the program declares
/// itself always wins, so a local `floor` is not rewritten to `math.floor`. And
/// a name that two imported modules both export is an error rather than a coin
/// toss - a silently chosen module would make the program's meaning depend on
/// import order.
pub fn qualify_imported_calls(
    stmts: &[Stmt],
    resolved: &ResolvedImports,
) -> Result<Vec<Stmt>, CompileError> {
    // What each imported module exports, as bare name -> qualified name.
    let mut exported: HashMap<&str, Vec<String>> = HashMap::new();
    for decl in &resolved.functions {
        let StmtKind::Function {
            name: qualified,
            exported: is_exported,
            ..
        } = &decl.kind
        else {
            continue;
        };
        if !is_exported {
            continue;
        }
        let Some((_, bare)) = qualified.rsplit_once('.') else {
            continue;
        };
        let candidates = exported.entry(bare).or_default();
        if !candidates.contains(qualified) {
            candidates.push(qualified.clone());
        }
    }
    for module in &resolved.modules {
        exported.entry(module).or_default();
    }

    // Every struct every imported module declares, under its bare name, so an
    // annotation or a record literal that names one can be rewritten the same
    // way a call is. A local declaration shadows it, which is the rule for a
    // function and is the rule here too.
    let mut imported_structs: HashMap<&str, Vec<String>> = HashMap::new();
    for (module, names) in &resolved.structs {
        for bare in names {
            let candidates = imported_structs.entry(bare.as_str()).or_default();
            let qualified = format!("{module}.{bare}");
            if !candidates.contains(&qualified) {
                candidates.push(qualified);
            }
        }
    }
    let mut local_structs: Vec<&str> = Vec::new();
    collect_local_struct_names(stmts, &mut local_structs);

    // The program's own functions, which shadow anything imported.
    let mut local: Vec<&str> = Vec::new();
    collect_local_function_names(stmts, &mut local);

    let mut out = Vec::with_capacity(stmts.len());
    for stmt in stmts {
        qualify_stmt(
            stmt,
            &exported,
            &local,
            &imported_structs,
            &local_structs,
            &mut out,
        )?;
    }
    Ok(out)
}

fn collect_local_function_names<'a>(stmts: &'a [Stmt], out: &mut Vec<&'a str>) {
    for stmt in stmts {
        if let StmtKind::Function { name, .. } = &stmt.kind {
            out.push(name);
        }
    }
}

fn collect_local_struct_names<'a>(stmts: &'a [Stmt], out: &mut Vec<&'a str>) {
    for stmt in stmts {
        if let StmtKind::Struct { name, .. } = &stmt.kind {
            out.push(name);
        }
    }
}

/// The qualified form of a struct name, or the name as written.
///
/// A local declaration shadows an imported one, and a name two imported modules
/// both declare is an error rather than a coin toss — the same two rules
/// `resolve_qualified` applies to a function, for the same reason: a silently
/// chosen module would make the program's meaning depend on import order.
fn resolve_struct_name<'a>(
    name: &'a str,
    imported: &HashMap<&'a str, Vec<String>>,
    local: &[&'a str],
) -> Result<String, String> {
    if name.contains('.') || local.contains(&name) {
        return Ok(name.to_string());
    }
    let Some(candidates) = imported.get(name) else {
        return Ok(name.to_string());
    };
    let mut candidates = candidates.clone();
    candidates.sort();
    candidates.dedup();
    if candidates.len() == 1 {
        return Ok(candidates[0].clone());
    }
    // Sorted before they are named: the candidate list is built by iterating
    // the modules' `HashMap`, whose order is seeded per process, so the two
    // modules could swap places in this message between otherwise identical
    // compilations.
    Err(format!(
        "'{}' is a struct exported by more than one imported module ({}); write it as module.{}",
        name,
        candidates.join(", "),
        name
    ))
}

/// Find the qualified form of `name`, or explain why there isn't one.
fn resolve_qualified(
    name: &str,
    exported: &HashMap<&str, Vec<String>>,
) -> Option<Result<String, String>> {
    if name.contains('.') {
        return None;
    }
    let candidates = exported.get(name)?;
    let mut unique = Vec::with_capacity(candidates.len());
    for candidate in candidates {
        if !unique.contains(candidate) {
            unique.push(candidate.clone());
        }
    }

    if unique.len() == 1 {
        return Some(Ok(unique[0].clone()));
    }
    if unique.is_empty() {
        return Some(Err(format!(
            "module '{}' is imported but exports nothing",
            name
        )));
    }
    Some(Err(format!(
        "'{}' is exported by more than one imported module ({}); qualify it",
        name,
        unique.join(", ")
    )))
}

fn qualify_stmt(
    stmt: &Stmt,
    exported: &HashMap<&str, Vec<String>>,
    local: &[&str],
    structs: &HashMap<&str, Vec<String>>,
    local_structs: &[&str],
    out: &mut Vec<Stmt>,
) -> Result<(), CompileError> {
    // Every rebuilt statement keeps `stmt.span`, for the reason given in
    // `qualify_expr`: only the names inside change, so the statement is still in
    // the place it was written.
    let span = stmt.span;
    let push = |out: &mut Vec<Stmt>, kind: StmtKind| out.push(Stmt::new(kind, span));

    match &stmt.kind {
        StmtKind::Function {
            name,
            params,
            return_type,
            body,
            exported: is_exported,
        } => {
            // A type annotation is a name that can be a record, and a record
            // declared in an imported module is reached as `module.Struct`. The
            // same two shadows a call obeys apply: a local declaration wins, and
            // a name two modules both export is an error rather than a guess.
            let rewritten_params = params
                .iter()
                .map(|param| {
                    Ok(Param {
                        name: param.name.clone(),
                        ty: param
                            .ty
                            .as_ref()
                            .map(|ty| qualify_type(ty, structs, local_structs, stmt.span))
                            .transpose()?,
                    })
                })
                .collect::<Result<Vec<_>, CompileError>>()?;
            let rewritten_return = return_type
                .as_ref()
                .map(|ty| qualify_type(ty, structs, local_structs, stmt.span))
                .transpose()?;

            let mut inner = Vec::with_capacity(body.len());
            for s in body {
                qualify_stmt(s, exported, local, structs, local_structs, &mut inner)?;
            }
            push(
                out,
                StmtKind::Function {
                    name: name.clone(),
                    params: rewritten_params,
                    return_type: rewritten_return,
                    body: inner,
                    exported: *is_exported,
                },
            );
        }
        StmtKind::If {
            condition,
            then_body,
            else_body,
        } => {
            let condition = qualify_expr(condition, exported, local, structs, local_structs)?;
            let mut inner = Vec::with_capacity(then_body.len());
            for s in then_body {
                qualify_stmt(s, exported, local, structs, local_structs, &mut inner)?;
            }
            let else_body = match else_body {
                Some(body) => {
                    let mut nested = Vec::with_capacity(body.len());
                    for s in body {
                        qualify_stmt(s, exported, local, structs, local_structs, &mut nested)?;
                    }
                    Some(nested)
                }
                None => None,
            };
            push(
                out,
                StmtKind::If {
                    condition,
                    then_body: inner,
                    else_body,
                },
            );
        }
        StmtKind::While { condition, body } => {
            let condition = qualify_expr(condition, exported, local, structs, local_structs)?;
            let mut inner = Vec::with_capacity(body.len());
            for s in body {
                qualify_stmt(s, exported, local, structs, local_structs, &mut inner)?;
            }
            push(
                out,
                StmtKind::While {
                    condition,
                    body: inner,
                },
            );
        }
        StmtKind::Block(inner) => {
            let mut nested = Vec::with_capacity(inner.len());
            for s in inner {
                qualify_stmt(s, exported, local, structs, local_structs, &mut nested)?;
            }
            push(out, StmtKind::Block(nested));
        }
        StmtKind::ForScope { name, body } => {
            let mut nested = Vec::with_capacity(body.len());
            for s in body {
                qualify_stmt(s, exported, local, structs, local_structs, &mut nested)?;
            }
            push(
                out,
                StmtKind::ForScope {
                    name: name.clone(),
                    body: nested,
                },
            );
        }
        StmtKind::Expression(e) => {
            push(
                out,
                StmtKind::Expression(qualify_expr(e, exported, local, structs, local_structs)?),
            );
        }
        StmtKind::Return(e) => {
            // A bare `return` has no expression to qualify.
            let e = e
                .as_ref()
                .map(|e| qualify_expr(e, exported, local, structs, local_structs))
                .transpose()?;
            push(out, StmtKind::Return(e));
        }
        StmtKind::Let { name, ty, value } => {
            let value = qualify_expr(value, exported, local, structs, local_structs)?;
            // A written annotation is a name that can be a record, so it is
            // rewritten the same way a parameter's is.
            let ty = ty
                .as_ref()
                .map(|ty| qualify_type(ty, structs, local_structs, stmt.span))
                .transpose()?;
            push(
                out,
                StmtKind::Let {
                    name: name.clone(),
                    ty,
                    value,
                },
            );
        }
        StmtKind::Assign { name, value } => {
            let value = qualify_expr(value, exported, local, structs, local_structs)?;
            push(
                out,
                StmtKind::Assign {
                    name: name.clone(),
                    value,
                },
            );
        }
        StmtKind::IndexAssign { base, index, value } => {
            let base = qualify_expr(base, exported, local, structs, local_structs)?;
            let index = qualify_expr(index, exported, local, structs, local_structs)?;
            let value = qualify_expr(value, exported, local, structs, local_structs)?;
            push(
                out,
                StmtKind::IndexAssign {
                    base: Box::new(base),
                    index: Box::new(index),
                    value: Box::new(value),
                },
            );
        }
        // `p.x = double(3)` — same three parts as an index write, one of them
        // spelled as a name instead of an expression. The field name is fixed by
        // the record's declaration, so it is carried across as written, while the
        // base and the value are expressions and both are walked. Leaving this
        // form to the old catch-all meant an assignment to a field rejected the
        // same call the line before it accepted, as a missing function.
        StmtKind::FieldAssign { base, field, value } => {
            let base = qualify_expr(base, exported, local, structs, local_structs)?;
            let value = qualify_expr(value, exported, local, structs, local_structs)?;
            push(
                out,
                StmtKind::FieldAssign {
                    base: Box::new(base),
                    field: field.clone(),
                    value,
                },
            );
        }
        // `panic(double(3))` — the message is an expression like any other. It
        // is usually a string literal, and that is likely why this one went
        // unnoticed: the ordinary case has nothing inside it to qualify.
        StmtKind::Panic(message) => {
            push(
                out,
                StmtKind::Panic(qualify_expr(
                    message,
                    exported,
                    local,
                    structs,
                    local_structs,
                )?),
            );
        }
        // Two bodies rather than one, and the binding is a name the statement
        // introduces rather than an expression, so it is cloned. A call in
        // either body is unqualified without this: the arm above copied both
        // lists wholesale, so `try { println(double(3)) }` failed while the
        // same call outside a `try` compiled.
        StmtKind::TryCatch {
            try_body,
            catch_var,
            catch_body,
        } => {
            let mut try_inner = Vec::with_capacity(try_body.len());
            for s in try_body {
                qualify_stmt(s, exported, local, structs, local_structs, &mut try_inner)?;
            }
            let mut catch_inner = Vec::with_capacity(catch_body.len());
            for s in catch_body {
                qualify_stmt(s, exported, local, structs, local_structs, &mut catch_inner)?;
            }
            push(
                out,
                StmtKind::TryCatch {
                    try_body: try_inner,
                    catch_var: catch_var.clone(),
                    catch_body: catch_inner,
                },
            );
        }
        // These four hold no expression, so there is nothing inside them for a
        // name to sit in: an import names a file, a struct declares fields, and
        // break and continue carry nothing at all. Naming them rather than
        // taking a catch-all is what makes a new statement kind fail to compile
        // here instead of silently skipping its expressions — which is how the
        // three arms above went missing.
        StmtKind::Struct { name, fields } => {
            let fields = fields
                .iter()
                .map(|(field, ty)| {
                    Ok((
                        field.clone(),
                        qualify_type(ty, structs, local_structs, stmt.span)?,
                    ))
                })
                .collect::<Result<Vec<_>, CompileError>>()?;
            push(
                out,
                StmtKind::Struct {
                    name: name.clone(),
                    fields,
                },
            );
        }
        StmtKind::Import(_) | StmtKind::Break | StmtKind::Continue => push(out, stmt.kind.clone()),
    }
    Ok(())
}

fn qualify_expr(
    expr: &Expr,
    exported: &HashMap<&str, Vec<String>>,
    local: &[&str],
    structs: &HashMap<&str, Vec<String>>,
    local_structs: &[&str],
) -> Result<Expr, CompileError> {
    // Every rebuilt node keeps `expr.span`. Qualifying a name does not move the
    // expression - `ai.generate("x")` and `generate("x")` are the same text in
    // the same place - so the span is carried through unchanged rather than
    // recomputed. Recomputing it would be wrong as well as pointless: this pass
    // runs after parsing, so nothing here has a position other than the one it
    // was given.
    let span = expr.span;

    Ok(Expr::new(
        match &expr.kind {
            ExprKind::Call(name, args) => {
                // A local declaration shadows an import of the same name, so the
                // name is left alone and resolves as written.
                if !local.contains(&name.as_str()) {
                    match resolve_qualified(name, exported) {
                        Some(Ok(qualified)) => {
                            let mut new_args = Vec::with_capacity(args.len());
                            for arg in args {
                                new_args.push(qualify_expr(
                                    arg,
                                    exported,
                                    local,
                                    structs,
                                    local_structs,
                                )?);
                            }
                            return Ok(Expr::new(ExprKind::Call(qualified, new_args), span));
                        }
                        Some(Err(message)) => {
                            // The one diagnostic in this pass that had no
                            // position. It has one to point at: the call being
                            // qualified, which is where the name that could not
                            // be resolved was written.
                            //
                            // The file name is still absent, because
                            // `qualify_expr` is a free function and the file is a
                            // field of the loader that called it — threading it
                            // through would touch about twenty call sites for one
                            // diagnostic. The message names the symbol and the
                            // ambiguity is between two imported modules of a single
                            // entry point, so a line and column without a file is
                            // the useful half rather than none of it. Passing the
                            // file as well is left for whoever wants it.
                            return Err(CompileError::new(
                                ErrorKind::Other,
                                &message,
                                None,
                                span.start.line,
                                span.start.column,
                            ));
                        }
                        None => {}
                    }
                }
                let mut new_args = Vec::with_capacity(args.len());
                for arg in args {
                    new_args.push(qualify_expr(arg, exported, local, structs, local_structs)?);
                }
                ExprKind::Call(name.clone(), new_args)
            }
            ExprKind::Add(a, b) => {
                binary(a, b, exported, local, structs, local_structs, ExprKind::Add)?
            }
            ExprKind::Sub(a, b) => {
                binary(a, b, exported, local, structs, local_structs, ExprKind::Sub)?
            }
            ExprKind::Mul(a, b) => {
                binary(a, b, exported, local, structs, local_structs, ExprKind::Mul)?
            }
            ExprKind::Div(a, b) => {
                binary(a, b, exported, local, structs, local_structs, ExprKind::Div)?
            }
            ExprKind::Mod(a, b) => {
                binary(a, b, exported, local, structs, local_structs, ExprKind::Mod)?
            }
            ExprKind::And(a, b) => {
                binary(a, b, exported, local, structs, local_structs, ExprKind::And)?
            }
            ExprKind::Or(a, b) => {
                binary(a, b, exported, local, structs, local_structs, ExprKind::Or)?
            }
            // The comparisons, which used to fall through untouched. `if double(3)
            // == 6` is an `Eq` wrapping a `Call`, and a pass that only walked
            // arithmetic and logic left the call as written — so the program
            // failed with "no function named 'double'" while the same call on its
            // own line compiled.
            ExprKind::Eq(a, b) => {
                binary(a, b, exported, local, structs, local_structs, ExprKind::Eq)?
            }
            ExprKind::Ne(a, b) => {
                binary(a, b, exported, local, structs, local_structs, ExprKind::Ne)?
            }
            ExprKind::Lt(a, b) => {
                binary(a, b, exported, local, structs, local_structs, ExprKind::Lt)?
            }
            ExprKind::Le(a, b) => {
                binary(a, b, exported, local, structs, local_structs, ExprKind::Le)?
            }
            ExprKind::Gt(a, b) => {
                binary(a, b, exported, local, structs, local_structs, ExprKind::Gt)?
            }
            ExprKind::Ge(a, b) => {
                binary(a, b, exported, local, structs, local_structs, ExprKind::Ge)?
            }
            ExprKind::Index(a, b) => ExprKind::Index(
                Box::new(qualify_expr(a, exported, local, structs, local_structs)?),
                Box::new(qualify_expr(b, exported, local, structs, local_structs)?),
            ),
            ExprKind::Not(inner) => ExprKind::Not(Box::new(qualify_expr(
                inner,
                exported,
                local,
                structs,
                local_structs,
            )?)),
            // `-double(3)` is a `Neg` around a `Call`, and a prefix minus is the
            // same kind of container an `if` condition is.
            ExprKind::Neg(inner) => ExprKind::Neg(Box::new(qualify_expr(
                inner,
                exported,
                local,
                structs,
                local_structs,
            )?)),
            ExprKind::Array(items) => {
                let mut new_items = Vec::with_capacity(items.len());
                for item in items {
                    new_items.push(qualify_expr(item, exported, local, structs, local_structs)?);
                }
                ExprKind::Array(new_items)
            }
            // `p.x` — the field name is fixed by the record's declaration, so
            // only the base is an expression that can contain a call.
            ExprKind::Field(base, name) => ExprKind::Field(
                Box::new(qualify_expr(base, exported, local, structs, local_structs)?),
                name.clone(),
            ),
            // `P { x: double(3) }` — every field's value is an expression, and
            // the fields' own names are declarations rather than references, so
            // they are carried across as written. The *record's* name is a
            // reference, though: `Point { .. }` in a file that imports `shapes`
            // means `shapes.Point`, and rewriting it here is what lets the
            // program construct a record the module declared.
            ExprKind::RecordLit(name, fields) => {
                let name =
                    resolve_struct_name(name, structs, local_structs).map_err(|message| {
                        CompileError::new(
                            ErrorKind::Other,
                            &message,
                            None,
                            span.start.line,
                            span.start.column,
                        )
                    })?;
                let mut qualified = Vec::with_capacity(fields.len());
                for (field, value) in fields {
                    qualified.push((
                        field.clone(),
                        qualify_expr(value, exported, local, structs, local_structs)?,
                    ));
                }
                ExprKind::RecordLit(name, qualified)
            }
            // `math.double(triple(2))` — the qualifier is written out, so the
            // callee is left exactly as it was; the arguments are ordinary
            // expressions and one of them is a bare imported name.
            ExprKind::ModuleCall(module, function, args) => {
                let mut new_args = Vec::with_capacity(args.len());
                for arg in args {
                    new_args.push(qualify_expr(arg, exported, local, structs, local_structs)?);
                }
                ExprKind::ModuleCall(module.clone(), function.clone(), new_args)
            }
            // Both halves of a `match` are expressions: the scrutinee, and each
            // arm's body. A pattern is not — it names values, it does not call
            // them — so it is cloned rather than walked.
            ExprKind::Match(scrutinee, arms) => {
                let scrutinee = Box::new(qualify_expr(
                    scrutinee,
                    exported,
                    local,
                    structs,
                    local_structs,
                )?);
                let mut qualified = Vec::with_capacity(arms.len());
                for arm in arms {
                    qualified.push(MatchArm {
                        pattern: arm.pattern.clone(),
                        body: qualify_expr(&arm.body, exported, local, structs, local_structs)?,
                    });
                }
                ExprKind::Match(scrutinee, qualified)
            }
            // Every remaining variant is a literal or a name: there is nothing
            // inside them to qualify. Naming them rather than taking a
            // catch-all is what makes a new expression kind fail to compile
            // here instead of silently skipping its subexpressions — which is
            // exactly how the arms above went missing.
            ExprKind::Number(_)
            | ExprKind::U64(_)
            | ExprKind::Float(_)
            | ExprKind::Bool(_)
            | ExprKind::String(_)
            | ExprKind::Identifier(_) => expr.kind.clone(),
        },
        span,
    ))
}

/// Rewrite a type annotation that may name an imported record.
///
/// The name is the only part that moves. `-> Point` in a file that imports
/// `shapes` becomes `-> shapes.Point`, and a parameter `p: Point` becomes
/// `p: shapes.Point`, so the type checker sees the same name the loader
/// registered the declaration under. Anything that is not a record — a
/// primitive, or a name already written as `module.Struct` — is returned as it
/// was.
///
/// An ambiguous imported name is reported at the type annotation where it was
/// written rather than being left for the type checker to misreport as unknown.
fn qualify_type(
    ty: &Type,
    structs: &HashMap<&str, Vec<String>>,
    local_structs: &[&str],
    span: Span,
) -> Result<Type, CompileError> {
    match ty {
        Type::Record(name) => resolve_struct_name(name, structs, local_structs)
            .map(Type::Record)
            .map_err(|message| {
                CompileError::new(
                    ErrorKind::Other,
                    &message,
                    None,
                    span.start.line,
                    span.start.column,
                )
            }),
        Type::Array(element) => Ok(Type::Array(Box::new(qualify_type(
            element,
            structs,
            local_structs,
            span,
        )?))),
        _ => Ok(ty.clone()),
    }
}

/// Rebuilds a binary node with both operands qualified.
///
/// Returns the `ExprKind` and not a whole `Expr`, because the caller wraps every
/// arm of its match in one `Expr::new` with the span it carried in — so a span
/// attached here would have to be threaded in and then overwritten.
fn binary(
    a: &Expr,
    b: &Expr,
    exported: &HashMap<&str, Vec<String>>,
    local: &[&str],
    structs: &HashMap<&str, Vec<String>>,
    local_structs: &[&str],
    make: fn(Box<Expr>, Box<Expr>) -> ExprKind,
) -> Result<ExprKind, CompileError> {
    Ok(make(
        Box::new(qualify_expr(a, exported, local, structs, local_structs)?),
        Box::new(qualify_expr(b, exported, local, structs, local_structs)?),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_module_loader_creation() {
        let loader = ModuleLoader::new();
        assert_eq!(loader.loaded_modules.len(), 0);
        assert!(loader.search_paths.len() >= 2);
    }
}
