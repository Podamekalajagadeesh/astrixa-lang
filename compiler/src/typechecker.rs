use crate::ast::{Expr, ExprKind, PatternKind, Span, Stmt, StmtKind};
use crate::error::CompileError;
pub use crate::types::Type;
use std::collections::HashMap;

// STEP 46: Function signature for type checking
#[derive(Debug, Clone)]
pub struct FunctionSignature {
    pub params: Vec<Type>,
    pub return_type: Type,
}

pub struct TypeChecker {
    symbols: HashMap<String, Type>,
    functions: HashMap<String, FunctionSignature>, // STEP 46: Function signatures
    /// Parameter types inferred from call sites, keyed by function name. Filled
    /// in before any body is checked; see `infer_param_types_from_calls`.
    inferred_params: HashMap<String, Vec<Type>>,
    errors: Vec<CompileError>,
    file: Option<String>,
    /// Private function names mapped to the module that owns them.
    ///
    /// A module can have helpers, and an exported function can call them, but a
    /// program that imported the module cannot. Without this, `export` would
    /// mean nothing: a helper would have to be exported to be usable at all.
    ///
    /// Keyed by bare name, because that is how a private helper is registered -
    /// its own module calls it unqualified, and rewriting that call would mean
    /// rewriting the module's whole expression tree.
    private_imports: HashMap<String, String>,
    /// Each function's own names, kept after its body has been checked.
    ///
    /// `symbols` is the table the checker resolves against, and it is correct
    /// only *while* a body is being walked: a local belongs to one function and
    /// has to stop existing when that function ends. Lowering runs later and
    /// asks a different question - "in `main`, what type is `assessment`?" - which
    /// the final `symbols` can no longer answer, because by then it holds only
    /// the function declarations. So each body is kept here, per function, and
    /// looked up by name.
    ///
    /// This is the record that `TypeEnv` hands to lowering. Before it existed,
    /// lowering was served by a symbol table that still held the last function's
    /// locals, which is why removing the leak surfaced as a `println` picking the
    /// wrong host import.
    scopes: HashMap<String, HashMap<String, Type>>,
    /// Every declared record, as its fields in declaration order.
    ///
    /// The position in the vector *is* the field's offset, so this is never
    /// reordered or searched by name: lowering and codegen both read the index.
    /// Names are kept alongside because a field read names its field and has to
    /// become an index before anything is emitted.
    records: HashMap<String, Vec<(String, Type)>>,
    /// Type annotations that name a record, as the record name, collected while
    /// checking so they can be resolved once every declaration is known.
    ///
    /// A record may be declared after the annotation that names it, and the parser
    /// cannot tell a record name from a typo - it has no list of declarations to
    /// check against - so `unknown type` is decided here rather than there.
    ///
    /// The first field is where it was written, so the message can say which.
    pending_record_refs: Vec<(String, String, Span)>,
    /// Names bound by a `let`, parameter, loop variable or pattern in the function
    /// currently being checked.
    ///
    /// `symbols` cannot answer "is this a local?" on its own, because a function's
    /// name is in there too, as its return type. Comparing the two types to tell
    /// them apart is a guess: `fn f { return 1 }` and `let f = 42` are both `Int`,
    /// so a local shadowing a function was indistinguishable from the function
    /// itself and reading the local was rejected.
    ///
    /// This is the explicit answer, and it is restored per function alongside
    /// `symbols` so it stays inside the same scope.
    locals: std::collections::HashSet<String>,
    /// How many loops the current body is inside.
    ///
    /// Reset at each function, because a `break` in a function called from
    /// inside a loop leaves that function, not the caller's loop.
    loop_depth: usize,
    /// The module whose function body is being checked, if any.
    ///
    /// Set while walking an imported function so a call to one of its own
    /// private helpers is allowed here and nowhere else.
    current_module: Option<String>,
}

impl TypeChecker {
    pub fn new(file: Option<String>) -> Self {
        Self {
            symbols: HashMap::new(),
            functions: HashMap::new(), // STEP 46: Initialize function table
            inferred_params: HashMap::new(),
            errors: Vec::new(),
            file,
            private_imports: HashMap::new(),
            current_module: None,
            loop_depth: 0,
            scopes: HashMap::new(),
            records: HashMap::new(),
            pending_record_refs: Vec::new(),
            locals: std::collections::HashSet::new(),
        }
    }

    /// Record which imported functions are private, and to which module.
    pub fn set_private_imports(&mut self, private: HashMap<String, String>) {
        self.private_imports = private;
    }

    /// Whether `name` may be called from the module currently being checked.
    fn visibility_allows(&self, name: &str) -> bool {
        match self.private_imports.get(name) {
            Some(owner) => Some(owner.as_str()) == self.current_module.as_deref(),
            None => true,
        }
    }

    /// The record a type names, if it is one.
    fn record_name_of(&self, ty: &Type) -> Option<String> {
        match ty {
            Type::Record(name) => Some(name.clone()),
            _ => None,
        }
    }

    pub fn check(&mut self, stmts: &[Stmt]) -> Result<(), Vec<CompileError>> {
        // Parameter types have no annotation to read, so they are inferred from
        // the calls. That has to happen before any body is checked: a body that
        // indexes a parameter needs to know the parameter is an array, and a
        // function is usually defined before it is first called.
        self.infer_param_types_from_calls(stmts);

        // Records are registered before anything is checked, so a field may name
        // a record declared later in the file and a literal may name a record
        // declared before the function that builds it.
        self.collect_records(stmts);

        for stmt in stmts {
            self.check_stmt(stmt);
        }

        // Field types that name a record are resolved here rather than at the
        // declaration, so declaration order does not matter.
        self.resolve_record_refs();

        if self.errors.is_empty() {
            Ok(())
        } else {
            Err(self.errors.clone())
        }
    }

    /// Register every record declaration, at any depth.
    ///
    /// A declaration is a fact about the module rather than about a function, so
    /// this runs over the whole program before checking rather than as a
    /// statement. Doing it first is what lets a record be used before the line
    /// that declares it.
    fn collect_records(&mut self, stmts: &[Stmt]) {
        for stmt in stmts {
            let span = stmt.span;
            match &stmt.kind {
                StmtKind::Struct { name, fields } => {
                    if self.records.contains_key(name) {
                        self.errors.push(CompileError::type_error(
                            &format!("record '{name}' is declared more than once"),
                            self.file.clone(),
                            span.start.line,
                            span.start.column,
                        ));
                        continue;
                    }
                    self.records.insert(name.clone(), fields.clone());
                }
                StmtKind::Function { body, .. } => self.collect_records(body),
                StmtKind::Block(body) => self.collect_records(body),
                StmtKind::If {
                    then_body,
                    else_body,
                    ..
                } => {
                    self.collect_records(then_body);
                    if let Some(else_body) = else_body {
                        self.collect_records(else_body);
                    }
                }
                StmtKind::While { body, .. } => self.collect_records(body),
                _ => {}
            }
        }
    }

    /// Report an annotation that names a record that was never declared.
    ///
    /// The message is the same shape the parser used to produce, listing the five
    /// primitives and any record that does exist, so `let x: Bogus = 1` reads as it
    /// always did - only now a program that names a real record gets through.
    fn resolve_record_refs(&mut self) {
        if self.pending_record_refs.is_empty() {
            return;
        }

        let mut declared: Vec<String> = self.records.keys().cloned().collect();
        declared.sort();
        let known = crate::types::Type::known_type_names(&declared);

        // The span travels with the pending reference rather than being looked up
        // here, because by the time this runs the `Stmt::Struct` that declared the
        // field has been checked and is no longer in scope. This is the one error
        // site of 52 that had no node to point at, and RFC 0006 records it as an
        // exception rather than claiming the fix was uniform.
        for (where_written, target, span) in std::mem::take(&mut self.pending_record_refs) {
            if self.records.contains_key(&target) {
                continue;
            }
            self.errors.push(CompileError::type_error(
                &format!("unknown type '{target}' in {where_written}; expected one of {known}"),
                self.file.clone(),
                span.start.line,
                span.start.column,
            ));
        }
    }

    /// Widen parameter types from the arguments each function is called with.
    ///
    /// Parameters have no annotation to read, so they start as `Int` and become
    /// `Array` when a call passes one. That is what lets an array cross a
    /// function boundary: a WebAssembly local is untyped, so the address arrives
    /// intact and only the checker has to agree.
    ///
    /// This has to run before any body is checked, because a body that indexes a
    /// parameter needs to know that parameter is an array, and a function is
    /// usually defined before it is first called. It iterates to a fixpoint
    /// because a function's type can depend on a call that only appears in a
    /// body checked later - `main` calling `f` which calls `g` - and the only
    /// widening is `Int` to `Array`, so it terminates.
    fn infer_param_types_from_calls(&mut self, stmts: &[Stmt]) {
        let mut arities: HashMap<String, usize> = HashMap::new();
        for stmt in stmts {
            if let StmtKind::Function { name, params, .. } = &stmt.kind {
                arities.insert(name.clone(), params.len());
            }
        }

        let mut inferred: HashMap<String, Vec<Type>> = arities
            .iter()
            .map(|(name, arity)| (name.clone(), vec![Type::Int; *arity]))
            .collect();

        let bodies: Vec<&Vec<Stmt>> = stmts
            .iter()
            .filter_map(|s| match &s.kind {
                StmtKind::Function { body, .. } => Some(body),
                _ => None,
            })
            .collect();

        loop {
            let mut changed = false;
            for body in &bodies {
                // Locals are resolved from the body's own `let` bindings, in
                // source order, because the symbol table the checker will build
                // later does not exist yet.
                let mut locals: HashMap<String, bool> = HashMap::new();
                for (name, arg_is_array) in collect_let_bindings(body) {
                    let is_array = match arg_is_array {
                        LetBinding::Literal(v) => v,
                        LetBinding::Name(n) => locals.get(&n).copied().unwrap_or(false),
                    };
                    locals.insert(name, is_array);
                }

                let calls = collect_calls(body);
                for (name, args) in calls {
                    let Some(callee) = inferred.get_mut(&name) else {
                        continue;
                    };
                    for (i, arg) in args.iter().enumerate() {
                        if i < callee.len()
                            && callee[i] == Type::Int
                            && is_array_expression(arg, &locals)
                        {
                            callee[i] = Type::Array;
                            changed = true;
                        }
                    }
                }
            }
            if !changed {
                break;
            }
        }

        self.inferred_params = inferred;
    }

    fn check_stmt(&mut self, stmt: &Stmt) {
        // As in `check_expr`: the statement being checked is what a diagnostic
        // from here is about.
        let span = stmt.span;

        match &stmt.kind {
            StmtKind::Break | StmtKind::Continue => {
                // Rejected here rather than left to reach codegen, where a
                // branch with no target would have nothing to point at.
                if self.loop_depth == 0 {
                    let word = if matches!(stmt.kind, StmtKind::Break) {
                        "break"
                    } else {
                        "continue"
                    };
                    self.errors.push(CompileError::type_error(
                        &format!("'{}' is only valid inside a loop", word),
                        self.file.clone(),
                        span.start.line,
                        span.start.column,
                    ));
                }
            }
            StmtKind::Block(stmts) => {
                for inner in stmts {
                    self.check_stmt(inner);
                }
            }
            StmtKind::Import(_) => {
                // Imports are handled at module level, not type-checked here
            }
            StmtKind::Struct { name, fields } => {
                // Registered by `collect_records` before any of this ran, so the
                // duplicate check and the field validation happen there. What is
                // left is to note which field types name a record, so
                // `resolve_record_refs` can reject the ones that do not exist.
                for (field, ty) in fields {
                    if let Type::Record(target) = ty {
                        self.pending_record_refs.push((
                            format!("field '{name}.{field}'"),
                            target.clone(),
                            span,
                        ));
                    }
                    if ty.is_text() {
                        // A field is one slot. A string is a `(ptr, len)` pair, so
                        // there is no representation for text in a field - the
                        // same limit an array element has, for the same reason.
                        self.errors.push(CompileError::type_error(
                            &format!(
                                "field '{}.{}' cannot be of type {}: a field holds one value, and text is a (ptr, len) pair",
                                name,
                                field,
                                Self::type_to_readable_name(ty)
                            ),
                            self.file.clone(),
                            span.start.line,
                            span.start.column,
                        ));
                    }
                }
            }
            StmtKind::Function {
                name,
                params,
                return_type,
                body,
                ..
            } => {
                // Register function signature with provisional return type (may be
                // inferred). Parameter types come from the call sites, which were
                // scanned before any body was checked, and fall back to `Int` for
                // a parameter no call has pinned down.
                let mut param_types = self
                    .inferred_params
                    .get(name)
                    .cloned()
                    .unwrap_or_else(|| vec![Type::Int; params.len()]);
                // An annotation is the type. Inference only fills in the
                // parameters that were left unannotated, so a written `xs: Array`
                // no longer depends on somebody happening to call it with one.
                for (i, param) in params.iter().enumerate() {
                    if let Some(declared) = &param.ty {
                        if i < param_types.len() {
                            param_types[i] = declared.clone();
                        }
                    }
                }
                // The provisional signature exists so a body can call itself, and
                // the *declared* return type is what such a call should be checked
                // against: `fn f(n: int) -> int { return f(n - 1) }` has a recursive
                // call whose type is known from the declaration. Without an
                // annotation the provisional type is `Void`, which is what it was
                // before RFC 0008 and is the honest answer for a function whose
                // return type is not yet known.
                let provisional_return = return_type.clone().unwrap_or(Type::Void);

                let provisional_sig = FunctionSignature {
                    params: param_types.clone(),
                    return_type: provisional_return.clone(),
                };
                self.functions.insert(name.clone(), provisional_sig);
                self.symbols.insert(name.clone(), provisional_return);

                // The table as it stands *outside* this function: every function
                // declared so far, plus whatever the caller had bound.
                //
                // The body's own names are restored from this on the way out.
                // Removing only the parameters was not enough, because a `let`
                // inside the body is registered the same way and was never taken
                // back out — so a local in `f` stayed in scope for the rest of the
                // file, and a function written after it would compile against a
                // name that does not exist at runtime. Restoring the snapshot
                // takes out everything the body introduced: parameters, `let`
                // bindings, `for` variables and `match` patterns alike.
                //
                // It is taken *after* the function's own name is inserted, so the
                // declaration survives and only the body does not.
                let enclosing_symbols = self.symbols.clone();
                let enclosing_locals = self.locals.clone();

                // Register parameters as local variables, using the type
                // inferred from the calls rather than assuming `Int`, so that a
                // body can index an array parameter.
                for (i, param) in params.iter().enumerate() {
                    let param_type = param
                        .ty
                        .clone()
                        .or_else(|| param_types.get(i).cloned())
                        .unwrap_or(Type::Int);

                    // A written annotation is the type. If it names a record, the
                    // name is not checked here - a record may be declared later in
                    // the file - so it is queued for `resolve_record_refs`.
                    if let Some(Type::Record(target)) = &param.ty {
                        self.pending_record_refs.push((
                            format!("parameter '{}' of '{name}'", param.name),
                            target.clone(),
                            span,
                        ));
                    }

                    self.locals.insert(param.name.clone());
                    self.symbols.insert(param.name.clone(), param_type);
                }

                // Check function body. A function whose name is qualified
                // belongs to a module, so its own private helpers are callable
                // here - and only here. The previous module is restored after,
                // because a module function may be followed by the importing
                // program's functions in the same walk.
                // A `break` here belongs to a loop in this function, not to
                // whatever loop the caller was in.
                let caller_loop_depth = std::mem::replace(&mut self.loop_depth, 0);

                let previous_module = self.current_module.clone();
                self.current_module = name.split_once('.').map(|(m, _)| m.to_string());

                for inner_stmt in body {
                    self.check_stmt(inner_stmt);
                }

                // Infer function return type from return statements.
                //
                // This runs *before* the module context is restored. It calls
                // `check_expr` on every `return` expression, so restoring first
                // meant a module function's own call to a private helper was
                // checked a second time with no module context, and rejected.
                let returns = self.collect_return_types_in_body(body);
                self.current_module = previous_module;
                self.loop_depth = caller_loop_depth;
                let return_types: Vec<Type> = returns.iter().map(|(t, _)| t.clone()).collect();
                let inferred_return = if return_types.is_empty() {
                    Type::Void
                } else {
                    // Ensure all return types are consistent
                    let first = return_types[0].clone();
                    let mut consistent = true;
                    for t in &return_types {
                        if *t != first && *t != Type::Unknown {
                            consistent = false;
                            break;
                        }
                    }
                    if consistent {
                        first
                    } else {
                        self.errors.push(CompileError::type_error(
                            &format!(
                                "inconsistent return types in function '{}' (found {:?})",
                                name, return_types
                            ),
                            self.file.clone(),
                            span.start.line,
                            span.start.column,
                        ));
                        Type::Unknown
                    }
                };

                // **Check a declared return type against the body.** RFC 0008.
                //
                // The inferred type is computed either way — a function with an
                // annotation is not re-typed differently, it is *compared*. The
                // comparison is skipped when either side is `Unknown`, because
                // `Unknown` means a value was already reported and a second
                // error about it is the cascade the checker avoids everywhere
                // else.
                if let Some(declared) = return_type.as_ref() {
                    // The offending `return`, so the error lands where the reader
                    // is looking. A function with one wrong return out of six is a
                    // different problem from one where all six are wrong, and the
                    // line is the only thing that tells them apart.
                    let offending = returns
                        .iter()
                        .find(|(t, _)| t != declared && *t != Type::Unknown)
                        .map(|(_, at)| *at)
                        .unwrap_or(span);

                    if returns.is_empty() {
                        self.errors.push(CompileError::type_error(
                            &format!(
                                "'{}' is declared to return {} but its body never returns a value",
                                name,
                                Self::type_to_readable_name(declared)
                            ),
                            self.file.clone(),
                            span.start.line,
                            span.start.column,
                        ));
                    } else if offending != span {
                        self.errors.push(CompileError::type_error(
                            &format!(
                                "'{}' is declared to return {} but returns {}",
                                name,
                                Self::type_to_readable_name(declared),
                                Self::type_to_readable_name(&inferred_return)
                            ),
                            self.file.clone(),
                            offending.start.line,
                            offending.start.column,
                        ));
                    }
                }

                // Update function signature and symbol with inferred type
                //
                // With an annotation, the *declared* type is what callers see, so
                // a mismatch above is the caller's problem too and not something
                // to paper over by re-registering the body's own idea. A function
                // declared `-> int` that returns a string should not be callable
                // as if it returned a string.
                let effective_return = match return_type.as_ref() {
                    Some(declared) if inferred_return == Type::Unknown => declared.clone(),
                    _ => inferred_return.clone(),
                };

                if let Some(sig) = self.functions.get_mut(name) {
                    sig.return_type = effective_return.clone();
                }

                // Leave the table as it was found, then re-register this function
                // with the type its body implied. Assigning the clone rather than
                // deleting the body's names individually means a binding the
                // checker learns about in a path added later is contained too.
                //
                // The table as it stands here is the function's own scope — its
                // name, its parameters and every binding its body made — and
                // lowering needs it once checking is over. Keep it before
                // restoring.
                self.scopes.insert(name.clone(), self.symbols.clone());
                self.symbols = enclosing_symbols;
                self.locals = enclosing_locals;
                self.symbols.insert(name.clone(), inferred_return);
            }
            StmtKind::Expression(expr) => {
                // The value is discarded, but the expression still has to
                // type-check. Skipping this let `print(42)` compile, even
                // though a string builtin given an int emits a module that
                // fails WebAssembly validation.
                self.check_expr(expr);
            }
            StmtKind::Let { name, value, ty } => {
                // A written type is what the variable is; otherwise the type is
                // whatever the initializer turned out to be.
                let value_type = self.check_expr(value);

                let declared = ty.clone();
                if let Some(declared) = declared {
                    // As with a parameter: a written annotation may name a record,
                    // and whether it does is not known until every declaration is.
                    if let Type::Record(target) = &declared {
                        self.pending_record_refs.push((
                            format!("the declaration of '{name}'"),
                            target.clone(),
                            span,
                        ));
                    }

                    if value_type != Type::Unknown && value_type != declared {
                        self.errors.push(CompileError::type_error(
                            &format!(
                                "'{}' is declared {} but is given {}",
                                name,
                                Self::type_to_readable_name(&declared),
                                Self::type_to_readable_name(&value_type)
                            ),
                            self.file.clone(),
                            span.start.line,
                            span.start.column,
                        ));
                    }
                    self.locals.insert(name.clone());
                    self.symbols.insert(name.clone(), declared);
                } else {
                    self.locals.insert(name.clone());
                    self.symbols.insert(name.clone(), value_type);
                }
            }
            StmtKind::If {
                condition,
                then_body,
                else_body,
            } => {
                // Check condition expression must be Bool or Int
                let cond_type = self.check_expr(condition);
                if cond_type != Type::Int && cond_type != Type::Bool && cond_type != Type::Unknown {
                    self.errors.push(CompileError::type_error(
                        &format!(
                            "if condition must be Bool, got {}",
                            Self::type_to_readable_name(&cond_type)
                        ),
                        self.file.clone(),
                        span.start.line,
                        span.start.column,
                    ));
                }

                // Check then body
                for stmt in then_body {
                    self.check_stmt(stmt);
                }

                // Check else body if present
                if let Some(body) = else_body {
                    for stmt in body {
                        self.check_stmt(stmt);
                    }
                }
            }
            StmtKind::IndexAssign { base, index, value } => {
                // `a[i] = v` needs `a` to be an array, `i` an integer, and `v` an
                // integer. Assigning through an index is the one write path into
                // array storage, so it gets the same checks as a read.
                let base_type = self.check_expr(base);
                if base_type != Type::Array && base_type != Type::Unknown {
                    self.errors.push(CompileError::type_error(
                        &format!(
                            "cannot assign into a value of type {}",
                            Self::type_to_readable_name(&base_type)
                        ),
                        self.file.clone(),
                        span.start.line,
                        span.start.column,
                    ));
                }
                let index_type = self.check_expr(index);
                if index_type != Type::Int && index_type != Type::Unknown {
                    self.errors.push(CompileError::type_error(
                        "an index must be an integer",
                        self.file.clone(),
                        span.start.line,
                        span.start.column,
                    ));
                }
                let value_type = self.check_expr(value);
                if value_type != Type::Int && value_type != Type::Unknown {
                    self.errors.push(CompileError::type_error(
                        "array elements must be integers",
                        self.file.clone(),
                        span.start.line,
                        span.start.column,
                    ));
                }
            }

            StmtKind::FieldAssign { base, field, value } => {
                // `r.f = v` needs `r` to be a record with a field `f`, and `v` to
                // be of that field's declared type. The base is checked as an
                // expression, so `f().x = 1` type-checks the same way it lowers.
                let base_type = self.check_expr(base);
                let Some(record_name) = self.record_name_of(&base_type) else {
                    if base_type != Type::Unknown {
                        self.errors.push(CompileError::type_error(
                            &format!(
                                "cannot assign to a field of a value of type {}: it is not a record",
                                Self::type_to_readable_name(&base_type)
                            ),
                            self.file.clone(),
                            span.start.line,
                            span.start.column,
                        ));
                    }
                    self.check_expr(value);
                    return;
                };

                let declared = self.records.get(&record_name).and_then(|fields| {
                    fields
                        .iter()
                        .find(|(name, _)| name == field)
                        .map(|(_, ty)| ty.clone())
                });

                let Some(declared) = declared else {
                    self.errors.push(CompileError::type_error(
                        &format!("'{record_name}' has no field '{field}'"),
                        self.file.clone(),
                        span.start.line,
                        span.start.column,
                    ));
                    self.check_expr(value);
                    return;
                };

                let value_type = self.check_expr(value);
                if value_type != Type::Unknown
                    && declared != Type::Unknown
                    && !types_agree(&value_type, &declared)
                {
                    self.errors.push(CompileError::type_error(
                        &format!(
                            "cannot assign {} to field '{}.{}', which is {}",
                            Self::type_to_readable_name(&value_type),
                            record_name,
                            field,
                            Self::type_to_readable_name(&declared)
                        ),
                        self.file.clone(),
                        span.start.line,
                        span.start.column,
                    ));
                }
            }

            StmtKind::Assign { name, value } => {
                // Check that variable is already defined
                if !self.symbols.contains_key(name) {
                    self.errors.push(CompileError::type_error(
                        &format!("variable '{}' not defined", name),
                        self.file.clone(),
                        span.start.line,
                        span.start.column,
                    ));
                }

                // Check the value expression type is compatible
                let value_type = self.check_expr(value);
                let var_type = self.symbols.get(name).cloned().unwrap_or(Type::Unknown);

                if var_type != Type::Unknown
                    && value_type != Type::Unknown
                    && var_type != value_type
                {
                    self.errors.push(CompileError::type_error(
                        &format!(
                            "cannot assign {} to variable of type {}",
                            Self::type_to_readable_name(&value_type),
                            Self::type_to_readable_name(&var_type)
                        ),
                        self.file.clone(),
                        span.start.line,
                        span.start.column,
                    ));
                }
            }
            StmtKind::While { condition, body } => {
                // Check condition expression must be Bool or Int
                let cond_type = self.check_expr(condition);
                if cond_type != Type::Int && cond_type != Type::Bool && cond_type != Type::Unknown {
                    self.errors.push(CompileError::type_error(
                        &format!(
                            "while condition must be Bool, got {}",
                            Self::type_to_readable_name(&cond_type)
                        ),
                        self.file.clone(),
                        span.start.line,
                        span.start.column,
                    ));
                }

                // Check loop body
                self.loop_depth += 1;
                for stmt in body {
                    self.check_stmt(stmt);
                }
                self.loop_depth -= 1;
            }
            StmtKind::Return(expr) => {
                // STEP 46: Check return expression type
                let _return_type = self.check_expr(expr);
                // Function-level inference happens in the function arm
            }
            StmtKind::Panic(expr) => {
                // STEP 48: Check panic expression must be a string
                let expr_type = self.check_expr(expr);
                if expr_type != Type::String && expr_type != Type::Unknown {
                    self.errors.push(CompileError::type_error(
                        &format!(
                            "panic() requires a string message, got {}",
                            Self::type_to_readable_name(&expr_type)
                        ),
                        self.file.clone(),
                        span.start.line,
                        span.start.column,
                    ));
                }
            }
            StmtKind::TryCatch {
                try_body,
                catch_var,
                catch_body,
            } => {
                // Check try body
                for stmt in try_body {
                    self.check_stmt(stmt);
                }

                // If there's a catch variable, register it as a String type (panic messages are strings)
                if let Some(var_name) = catch_var {
                    self.symbols.insert(var_name.clone(), Type::String);
                }

                // Check catch body
                for stmt in catch_body {
                    self.check_stmt(stmt);
                }

                // Unregister catch variable after checking catch body
                if let Some(var_name) = catch_var {
                    self.symbols.remove(var_name);
                }
            }
        }
    }

    // Collect return types from a sequence of statements (recursively)
    /// Every `return` in a body, with the type it returns and where it is.
    ///
    /// The position is what lets a declared return type be reported at the
    /// `return` that disagrees with it rather than at the declaration. A function
    /// with six returns and one wrong one is a different problem from one where
    /// all six are wrong, and the line is the only thing that tells them apart.
    fn collect_return_types_in_body(&mut self, body: &[Stmt]) -> Vec<(Type, Span)> {
        let mut returns = Vec::new();
        for stmt in body {
            match &stmt.kind {
                StmtKind::Return(expr) => {
                    returns.push((self.check_expr(expr), stmt.span));
                }
                StmtKind::If {
                    then_body,
                    else_body,
                    ..
                } => {
                    returns.extend(self.collect_return_types_in_body(then_body));
                    if let Some(else_b) = else_body {
                        returns.extend(self.collect_return_types_in_body(else_b));
                    }
                }
                StmtKind::While {
                    body: loop_body, ..
                } => {
                    returns.extend(self.collect_return_types_in_body(loop_body));
                }
                StmtKind::TryCatch {
                    try_body,
                    catch_body,
                    ..
                } => {
                    returns.extend(self.collect_return_types_in_body(try_body));
                    returns.extend(self.collect_return_types_in_body(catch_body));
                }
                StmtKind::Function { body: inner, .. } => {
                    // Nested function: do not consider its returns for outer function
                    let _ = inner; // explicitly ignore
                }
                _ => {}
            }
        }
        returns
    }

    fn check_expr(&mut self, expr: &Expr) -> Type {
        // Every diagnostic raised from here is about `expr`, so the span is bound
        // once and the 33 call sites below read it. Before RFC 0006 each of them
        // pushed a literal 0, which is why a type error on line 9 of a 12-line
        // file reported line 0.
        let span = expr.span;

        match &expr.kind {
            ExprKind::Number(_) => Type::Int,
            ExprKind::Array(items) => {
                // Integers only. The element type is checked rather than assumed
                // so that `[1, "two"]` is reported where it is written.
                for item in items {
                    let ty = self.check_expr(item);
                    if ty != Type::Int && ty != Type::Unknown {
                        self.errors.push(CompileError::type_error(
                            "array elements must be integers",
                            self.file.clone(),
                            span.start.line,
                            span.start.column,
                        ));
                    }
                }
                Type::Array
            }
            ExprKind::Index(base, index) => {
                let base_type = self.check_expr(base);
                let index_type = self.check_expr(index);

                if base_type != Type::Array && base_type != Type::Unknown {
                    self.errors.push(CompileError::type_error(
                        &format!(
                            "cannot index a value of type {}",
                            Self::type_to_readable_name(&base_type)
                        ),
                        self.file.clone(),
                        span.start.line,
                        span.start.column,
                    ));
                }
                if index_type != Type::Int && index_type != Type::Unknown {
                    self.errors.push(CompileError::type_error(
                        "an index must be an integer",
                        self.file.clone(),
                        span.start.line,
                        span.start.column,
                    ));
                }

                Type::Int
            }
            ExprKind::RecordLit(name, fields) => {
                // A record is built by naming every field. A field the record does
                // not declare, one given twice, and one left out are all errors
                // rather than a zero: a field that silently defaults is a value
                // that looks right and is not, which is the failure this language
                // keeps refusing to produce.
                let Some(declared) = self.records.get(name).cloned() else {
                    self.errors.push(CompileError::type_error(
                        &format!("no record named '{name}' is declared"),
                        self.file.clone(),
                        span.start.line,
                        span.start.column,
                    ));
                    for (_, value) in fields {
                        self.check_expr(value);
                    }
                    return Type::Unknown;
                };

                let mut seen: Vec<&str> = Vec::new();
                for (field, value) in fields {
                    if seen.contains(&field.as_str()) {
                        self.errors.push(CompileError::type_error(
                            &format!("field '{field}' is given twice in '{name}'"),
                            self.file.clone(),
                            span.start.line,
                            span.start.column,
                        ));
                    }
                    seen.push(field);

                    let Some((_, field_type)) = declared
                        .iter()
                        .find(|(declared_name, _)| declared_name == field)
                    else {
                        self.errors.push(CompileError::type_error(
                            &format!("'{name}' has no field '{field}'"),
                            self.file.clone(),
                            span.start.line,
                            span.start.column,
                        ));
                        self.check_expr(value);
                        continue;
                    };

                    let value_type = self.check_expr(value);
                    if value_type != Type::Unknown && !types_agree(&value_type, field_type) {
                        self.errors.push(CompileError::type_error(
                            &format!(
                                "field '{}.{}' is {}, given {}",
                                name,
                                field,
                                Self::type_to_readable_name(field_type),
                                Self::type_to_readable_name(&value_type)
                            ),
                            self.file.clone(),
                            span.start.line,
                            span.start.column,
                        ));
                    }
                }

                for (declared_name, _) in &declared {
                    if !seen.contains(&declared_name.as_str()) {
                        self.errors.push(CompileError::type_error(
                            &format!("field '{}.{}' is not given", name, declared_name),
                            self.file.clone(),
                            span.start.line,
                            span.start.column,
                        ));
                    }
                }

                Type::Record(name.clone())
            }
            ExprKind::Field(base, field) => {
                let base_type = self.check_expr(base);

                let Some(record_name) = self.record_name_of(&base_type) else {
                    if base_type != Type::Unknown {
                        self.errors.push(CompileError::type_error(
                            &format!(
                                "cannot read field '{}' of a value of type {}: it is not a record",
                                field,
                                Self::type_to_readable_name(&base_type)
                            ),
                            self.file.clone(),
                            span.start.line,
                            span.start.column,
                        ));
                    }
                    return Type::Unknown;
                };

                match self.records.get(&record_name).and_then(|fields| {
                    fields
                        .iter()
                        .find(|(name, _)| name == field)
                        .map(|(_, ty)| ty.clone())
                }) {
                    Some(field_type) => field_type,
                    None => {
                        self.errors.push(CompileError::type_error(
                            &format!("'{record_name}' has no field '{field}'"),
                            self.file.clone(),
                            span.start.line,
                            span.start.column,
                        ));
                        Type::Unknown
                    }
                }
            }
            ExprKind::Float(_) => Type::Float,
            ExprKind::Bool(_) => Type::Bool,
            ExprKind::String(_) => Type::String,
            ExprKind::Identifier(name) => {
                // A name that is not in scope is an error, not an `Unknown`.
                //
                // This used to fall through to `Type::Unknown`, which is the
                // right answer for a name the checker has not resolved *yet* and
                // the wrong answer for one that does not exist. Nothing
                // downstream distinguished the two: lowering emitted
                // `local.get $name` for the missing name, so the module was
                // reported as a success and then rejected by every WebAssembly
                // assembler with "undefined local variable". A typo read as a
                // working program right up until the moment it was run.
                //
                // `Unknown` still means "not known yet" everywhere it is used -
                // this arm is the one place where the question "is this name
                // declared?" has a definite answer either way.
                // A function name reached as a *value* rather than as a call.
                //
                // This used to return `Unknown` silently, on the reasoning that
                // "using one is rejected separately, by the call check". That is
                // true of `f(x)` and false of a bare `f` — a statement that names
                // a function and calls nothing. `ExprKind::Call` is a different
                // variant, so the call check never saw it, and lowering reached it
                // as a local: `fn main { helper }` compiled, reported
                // "Parsing successful", and emitted
                //
                //     undefined local variable "$helper"
                //
                // Two programs in tests/ hit it, and the error names a local
                // rather than the line that caused it.
                //
                // Rejected rather than read as a call with no arguments, because
                // a call with arguments is a misspelling and a function has no
                // value here: there are no first-class functions, so a bare name
                // cannot mean anything else. The message says both.
                //
                // Checked *before* `symbols`, because a function's name is
                // registered there too — as the function's return type, which is
                // what makes `f` resolvable as an expression at all. `locals` is
                // what says whether something *else* has taken the name: a `let`,
                // a parameter, a loop variable or a pattern all shadow the
                // function, and reading one of those is a local, not a mistake.
                if self.functions.contains_key(name) && !self.locals.contains(name) {
                    self.errors.push(CompileError::type_error(
                        &format!(
                            "'{name}' is a function, not a value: write '{name}()' to call it"
                        ),
                        self.file.clone(),
                        span.start.line,
                        span.start.column,
                    ));
                    return Type::Unknown;
                }

                if let Some(found) = self.symbols.get(name).cloned() {
                    return found;
                }

                self.errors.push(CompileError::type_error(
                    &format!("'{name}' is not declared"),
                    self.file.clone(),
                    span.start.line,
                    span.start.column,
                ));
                Type::Unknown
            }
            ExprKind::Call(name, args) => {
                // STEP 46: Check function call arguments
                // Clone the signature to avoid borrowing issues
                let sig = self.functions.get(name).cloned();

                // A builtin's arity used to go unchecked. The registry has carried
                // a `param_count` throughout and nothing read it.
                //
                // `print("a", 1)` pushed a pointer, a length and the `1`, and
                // `print_str` is imported as `(param i32 i32)`. An extra operand
                // left the module invalid, so that shape was caught by any
                // assembler - but only when the call did not happen to end in
                // something that still type-checked. Given two integer arguments
                // the call consumed the two most recent, leaving the string's own
                // pointer and length shifted by one. That validates: `print("a",
                // 1)` reported success, ran, and printed an empty line with the
                // `1` discarded.
                //
                // Nothing caught it, because `wat_validity.rs` validates the
                // examples rather than the language and no example does it. A
                // declared function of the same name takes precedence and is
                // checked against its own signature below, so a local `print`
                // is not measured against the builtin's.
                //
                // Reported without changing the return type: a builtin that
                // returns a host string still has to be typed as one, so that the
                // rest of this match is left as it was.
                if sig.is_none() {
                    if let Some(reason) = crate::stdlib::uncallable_builtin(name) {
                        self.errors.push(CompileError::type_error(
                            &format!("'{name}' cannot be called: {reason}"),
                            self.file.clone(),
                            span.start.line,
                            span.start.column,
                        ));
                    }

                    if let Some(arity) = crate::stdlib::builtin_arity(name) {
                        if args.len() != arity {
                            self.errors.push(CompileError::type_error(
                                &format!(
                                    "'{}' expects {} argument{}, got {}",
                                    name,
                                    arity,
                                    if arity == 1 { "" } else { "s" },
                                    args.len()
                                ),
                                self.file.clone(),
                                span.start.line,
                                span.start.column,
                            ));
                        }
                    }
                }

                if let Some(sig) = sig {
                    // A private helper is registered under its bare name, so this
                    // is the check that stops an importing program reaching it.
                    if !self.visibility_allows(name) {
                        self.errors.push(CompileError::type_error(
                            &format!(
                                "'{}' is private to module '{}'. Mark it 'export fn' to make it callable from here",
                                name,
                                self.private_imports
                                    .get(name)
                                    .map(String::as_str)
                                    .unwrap_or("?")
                            ),
                            self.file.clone(),
                            span.start.line,
                            span.start.column,
                        ));
                    }

                    // Check argument count
                    if args.len() != sig.params.len() {
                        self.errors.push(CompileError::type_error(
                            &format!(
                                "function '{}' expects {} arguments, got {}",
                                name,
                                sig.params.len(),
                                args.len()
                            ),
                            self.file.clone(),
                            span.start.line,
                            span.start.column,
                        ));
                    }

                    // Check argument types
                    for (i, arg) in args.iter().enumerate() {
                        let arg_type = self.check_expr(arg);
                        if i < sig.params.len() {
                            // Parameters have no annotation to read, so their
                            // type is provisional: they start as `Int` and widen
                            // to `Array` when a call passes one. That is how an
                            // array can cross a function boundary at all, since
                            // a WebAssembly local is untyped and the pointer
                            // arrives intact either way. The cost is that a
                            // parameter's real type depends on the calls that
                            // reach it, which is the gap type annotations are
                            // for.
                            if sig.params[i] == Type::Int && arg_type == Type::Array {
                                if let Some(entry) = self.functions.get_mut(name) {
                                    if i < entry.params.len() {
                                        entry.params[i] = Type::Array;
                                    }
                                }
                            }

                            let expected_type = &sig.params[i];
                            if arg_type != *expected_type && arg_type != Type::Unknown {
                                self.errors.push(CompileError::type_error(
                                    &format!(
                                        "argument {} of function '{}' expects {}, got {}",
                                        i,
                                        name,
                                        Self::type_to_readable_name(expected_type),
                                        Self::type_to_readable_name(&arg_type)
                                    ),
                                    self.file.clone(),
                                    span.start.line,
                                    span.start.column,
                                ));
                            }
                        }
                    }

                    sig.return_type.clone()
                } else if crate::stdlib::is_string_param_builtin(name) {
                    // A string reaches the host as a (ptr, len) pair, while an
                    // integer reaches `print_int` as a single value; lowering
                    // picks the import from the argument type. Reject only the
                    // types neither import can represent, rather than letting
                    // them produce a module that fails validation. A host string
                    // is accepted here too: it is a pointer, so it goes out
                    // through the single-value import.
                    for (i, arg) in args.iter().enumerate() {
                        let arg_type = self.check_expr(arg);
                        // A `Bool` is one `i32` on the stack - the compiler emits
                        // `i32.const 1` for `true` - so the integer import takes it.
                        // It was rejected here, which left `flag == false` usable
                        // only where the answer is discarded: two booleans could be
                        // compared in a condition and nowhere else. See RFC 0005.
                        if !arg_type.is_text()
                            && !matches!(arg_type, Type::Int | Type::Bool | Type::Unknown)
                        {
                            self.errors.push(CompileError::type_error(
                                &format!(
                                    "'{}' expects a string or int argument, got {} (argument {})",
                                    name,
                                    Self::type_to_readable_name(&arg_type),
                                    i
                                ),
                                self.file.clone(),
                                span.start.line,
                                span.start.column,
                            ));
                        }
                    }
                    Type::Int
                } else if crate::stdlib::returns_host_string(name) {
                    // `ai.generate` and friends return an address into host
                    // memory, not a number and not a (ptr, len) pair. Typing
                    // this as Int made `print(ai.generate(...))` print the
                    // address.
                    Type::HostString
                } else {
                    // A name that is neither a declared function nor a registered
                    // builtin cannot be called. This used to fall through to
                    // "assume Int" and say nothing, so a mistyped callee passed
                    // the type check and then produced a module that failed
                    // WebAssembly validation - `undefined function variable` -
                    // long after the point where the mistake was visible.
                    //
                    // The case that matters most is a function-typed parameter.
                    // `f(x)` where `f` is a parameter type-checks as a call to a
                    // function nobody declared, because the checker has no
                    // function type to compare against. Rejecting the unknown
                    // name is what stops that from reaching codegen.
                    if !crate::stdlib::is_stdlib(name) {
                        self.errors.push(CompileError::type_error(
                            &format!(
                                "no function named '{}' is declared. A name that is not a parameter is resolved as a top-level function, and functions cannot be passed as values in this language yet",
                                name
                            ),
                            self.file.clone(),
                            span.start.line,
                            span.start.column,
                        ));
                    }

                    // For stdlib or unknown functions, assume Int return type
                    if name == "len" {
                        for (i, arg) in args.iter().enumerate() {
                            if self.check_expr(arg) == Type::String {
                                // `len` takes one pointer and reads to the NUL
                                // terminator, but a literal arrives as a
                                // `(ptr, len)` pair, so the two do not line up
                                // and the result was meaningless. A host string
                                // is a single NUL-terminated pointer, so
                                // `len(ai.generate(..))` is fine and stays
                                // allowed.
                                self.errors.push(CompileError::type_error(
                                    &format!(
                                        "'len' does not accept a string literal (argument {}): a literal is a (ptr, len) pair but 'len' takes a single pointer. The length is already known at compile time; use 'len' on a string returned by the host",
                                        i
                                    ),
                                    self.file.clone(),
                                    span.start.line,
                                    span.start.column,
                                ));
                            }
                        }
                    }
                    Type::Int
                }
            }

            // Add operator: can work with Int (addition) or String (concatenation)
            ExprKind::Add(left, right) => {
                let left_type = self.check_expr(left);
                let right_type = self.check_expr(right);

                if left_type == Type::Int && right_type == Type::Int {
                    Type::Int
                } else if left_type == Type::String && right_type == Type::String {
                    // A literal string reaches the host as a `(ptr, len)` pair
                    // but a local holds one slot, so the pair is not something
                    // that survives being stored, and no concatenation is
                    // emitted. Accepting it produced a module that printed the
                    // right operand followed by uninitialised memory, so refuse
                    // it here and let the compile fail where it is fixable.
                    self.errors.push(CompileError::type_error(
                        "string concatenation is not implemented: \"a\" + \"b\" compiles but does not concatenate. Print the values on separate lines instead",
                        self.file.clone(),
                        span.start.line,
                        span.start.column,
                    ));
                    Type::Unknown
                } else if left_type == Type::Unknown || right_type == Type::Unknown {
                    Type::Unknown
                } else if left_type == Type::HostString || right_type == Type::HostString {
                    // A host string is a bare pointer: the compiler has no
                    // length to concatenate with, so the addition cannot be
                    // given a representation. Say so rather than emitting code
                    // that would read whatever bytes follow the buffer.
                    self.errors.push(CompileError::type_error(
                        &format!(
                            "cannot add {} to {}: a string returned by the host has no length known at compile time, so it cannot be concatenated; print it instead",
                            Self::type_to_readable_name(&right_type),
                            Self::type_to_readable_name(&left_type)
                        ),
                        self.file.clone(),
                        span.start.line,
                        span.start.column,
                    ));
                    Type::Unknown
                } else {
                    self.errors.push(CompileError::type_error(
                        &format!("cannot add {} and {} (both operands must be Int or both must be String)",
                            Self::type_to_readable_name(&left_type),
                            Self::type_to_readable_name(&right_type)),
                        self.file.clone(),
                        span.start.line,
                        span.start.column,
                    ));
                    Type::Unknown
                }
            }

            // Other arithmetic operators: require both operands to be Int
            ExprKind::Sub(left, right)
            | ExprKind::Mul(left, right)
            | ExprKind::Div(left, right)
            | ExprKind::Mod(left, right) => {
                let left_type = self.check_expr(left);
                let right_type = self.check_expr(right);

                if left_type == Type::Int && right_type == Type::Int {
                    Type::Int
                } else if left_type == Type::Unknown || right_type == Type::Unknown {
                    Type::Unknown
                } else {
                    self.errors.push(CompileError::type_error(
                        &format!(
                            "arithmetic operator requires Int operands, got {} and {}",
                            Self::type_to_readable_name(&left_type),
                            Self::type_to_readable_name(&right_type)
                        ),
                        self.file.clone(),
                        span.start.line,
                        span.start.column,
                    ));
                    Type::Unknown
                }
            }

            // Comparison operators: `Int` operands for the ordering operators,
            // text operands for `==` and `!=`. Returns Bool.
            //
            // `==` and `!=` are separate arms rather than one `|` arm so that
            // the diagnostic can name the operator the programmer wrote. In a
            // combined arm the only thing in scope is the pair of operands, and
            // an operand is never itself a comparison - so a helper reading the
            // operator off the left operand always reports `==`, even for `!=`.
            ExprKind::Eq(left, right) => self.check_equality(left, right, "=="),
            ExprKind::Ne(left, right) => self.check_equality(left, right, "!="),

            ExprKind::Neg(inner) => {
                // `-a` where `a` is an integer.
                //
                // A record is refused, and the refusal is the point rather than an
                // oversight: a record is one `i32` on the stack and that `i32` is
                // an address, so negating one would silently negate a pointer.
                // That is the worst reading an operator whose job is arithmetic
                // can have, and it is the same reasoning that keeps `==` off two
                // records. See RFC 0005.
                let inner_type = self.check_expr(inner);

                if inner_type != Type::Int && inner_type != Type::Unknown {
                    self.errors.push(CompileError::type_error(
                        &format!(
                            "'-' expects an Int, got {}. A record is an address and negating \
                             one would negate the pointer",
                            Self::type_to_readable_name(&inner_type)
                        ),
                        self.file.clone(),
                        span.start.line,
                        span.start.column,
                    ));
                    return Type::Unknown;
                }

                Type::Int
            }

            ExprKind::And(left, right) => self.check_logical(left, right, "&&"),
            ExprKind::Or(left, right) => self.check_logical(left, right, "||"),
            ExprKind::Not(inner) => {
                let inner_type = self.check_expr(inner);
                if inner_type != Type::Bool && inner_type != Type::Unknown {
                    self.errors.push(CompileError::type_error(
                        &format!(
                            "'!' expects a Bool, got {}",
                            Self::type_to_readable_name(&inner_type)
                        ),
                        self.file.clone(),
                        span.start.line,
                        span.start.column,
                    ));
                }
                Type::Bool
            }

            // Ordering operators: Int operands only. There is no defined order
            // on text, so `<` on strings is rejected rather than given a
            // meaning.
            ExprKind::Lt(left, right)
            | ExprKind::Le(left, right)
            | ExprKind::Gt(left, right)
            | ExprKind::Ge(left, right) => {
                let left_type = self.check_expr(left);
                let right_type = self.check_expr(right);

                // An unknown operand is tolerated so a type error is reported
                // once, by the sub-expression that produced it, rather than
                // twice: once there and again here as a bad comparison.
                if (left_type == Type::Int && right_type == Type::Int)
                    || left_type == Type::Unknown
                    || right_type == Type::Unknown
                {
                    Type::Bool
                } else {
                    self.errors.push(CompileError::type_error(
                        &format!(
                            "comparison operator requires Int operands, got {} and {}",
                            Self::type_to_readable_name(&left_type),
                            Self::type_to_readable_name(&right_type)
                        ),
                        self.file.clone(),
                        span.start.line,
                        span.start.column,
                    ));
                    Type::Bool
                }
            }

            ExprKind::ModuleCall(module_name, func_name, args) => {
                // The qualified name is what both the stdlib registry and the
                // import resolver are keyed by: `ai.generate` is a builtin, and
                // `crypto.digest` is a function an `import crypto` brought in.
                let qualified = format!("{}.{}", module_name, func_name);

                // An imported function is registered like any other, with its
                // return type inferred from its own `return` statements, so it
                // resolves here exactly the way a plain call does.
                if let Some(sig) = self.functions.get(&qualified).cloned() {
                    if !self.visibility_allows(&qualified) {
                        self.errors.push(CompileError::type_error(
                            &format!(
                                "'{}' is private to its module. Mark it 'export fn' to make it callable from here",
                                qualified
                            ),
                            self.file.clone(),
                            span.start.line,
                            span.start.column,
                        ));
                    }

                    if args.len() != sig.params.len() {
                        self.errors.push(CompileError::type_error(
                            &format!(
                                "'{}' expects {} arguments, got {}",
                                qualified,
                                sig.params.len(),
                                args.len()
                            ),
                            self.file.clone(),
                            span.start.line,
                            span.start.column,
                        ));
                    }
                    for arg in args {
                        self.check_expr(arg);
                    }
                    return sig.return_type;
                }

                for arg in args {
                    self.check_expr(arg);
                }

                // Otherwise the name has to be one codegen can actually import.
                //
                // Lowering emits a call for any `module.function`, but the
                // import is only declared for names codegen knows. So
                // `json.parse` or `net.http` type-checked, emitted
                // `call $json_parse`, declared no matching import, and the
                // compiler wrote a module that failed WebAssembly validation
                // while reporting success.
                if !crate::stdlib::is_stdlib(&qualified) {
                    self.errors.push(CompileError::type_error(
                        &format!(
                            "no function named '{}'. It is neither a stdlib function nor one brought in by an `import`; the stdlib modules are: ai, web3, fs",
                            qualified
                        ),
                        self.file.clone(),
                        span.start.line,
                        span.start.column,
                    ));
                } else if let Some(reason) = crate::stdlib::uncallable_builtin(&qualified) {
                    self.errors.push(CompileError::type_error(
                        &format!("'{qualified}' cannot be called: {reason}"),
                        self.file.clone(),
                        span.start.line,
                        span.start.column,
                    ));
                } else if let Some(arity) = crate::stdlib::builtin_arity(&qualified) {
                    // The same unchecked arity as a bare builtin call. This is a
                    // separate path because the import resolver has already
                    // rewritten an imported call to its qualified name, so
                    // `ai.classify("a", "b")` arrives here and not at `ExprKind::Call`.
                    if args.len() != arity {
                        self.errors.push(CompileError::type_error(
                            &format!(
                                "'{}' expects {} argument{}, got {}",
                                qualified,
                                arity,
                                if arity == 1 { "" } else { "s" },
                                args.len()
                            ),
                            self.file.clone(),
                            span.start.line,
                            span.start.column,
                        ));
                    }
                }

                if crate::stdlib::returns_host_string(&qualified) {
                    Type::HostString
                } else {
                    Type::Int
                }
            }
            ExprKind::Match(scrutinee, arms) => {
                let scrutinee_type = self.check_expr(scrutinee);
                let mut arm_types = Vec::new();

                for arm in arms {
                    // For Variable patterns, register the variable with scrutinee type
                    if let PatternKind::Variable(name) = &arm.pattern.kind {
                        self.symbols.insert(name.clone(), scrutinee_type.clone());
                    }

                    let arm_type = self.check_expr(&arm.body);
                    arm_types.push(arm_type);

                    // Clean up variable pattern binding
                    if let PatternKind::Variable(name) = &arm.pattern.kind {
                        self.symbols.remove(name);
                    }
                }

                // Check that all arms return the same type
                let first = arm_types.first().cloned().unwrap_or(Type::Unknown);
                let consistent = arm_types.iter().all(|t| *t == first || *t == Type::Unknown);

                if consistent {
                    first
                } else {
                    self.errors.push(CompileError::type_error(
                        "inconsistent types in match arms",
                        self.file.clone(),
                        span.start.line,
                        span.start.column,
                    ));
                    Type::Unknown
                }
            }
        }
    }

    fn type_to_readable_name(t: &Type) -> &'static str {
        match t {
            Type::Int => "Int",
            Type::Array => "Array",
            Type::Float => "Float",
            Type::Bool => "Bool",
            Type::String => "String",
            Type::HostString => "a string returned by the host",
            // Leaked so the signature can stay `&'static str`. Only ever a name
            // for a diagnostic, and there is one of these per record type in the
            // program, so it cannot grow with anything the program does at run
            // time.
            Type::Record(name) => Box::leak(name.clone().into_boxed_str()),
            Type::Void => "Void",
            Type::Unknown => "Unknown",
        }
    }

    /// Type-check `left && right` or `left || right`.
    ///
    /// Both operands must be Bool. Int is let through as well, because
    /// `x > 0 && y < 10` is the ordinary way to write a compound condition and
    /// its operands are Ints that the comparisons reduce to 0/1. Rejecting that
    /// would make the operators useless.
    fn check_logical(&mut self, left: &Expr, right: &Expr, operator: &str) -> Type {
        // The whole expression, so `a && b` reports across both operands rather
        // than at the left one alone.
        let span = Span {
            start: left.span.start,
            end: right.span.end,
        };
        let left_type = self.check_expr(left);
        let right_type = self.check_expr(right);

        for (side, operand_type) in [("left", &left_type), ("right", &right_type)] {
            if *operand_type != Type::Bool && *operand_type != Type::Int {
                self.errors.push(CompileError::type_error(
                    &format!(
                        "'{}' expects Bool operands; the {} side is {}",
                        operator,
                        side,
                        Self::type_to_readable_name(operand_type)
                    ),
                    self.file.clone(),
                    span.start.line,
                    span.start.column,
                ));
            }
        }

        Type::Bool
    }

    /// Type-check an equality comparison, where `operator` is the spelling the
    /// programmer used.
    ///
    /// The two string representations are both accepted on either side, so a
    /// literal can be compared against a string the host returned. That mix is
    /// the point: it is what lets a program's decision depend on what an AI
    /// builtins answered.
    fn check_equality(&mut self, left: &Expr, right: &Expr, operator: &str) -> Type {
        // The whole `a == b`, for the same reason as in `check_logical`.
        let span = Span {
            start: left.span.start,
            end: right.span.end,
        };
        let left_type = self.check_expr(left);
        let right_type = self.check_expr(right);

        // Two booleans is a comparison with an obvious answer, so it is allowed.
        // It was not, and `if f == false` was a type error: "requires two Int
        // operands or two text operands, got Bool and Bool". One line of
        // `tests/test_booleans.ax`, and the whole program did not compile.
        //
        // It needs no representation work. A `true` is already `i32.const 1` and
        // a `false` is `i32.const 0`, so this is `i32.eq` on the stack the
        // compiler already produces. See RFC 0005.
        //
        // Two records stays rejected, and the reason is the one that has applied
        // to every type check here: a record is an address, so `a == b` would
        // answer "is this the same block" while a reader would take it for "do
        // these have equal fields".
        //
        // Same tolerance for an unknown operand as the ordering operators use.
        if (left_type == Type::Int && right_type == Type::Int)
            || (left_type == Type::Bool && right_type == Type::Bool)
            || (left_type.is_text() && right_type.is_text())
            || left_type == Type::Unknown
            || right_type == Type::Unknown
        {
            Type::Bool
        } else {
            self.errors.push(CompileError::type_error(
                &format!(
                    "'{}' requires two Int, Bool or text operands, got {} and {}",
                    operator,
                    Self::type_to_readable_name(&left_type),
                    Self::type_to_readable_name(&right_type)
                ),
                self.file.clone(),
                span.start.line,
                span.start.column,
            ));
            Type::Bool
        }
    }

    pub fn get_errors(&self) -> Vec<CompileError> {
        self.errors.clone()
    }

    /// A snapshot of the types gathered during checking, for consumers that
    /// run afterwards.
    ///
    /// Lowering needs to know whether a `print` argument is an integer or a
    /// string in order to pick the host import, but it runs after this checker
    /// has already finished and must not record a second set of diagnostics.
    pub fn type_env(&self) -> TypeEnv {
        let function_returns = self
            .functions
            .iter()
            .map(|(name, sig)| (name.clone(), sig.return_type.clone()))
            .collect();
        TypeEnv {
            scopes: self.scopes.clone(),
            function_returns,
            records: self.records.clone(),
        }
    }
}

/// Types known after checking, used for read-only queries during lowering.
#[derive(Debug, Clone, Default)]
pub struct TypeEnv {
    /// Each function's own names: its parameters and its locals, keyed by
    /// function name.
    ///
    /// Scoped rather than flat because a name is only meaningful inside the
    /// function that bound it, and because the table the checker resolved
    /// against is deliberately empty of locals by the time lowering runs.
    pub scopes: HashMap<String, HashMap<String, Type>>,
    /// Declared or inferred return type of each function.
    pub function_returns: HashMap<String, Type>,
    /// Every declared record's fields, in declaration order.
    ///
    /// Lowering needs this to turn a field *name* into the offset it was
    /// declared at, which is the only place a name and an address are connected.
    /// The type checker has already rejected a field a record does not declare,
    /// so the lookup here is expected to succeed and falls back to offset 0 if it
    /// somehow does not - emitting a wrong address silently would be worse than
    /// reading the first field, and the checker has already said the program is
    /// well formed by the time this runs.
    pub records: HashMap<String, Vec<(String, Type)>>,
}

impl TypeEnv {
    /// The byte offset of `field` in `record`, or `None` if it has no such field.
    pub fn field_offset(&self, record: &str, field: &str) -> Option<u32> {
        let fields = self.records.get(record)?;
        let index = fields.iter().position(|(name, _)| name == field)?;
        Some((index * 4) as u32)
    }

    /// The type of `name` as seen from inside `function`.
    ///
    /// `None` when the function has no recorded scope — which is the normal
    /// answer when the compiler runs without type information, and is treated by
    /// callers as "not an integer".
    pub fn lookup(&self, function: Option<&str>, name: &str) -> Option<Type> {
        let scope = self.scopes.get(function?)?;
        if let Some(found) = scope.get(name) {
            return Some(found.clone());
        }
        // A function name used as a value carries its return type. Reading one is
        // rejected by the call check, so this only answers a question lowering
        // asks about a program that already compiled.
        self.function_returns.get(name).cloned()
    }
}

/// Best-effort, side-effect-free type of an expression.
///
/// This deliberately does not mirror every rule in `check_expr`: it exists so
/// lowering can pick a host import, and it never records diagnostics. Anything
/// it cannot determine is `Unknown`, which callers treat as "not an integer".
pub fn infer_type(env: &TypeEnv, expr: &Expr) -> Type {
    infer_type_in(env, None, expr)
}

/// [`infer_type`], resolved as the name would be seen from inside `function`.
///
/// A local is only in scope in the function that bound it, so a question about
/// an identifier is a question about a function as much as about a name. The
/// two-argument form remains for callers that have no function to hand — it
/// answers only for names a function's own scope does not define.
pub fn infer_type_in(env: &TypeEnv, function: Option<&str>, expr: &Expr) -> Type {
    match &expr.kind {
        // An index reads an integer out of an array and yields an integer;
        // the array itself is only ever a value, never printed directly.
        ExprKind::Index(_, _) => Type::Int,
        ExprKind::Array(_) => Type::Array,
        // All three always produce a 0/1 whatever the operands are, which is
        // what makes them safe to use as a condition.
        // Every comparison yields a flag, whatever it compared. None of these had
        // an arm, so they came back `Unknown`, which lowering reads as "might be
        // text" - so `println(a == b)` chose the two-value text import and produced
        // a module that failed validation with one value on the stack. A `Bool` is
        // `i32.const 0` or `1`, so `print_int` is the import that matches. See
        // RFC 0005.
        ExprKind::Eq(_, _)
        | ExprKind::Ne(_, _)
        | ExprKind::Lt(_, _)
        | ExprKind::Le(_, _)
        | ExprKind::Gt(_, _)
        | ExprKind::Ge(_, _)
        | ExprKind::And(_, _)
        | ExprKind::Or(_, _)
        | ExprKind::Not(_) => Type::Bool,
        // A negation is an integer whatever its operand was, and the type checker
        // has already rejected the cases where it is not. Without this it came back
        // `Unknown`, which lowering reads as "might be text", so `println(-5)`
        // chose the two-value `println_str` import and produced a module that
        // fails validation with one value on the stack — the same shape of mistake
        // the `Field` arm records.
        ExprKind::Neg(_) => Type::Int,
        ExprKind::Number(_) => Type::Int,
        ExprKind::Float(_) => Type::Float,
        ExprKind::Bool(_) => Type::Bool,
        ExprKind::String(_) => Type::String,
        ExprKind::Identifier(name) => env.lookup(function, name).unwrap_or(Type::Unknown),
        ExprKind::RecordLit(name, _) => Type::Record(name.clone()),
        // The field's declared type, found through the base's type. Without this
        // it came back `Unknown`, which lowering reads as "might be text", and it
        // chose the two-value `println_str` import for an integer - a module that
        // fails validation with one value on the stack, which is the same shape
        // the `ModuleCall` arm below records.
        ExprKind::Field(base, field) => {
            let base_type = infer_type_in(env, function, base);
            match base_type {
                Type::Record(record) => env
                    .records
                    .get(&record)
                    .and_then(|fields| {
                        fields
                            .iter()
                            .find(|(name, _)| name == field)
                            .map(|(_, ty)| ty.clone())
                    })
                    .unwrap_or(Type::Unknown),
                _ => Type::Unknown,
            }
        }
        ExprKind::Call(name, _) => {
            if let Some(sig) = env.function_returns.get(name) {
                sig.clone()
            } else {
                crate::stdlib::builtin_return_type(name)
            }
        }
        ExprKind::ModuleCall(module_name, func_name, _) => {
            let qualified = format!("{}.{}", module_name, func_name);
            // An imported function is in the table under its qualified name.
            // Without this it came back `Unknown`, and lowering read that as
            // "might be text", chose the two-value `println_str` import, and
            // wrote a module that failed validation with one value on the stack.
            if let Some(sig) = env.function_returns.get(&qualified) {
                sig.clone()
            } else {
                crate::stdlib::builtin_return_type(&qualified)
            }
        }
        ExprKind::Add(l, r) | ExprKind::Sub(l, r) | ExprKind::Mul(l, r) | ExprKind::Mod(l, r) => {
            // Numeric if either side is; string concatenation is a separate
            // case that the type checker already validates.
            let lt = infer_type_in(env, function, l);
            let rt = infer_type_in(env, function, r);
            if lt == Type::String || rt == Type::String {
                Type::String
            } else if lt == Type::Int || rt == Type::Int {
                Type::Int
            } else {
                Type::Unknown
            }
        }
        _ => Type::Unknown,
    }
}

/// Every call in a function body, with its arguments, in the order written.
///
/// Walking nested bodies needs no type context, so this is a plain traversal
/// rather than part of the checker.
fn collect_calls(stmts: &[Stmt]) -> Vec<(String, &Vec<Expr>)> {
    let mut out = Vec::new();
    collect_calls_into(stmts, &mut out);
    out
}

fn collect_calls_into<'a>(stmts: &'a [Stmt], out: &mut Vec<(String, &'a Vec<Expr>)>) {
    for stmt in stmts {
        match &stmt.kind {
            StmtKind::Function { body, .. } => collect_calls_into(body, out),
            StmtKind::Block(inner) => collect_calls_into(inner, out),
            StmtKind::If {
                then_body,
                else_body,
                ..
            } => {
                collect_calls_into(then_body, out);
                if let Some(else_body) = else_body {
                    collect_calls_into(else_body, out);
                }
            }
            StmtKind::While { body, .. } => collect_calls_into(body, out),
            StmtKind::Expression(e) | StmtKind::Return(e) => collect_calls_in_expr(e, out),
            StmtKind::Let { value, .. } | StmtKind::Assign { value, .. } => {
                collect_calls_in_expr(value, out)
            }
            StmtKind::IndexAssign { base, index, value } => {
                collect_calls_in_expr(base, out);
                collect_calls_in_expr(index, out);
                collect_calls_in_expr(value, out);
            }
            _ => {}
        }
    }
}

fn collect_calls_in_expr<'a>(expr: &'a Expr, out: &mut Vec<(String, &'a Vec<Expr>)>) {
    match &expr.kind {
        ExprKind::Call(name, args) => {
            out.push((name.clone(), args));
            for arg in args {
                collect_calls_in_expr(arg, out);
            }
        }
        ExprKind::And(a, b)
        | ExprKind::Or(a, b)
        | ExprKind::Add(a, b)
        | ExprKind::Sub(a, b)
        | ExprKind::Mul(a, b)
        | ExprKind::Div(a, b)
        | ExprKind::Mod(a, b)
        | ExprKind::Index(a, b) => {
            collect_calls_in_expr(a, out);
            collect_calls_in_expr(b, out);
        }
        ExprKind::Not(inner) => collect_calls_in_expr(inner, out),
        ExprKind::Array(items) => {
            for item in items {
                collect_calls_in_expr(item, out);
            }
        }
        _ => {}
    }
}

/// What a `let` is bound to, as far as array-ness is concerned.
enum LetBinding {
    /// An array literal.
    Literal(bool),
    /// Another name, whose array-ness has to be looked up.
    Name(String),
}

/// The `let` bindings of a body, in source order.
///
/// Only array-ness is tracked. That is the single question this pass asks, and
/// answering it any other way would mean re-implementing inference here.
fn collect_let_bindings(stmts: &[Stmt]) -> Vec<(String, LetBinding)> {
    let mut out = Vec::new();
    collect_let_bindings_into(stmts, &mut out);
    out
}

fn collect_let_bindings_into(stmts: &[Stmt], out: &mut Vec<(String, LetBinding)>) {
    for stmt in stmts {
        match &stmt.kind {
            StmtKind::Function { body, .. } => collect_let_bindings_into(body, out),
            StmtKind::Block(inner) => collect_let_bindings_into(inner, out),
            StmtKind::If {
                then_body,
                else_body,
                ..
            } => {
                collect_let_bindings_into(then_body, out);
                if let Some(else_body) = else_body {
                    collect_let_bindings_into(else_body, out);
                }
            }
            StmtKind::While { body, .. } => collect_let_bindings_into(body, out),
            StmtKind::Let { name, value, .. } => match &value.kind {
                ExprKind::Array(_) => out.push((name.clone(), LetBinding::Literal(true))),
                ExprKind::Identifier(other) => {
                    out.push((name.clone(), LetBinding::Name(other.clone())))
                }
                _ => out.push((name.clone(), LetBinding::Literal(false))),
            },
            _ => {}
        }
    }
}

/// Whether an expression is an array, given the body's array-typed locals.
fn is_array_expression(expr: &Expr, locals: &HashMap<String, bool>) -> bool {
    match &expr.kind {
        ExprKind::Array(_) => true,
        ExprKind::Identifier(name) => locals.get(name).copied().unwrap_or(false),
        _ => false,
    }
}

/// Whether a value of `value` may be stored where `declared` is expected.
///
/// Today only exact agreement counts, and this is the one place that says so, so
/// that widening it later is a single deliberate change rather than a sweep.
///
/// The tempting candidates are all wrong here. `String` and `HostString` are both
/// text to a reader and different things on the stack — one is a `(ptr, len)`
/// pair, the other a single pointer — so a host string is not a string, which is
/// the distinction `is_string_param_builtin` also turns on. `Bool` and `Int` are
/// both `i32` and a program that assigns one to the other has made a mistake the
/// checker can still catch. And `Float` is not `Int` even though both are
/// numbers, because the value stored would be read back through the wrong one.
fn types_agree(value: &Type, declared: &Type) -> bool {
    value == declared
}
