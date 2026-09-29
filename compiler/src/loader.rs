use crate::ast::{Expr, ExprKind, Module, Span, Stmt, StmtKind};
use crate::error::{CompileError, ErrorKind};
use crate::lexer::Lexer;
use crate::parser::Parser;
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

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
        let filename = format!("{}.ax", name);

        for search_path in &self.search_paths {
            let candidate = search_path.join(&filename);
            if candidate.exists() {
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
        let mut seen: Vec<String> = Vec::new();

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
                    &mut seen,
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
        })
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
        seen: &mut Vec<String>,
    ) -> Result<(), CompileError> {
        if seen.iter().any(|n| n == name) {
            // Already expanded. Returning quietly is what makes a diamond
            // import work, and it also stops `a` importing `b` importing `a`.
            return Ok(());
        }
        seen.push(name.to_string());

        let module = self.load_module(name, span)?.clone();

        // A module may import further modules, and they are prefixed with their
        // own name so `a.b.fn` is reachable from the importing file.
        //
        // A nested import is reported at its *own* statement, not at the import
        // that led here. A file whose module `a` imports a missing `b` should
        // point at the `import b` inside `a.ax` — a different file, and a
        // different line from the `import a` in the entry point.
        for stmt in &module.statements {
            if let StmtKind::Import(nested) = &stmt.kind {
                self.resolve_one(nested, stmt.span, exported, private, private_owners, seen)?;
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
                // synthesised - only the name is rewritten - so a diagnostic
                // about it should point at the function in the module file,
                // which is where the user wrote it.
                let declaration = Stmt::new(
                    StmtKind::Function {
                        name: format!("{name}.{fn_name}"),
                        params: params.clone(),
                        return_type: return_type.clone(),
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
                    private.push(Stmt::new(
                        StmtKind::Function {
                            name: fn_name.clone(),
                            params: params.clone(),
                            return_type: return_type.clone(),
                            body: body.clone(),
                            exported: false,
                        },
                        stmt.span,
                    ));
                }
            }
        }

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
        let Some((_, bare)) = qualified.split_once('.') else {
            continue;
        };
        exported.entry(bare).or_default().push(qualified.clone());
    }

    // The program's own functions, which shadow anything imported.
    let mut local: Vec<&str> = Vec::new();
    collect_local_function_names(stmts, &mut local);

    let mut out = Vec::with_capacity(stmts.len());
    for stmt in stmts {
        qualify_stmt(stmt, &exported, &local, &mut out)?;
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

/// Find the qualified form of `name`, or explain why there isn't one.
fn resolve_qualified(
    name: &str,
    exported: &HashMap<&str, Vec<String>>,
) -> Option<Result<String, String>> {
    if name.contains('.') {
        return None;
    }
    let candidates = exported.get(name)?;

    if candidates.len() == 1 {
        return Some(Ok(candidates[0].clone()));
    }
    if candidates.is_empty() {
        return Some(Err(format!(
            "module '{}' is imported but exports nothing",
            name
        )));
    }
    Some(Err(format!(
        "'{}' is exported by more than one imported module ({}); qualify it",
        name,
        candidates.join(", ")
    )))
}

fn qualify_stmt(
    stmt: &Stmt,
    exported: &HashMap<&str, Vec<String>>,
    local: &[&str],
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
            let mut inner = Vec::with_capacity(body.len());
            for s in body {
                qualify_stmt(s, exported, local, &mut inner)?;
            }
            push(
                out,
                StmtKind::Function {
                    name: name.clone(),
                    params: params.clone(),
                    return_type: return_type.clone(),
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
            let condition = qualify_expr(condition, exported, local)?;
            let mut inner = Vec::with_capacity(then_body.len());
            for s in then_body {
                qualify_stmt(s, exported, local, &mut inner)?;
            }
            let else_body = match else_body {
                Some(body) => {
                    let mut nested = Vec::with_capacity(body.len());
                    for s in body {
                        qualify_stmt(s, exported, local, &mut nested)?;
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
            let condition = qualify_expr(condition, exported, local)?;
            let mut inner = Vec::with_capacity(body.len());
            for s in body {
                qualify_stmt(s, exported, local, &mut inner)?;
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
                qualify_stmt(s, exported, local, &mut nested)?;
            }
            push(out, StmtKind::Block(nested));
        }
        StmtKind::Expression(e) => {
            push(out, StmtKind::Expression(qualify_expr(e, exported, local)?));
        }
        StmtKind::Return(e) => {
            push(out, StmtKind::Return(qualify_expr(e, exported, local)?));
        }
        StmtKind::Let { name, ty, value } => {
            let value = qualify_expr(value, exported, local)?;
            push(
                out,
                StmtKind::Let {
                    name: name.clone(),
                    ty: ty.clone(),
                    value,
                },
            );
        }
        StmtKind::Assign { name, value } => {
            let value = qualify_expr(value, exported, local)?;
            push(
                out,
                StmtKind::Assign {
                    name: name.clone(),
                    value,
                },
            );
        }
        StmtKind::IndexAssign { base, index, value } => {
            let base = qualify_expr(base, exported, local)?;
            let index = qualify_expr(index, exported, local)?;
            let value = qualify_expr(value, exported, local)?;
            push(
                out,
                StmtKind::IndexAssign {
                    base: Box::new(base),
                    index: Box::new(index),
                    value: Box::new(value),
                },
            );
        }
        other => push(out, other.clone()),
    }
    Ok(())
}

fn qualify_expr(
    expr: &Expr,
    exported: &HashMap<&str, Vec<String>>,
    local: &[&str],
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
                                new_args.push(qualify_expr(arg, exported, local)?);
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
                    new_args.push(qualify_expr(arg, exported, local)?);
                }
                ExprKind::Call(name.clone(), new_args)
            }
            ExprKind::Add(a, b) => binary(a, b, exported, local, ExprKind::Add)?,
            ExprKind::Sub(a, b) => binary(a, b, exported, local, ExprKind::Sub)?,
            ExprKind::Mul(a, b) => binary(a, b, exported, local, ExprKind::Mul)?,
            ExprKind::Div(a, b) => binary(a, b, exported, local, ExprKind::Div)?,
            ExprKind::Mod(a, b) => binary(a, b, exported, local, ExprKind::Mod)?,
            ExprKind::And(a, b) => binary(a, b, exported, local, ExprKind::And)?,
            ExprKind::Or(a, b) => binary(a, b, exported, local, ExprKind::Or)?,
            ExprKind::Index(a, b) => ExprKind::Index(
                Box::new(qualify_expr(a, exported, local)?),
                Box::new(qualify_expr(b, exported, local)?),
            ),
            ExprKind::Not(inner) => ExprKind::Not(Box::new(qualify_expr(inner, exported, local)?)),
            ExprKind::Array(items) => {
                let mut new_items = Vec::with_capacity(items.len());
                for item in items {
                    new_items.push(qualify_expr(item, exported, local)?);
                }
                ExprKind::Array(new_items)
            }
            other => other.clone(),
        },
        span,
    ))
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
    make: fn(Box<Expr>, Box<Expr>) -> ExprKind,
) -> Result<ExprKind, CompileError> {
    Ok(make(
        Box::new(qualify_expr(a, exported, local)?),
        Box::new(qualify_expr(b, exported, local)?),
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
