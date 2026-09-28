use crate::ast::{Module, Stmt};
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
    pub fn load_module(&mut self, name: &str) -> Result<&Module, CompileError> {
        if self.loaded_modules.contains_key(name) {
            return Ok(&self.loaded_modules[name]);
        }

        let module_file = self.find_module_file(name)?;

        let source = fs::read_to_string(&module_file).map_err(|e| {
            CompileError::new(
                ErrorKind::ImportError,
                &format!("Failed to read module '{}': {}", name, e),
                None,
                0,
                0,
            )
        })?;

        let module = self.parse_module(name, &source)?;

        self.loaded_modules.insert(name.to_string(), module);

        Ok(&self.loaded_modules[name])
    }

    /// Find the module file in search paths
    fn find_module_file(&self, name: &str) -> Result<PathBuf, CompileError> {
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
            0,
            0,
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
            if let Stmt::Import(module) = stmt {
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
    /// `Expr::ModuleCall("crypto", "digest", ..)` matches it and nothing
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
            if let Stmt::Import(name) = stmt {
                self.resolve_one(
                    name,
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
    fn resolve_one(
        &mut self,
        name: &str,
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

        let module = self.load_module(name)?.clone();

        // A module may import further modules, and they are prefixed with their
        // own name so `a.b.fn` is reachable from the importing file.
        for stmt in &module.statements {
            if let Stmt::Import(nested) = stmt {
                self.resolve_one(nested, exported, private, private_owners, seen)?;
            }
        }

        for stmt in &module.statements {
            if let Stmt::Function {
                name: fn_name,
                params,
                body,
                return_type,
                exported: is_exported,
                ..
            } = stmt
            {
                let declaration = Stmt::Function {
                    name: format!("{name}.{fn_name}"),
                    params: params.clone(),
                    return_type: return_type.clone(),
                    body: body.clone(),
                    exported: *is_exported,
                };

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
                    if let Some(owner) = private.iter().find_map(|existing| match existing {
                        Stmt::Function { name, .. } if name == fn_name => Some(name.clone()),
                        _ => None,
                    }) {
                        return Err(CompileError::new(
                            ErrorKind::Other,
                            &format!(
                                "modules '{}' and '{}' both define a private function '{}'. Private functions share one namespace, so they need distinct names",
                                owner, name, fn_name
                            ),
                            None,
                            0,
                            0,
                        )
                        .help("rename one of them, or mark it 'export' and call it as module.name"));
                    }

                    private_owners.insert(fn_name.clone(), name.to_string());
                    private.push(Stmt::Function {
                        name: fn_name.clone(),
                        params: params.clone(),
                        return_type: return_type.clone(),
                        body: body.clone(),
                        exported: false,
                    });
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
