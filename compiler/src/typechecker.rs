use crate::ast::{Expr, ExprKind, MatchArm, PatternKind, Span, Stmt, StmtKind};
use crate::error::CompileError;
pub use crate::types::Type;
use std::collections::{HashMap, HashSet};

// STEP 46: Function signature for type checking
#[derive(Debug, Clone)]
pub struct FunctionSignature {
    pub params: Vec<Type>,
    pub return_type: Type,
}

#[derive(Debug, Clone)]
pub struct LoopBindingInfo {
    pub ty: Type,
    pub restore_previous: bool,
}

pub struct TypeChecker {
    symbols: HashMap<String, Type>,
    functions: HashMap<String, FunctionSignature>, // STEP 46: Function signatures
    /// Parameter types inferred from call sites, keyed by function name. Filled
    /// in before any body is checked; see `infer_param_types_from_calls`.
    inferred_params: HashMap<String, Vec<Type>>,
    errors: Vec<CompileError>,
    file: Option<String>,
    /// Explicit compile target (default V0). Used for conservative feature gating.
    abi_target: crate::abi::AbiTarget,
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
    /// The declared return type of the function whose body is being checked,
    /// or `None` when it is unannotated.
    ///
    /// `return` is checked while the body walks, but the declared type is
    /// compared against the collected returns afterwards — so a value the
    /// backend cannot represent, which is refused on sight, has to know here
    /// whether that later comparison will report the same mistake. Without it,
    /// `-> int { return println(1) }` would produce two diagnostics for one
    /// error: this rule and the declaration mismatch.
    current_declared_return: Option<Type>,
    /// Every `return` the body walk of the function currently being checked
    /// has passed, as the type the expression checked to and the statement's
    /// span.
    ///
    /// The walk *is* the collection: `StmtKind::Return` records its answer
    /// where it checks the expression, and the function arm takes the list
    /// after the body has been walked. A second, separate walk over the same
    /// body — what this used to be — saw every `return` expression a second
    /// time (so every error inside one was reported twice) and walked a
    /// *narrower* set of statements than `check_stmt` does (so a `return` the
    /// `for` desugaring buried in a `Block` was invisible to return-type
    /// inference and to the declared return check). One walk, one answer,
    /// one diagnostic.
    pending_returns: Vec<(Type, Span)>,
    /// Whether the function currently being checked is a contract method (Astrixcoin subset).
    current_contract_method: bool,
    /// Names bound by a `match` pattern whose arm has already ended, mapped to
    /// the pattern that bound them.
    ///
    /// A pattern binding is the one binding in the language whose scope is not
    /// the whole function. Lowering gives it a slot for the arm alone and takes
    /// the name back when the arm ends (`LowerCtx::shadow` / `unshadow`), while
    /// `symbols` keeps the name because lowering reads this table later to pick a
    /// host import for a call *inside* the arm. The two therefore disagree once
    /// the arm is over, and a use after the `match` is resolved by this table as
    /// a live local and by lowering as a name with no slot — which reaches
    /// codegen as `local.get $name` and is rejected by every assembler with
    /// "undefined local variable", after the compiler reported success.
    ///
    /// So the name stays in `symbols` for lowering's benefit and is recorded
    /// here instead, and a use of one is refused at the line it was written.
    ///
    /// Only names the *function* did not already own are recorded: one that
    /// shadows a `let`, a parameter or a loop variable is restored to what it
    /// shadowed when the arm ends and reads correctly afterwards, which is the
    /// behaviour `p_shadow` and the comment on the `Variable` arm exist to keep.
    /// A later `let` of the same name removes the entry, because that is the
    /// name becoming a real local again.
    ///
    /// Per function, saved and restored with `symbols` and `locals`, so a name
    /// retired in one function is not reported as out of scope in another —
    /// there it is simply not declared, which is the more useful answer.
    pattern_retired: HashMap<String, Span>,
    /// The function whose body is currently being checked.
    current_function: Option<String>,
    /// For-loop bindings currently being checked, paired with their source span.
    for_scope_stack: Vec<(String, Span)>,
    /// Binding types and restoration behavior consumed by lowering.
    loop_bindings: HashMap<(String, usize, usize), LoopBindingInfo>,
}

impl TypeChecker {
    pub fn new(file: Option<String>) -> Self {
        Self::new_with_abi_target(file, crate::abi::AbiTarget::V0)
    }

    pub fn new_with_abi_target(file: Option<String>, abi_target: crate::abi::AbiTarget) -> Self {
        Self {
            symbols: HashMap::new(),
            functions: HashMap::new(), // STEP 46: Initialize function table
            inferred_params: HashMap::new(),
            errors: Vec::new(),
            file,
            abi_target,
            private_imports: HashMap::new(),
            current_module: None,
            current_declared_return: None,
            loop_depth: 0,
            scopes: HashMap::new(),
            records: HashMap::new(),
            pending_record_refs: Vec::new(),
            locals: std::collections::HashSet::new(),
            pending_returns: Vec::new(),
            current_contract_method: false,
            pattern_retired: HashMap::new(),
            current_function: None,
            for_scope_stack: Vec::new(),
            loop_bindings: HashMap::new(),
        }
    }

    fn queue_record_refs(&mut self, context: String, ty: &Type, span: Span) {
        match ty {
            Type::Record(target) => {
                self.pending_record_refs
                    .push((context, target.clone(), span));
            }
            Type::Array(element) => self.queue_record_refs(context, element, span),
            _ => {}
        }
    }

    fn record_refs_resolve(&self, ty: &Type) -> bool {
        match ty {
            Type::Record(target) => self.records.contains_key(target),
            Type::Array(element) => self.record_refs_resolve(element),
            _ => true,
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

    fn reject_v1_u64_storage(&mut self, ty: &Type, context: &str, span: Span) {
        if self.abi_target != crate::abi::AbiTarget::V1 || ty != &Type::U64 {
            return;
        }

        self.errors.push(
            CompileError::type_error(
                &format!(
                    "U64 is not supported in ABI v1 {context}; aggregate storage uses i32 slots"
                ),
                self.file.clone(),
                span.start.line,
                span.start.column,
            )
            .with_code("AX-TYP-0203")
            .with_stage(crate::error::DiagnosticStage::TypeChecking)
            .help(
                "Use U64 only as a scalar value; record and map storage currently use i32 slots.",
            ),
        );
    }

    pub fn check(&mut self, stmts: &[Stmt]) -> Result<(), Vec<CompileError>> {
        // Unannotated parameter types are inferred from calls before any body
        // is checked: a body that indexes an array parameter or reads a record
        // field needs to know its type, and functions may precede their callers.
        self.infer_param_types_from_calls(stmts);

        // Records are registered before anything is checked, so a field may name
        // a record declared later in the file and a literal may name a record
        // declared before the function that builds it.
        self.collect_records(stmts);

        // Function declarations are a fact about the module in the same way a
        // record is, so they are collected before any body is checked and a
        // program with two of one name is refused before the second body is
        // walked.
        self.check_function_declarations(stmts);
        self.predeclare_annotated_functions(stmts);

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
                StmtKind::Block(body) | StmtKind::ForScope { body, .. } => {
                    self.collect_records(body)
                }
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

    /// Report a top-level function name used more than once, and one that
    /// collides with a builtin the program actually calls.
    ///
    /// A declaration is a fact about the module rather than about a function, so
    /// this runs over the whole program before checking, the way `collect_records`
    /// does. Only the top level is walked: the parser accepts `fn` nowhere else,
    /// and a nested one never reaches here.
    fn check_function_declarations(&mut self, stmts: &[Stmt]) {
        let mut first: HashMap<String, Span> = HashMap::new();
        for stmt in stmts {
            let StmtKind::Function { name, .. } = &stmt.kind else {
                continue;
            };
            if first.contains_key(name) {
                let previous = first[name];
                self.errors.push(
                    CompileError::type_error(
                        &format!("function '{name}' is declared more than once"),
                        self.file.clone(),
                        stmt.span.start.line,
                        stmt.span.start.column,
                    )
                    .help(&format!(
                        "the first declaration is on line {}",
                        previous.start.line
                    )),
                );
            } else {
                first.insert(name.clone(), stmt.span);
            }
        }

        if first.is_empty() {
            return;
        }

        let mut called: HashSet<&str> = HashSet::new();
        collect_called_names(stmts, &mut called);

        for (name, span) in &first {
            if called.contains(name.as_str()) && crate::stdlib::is_stdlib(name) {
                self.errors.push(
                    CompileError::type_error(
                        &format!("'{name}' collides with a builtin of the same name"),
                        self.file.clone(),
                        span.start.line,
                        span.start.column,
                    )
                    .help(&format!(
                        "a call to '{name}' is always lowered to the builtin, so this declaration is dead code - and, for most builtins, a module that does not assemble. Rename the function"
                    )),
                );
            }
        }
    }

    /// Make declared signatures available to calls before their bodies are
    /// checked. An unannotated return type still has to be inferred by walking
    /// its body, but an annotation is already a complete result type and can
    /// carry through an earlier wrapper function.
    fn predeclare_annotated_functions(&mut self, stmts: &[Stmt]) {
        for stmt in stmts {
            let StmtKind::Function {
                name,
                params,
                return_type: Some(return_type),
                ..
            } = &stmt.kind
            else {
                continue;
            };
            if !self.record_refs_resolve(return_type) {
                continue;
            }

            let mut param_types = self
                .inferred_params
                .get(name)
                .cloned()
                .unwrap_or_else(|| vec![Type::Int; params.len()]);
            for (i, param) in params.iter().enumerate() {
                if let Some(declared) = &param.ty {
                    if i < param_types.len() {
                        param_types[i] = declared.clone();
                    }
                }
            }

            self.functions
                .entry(name.clone())
                .or_insert_with(|| FunctionSignature {
                    params: param_types,
                    return_type: return_type.clone(),
                });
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
            let lower = target.to_ascii_lowercase();
            let planned = matches!(lower.as_str(), "bytes");
            let msg = if planned {
                format!(
                    "unknown type '{target}' in {where_written}; '{target}' is planned for Astrixcoin contracts but is not implemented yet (expected one of {known})"
                )
            } else {
                format!("unknown type '{target}' in {where_written}; expected one of {known}")
            };
            let mut err = CompileError::type_error(
                &msg,
                self.file.clone(),
                span.start.line,
                span.start.column,
            );
            if planned {
                err = err.help(
                    "See docs/ASTRIXCOIN_ROADMAP.md and rfcs/0013-astrixcoin-contract-subset.md",
                );
            }
            self.errors.push(err);
        }
    }

    /// Widen parameter types from the arguments each function is called with.
    ///
    /// Parameters without annotations start as `Int` and widen when calls pass
    /// arrays or records. Those aggregates cross a function boundary in one
    /// pointer-sized slot; the checker only has to agree on their element or
    /// nominal record type.
    ///
    /// This has to run before any body is checked, because a body that indexes a
    /// parameter needs to know that parameter is an array, and a function is
    /// usually defined before it is first called. It iterates to a fixpoint
    /// because a function's type can depend on a call that only appears in a
    /// body checked later. Widening is from the `Int` placeholder to an
    /// aggregate, and array elements only become more specific, so it
    /// terminates.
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
                // later does not exist yet. Known record and array values are
                // retained so calls can infer aggregate parameter types.
                let mut locals: HashMap<String, Type> = HashMap::new();
                for (name, binding) in collect_let_bindings(body) {
                    let bound = match binding {
                        LetBinding::Expression(expr) => {
                            let ty = literal_expression_type(&expr, &locals);
                            (ty != Type::Unknown).then_some(ty)
                        }
                    };
                    match bound {
                        Some(ty) => {
                            locals.insert(name, ty);
                        }
                        None => {
                            locals.remove(&name);
                        }
                    }
                }

                let calls = collect_calls(body);
                for (name, args) in calls {
                    let Some(callee) = inferred.get_mut(&name) else {
                        continue;
                    };
                    for (i, arg) in args.iter().enumerate() {
                        if i >= callee.len() {
                            continue;
                        }
                        let incoming = literal_expression_type(arg, &locals);
                        if !matches!(incoming, Type::Array(_) | Type::Record(_)) {
                            continue;
                        }
                        // A later, more specific array argument can pin an
                        // earlier empty-array argument. Records are nominal:
                        // repeated calls widen only when they name the same one.
                        let widened = match (&callee[i], &incoming) {
                            (Type::Int, Type::Array(_) | Type::Record(_)) => Some(incoming.clone()),
                            (Type::Array(existing), Type::Array(incoming)) => {
                                merge_array_element_types(existing, incoming)
                                    .map(|merged| Type::Array(Box::new(merged)))
                            }
                            (Type::Record(existing), Type::Record(incoming))
                                if existing == incoming =>
                            {
                                Some(Type::Record(existing.clone()))
                            }
                            _ => None,
                        };
                        if let Some(widened) = widened {
                            if widened != callee[i] {
                                callee[i] = widened;
                                changed = true;
                            }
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
            StmtKind::ForScope { name, body } => {
                let prior_symbol = self.symbols.get(name).cloned();
                let prior_local = self.locals.contains(name);
                let prior_pattern = self.pattern_retired.get(name).copied();
                let restore_previous = prior_symbol.is_some();

                if let Some(function) = &self.current_function {
                    self.loop_bindings.insert(
                        (function.clone(), span.start.line, span.start.column),
                        LoopBindingInfo {
                            ty: Type::Unknown,
                            restore_previous,
                        },
                    );
                }

                self.for_scope_stack.push((name.clone(), span));
                for inner in body {
                    self.check_stmt(inner);
                }
                self.for_scope_stack.pop();

                if let Some(prior_symbol) = prior_symbol {
                    self.symbols.insert(name.clone(), prior_symbol);
                    if prior_local {
                        self.locals.insert(name.clone());
                    } else {
                        self.locals.remove(name);
                    }
                    match prior_pattern {
                        Some(pattern_span) => {
                            self.pattern_retired.insert(name.clone(), pattern_span);
                        }
                        None => {
                            self.pattern_retired.remove(name);
                        }
                    }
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
                    self.reject_v1_u64_storage(ty, &format!("record field '{name}.{field}'"), span);
                    self.queue_record_refs(format!("field '{name}.{field}'"), ty, span);
                }
                // A `string` field used to be refused here, with the reason that
                // a field holds one value and text was a `(ptr, len)` pair. RFC
                // 0009 made text one pointer, so the reason went and RFC 0010
                // removed the line that outlived it. Nothing else in this arm
                // needs to know: the field's type is in `collect_records`' table,
                // and a read of `t.payee` goes through `ExprKind::Field`, which
                // returns whatever the declaration says.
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
                // Pattern bindings retired inside this body are this body's
                // own; the enclosing function's are restored below.
                let enclosing_pattern_retired = std::mem::take(&mut self.pattern_retired);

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
                    if let Some(ty) = &param.ty {
                        self.queue_record_refs(
                            format!("parameter '{}' of '{name}'", param.name),
                            ty,
                            span,
                        );
                    }

                    self.locals.insert(param.name.clone());
                    self.symbols.insert(param.name.clone(), param_type);
                }

                // The same deferred check for a declared return type: a record
                // may be declared later in the file, so the name is queued here
                // and `resolve_record_refs` decides, once every declaration is
                // known. Without this the annotation was unchecked — the body's
                // returns were compared against the written type by name, and an
                // unknown name just compared unequal and was reported as a return
                // mismatch rather than as the unknown type it was.
                if let Some(ty) = &return_type {
                    self.queue_record_refs(format!("return type of '{name}'"), ty, span);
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
                let previous_function = self.current_function.replace(name.clone());
                let prev_contract_method = std::mem::replace(
                    &mut self.current_contract_method,
                    name.contains("__")
                        && param_types
                            .first()
                            .map(|t| matches!(t, Type::Record(r) if r.ends_with("__State")))
                            .unwrap_or(false),
                );

                // Visible to every `return` in the body, so one that carries a
                // value the backend cannot represent can tell whether the
                // declared-type comparison below will say so instead. `None`
                // means unannotated: no such comparison exists.
                let previous_declared_return =
                    std::mem::replace(&mut self.current_declared_return, return_type.clone());

                // Anything an enclosing body has collected so far is set aside
                // for that body: `pending_returns` is one stack for the whole
                // walk, and this arm — which the AST allows at a nesting the
                // surface syntax does not — must not take its enclosing
                // function's returns for its own.
                let enclosing_returns = std::mem::take(&mut self.pending_returns);

                // The body walk *is* the return collection: each `return`
                // checks its expression once, here — while `current_module`
                // and `current_declared_return` still name this function,
                // which is the context a private helper call inside a `return`
                // needs — and records the answer for the inference below.
                for inner_stmt in body {
                    self.check_stmt(inner_stmt);
                }
                self.current_function = previous_function;

                let returns = std::mem::replace(&mut self.pending_returns, enclosing_returns);
                self.current_module = previous_module;
                self.current_declared_return = previous_declared_return;
                self.current_contract_method = prev_contract_method;
                self.loop_depth = caller_loop_depth;
                let return_types: Vec<Type> = returns.iter().map(|(t, _)| t.clone()).collect();
                // The first return whose type is *known*, which is what every
                // other return is measured against. Taking `return_types[0]`
                // instead made the answer depend on which `return` happened to
                // be written first: a broken one — `Unknown`, already reported
                // for its own sake — at the head made every later, correct
                // return look inconsistent with it, and a program whose one
                // mistake was a typo was then reported as having two.
                let reference = return_types.iter().find(|t| **t != Type::Unknown).cloned();
                let consistent = match &reference {
                    Some(reference) => return_types
                        .iter()
                        .all(|t| *t == Type::Unknown || types_agree(t, reference, self.abi_target)),
                    // Every return was already reported and none of them has a
                    // type to disagree about — there is nothing to say here.
                    None => true,
                };
                let inferred_return = if return_types.is_empty() {
                    Type::Void
                } else if consistent {
                    // `None` here means every return was broken; each one has
                    // its own diagnostic and the function's type is unknowable.
                    reference.unwrap_or(Type::Unknown)
                } else {
                    // **An unannotated function only.** With an annotation the
                    // declaration below describes this mistake better than the
                    // set can — it names the type that was promised and the
                    // `return` that broke the promise — so reporting both would
                    // be one mistake twice.
                    if return_type.is_none() {
                        self.errors.push(CompileError::type_error(
                            &format!(
                                "inconsistent return types in function '{}' (found {:?})",
                                name, return_types
                            ),
                            self.file.clone(),
                            span.start.line,
                            span.start.column,
                        ));
                    }
                    Type::Unknown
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
                    // **A declared type that names a record nobody declared.**
                    //
                    // `resolve_record_refs` reports that name once, at the end of
                    // the walk, as `unknown type 'void' in return type of 'f'`.
                    // Comparing the body against a name that cannot resolve
                    // invents a second complaint out of the first: `fn f() ->
                    // void {}` said both "unknown type 'void'" and "'f' is
                    // declared to return void but its body never returns a
                    // value" — one mistake, two errors, and only the second one
                    // pointed at anything the reader could fix.
                    //
                    // `collect_records` has run by the time any body is walked,
                    // so "not in the table" here means "never will be" rather
                    // than "not yet". A record that does exist is compared by
                    // name exactly as before.
                    let declared_resolves = self.record_refs_resolve(declared);

                    // The offending `return`, so the error lands where the reader
                    // is looking. A function with one wrong return out of six is a
                    // different problem from one where all six are wrong, and the
                    // line is the only thing that tells them apart. Its *type*
                    // travels with it so the message names what was actually
                    // returned — the fold above gives up and answers `Unknown`
                    // when the returns disagree, and "returns Unknown" would put
                    // an internal name in front of a reader who wrote a String
                    // where an Int was promised. Nothing to compare against when
                    // the declared name does not resolve, so no offender to name.
                    let offending = if declared_resolves {
                        returns.iter().find(|(t, _)| {
                            *t != Type::Unknown && !types_agree(t, declared, self.abi_target)
                        })
                    } else {
                        None
                    };

                    // No `return` at all — and no other guarantee either. A
                    // body with no returns that still cannot fall off its end
                    // is a body of `panic` statements (each one ends in
                    // `unreachable`; see `statement_returns`), and "never
                    // returns a value" would be the wrong thing to say about a
                    // function that never returns at all. Such a body passes
                    // through both branches below without an error, and the
                    // declared type is what its callers are told.
                    //
                    // `declared_resolves` gates the whole chain: a name that is
                    // itself the mistake is not a rule to measure the body
                    // against, and the two branches that read `declared` directly
                    // would otherwise both report it a second time.
                    if declared_resolves && returns.is_empty() && !Self::statements_return(body) {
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
                    } else if let Some((offending_type, at)) = offending {
                        self.errors.push(CompileError::type_error(
                            &format!(
                                "'{}' is declared to return {} but returns {}",
                                name,
                                Self::type_to_readable_name(declared),
                                Self::type_to_readable_name(offending_type)
                            ),
                            self.file.clone(),
                            at.start.line,
                            at.start.column,
                        ));
                    } else if declared_resolves
                        && *declared != Type::Void
                        && !Self::statements_return(body)
                    {
                        // **The body contains a `return` but cannot reach one on
                        // every path.** RFC 0008's other half, and the case the
                        // two checks above cannot see: a body with no `return` at
                        // all is caught by `returns.is_empty()`, and a body whose
                        // `return` disagrees with the declaration is caught by
                        // `offending`, but a body that returns from one arm of an
                        // `if` and falls out of the other satisfies both — and
                        // then compiles to a function that hands its caller a
                        // fabricated `0` on the path that missed the `return`,
                        // because lowering appends `i32.const 0; return` to any
                        // function whose last instruction is not a return.
                        //
                        // That default is right for a procedure, which is why an
                        // unannotated function is exempt from this branch
                        // entirely — `-> int` is a promise and the `0` is not
                        // one it keeps. The `Void` carve-out is the same
                        // reasoning: a declared `-> void` promises nothing.
                        //
                        // Reported at the construct that misses the `return`,
                        // which is where the reader is looking. The declaration
                        // is the fallback for a body with no statement to blame.
                        let at = Self::first_fall_through(body)
                            .map(|s| s.span)
                            .unwrap_or(span);
                        self.errors.push(CompileError::type_error(
                            &format!(
                                "'{}' is declared to return {} but not every path through its \
                                 body returns: a path that falls off the end is given a 0, which \
                                 is not what this declares",
                                name,
                                Self::type_to_readable_name(declared)
                            ),
                            self.file.clone(),
                            at.start.line,
                            at.start.column,
                        ));
                    }
                }

                // Update function signature and symbol with the type callers see
                //
                // With an annotation, the *declared* type is what callers see, so
                // a mismatch above is the caller's problem too and not something
                // to paper over by re-registering the body's own idea. A function
                // declared `-> int` that returns a string should not be callable
                // as if it returned a string.
                //
                // The guard used to read `Some(declared) if inferred is Unknown
                // or Void`, which kept the declaration only when the body
                // produced no answer at all and handed callers the body's answer
                // whenever it produced a wrong one — the exact case the comment
                // above describes. `fn f() -> int { return 1.5 }` reported its
                // own mismatch and then typed `f` Float, so `println(f())`
                // reported a second, different complaint about a call the reader
                // had written correctly. The annotation is authoritative
                // whenever there is one; the body's inference is what an
                // *unannotated* function has to go on.
                let effective_return = return_type
                    .clone()
                    .unwrap_or_else(|| inferred_return.clone());

                if let Some(sig) = self.functions.get_mut(name) {
                    sig.return_type = effective_return.clone();
                }

                // Leave the table as it was found, then re-register this function
                // in the enclosing scope under the same type its signature now
                // carries. Assigning the clone rather than deleting the body's
                // names individually means a binding the checker learns about in
                // a path added later is contained too. Registering the annotation
                // rather than the body's inference keeps the two tables from
                // disagreeing about one function: `functions` has held
                // `effective_return` since above, and an entry here that said
                // something else would type a bare `f` differently from `f()`.
                //
                // The table as it stands here is the function's own scope — its
                // name, its parameters and every binding its body made — and
                // lowering needs it once checking is over. Keep it before
                // restoring.
                self.scopes.insert(name.clone(), self.symbols.clone());
                self.symbols = enclosing_symbols;
                self.locals = enclosing_locals;
                self.pattern_retired = enclosing_pattern_retired;
                self.symbols.insert(name.clone(), effective_return);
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
                    self.queue_record_refs(format!("the declaration of '{name}'"), &declared, span);

                    if value_type != Type::Unknown
                        && !types_agree(&value_type, &declared, self.abi_target)
                    {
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
                    } else {
                        // The annotation agrees (or the value's type is not
                        // known), so nothing else will complain: a value the
                        // backend cannot store has to be refused here, or it
                        // reaches codegen as an invalid module.
                        self.require_value(&value_type, value, "a variable initializer");
                    }
                    self.locals.insert(name.clone());
                    self.symbols.insert(name.clone(), declared);
                    // The name is a real local again from here. A `let` after
                    // a `match` that bound the same name (`match a { v => v }`
                    // then `let v = 7`) has to reach its reads as the new
                    // binding, not be refused for the arm that used to own it.
                    self.pattern_retired.remove(name);
                } else {
                    // No annotation, so no mismatch rule to defer to.
                    self.require_value(&value_type, value, "a variable initializer");
                    self.locals.insert(name.clone());
                    self.symbols.insert(name.clone(), value_type);
                    // As above: a `let` ends any earlier pattern binding of
                    // the same name.
                    self.pattern_retired.remove(name);
                }

                if let Some((loop_name, loop_span)) = self.for_scope_stack.last() {
                    if loop_name == name && loop_span.start == span.start {
                        if let Some(function) = &self.current_function {
                            let key = (
                                function.clone(),
                                loop_span.start.line,
                                loop_span.start.column,
                            );
                            if let Some(binding) = self.loop_bindings.get_mut(&key) {
                                binding.ty =
                                    self.symbols.get(name).cloned().unwrap_or(Type::Unknown);
                            }
                        }
                    }
                }
            }
            StmtKind::If {
                condition,
                then_body,
                else_body,
            } => {
                // Check condition expression must be Bool or Int.
                //
                // The message has to name both. `Int` is accepted here and only
                // here — `if 1` compiles, while `let b: bool = 1` and `b + 1`
                // are refused — so a diagnostic that claims only `Bool` is valid
                // describes a rule the next line of the reader's own program
                // disproves.
                let cond_type = self.check_expr(condition);
                if cond_type != Type::Int && cond_type != Type::Bool && cond_type != Type::Unknown {
                    self.errors.push(CompileError::type_error(
                        &format!(
                            "if condition must be Bool or Int, got {}",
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
                // element of whatever the array holds. Assigning through an index
                // is the one write path into array storage, so it gets the same
                // checks as a read — including the one RFC 0010 added: the value
                // has to agree with the element type, or `xs[0] = "x"` would put
                // text where an array of integers is read back from.
                let base_type = self.check_expr(base);
                if base_type == Type::Map {
                    let index_type = self.check_expr(index);
                    if index_type != Type::Unknown
                        && !matches!(index_type, Type::Int | Type::Bool | Type::Address)
                    {
                        self.errors.push(CompileError::type_error(
                            &format!("map key type {} is not supported: current i32 storage-key ABI supports only Int/Bool/Address map keys", Self::type_to_readable_name(&index_type)),
                            self.file.clone(), span.start.line, span.start.column,
                        ));
                    }
                    let value_type = self.check_expr(value);
                    self.reject_v1_u64_storage(&value_type, "map index assignment value", span);
                    if value_type != Type::Unknown
                        && !matches!(
                            value_type,
                            Type::Int
                                | Type::U256
                                | Type::U64
                                | Type::Address
                                | Type::Bytes32
                                | Type::Bool
                        )
                    {
                        self.errors.push(CompileError::type_error(
                            &format!("map value must be an integer/address/bytes32-compatible value (MVP), got {}", Self::type_to_readable_name(&value_type)),
                            self.file.clone(), span.start.line, span.start.column,
                        ));
                    }
                    return;
                }
                if !base_type.is_array() && base_type != Type::Unknown {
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
                if base_type.is_array() {
                    if let Some(element) = self.pinned_element(&base_type, span) {
                        if value_type != Type::Unknown
                            && !types_agree(&value_type, &element, self.abi_target)
                        {
                            self.errors.push(CompileError::type_error(
                                &format!(
                                    "array elements are {}, given {}",
                                    Self::type_to_readable_name(&element),
                                    Self::type_to_readable_name(&value_type)
                                ),
                                self.file.clone(),
                                span.start.line,
                                span.start.column,
                            ));
                        }
                    }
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
                    && !types_agree(&value_type, &declared, self.abi_target)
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
                } else if value_type != Type::Unknown && declared != Type::Unknown {
                    // The declared mismatch above does not fire, so the two
                    // types agree — and that is not enough for the backend. A
                    // float literal reaches the store as `f32.const` into an
                    // `i32` slot, and a void builtin leaves nothing to store
                    // at all; both are refused by the same `require_value`
                    // every other value position already applies. Without this
                    // branch, `r.x = 1.5` into an `x: int` field type-checked
                    // and emitted a module that failed wasm validation.
                    self.require_value(
                        &value_type,
                        value,
                        &format!("an assignment to field '{record_name}.{field}'"),
                    );
                }
            }

            StmtKind::Assign { name, value } => {
                // Check that variable is already defined.
                //
                // A name a `match` pattern bound in an arm that is already over
                // is in `symbols` — it has to be, lowering reads it — so the
                // check below would have passed and lowering would have emitted
                // no store at all, because it looks the name up in a table the
                // arm's exit had already taken it out of. The assignment was
                // accepted and then dropped: no error, no write.
                if let Some(bound_at) = self.pattern_retired.get(name) {
                    let bound_line = bound_at.start.line;
                    self.errors.push(
                        CompileError::type_error(
                            &format!(
                                "'{name}' is bound by a match pattern on line {bound_line} \
                                 and is only in scope inside that arm"
                            ),
                            self.file.clone(),
                            span.start.line,
                            span.start.column,
                        )
                        .help(
                            "a pattern binding does not outlive its arm; bind the value with \
                             `let` after the match if it has to",
                        ),
                    );
                } else if !self.symbols.contains_key(name) {
                    self.errors.push(
                        CompileError::name_error(
                            &format!("variable '{name}' not defined"),
                            self.file.clone(),
                            span.start.line,
                            span.start.column,
                        )
                        .with_code("AX-NAM-0002")
                        .with_stage(crate::error::DiagnosticStage::TypeChecking),
                    );
                }

                // Check the value expression type is compatible
                let value_type = self.check_expr(value);
                let var_type = self.symbols.get(name).cloned().unwrap_or(Type::Unknown);

                if var_type != Type::Unknown
                    && value_type != Type::Unknown
                    && !types_agree(&value_type, &var_type, self.abi_target)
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
                } else {
                    // The types agree, so the mismatch above will not report
                    // it: a float literal stored into an `i32` slot, or a void
                    // call whose value the store never receives, is refused
                    // here rather than at validation time.
                    self.require_value(&value_type, value, "an assignment");
                }
            }
            StmtKind::While { condition, body } => {
                // Check condition expression must be Bool or Int — and name both
                // in the message, for the reason given at the `if` above.
                let cond_type = self.check_expr(condition);
                if cond_type != Type::Int && cond_type != Type::Bool && cond_type != Type::Unknown {
                    self.errors.push(CompileError::type_error(
                        &format!(
                            "while condition must be Bool or Int, got {}",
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
                //
                // A bare `return` has no expression to check. It is still
                // collected, as `Void`, and for a reason that is not tidiness:
                // leaving it out of `pending_returns` would leave `returns`
                // empty for a function whose only return is bare, and the
                // "never returns a value" branch only fires when the body also
                // fails the all-paths check — so `fn f() -> int { return }`
                // would pass both tests and compile to a fabricated 0. Recorded
                // as Void it answers the question directly: this path leaves
                // without the value the annotation promised, and the
                // declared-type comparison below names it.
                let value_type = match expr {
                    None => Type::Void,
                    Some(expr) => {
                        let value_type = self.check_expr(expr);

                        // A float literal written here reaches the store as
                        // `f32.const` into an `i32`, so it is refused — unless the
                        // declared return type already disagrees (`-> int` saying so
                        // once, below, rather than twice). An unannotated function
                        // has no such rule, so this is the only one that can fire.
                        //
                        // A void expression is *not* refused here. `fn f() { return h() }`
                        // where `h` is void compiles to valid wasm — the function is
                        // inferred void and its result is discarded, the same as a bare
                        // `h()` statement — and where the declaration disagrees
                        // (`-> int`) the collected returns already say so. The same
                        // holds for a void builtin: lowering pads its `return` with the
                        // zero a void function hands back anyway (see `lower_statement`),
                        // so `return println(1)` is the same module as `println(1)` plus
                        // a return nothing reads.
                        if matches!(expr.kind, ExprKind::Float(_)) {
                            let covered_by_declaration = self
                                .current_declared_return
                                .as_ref()
                                .is_some_and(|declared| {
                                    !types_agree(&Type::Float, declared, self.abi_target)
                                });
                            if !covered_by_declaration {
                                self.require_value(&Type::Float, expr, "a return statement");
                            }
                        }
                        value_type
                    }
                };
                // The answer goes to the function arm, which collects exactly
                // what this walk checked: one check per `return`, and no second
                // tree walk that would either re-report every error inside one
                // or miss the returns the `for` desugaring nests in a `Block`.
                self.pending_returns.push((value_type, span));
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
                // RFC 0011 §4.3, Option A: the construct parses — the parser
                // keeps `try`/`catch` in its grammar, which is what makes
                // removing this check later a change that cannot silently turn
                // `try` into an identifier — but nothing transfers control
                // into the catch body, so a program that compiles is a program
                // a reader believes works. Rejected here, before lowering
                // emits a body nothing branches to.
                //
                // The message and the help are settled wording: §4.3 states
                // both verbatim, and the position is the statement's own span,
                // which begins at the `try`.
                //
                // The bodies are still walked after this, so an unrelated
                // mistake inside them is still reported rather than hidden
                // behind the refusal — the rejection is one error, not a
                // reason to stop looking.
                self.errors.push(
                    CompileError::type_error(
                        "try/catch cannot be used: control transfer into `catch` is unimplemented",
                        self.file.clone(),
                        span.start.line,
                        span.start.column,
                    )
                    .help("the catch body is unreachable on every path; see RFC 0011, §4.3"),
                );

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

    /// Whether control that reaches the end of this statement sequence is
    /// guaranteed to leave the function through a `return` first.
    ///
    /// The question this answers is not "does this body contain a `return`"
    /// — that is what the walk-time return collection (`pending_returns`)
    /// establishes, and
    /// a body containing one can still fall off its end. It is "can control
    /// reach the end of the body without having returned", and the two are
    /// different for exactly the constructs below. A function whose answer is
    /// *no* is one the caller receives a fabricated `0` from, because lowering
    /// appends `i32.const 0; return` to any function whose last instruction is
    /// not a return (see `lower_function`). That default is correct for a
    /// procedure, which is why an unannotated function is exempt from this
    /// question entirely, and wrong for a declared non-void return type, which
    /// is a promise the fabricated value does not keep.
    ///
    /// Every rule here is deliberately conservative: a construct is given
    /// credit for returning only when the language's current semantics say
    /// control cannot get past it. When a form's behaviour is uncertain or
    /// unimplemented, it gets no credit, and the function is rejected rather
    /// than compiled to a default return. The failure mode of a wrong `true`
    /// is a silent `0` at runtime; the failure mode of a wrong `false` is a
    /// compile error that names a function that may in fact be correct.
    ///
    /// A sequence guarantees a return when some statement in it guarantees
    /// one. Statements after that point are unreachable — a `return` is the
    /// last thing that happens on its path — so they are not examined, which
    /// is what keeps a statement written after an unconditional `return` from
    /// being mistaken for a reachable fall-through.
    fn statements_return(body: &[Stmt]) -> bool {
        body.iter().any(Self::statement_returns)
    }

    /// Whether this statement guarantees control leaves the function through a
    /// `return`. See [`Self::statements_return`] for why the bar is set where
    /// it is.
    fn statement_returns(stmt: &Stmt) -> bool {
        match &stmt.kind {
            // A return is a return on every path that reaches it.
            StmtKind::Return(_) => true,

            StmtKind::If {
                then_body,
                // Both arms have to return: an `if` with no `else` is the
                // condition being false and nothing else, which is a path to
                // the end of the body. An empty `else` is not credit either —
                // `statements_return` on an empty sequence is `false`, which
                // is the same answer for the same reason.
                else_body: Some(else_body),
                ..
            } => Self::statements_return(then_body) && Self::statements_return(else_body),

            StmtKind::If { .. } => false,

            // The block guarantees what its statements guarantee, and the
            // `for` loop arrives here as one: the parser desugars `for` into a
            // `Let`, a `while true` and a `Break`, wrapped in a `Block`. The
            // `while` inside answers `false`, so the whole loop answers
            // `false`, which is right for a `for` that may run zero times and
            // is also right for the `while true` alone, because the `Break`
            // that leaves it is found by this same rule when it is a statement
            // the walk reaches.
            StmtKind::Block(statements) => Self::statements_return(statements),

            // A loop may run zero times, so a `return` in its body returns
            // only on the paths that enter the body — not on the path that
            // never does. This is not special-cased for `while true`: the
            // `for` desugaring produces exactly that shape and is left by its
            // `Break`, and proving a loop infinite would mean also proving it
            // unbreakable, which is a claim this analysis does not make.
            StmtKind::While { .. } | StmtKind::ForScope { .. } => false,

            // The try body is emitted verbatim, and the catch body is reached
            // only by falling out of the try body: lowering wraps the two in
            // blocks and branches past the catch on normal completion, and a
            // panic inside the try body traps (`call $panic; unreachable`) with
            // no handler to transfer to, because control transfer into `catch`
            // is not implemented. So when the try body itself returns on every
            // path, control cannot get past the construct — the same guarantee
            // the statements provide outside a try, from the same emitted
            // instructions. The *catch* body gets no credit of its own: it is
            // unreachable code today, and crediting it would invent a return
            // that exists only in the source.
            StmtKind::TryCatch { try_body, .. } => Self::statements_return(try_body),

            // A nested function's returns are its own. Its body does not run
            // when the outer function is called, so it cannot return for the
            // outer function, and crediting it would make every declared
            // closure whose inner function returns look exhaustive.
            StmtKind::Function { .. } => false,

            // `panic` is the one statement that is not a transfer and still
            // cannot be followed by anything: codegen emits the call and then
            // `unreachable`, so whatever the host's `panic` does — print and
            // abort, or return — the trap fires and control leaves the
            // function. This is not extended to `exit`, whose host import has
            // no `unreachable` after it: at the Wasm level the call returns
            // normally and the fabricated `0` is reachable, so `exit` earns no
            // credit.
            StmtKind::Panic(_) => true,

            // `break` and `continue` leave a loop, not the function, and the
            // `if`/`while` forms above answer for the paths past them. Every
            // other statement — a `let`, an assignment, an expression, an
            // `import` — completes and lets control continue to the next one,
            // so none of them guarantees a return by itself.
            _ => false,
        }
    }

    /// The first statement in a body that does not return, when no statement
    /// after it returns either — the place a path falls out of the function.
    ///
    /// This exists so the "not every path returns" diagnostic can point at the
    /// construct that misses a `return` instead of at the declaration, the way
    /// a wrong return type already points at the `return` that is wrong. The
    /// sequence is only walked when [`Self::statements_return`] has already
    /// said the body does not return on all paths, so a statement that returns
    /// is never the answer: it would end the search before reaching a gap, and
    /// its own suffix trivially "returns", so the pair of conditions below can
    /// only match a statement that does *not* return.
    ///
    /// Branching and looping statements are preferred over plain ones, because
    /// in `let i = 0` followed by a `while` that returns, the loop is the
    /// construct missing the guarantee and the `let` is only where the walk
    /// happened to start. A body of plain statements alone — nothing to branch
    /// on, so nothing that could have returned — points at its first statement.
    fn first_fall_through(body: &[Stmt]) -> Option<&Stmt> {
        let is_plain = |stmt: &Stmt| {
            matches!(
                stmt.kind,
                StmtKind::Let { .. }
                    | StmtKind::Assign { .. }
                    | StmtKind::Expression(_)
                    | StmtKind::Import(_)
                    | StmtKind::Break
                    | StmtKind::Continue
            )
        };
        let gap = |stmt: &Stmt, rest: &[Stmt]| {
            !Self::statement_returns(stmt) && !Self::statements_return(rest)
        };

        for (i, stmt) in body.iter().enumerate() {
            if !is_plain(stmt) && gap(stmt, &body[i + 1..]) {
                return Some(stmt);
            }
        }
        for (i, stmt) in body.iter().enumerate() {
            if gap(stmt, &body[i + 1..]) {
                return Some(stmt);
            }
        }
        // Only an empty body reaches this, and it has no statement to point
        // at. The caller falls back to the declaration's own span.
        None
    }

    /// Walk a call's arguments and check each against the callee's parameter.
    ///
    /// Shared by both spellings of a call to a registered function: `f(1)` and
    /// `mod.f(1)` resolve to the same entry, and until this was factored out
    /// only the bare spelling compared types — the qualified arm walked the
    /// arguments for their side effects and returned, so an imported module
    /// function accepted whatever it was given while its own bare name refused
    /// it, with only the spelling differing.
    ///
    /// `callee` is the name the entry is registered under, which is also the
    /// name the message reads, so an error looks like the program that caused it.
    fn check_arguments_against_signature(&mut self, callee: &str, args: &[Expr], span: &Span) {
        for (i, arg) in args.iter().enumerate() {
            let arg_type = self.check_expr(arg);
            let expected = match self.functions.get(callee).and_then(|sig| sig.params.get(i)) {
                Some(expected) => expected.clone(),
                None => continue,
            };

            // Parameters have no annotation to read, so their type is
            // provisional: they start as `Int` and widen to `Array` - now
            // `Array` *of the argument's elements* - when a call passes one.
            // That is how an array can cross a function boundary at all, since a
            // WebAssembly local is untyped and the pointer arrives intact either
            // way. The cost is that a parameter's real type depends on the calls
            // that reach it, which is the gap type annotations are for.
            if expected == Type::Int && arg_type.is_array() {
                if let Some(entry) = self.functions.get_mut(callee) {
                    if i < entry.params.len() {
                        entry.params[i] = arg_type.clone();
                    }
                }
            }

            if arg_type != Type::Unknown && !types_agree(&arg_type, &expected, self.abi_target) {
                self.errors.push(CompileError::type_error(
                    &format!(
                        "argument {} of function '{}' expects {}, got {}",
                        i,
                        callee,
                        Self::type_to_readable_name(&expected),
                        Self::type_to_readable_name(&arg_type)
                    ),
                    self.file.clone(),
                    span.start.line,
                    span.start.column,
                ));
            } else {
                // The signature accepts this type — which for an annotated
                // `float` parameter means a float literal would flow into an
                // `i32` argument slot, an invalid module. Refused here rather
                // than by the assembler.
                self.require_value(
                    &arg_type,
                    arg,
                    &format!("argument {i} of function '{callee}'"),
                );
            }
        }
    }

    /// Refuse a value the backend cannot represent, in a position that
    /// requires one.
    ///
    /// Both cases are the same shape: whatever fills this position must leave
    /// an `i32` on the operand stack, and neither of these does.
    ///
    /// A `Void` call leaves *nothing* behind, so the store or argument push
    /// that consumes it fails WebAssembly validation — `let x = println(1)`
    /// used to compile to a module no assembler would load, with
    /// `expected i32 but nothing on stack` reported by the runtime instead of
    /// by Astrixa.
    ///
    /// A float literal is `f32.const`, and every slot, parameter, field,
    /// argument and result in a module is an `i32`: there is no
    /// floating-point place to put it, which is why `let x = 1.5` produced the
    /// same invalid module. Floats are refused as *literals* rather than by
    /// type — a float-shaped value that is already an `i32` (a parameter's
    /// bits) moves through a slot without invalidating anything, and refusing
    /// that would reject code the assembler accepts for no safety gain.
    /// Floating-point *operations* are their own operand rules; this covers
    /// the literal with no operation around it, which those rules never saw.
    ///
    /// `context` is a noun phrase for the position — "a variable initializer",
    /// "a return statement". A position that already has a mismatch rule (a
    /// declared type that disagrees, a field of the wrong type) calls this
    /// only when the types *agree*, so one mistake stays one diagnostic.
    fn require_value(&mut self, value_type: &Type, value: &Expr, context: &str) {
        if *value_type == Type::Void {
            self.errors.push(CompileError::type_error(
                &format!("{context} needs a value, but this expression returns nothing"),
                self.file.clone(),
                value.span.start.line,
                value.span.start.column,
            ));
        } else if matches!(value.kind, ExprKind::Float(_)) {
            self.errors.push(CompileError::type_error(
                &format!(
                    "floating-point values are not implemented: {context} cannot take a \
                     float literal, because every value the module stores is an i32"
                ),
                self.file.clone(),
                value.span.start.line,
                value.span.start.column,
            ));
        }
    }

    fn check_expr(&mut self, expr: &Expr) -> Type {
        // Every diagnostic raised from here is about `expr`, so the span is bound
        // once and the 33 call sites below read it. Before RFC 0006 each of them
        // pushed a literal 0, which is why a type error on line 9 of a 12-line
        // file reported line 0.
        let span = expr.span;

        match &expr.kind {
            ExprKind::Number(n) => {
                if *n < i32::MIN as i64 || *n > i32::MAX as i64 {
                    self.errors.push(
                        CompileError::type_error(
                            &format!(
                                "integer literal {} is outside supported Int range ({} to {})",
                                n,
                                i32::MIN,
                                i32::MAX
                            ),
                            self.file.clone(),
                            span.start.line,
                            span.start.column,
                        )
                        .with_code("AX-TYP-0001")
                        .with_stage(crate::error::DiagnosticStage::TypeChecking)
                        .help(
                            "ASTRIXA Int is currently i32-backed (32-bit). Use a value in range.",
                        ),
                    );
                    return Type::Unknown;
                }
                Type::Int
            }
            ExprKind::U64(_) => {
                // ABI v1 vertical slice: U64 literal value/typing is accepted under explicit v1.
                // Execution is limited to constants/params/returns/locals/calls (no arithmetic/comparisons/conversions).
                if self.abi_target != crate::abi::AbiTarget::V1 {
                    self.errors.push(
                        CompileError::type_error(
                            "U64 literals require ABI v1 U64 execution support, which is not implemented yet",
                            self.file.clone(),
                            span.start.line,
                            span.start.column,
                        )
                        .with_code("AX-TYP-0202")
                        .with_stage(crate::error::DiagnosticStage::TypeChecking)
                        .help("Use Int for supported ABI v0 i32 execution, or select ABI v1 for the supported U64 subset."),
                    );
                }
                Type::U64
            }
            ExprKind::Array(items) => {
                // Every item has the same type. Integers, text, records, and
                // nested arrays all occupy one word-sized slot; other values
                // remain unsupported array elements.
                let mut element: Option<Type> = None;
                let mut mixed = false;
                for item in items {
                    let ty = self.check_expr(item);
                    if ty == Type::Unknown {
                        continue;
                    }
                    if !matches!(
                        ty,
                        Type::Int | Type::String | Type::Record(_) | Type::Array(_)
                    ) {
                        self.errors.push(CompileError::type_error(
                            &format!(
                                "array elements must be integers, text, records, or nested arrays, found {}",
                                Self::type_to_readable_name(&ty)
                            ),
                            self.file.clone(),
                            span.start.line,
                            span.start.column,
                        ));
                        continue;
                    }
                    match &element {
                        None => element = Some(ty),
                        Some(existing) => {
                            if let Some(merged) = merge_array_element_types(existing, &ty) {
                                element = Some(merged);
                            } else if !mixed {
                                mixed = true;
                                self.errors.push(CompileError::type_error(
                                    &format!(
                                        "array elements must all be the same type: expected {}, found {}",
                                        Self::type_to_readable_name(existing),
                                        Self::type_to_readable_name(&ty)
                                    ),
                                    self.file.clone(),
                                    span.start.line,
                                    span.start.column,
                                ));
                            }
                        }
                    }
                }
                Type::Array(Box::new(element.unwrap_or(Type::Unknown)))
            }
            ExprKind::Index(base, index) => {
                let base_type = self.check_expr(base);
                let index_type = self.check_expr(index);

                if base_type == Type::Map {
                    if index_type != Type::Unknown
                        && !matches!(index_type, Type::Int | Type::Bool | Type::Address)
                    {
                        self.errors.push(CompileError::type_error(
                            &format!("map key type {} is not supported: current i32 storage-key ABI supports only Int/Bool/Address map keys", Self::type_to_readable_name(&index_type)),
                            self.file.clone(), span.start.line, span.start.column,
                        ));
                    }
                    return Type::Int; // MVP: map values are integer/word slots
                }

                if !base_type.is_array() && base_type != Type::Unknown {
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

                // What comes back is what the array holds, which is the whole
                // point of giving it an element type: `println(a[0])` picks its
                // host import from this answer, so an array of text printed as
                // an integer would be a wrong answer from a program that
                // compiled. An array whose elements nothing has pinned is
                // refused rather than guessed at — see `pinned_element`.
                if base_type.is_array() {
                    self.pinned_element(&base_type, span)
                        .unwrap_or(Type::Unknown)
                } else {
                    Type::Unknown
                }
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
                    if value_type != Type::Unknown
                        && !types_agree(&value_type, field_type, self.abi_target)
                    {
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
                    } else {
                        // The declared field type accepts this value, so a
                        // float literal would be stored straight into the
                        // record's `i32` slot — refused here, not at
                        // validation.
                        self.require_value(&value_type, value, &format!("field '{name}.{field}'"));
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
                if let ExprKind::Identifier(base_name) = &base.kind {
                    if matches!(base_name.as_str(), "msg" | "tx" | "block") {
                        let supported = match base_name.as_str() {
                            "msg" => "msg.sender, msg.value",
                            "tx" => "tx.origin, tx.gas_price",
                            "block" => "block.number, block.timestamp, block.coinbase",
                            _ => "",
                        };
                        self.errors.push(CompileError::type_error(
                            &format!("'{}.{}' is not supported", base_name, field),
                            self.file.clone(), span.start.line, span.start.column,
                        ).help(&format!("Supported contract context fields: {}. See rfcs/0013-astrixcoin-contract-subset.md", supported)));
                        return Type::Unknown;
                    }
                }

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
                        let display_name = record_name
                            .strip_suffix("__State")
                            .unwrap_or(&record_name)
                            .to_string();
                        let help = if record_name.ends_with("__State") {
                            Some(
                                "Declare the field in `state ...` inside the contract.".to_string(),
                            )
                        } else {
                            None
                        };
                        let mut err = CompileError::type_error(
                            &format!("'{}' has no field '{}'", display_name, field),
                            self.file.clone(),
                            span.start.line,
                            span.start.column,
                        );
                        if let Some(h) = help {
                            err = err.help(&h);
                        }
                        self.errors.push(err);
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

                // A `match` pattern binding, whose arm is already over. The
                // name is in `symbols` on purpose — lowering reads it to type
                // a call made *inside* the arm — but lowering gave it a slot
                // for that arm alone and took the name back when the arm ended,
                // so reading it here would resolve as a live local and be
                // emitted as `local.get $v` for a local nothing declared.
                // Checked against `symbols`, because that is what the lookup
                // below would have accepted; after the function check, because
                // a name a pattern took from a function was restored to the
                // function when the arm ended and is a function again.
                if let Some(bound_at) = self.pattern_retired.get(name) {
                    let bound_line = bound_at.start.line;
                    self.errors.push(
                        CompileError::type_error(
                            &format!(
                                "'{name}' is bound by a match pattern on line {bound_line} \
                                 and is only in scope inside that arm"
                            ),
                            self.file.clone(),
                            span.start.line,
                            span.start.column,
                        )
                        .help(
                            "a pattern binding does not outlive its arm; bind the value with \
                             `let` after the match if it has to",
                        ),
                    );
                    return Type::Unknown;
                }

                if let Some(found) = self.symbols.get(name).cloned() {
                    return found;
                }

                let mut err = CompileError::type_error(
                    &format!("'{name}' is not declared"),
                    self.file.clone(),
                    span.start.line,
                    span.start.column,
                );
                if matches!(name.as_str(), "msg" | "tx" | "block" | "state") {
                    err = err.help(
                        "contract context is only available inside `contract` methods (supported: `msg.sender`, `msg.value`, `tx.origin`, `tx.gas_price`, `block.number`, `block.timestamp`, `block.coinbase`, `state.<field>`). Other tx/block fields are not implemented yet. See docs/ASTRIXCOIN_ROADMAP.md and rfcs/0013-astrixcoin-contract-subset.md",
                    );
                }
                self.errors.push(err);
                Type::Unknown
            }
            ExprKind::Call(name, args) => {
                // STEP 46: Check function call arguments
                // Clone the signature to avoid borrowing issues
                let sig = self.functions.get(name).cloned();

                if self.current_contract_method {
                    let forbidden = matches!(
                        name.as_str(),
                        "rand" | "time" | "sleep" | "input" | "println" | "print" | "exit"
                    );
                    if forbidden {
                        self.errors.push(CompileError::type_error(
                            &format!("'{}' is not allowed in contract methods (nondeterministic or host I/O)", name),
                            self.file.clone(), span.start.line, span.start.column,
                        ).help("Astrixcoin contracts must be deterministic. Use pure logic/state/chain context only."));
                    }
                } else if matches!(
                    name.as_str(),
                    "emit" | "storage_get" | "storage_set" | "storage_map_get" | "storage_map_set"
                ) {
                    self.errors.push(
                        CompileError::type_error(
                            &format!("'{}' is only valid inside contract methods", name),
                            self.file.clone(),
                            span.start.line,
                            span.start.column,
                        )
                        .help("Storage/event hooks are contract-only in the Astrixcoin subset."),
                    );
                }

                // A builtin's arity used to go unchecked. The registry has carried
                // a `param_count` throughout and nothing read it.
                //
                // `print("a", 1)` pushed a pointer, a length and the `1`, and
                // `print_str` was imported as `(param i32 i32)`. An extra operand
                // left the module invalid, so that shape was caught by any
                // assembler - but only when the call did not happen to end in
                // something that still type-checked. Given two integer arguments
                // the call consumed the two most recent, leaving the string's own
                // pointer and length shifted by one. That validates: `print("a",
                // 1)` reported success, ran, and printed an empty line with the
                // `1` discarded. (RFC 0009 made a string one pointer and the
                // imports `print_text`/`print_int`, each `(param i32)`; the
                // mismatch is one operand instead of two, and the arity check
                // reports it either way.)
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
                //
                // Arguments are checked here too, once, for every builtin that
                // has no signature — which is all of them. They were not: only
                // `print`, `println` and `panic` walked their arguments, so
                // `abs(typo)` compiled, reported success, and emitted
                // `local.get $typo` for a local that does not exist (no
                // assembler accepts it), while `abs("x")` and `len(42)`
                // compiled and computed nonsense at run time. The arity check
                // above this one was added for the same reason and had the same
                // blind spot about what the arguments *were*.
                //
                // The types are kept because the three string-parameter builtins
                // below need them and must not walk the arguments a second time.
                let mut builtin_arg_types: Vec<Type> = Vec::new();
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
                        let ok = match name.as_str() {
                            "require" => args.len() == 1 || args.len() == 2,
                            "revert" => args.is_empty() || args.len() == 1,
                            _ => args.len() == arity,
                        };
                        if !ok {
                            let expected = match name.as_str() {
                                "require" => "1 or 2".to_string(),
                                "revert" => "0 or 1".to_string(),
                                _ => arity.to_string(),
                            };
                            self.errors.push(CompileError::type_error(
                                &format!(
                                    "'{}' expects {} argument{}, got {}",
                                    name,
                                    expected,
                                    if expected == "1" { "" } else { "s" },
                                    args.len()
                                ),
                                self.file.clone(),
                                span.start.line,
                                span.start.column,
                            ));
                        }
                    }

                    for (i, arg) in args.iter().enumerate() {
                        let arg_type = self.check_expr(arg);
                        if (name == "require" || name == "assert") && i == 0 {
                            if arg_type != Type::Unknown
                                && arg_type != Type::Bool
                                && arg_type != Type::Int
                            {
                                self.errors.push(CompileError::type_error(
                                    &format!(
                                        "'{}' expects Bool or Int condition, got {} (argument 0)",
                                        name,
                                        Self::type_to_readable_name(&arg_type)
                                    ),
                                    self.file.clone(),
                                    span.start.line,
                                    span.start.column,
                                ));
                            }
                        } else if name == "emit" && i == 0 {
                            match &arg_type {
                                Type::Record(r) if r.contains("__Event__") => {}
                                Type::Unknown => {}
                                Type::Record(_) => {
                                    self.errors.push(CompileError::type_error(
                                        &format!("'emit' expects a declared contract event record, got {}", Self::type_to_readable_name(&arg_type)),
                                        self.file.clone(), span.start.line, span.start.column,
                                    ).help("Declare an event in the contract and emit it as: emit(Name { field: value })"));
                                }
                                _ => {
                                    self.errors.push(CompileError::type_error(
                                        &format!("'emit' expects an event record value, got {}", Self::type_to_readable_name(&arg_type)),
                                        self.file.clone(), span.start.line, span.start.column,
                                    ).help("Declare an event in the contract and emit it as: emit(Name { field: value })"));
                                }
                            }
                        } else if (name == "storage_get" && i == 0)
                            || (name == "storage_set" && (i == 0 || i == 1))
                        {
                            self.reject_v1_u64_storage(
                                &arg_type,
                                &format!("'{name}' argument {i}"),
                                span,
                            );
                            if arg_type != Type::Unknown
                                && !matches!(
                                    arg_type,
                                    Type::Int
                                        | Type::U256
                                        | Type::U64
                                        | Type::Address
                                        | Type::Bytes32
                                        | Type::Bytes
                                        | Type::String
                                        | Type::Bool
                                )
                            {
                                self.errors.push(CompileError::type_error(
                                    &format!("'{}' expects an integer/address/bytes/string-compatible key/value, got {} (argument {})", name, Self::type_to_readable_name(&arg_type), i),
                                    self.file.clone(), span.start.line, span.start.column,
                                ));
                            }
                        } else if (name == "storage_map_get" && i == 0)
                            || (name == "storage_map_set" && i == 0)
                        {
                            if arg_type != Type::Unknown
                                && !matches!(arg_type, Type::Int | Type::Bool | Type::Address)
                            {
                                self.errors.push(CompileError::type_error(
                                    &format!("'{}' map id type {} is not supported: current i32 storage-key ABI supports only Int/Bool/Address map ids (argument 0)", name, Self::type_to_readable_name(&arg_type)),
                                    self.file.clone(), span.start.line, span.start.column,
                                ));
                            }
                        } else if (name == "storage_map_get" && i == 1)
                            || (name == "storage_map_set" && i == 1)
                        {
                            if arg_type != Type::Unknown
                                && !matches!(arg_type, Type::Int | Type::Bool | Type::Address)
                            {
                                self.errors.push(CompileError::type_error(
                                    &format!("'{}' map key type {} is not supported: current i32 storage-key ABI supports only Int/Bool/Address map keys (argument {})", name, Self::type_to_readable_name(&arg_type), i),
                                    self.file.clone(), span.start.line, span.start.column,
                                ));
                            }
                        } else if name == "storage_map_set" && i == 2 {
                            self.reject_v1_u64_storage(
                                &arg_type,
                                "'storage_map_set' argument 2",
                                span,
                            );
                            if arg_type != Type::Unknown
                                && !matches!(
                                    arg_type,
                                    Type::Int
                                        | Type::U256
                                        | Type::U64
                                        | Type::Address
                                        | Type::Bytes32
                                        | Type::Bool
                                )
                            {
                                self.errors.push(CompileError::type_error(
                                    &format!("'storage_map_set' map value must be an integer/address/bytes32/bool-compatible value (MVP), got {} (argument 2)", Self::type_to_readable_name(&arg_type)),
                                    self.file.clone(), span.start.line, span.start.column,
                                ));
                            }
                        } else if let Some(kind) = crate::stdlib::builtin_arg_kind(name, i) {
                            if arg_type != Type::Unknown && !kind.accepts(&arg_type) {
                                self.errors.push(CompileError::type_error(
                                    &format!(
                                        "'{}' expects {}, got {} (argument {})",
                                        name,
                                        kind.describe(),
                                        Self::type_to_readable_name(&arg_type),
                                        i
                                    ),
                                    self.file.clone(),
                                    span.start.line,
                                    span.start.column,
                                ));
                            }
                        }
                        builtin_arg_types.push(arg_type);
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
                    self.check_arguments_against_signature(name, args, &span);

                    sig.return_type.clone()
                } else if matches!(name.as_str(), "int_to_u64" | "u64_to_int") {
                    // ABI v1 conversion intrinsics (metadata-declared). Not ABI v0 builtins/imports.
                    if self.abi_target != crate::abi::AbiTarget::V1 {
                        self.errors.push(CompileError::type_error(
                            &format!("'{}' is only available under explicit ABI v1", name),
                            self.file.clone(), span.start.line, span.start.column,
                        ).with_code("AX-TYP-0202").with_stage(crate::error::DiagnosticStage::TypeChecking)
                        .help("Select ABI v1 explicitly. ABI v0 has no U64 conversion intrinsics."));
                        // still typecheck arg for diagnostics
                        for a in args {
                            self.check_expr(a);
                        }
                        return if name == "int_to_u64" {
                            Type::U64
                        } else {
                            Type::Int
                        };
                    }
                    if args.len() != 1 {
                        self.errors.push(
                            CompileError::type_error(
                                &format!("'{}' expects 1 argument, got {}", name, args.len()),
                                self.file.clone(),
                                span.start.line,
                                span.start.column,
                            )
                            .with_code("AX-TYP-0201")
                            .with_stage(crate::error::DiagnosticStage::TypeChecking),
                        );
                        for a in args {
                            self.check_expr(a);
                        }
                        return if name == "int_to_u64" {
                            Type::U64
                        } else {
                            Type::Int
                        };
                    }
                    let arg_ty = self.check_expr(&args[0]);
                    match name.as_str() {
                        "int_to_u64" => {
                            if arg_ty != Type::Unknown && arg_ty != Type::Int {
                                self.errors.push(CompileError::type_error(
                                    &format!("'int_to_u64' expects Int, got {}", Self::type_to_readable_name(&arg_ty)),
                                    self.file.clone(), span.start.line, span.start.column,
                                ).with_code("AX-TYP-0201").with_stage(crate::error::DiagnosticStage::TypeChecking)
                                .help("Explicit conversions only: pass an Int in range 0..=2147483647."));
                            }
                            // Constant validation (safe compile-time check)
                            if let ExprKind::Number(n) = &args[0].kind {
                                if *n < 0 || *n > i32::MAX as i64 {
                                    self.errors.push(CompileError::type_error(
                                        &format!("int_to_u64 invalid conversion: Int {} is outside 0..=2147483647", n),
                                        self.file.clone(), span.start.line, span.start.column,
                                    ).with_code("AX-TYP-0201").with_stage(crate::error::DiagnosticStage::TypeChecking)
                                    .help("Checked Int->U64 accepts only 0..=2147483647 (InvalidConversion)."));
                                }
                            } else if let ExprKind::Neg(inner) = &args[0].kind {
                                if matches!(&inner.kind, ExprKind::Number(n) if *n != 0) {
                                    self.errors.push(CompileError::type_error(
                                        "int_to_u64 invalid conversion: negative Int is not representable as U64",
                                        self.file.clone(), span.start.line, span.start.column,
                                    ).with_code("AX-TYP-0201").with_stage(crate::error::DiagnosticStage::TypeChecking)
                                    .help("Checked Int->U64 accepts only 0..=2147483647 (InvalidConversion)."));
                                }
                            }
                            // Non-constant runtime conversion is blocked: no specified ABI v1 InvalidConversion transport.
                            let is_const_int = matches!(&args[0].kind, ExprKind::Number(_))
                                || matches!(&args[0].kind, ExprKind::Neg(inner) if matches!(inner.kind, ExprKind::Number(_)));
                            if !is_const_int && (arg_ty == Type::Int || arg_ty == Type::Unknown) {
                                self.errors.push(CompileError::type_error(
                                    "runtime int_to_u64 conversion is not implemented: InvalidConversion transport is not specified in current compiler/runtime ABI",
                                    self.file.clone(), span.start.line, span.start.column,
                                ).with_code("AX-TYP-0201").with_stage(crate::error::DiagnosticStage::TypeChecking)
                                .help("Use a compile-time Int constant in range 0..=2147483647. Runtime conversion requires a specified InvalidConversion transport."));
                            }
                            Type::U64
                        }
                        "u64_to_int" => {
                            if arg_ty != Type::Unknown && arg_ty != Type::U64 {
                                self.errors.push(CompileError::type_error(
                                    &format!("'u64_to_int' expects U64, got {}", Self::type_to_readable_name(&arg_ty)),
                                    self.file.clone(), span.start.line, span.start.column,
                                ).with_code("AX-TYP-0201").with_stage(crate::error::DiagnosticStage::TypeChecking)
                                .help("Explicit conversions only: pass a U64 in range 0..=2147483647."));
                            }
                            if let ExprKind::U64(v) = &args[0].kind {
                                if *v > i32::MAX as u64 {
                                    self.errors.push(CompileError::type_error(
                                        &format!("u64_to_int invalid conversion: U64 {} is outside 0..=2147483647", v),
                                        self.file.clone(), span.start.line, span.start.column,
                                    ).with_code("AX-TYP-0201").with_stage(crate::error::DiagnosticStage::TypeChecking)
                                    .help("Checked U64->Int accepts only 0..=2147483647 (InvalidConversion)."));
                                }
                            }
                            let is_const_u64 = matches!(&args[0].kind, ExprKind::U64(_));
                            if !is_const_u64 && (arg_ty == Type::U64 || arg_ty == Type::Unknown) {
                                self.errors.push(CompileError::type_error(
                                    "runtime u64_to_int conversion is not implemented: InvalidConversion transport is not specified in current compiler/runtime ABI",
                                    self.file.clone(), span.start.line, span.start.column,
                                ).with_code("AX-TYP-0201").with_stage(crate::error::DiagnosticStage::TypeChecking)
                                .help("Use a compile-time U64 constant in range 0..=2147483647. Runtime conversion requires a specified InvalidConversion transport."));
                            }
                            Type::Int
                        }
                        _ => Type::Unknown,
                    }
                } else if crate::stdlib::is_string_param_builtin(name) {
                    // The arguments were walked above, by the same code that
                    // walks every other builtin's — so this is only the part
                    // that is specific to `print` and `println`: which types
                    // have an import to go out through.
                    //
                    // A `Bool` is one `i32` on the stack - the compiler emits
                    // `i32.const 1` for `true` - so the integer import takes it.
                    // It was rejected here, which left `flag == false` usable
                    // only where the answer is discarded: two booleans could be
                    // compared in a condition and nowhere else. See RFC 0005.
                    //
                    // `panic` is registered with these two, but it is a keyword
                    // parsed only as a statement, so `panic(42)` is caught by
                    // `StmtKind::Panic` and never reaches this arm.
                    for (i, arg_type) in builtin_arg_types.iter().enumerate() {
                        if *arg_type != Type::Unknown
                            && !arg_type.is_text()
                            && !matches!(arg_type, Type::Int | Type::Bool)
                        {
                            self.errors.push(CompileError::type_error(
                                &format!(
                                    "'{}' expects a string or int argument, got {} (argument {})",
                                    name,
                                    Self::type_to_readable_name(arg_type),
                                    i
                                ),
                                self.file.clone(),
                                span.start.line,
                                span.start.column,
                            ));
                        }
                    }
                    // The registry says `void`, and the imports agree:
                    // `println_text` and friends declare no result, so the
                    // call leaves nothing on the operand stack. It used to be
                    // typed `Int` here, which let `let x = println(1)` pass
                    // every value check and then fail WebAssembly validation
                    // at the store.
                    Type::Void
                } else if crate::stdlib::returns_host_string(name) {
                    // `ai.generate` and friends return text, not a number. Typing
                    // this as Int made `print(ai.generate(...))` print the address.
                    Type::String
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

                    // For stdlib or unknown functions, assume Int return type.
                    //
                    // `len` used to be special-cased here to refuse a string
                    // *literal*, on the grounds that a literal was a `(ptr, len)`
                    // pair and `len` takes one pointer — so the two did not line up
                    // and the answer was meaningless. RFC 0009 stores a literal
                    // NUL-terminated, so a literal and a host string are the same
                    // one pointer and `len("abc")` is 3. The special case is gone
                    // rather than relaxed, because there is no longer a difference
                    // between the two arguments to branch on.
                    //
                    // Except where the registry says `void` — `exit` and `sleep`
                    // declare no result in `generate_import`, and typing them
                    // `Int` would let `let x = sleep(1)` reach a `local.set`
                    // with nothing on the stack, the same invalid module
                    // `println` used to make.
                    if crate::stdlib::get_stdlib_info(name).map(|f| f.return_type) == Some("void") {
                        Type::Void
                    } else {
                        Type::Int
                    }
                }
            }

            // Add operator: can work with Int (addition) or String (concatenation)
            ExprKind::Add(left, right) => {
                let left_type = self.check_expr(left);
                let right_type = self.check_expr(right);

                if left_type == Type::Int && right_type == Type::Int {
                    Type::Int
                } else if (left_type == Type::U64 && right_type == Type::U256)
                    || (left_type == Type::U256 && right_type == Type::U64)
                {
                    self.errors.push(
                        CompileError::type_error(
                            &format!(
                                "mixed U64/U256 arithmetic is not supported (got {} + {})",
                                Self::type_to_readable_name(&left_type),
                                Self::type_to_readable_name(&right_type)
                            ),
                            self.file.clone(),
                            span.start.line,
                            span.start.column,
                        )
                        .with_code("AX-TYP-0201")
                        .with_stage(crate::error::DiagnosticStage::TypeChecking)
                        .help("Use the same numeric type for both operands (U256 with U256/Int, or U64 only where fully supported)."),
                    );
                    Type::Unknown
                } else if is_numeric(&left_type)
                    && is_numeric(&right_type)
                    && (left_type == Type::U256 || right_type == Type::U256)
                {
                    // MVP numeric path for Astrixcoin contract subset (u256 modeled as i32/i64 backend value).
                    Type::U256
                } else if left_type == Type::U64 && right_type == Type::U64 {
                    if self.abi_target == crate::abi::AbiTarget::V1 {
                        Type::U64
                    } else {
                        self.errors.push(
                            CompileError::type_error(
                                &format!(
                                    "U64 arithmetic is not supported yet (got {} + {}); ABI v0 cannot execute U64 arithmetic",
                                    Self::type_to_readable_name(&left_type),
                                    Self::type_to_readable_name(&right_type)
                                ),
                                self.file.clone(),
                                span.start.line,
                                span.start.column,
                            )
                            .with_code("AX-TYP-0201")
                            .with_stage(crate::error::DiagnosticStage::TypeChecking)
                            .help("Use explicit ABI v1 target for supported U64 arithmetic, or use Int on ABI v0."),
                        );
                        Type::Unknown
                    }
                } else if left_type == Type::U64 || right_type == Type::U64 {
                    self.errors.push(
                        CompileError::type_error(
                            &format!(
                                "mixed Int/U64 arithmetic is not supported (got {} + {})",
                                Self::type_to_readable_name(&left_type),
                                Self::type_to_readable_name(&right_type)
                            ),
                            self.file.clone(),
                            span.start.line,
                            span.start.column,
                        )
                        .with_code("AX-TYP-0201")
                        .with_stage(crate::error::DiagnosticStage::TypeChecking)
                        .help("Use the same numeric type on both sides. Explicit Int/U64 conversions are not implemented yet."),
                    );
                    Type::Unknown
                } else if left_type == Type::String && right_type == Type::String {
                    Type::String
                } else if left_type == Type::Unknown || right_type == Type::Unknown {
                    Type::Unknown
                } else if left_type.is_text() || right_type.is_text() {
                    self.errors.push(CompileError::type_error(
                        &format!(
                            "cannot add {} and {}: use two String operands for concatenation or two Int operands for integer addition",
                            Self::type_to_readable_name(&left_type),
                            Self::type_to_readable_name(&right_type)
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
                } else if (left_type == Type::U64 && right_type == Type::U256)
                    || (left_type == Type::U256 && right_type == Type::U64)
                {
                    self.errors.push(
                        CompileError::type_error(
                            &format!(
                                "mixed U64/U256 arithmetic is not supported (got {} and {})",
                                Self::type_to_readable_name(&left_type),
                                Self::type_to_readable_name(&right_type)
                            ),
                            self.file.clone(),
                            span.start.line,
                            span.start.column,
                        )
                        .with_code("AX-TYP-0201")
                        .with_stage(crate::error::DiagnosticStage::TypeChecking)
                        .help("Use the same numeric type for both operands (U256 with U256/Int, or U64 only where fully supported)."),
                    );
                    Type::Unknown
                } else if is_numeric(&left_type)
                    && is_numeric(&right_type)
                    && (left_type == Type::U256 || right_type == Type::U256)
                {
                    Type::U256
                } else if left_type == Type::U64 && right_type == Type::U64 {
                    if self.abi_target == crate::abi::AbiTarget::V1 {
                        Type::U64
                    } else {
                        self.errors.push(
                            CompileError::type_error(
                                &format!(
                                    "U64 arithmetic is not supported yet (got {} and {}); ABI v0 cannot execute U64 arithmetic",
                                    Self::type_to_readable_name(&left_type),
                                    Self::type_to_readable_name(&right_type)
                                ),
                                self.file.clone(),
                                span.start.line,
                                span.start.column,
                            )
                            .with_code("AX-TYP-0201")
                            .with_stage(crate::error::DiagnosticStage::TypeChecking)
                            .help("Use explicit ABI v1 target for supported U64 arithmetic, or use Int on ABI v0."),
                        );
                        Type::Unknown
                    }
                } else if left_type == Type::U64 || right_type == Type::U64 {
                    self.errors.push(
                        CompileError::type_error(
                            &format!(
                                "mixed Int/U64 arithmetic is not supported (got {} and {})",
                                Self::type_to_readable_name(&left_type),
                                Self::type_to_readable_name(&right_type)
                            ),
                            self.file.clone(),
                            span.start.line,
                            span.start.column,
                        )
                        .with_code("AX-TYP-0201")
                        .with_stage(crate::error::DiagnosticStage::TypeChecking)
                        .help("Use the same numeric type on both sides. Explicit Int/U64 conversions are not implemented yet."),
                    );
                    Type::Unknown
                } else if left_type == Type::Unknown || right_type == Type::Unknown {
                    Type::Unknown
                } else {
                    self.errors.push(CompileError::type_error(
                        &format!(
                            "arithmetic operator requires numeric operands, got {} and {}",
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

            // Equality operators share one compatibility rule, passing their
            // spelling through so diagnostics identify the written operator.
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
                //
                // Special case: `-2147483648` parses as Neg(Number(2147483648)).
                // The magnitude 2147483648 is one above i32::MAX but the negated
                // value is exactly i32::MIN, which is representable as an i32.
                //
                // Int arithmetic is defined as wrapping i32. That means
                // `-(-2147483648)` / `-(-2147483648 + 0)` is representable as a
                // wrapping negation (result -2147483648), not a type error.
                if let ExprKind::Number(n) = &inner.kind {
                    if *n == (i32::MAX as i64 + 1) {
                        return Type::Int;
                    }
                }
                if let ExprKind::U64(_) = &inner.kind {
                    self.errors.push(CompileError::type_error(
                        "cannot negate a U64 literal: U64 is unsigned and negative U64 values are not allowed",
                        self.file.clone(),
                        span.start.line,
                        span.start.column,
                    ));
                    return Type::Unknown;
                }
                let inner_type = self.check_expr(inner);
                if inner_type == Type::U64 {
                    self.errors.push(CompileError::type_error(
                        "cannot negate a U64 value: U64 is unsigned and unary negation is not supported",
                        self.file.clone(),
                        span.start.line,
                        span.start.column,
                    ));
                    return Type::Unknown;
                }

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
                //
                if left_type == Type::U64 && right_type == Type::U64 {
                    if self.abi_target != crate::abi::AbiTarget::V1 {
                        self.errors.push(
                            CompileError::type_error(
                                "U64 comparisons require ABI v1 U64 execution support",
                                self.file.clone(),
                                span.start.line,
                                span.start.column,
                            )
                            .with_code("AX-TYP-0202")
                            .with_stage(crate::error::DiagnosticStage::TypeChecking)
                            .help("Select ABI v1 explicitly for supported U64 comparisons."),
                        );
                    }
                    Type::Bool
                } else if (left_type == Type::U64 || right_type == Type::U64)
                    && is_numeric(&left_type)
                    && is_numeric(&right_type)
                {
                    // V1: strict no implicit Int/U64 comparison. V0: preserve legacy nominal-U64 numeric comparison behavior.
                    if self.abi_target == crate::abi::AbiTarget::V1 {
                        self.errors.push(CompileError::type_error(
                            &format!(
                                "mixed Int/U64 comparison is not supported (got {} and {})",
                                Self::type_to_readable_name(&left_type),
                                Self::type_to_readable_name(&right_type)
                            ),
                            self.file.clone(), span.start.line, span.start.column,
                        ).with_code("AX-TYP-0201").with_stage(crate::error::DiagnosticStage::TypeChecking)
                        .help("Use the same numeric type on both sides. Explicit Int/U64 conversions are not implemented yet."));
                        Type::Bool
                    } else {
                        // Legacy ABI v0 nominal-U64 compatibility.
                        Type::Bool
                    }
                } else if (left_type == Type::Int && right_type == Type::Int)
                    || (is_numeric(&left_type) && is_numeric(&right_type))
                    || left_type == Type::Unknown
                    || right_type == Type::Unknown
                {
                    Type::Bool
                } else {
                    self.errors.push(CompileError::type_error(
                        &format!(
                            "comparison operator requires numeric operands, got {} and {}",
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
                    // The same argument check as the bare spelling. This arm used
                    // to walk the arguments and compare none of them, so an
                    // imported function accepted whatever it was given when it
                    // was called `module.function(...)` and refused the same
                    // call under its bare name.
                    self.check_arguments_against_signature(&qualified, args, &span);
                    return sig.return_type;
                }

                let mut arg_types: Vec<Type> = Vec::new();
                for arg in args {
                    arg_types.push(self.check_expr(arg));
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
                            "no function named '{}'. It is neither a stdlib function nor one brought in by an `import`; the stdlib modules are: ai, web3, fs, string",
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
                    // The same arity check as a bare builtin call. This is a
                    // separate path because the import resolver has already
                    // rewritten an imported call to its qualified name, so
                    // `ai.classify("a", "b")` arrives here and not at `ExprKind::Call`.
                    let ok = match qualified.as_str() {
                        "require" => args.len() == 1 || args.len() == 2,
                        "revert" => args.is_empty() || args.len() == 1,
                        _ => args.len() == arity,
                    };
                    if !ok {
                        let expected = match qualified.as_str() {
                            "require" => "1 or 2".to_string(),
                            "revert" => "0 or 1".to_string(),
                            _ => arity.to_string(),
                        };
                        self.errors.push(CompileError::type_error(
                            &format!(
                                "'{}' expects {} argument{}, got {}",
                                qualified,
                                expected,
                                if expected == "1" { "" } else { "s" },
                                args.len()
                            ),
                            self.file.clone(),
                            span.start.line,
                            span.start.column,
                        ));
                    }
                }

                // The same argument check as a bare builtin call, for the same
                // reason: this is where a rewritten `ai.classify(42)` arrives, so
                // without it the qualified spelling would be the one that lets a
                // number reach a model.
                for (i, arg_type) in arg_types.iter().enumerate() {
                    if (qualified == "require" || qualified == "assert") && i == 0 {
                        if *arg_type != Type::Unknown
                            && *arg_type != Type::Bool
                            && *arg_type != Type::Int
                        {
                            self.errors.push(CompileError::type_error(
                                &format!(
                                    "'{}' expects Bool or Int condition, got {} (argument 0)",
                                    qualified,
                                    Self::type_to_readable_name(arg_type)
                                ),
                                self.file.clone(),
                                span.start.line,
                                span.start.column,
                            ));
                        }
                    } else if (qualified == "storage_get" && i == 0)
                        || (qualified == "storage_set" && (i == 0 || i == 1))
                    {
                        self.reject_v1_u64_storage(
                            arg_type,
                            &format!("'{qualified}' argument {i}"),
                            span,
                        );
                        if *arg_type != Type::Unknown
                            && !matches!(
                                arg_type,
                                Type::Int
                                    | Type::U256
                                    | Type::U64
                                    | Type::Address
                                    | Type::Bytes32
                                    | Type::Bytes
                                    | Type::String
                                    | Type::Bool
                            )
                        {
                            self.errors.push(CompileError::type_error(
                                &format!("'{}' expects an integer/address/bytes/string-compatible key/value, got {} (argument {})", qualified, Self::type_to_readable_name(arg_type), i),
                                self.file.clone(), span.start.line, span.start.column,
                            ));
                        }
                    } else if (qualified == "storage_map_get" && i == 0)
                        || (qualified == "storage_map_set" && i == 0)
                    {
                        if *arg_type != Type::Unknown
                            && !matches!(arg_type, Type::Int | Type::Bool | Type::Address)
                        {
                            self.errors.push(CompileError::type_error(
                                &format!("'{}' map id type {} is not supported: current i32 storage-key ABI supports only Int/Bool/Address map ids (argument 0)", qualified, Self::type_to_readable_name(arg_type)),
                                self.file.clone(), span.start.line, span.start.column,
                            ));
                        }
                    } else if (qualified == "storage_map_get" && i == 1)
                        || (qualified == "storage_map_set" && i == 1)
                    {
                        if *arg_type != Type::Unknown
                            && !matches!(arg_type, Type::Int | Type::Bool | Type::Address)
                        {
                            self.errors.push(CompileError::type_error(
                                &format!("'{}' map key type {} is not supported: current i32 storage-key ABI supports only Int/Bool/Address map keys (argument {})", qualified, Self::type_to_readable_name(arg_type), i),
                                self.file.clone(), span.start.line, span.start.column,
                            ));
                        }
                    } else if qualified == "storage_map_set" && i == 2 {
                        self.reject_v1_u64_storage(arg_type, "'storage_map_set' argument 2", span);
                        if *arg_type != Type::Unknown
                            && !matches!(
                                arg_type,
                                Type::Int
                                    | Type::U256
                                    | Type::U64
                                    | Type::Address
                                    | Type::Bytes32
                                    | Type::Bool
                            )
                        {
                            self.errors.push(CompileError::type_error(
                                &format!("'storage_map_set' map value must be an integer/address/bytes32/bool-compatible value (MVP), got {} (argument 2)", Self::type_to_readable_name(arg_type)),
                                self.file.clone(), span.start.line, span.start.column,
                            ));
                        }
                    } else if qualified == "emit" && i == 0 {
                        match arg_type {
                            Type::Record(r) if r.contains("__Event__") => {}
                            Type::Unknown => {}
                            Type::Record(_) => {
                                self.errors.push(CompileError::type_error(
                                    &format!("'emit' expects a declared contract event record, got {}", Self::type_to_readable_name(arg_type)),
                                    self.file.clone(), span.start.line, span.start.column,
                                ).help("Declare an event in the contract and emit it as: emit(Name { field: value })"));
                            }
                            _ => {
                                self.errors.push(CompileError::type_error(
                                    &format!("'emit' expects an event record value, got {}", Self::type_to_readable_name(arg_type)),
                                    self.file.clone(), span.start.line, span.start.column,
                                ).help("Declare an event in the contract and emit it as: emit(Name { field: value })"));
                            }
                        }
                    } else if let Some(kind) = crate::stdlib::builtin_arg_kind(&qualified, i) {
                        if *arg_type != Type::Unknown && !kind.accepts(arg_type) {
                            self.errors.push(CompileError::type_error(
                                &format!(
                                    "'{}' expects {}, got {} (argument {})",
                                    qualified,
                                    kind.describe(),
                                    Self::type_to_readable_name(arg_type),
                                    i
                                ),
                                self.file.clone(),
                                span.start.line,
                                span.start.column,
                            ));
                        }
                    }
                }

                match crate::stdlib::builtin_return_type(&qualified) {
                    Type::String => Type::String,
                    Type::Bool => Type::Bool,
                    Type::Void => Type::Void,
                    _ => Type::Int,
                }
            }
            ExprKind::Match(scrutinee, arms) => {
                let scrutinee_type = self.check_expr(scrutinee);

                // The scrutinee is stored to a slot before any arm runs, so it
                // needs a value the store can hold: a void call leaves the
                // slot's `local.set` with nothing to write, and a float
                // literal writes `f32.const` into an `i32`.
                self.require_value(&scrutinee_type, scrutinee, "the match scrutinee");

                // Whether the patterns can match what is being matched against,
                // whether any of them is dead, and whether some arm must match.
                // Done before the bodies so that a `match` wrong in itself is
                // reported where it was written, rather than as a complaint
                // about a name inside an arm nobody can reach.
                self.check_match_arms(arms, &scrutinee_type, span);

                let mut arm_types = Vec::new();

                for arm in arms {
                    // For Variable patterns, register the variable with
                    // scrutinee type, remembering whatever the name meant
                    // outside the arm.
                    //
                    // Remembering is the whole point. A pattern can shadow a
                    // binding already in scope, and this used to delete the
                    // name after the arm whatever it had overwritten — so
                    // `let x = 1  let y = match x { x => 9 }  println(x)`
                    // reported "'x' is not declared" two lines below a
                    // declaration of `x`, with nothing to say that a `match`
                    // was the cause.
                    //
                    // Whether the arm *shadows* decides what happens when the
                    // arm ends, and it is answered before the insert rather
                    // than by whether an old value happened to be there: a
                    // name a previous `match` retired is still in `symbols`
                    // (lowering needs it) and must not be mistaken for one the
                    // function owns. Two matches binding the same name are the
                    // case that tells them apart.
                    let shadowed = if let PatternKind::Variable(name) = &arm.pattern.kind {
                        let prior = self.symbols.get(name).cloned();
                        let shadows_outer =
                            prior.is_some() && !self.pattern_retired.contains_key(name);
                        let prior = self.symbols.insert(name.clone(), scrutinee_type.clone());
                        // Re-binding supersedes the earlier retirement: this
                        // arm's body may read the name, and when this arm ends
                        // it is retired again against this pattern's span.
                        self.pattern_retired.remove(name);
                        Some((name.clone(), prior, shadows_outer))
                    } else {
                        None
                    };

                    let arm_type = self.check_expr(&arm.body);
                    // A float literal in an arm body is stored to the match's
                    // result slot whichever way the `match` is used — lowering
                    // materialises every arm's value — so it is refused even
                    // where the result is discarded. A void arm body is fine
                    // when it is: statement-position `match` runs the arm and
                    // keeps nothing, and that shape is tested by
                    // `match_arms::a_void_call_as_an_arm_body_runs`.
                    if matches!(arm.body.kind, ExprKind::Float(_)) {
                        self.require_value(&arm_type, &arm.body, "a match arm result");
                    }
                    arm_types.push(arm_type);

                    // Put the name back the way it was found. What it shadowed
                    // is restored; a name the pattern introduced is left
                    // standing in `symbols`, because a binding outliving the
                    // arm that made it is what `let` already does — the name
                    // map is one flat table per function and has no block
                    // scope — and taking it away again is what broke lowering.
                    //
                    // Lowering reads this table to decide whether a `print`
                    // argument is an integer or text. With the name deleted,
                    // `match 5 { n => println(n) }` inferred `n` as unknown,
                    // chose the text import, and printed whatever sat at the
                    // integer's address — an empty line. Deleting it also left
                    // `n + n` with no side known to be numeric, so the same
                    // import was chosen for the same reason.
                    //
                    // Left standing is not the same as left *usable*. Lowering
                    // gives a pattern binding a slot for the arm alone and
                    // takes the name back when the arm ends, so a use after the
                    // `match` resolves here as a live local and there as a name
                    // with no slot — `local.get $v` for a local nothing
                    // declared, which every assembler rejects after the
                    // compiler has said the program is fine. `pattern_retired`
                    // records it so that use is refused at its own line instead.
                    match shadowed {
                        Some((name, Some(prior), true)) => {
                            self.symbols.insert(name, prior);
                        }
                        Some((name, _, false)) => {
                            self.pattern_retired.insert(name, arm.pattern.span);
                        }
                        _ => {}
                    }
                }

                // Check that all arms return the same type. The reference is
                // the first arm whose type is *known*, which is what every
                // other arm is measured against. Taking `arm_types[0]` made
                // the answer depend on which arm was written first: an arm
                // whose body was already reported for its own sake (`Unknown`)
                // at the head made every later, correct arm look inconsistent
                // with it — `match 1 { 1 => zz, _ => 2 }` was two errors where
                // the same arms written in the other order were one.
                let reference = arm_types.iter().find(|t| **t != Type::Unknown).cloned();
                match &reference {
                    Some(reference) => {
                        let consistent = arm_types
                            .iter()
                            .all(|t| *t == Type::Unknown || t == reference);
                        if consistent {
                            reference.clone()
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
                    // Every arm was already reported and none of them has a
                    // type to disagree about — there is nothing to say here.
                    None => Type::Unknown,
                }
            }
        }
    }

    /// Check a `match`'s arms: that each literal pattern could match the
    /// scrutinee at all, that no arm is unreachable, and that some arm must
    /// match.
    ///
    /// Every one of these is about a program that would otherwise compile and
    /// quietly do the wrong thing. A pattern of the wrong type is an arm that
    /// can never be taken. A duplicate is the same, one arm later. And a `match`
    /// whose arms cover only some of the values leaves the result slot unwritten
    /// when none of them matches, which is a zero — so `match x { 1 => 10 }`
    /// prints 10 for 1 and 0 for everything else, with nothing said at compile
    /// time. There is no warning mechanism in this compiler to say it softly,
    /// and it would not be soft enough anyway.
    ///
    /// The scrutinee's type decides which rule applies. A Bool is two values and
    /// can be covered without a catch-all; every other type is open-ended, and
    /// needs one. An unknown scrutinee type gets neither rule: there is nothing
    /// to say that is not a guess, and an unknown type arrives with an error of
    /// its own already on its way.
    fn check_match_arms(&mut self, arms: &[MatchArm], scrutinee: &Type, span: Span) {
        // The line of the first arm that matches everything, and how it was
        // written. Anything after it is dead.
        let mut catch_all: Option<(usize, String)> = None;
        // Literals already used, keyed so that `1` and `"1"` are two patterns
        // rather than one. A `Vec` and not a set: a match has a handful of arms
        // at most, and a duplicate has to name the arm it duplicates.
        let mut seen: Vec<(String, Span)> = Vec::new();
        // Which of the two Booleans the literal arms cover.
        let mut true_seen = false;
        let mut false_seen = false;
        let bool_scrutinee = scrutinee == &Type::Bool;
        let known_scrutinee = scrutinee != &Type::Unknown;

        for arm in arms {
            let pattern_span = arm.pattern.span;

            if let Some((line, written)) = &catch_all {
                self.errors.push(CompileError::type_error(
                    &format!(
                        "this arm can never run: `{written}` on line {line} already matches every \
                         value, so nothing is left for this one",
                    ),
                    self.file.clone(),
                    pattern_span.start.line,
                    pattern_span.start.column,
                ));
                continue;
            }

            match &arm.pattern.kind {
                PatternKind::Wildcard => {
                    catch_all = Some((pattern_span.start.line, "_".to_string()))
                }
                PatternKind::Variable(name) => {
                    catch_all = Some((pattern_span.start.line, name.clone()))
                }
                PatternKind::Literal(expr) => {
                    self.check_int_literal_range(expr);
                    if let ExprKind::U64(_) = &expr.kind {
                        self.errors.push(
                            CompileError::type_error(
                                "U64 literals require ABI v1 U64 execution support, which is not implemented yet",
                                self.file.clone(),
                                expr.span.start.line,
                                expr.span.start.column,
                            )
                            .with_code("AX-TYP-0202")
                            .with_stage(crate::error::DiagnosticStage::TypeChecking)
                            .help("Use Int for supported ABI v0 i32 execution, or wait for explicit ABI v1 U64 execution support."),
                        );
                    }
                    let (key, written) = Self::pattern_key(expr);

                    if let Some((_, first)) = seen.iter().find(|(k, _)| *k == key) {
                        self.errors.push(CompileError::type_error(
                            &format!(
                                "this pattern is the same as the one on line {}: `{written}` is \
                                 listed twice, and only the first of the two can ever match",
                                first.start.line
                            ),
                            self.file.clone(),
                            pattern_span.start.line,
                            pattern_span.start.column,
                        ));
                    } else {
                        seen.push((key, pattern_span));
                    }

                    let pattern_type = Self::pattern_type(expr);
                    if known_scrutinee
                        && pattern_type != Type::Unknown
                        && !types_agree(&pattern_type, scrutinee, self.abi_target)
                    {
                        self.errors.push(CompileError::type_error(
                            &format!(
                                "pattern `{written}` is {}, but the value being matched is {}: \
                                 this arm can never match",
                                Self::type_to_readable_name(&pattern_type),
                                Self::type_to_readable_name(scrutinee)
                            ),
                            self.file.clone(),
                            pattern_span.start.line,
                            pattern_span.start.column,
                        ));
                    }

                    if let ExprKind::Bool(b) = &expr.kind {
                        if *b {
                            true_seen = true;
                        } else {
                            false_seen = true;
                        }
                    }
                }
            }
        }

        // A catch-all settles it, and so does not knowing what is being
        // matched — there the only honest answer is that something else has
        // already gone wrong.
        if catch_all.is_some() || !known_scrutinee {
            return;
        }

        if bool_scrutinee && true_seen && false_seen {
            return;
        }

        let detail = if bool_scrutinee {
            let covered = match (true_seen, false_seen) {
                (true, false) => "true",
                (false, true) => "false",
                _ => "neither of them",
            };
            format!("it covers {covered} of the two Bool values")
        } else {
            "there is no arm that matches every value, and values of this kind are open-ended"
                .to_string()
        };

        self.errors.push(CompileError::type_error(
            &format!(
                "this match is not exhaustive: {detail}. A value can reach the end of the arms \
                 with nothing having matched it, and the result is then 0. Add `_` — or a name, \
                 which also binds the value — as the last arm"
            ),
            self.file.clone(),
            span.start.line,
            span.start.column,
        ));
    }

    /// What a literal pattern matches against, as a key for the duplicate check
    /// and as the text it was written as.
    ///
    /// The key is tagged with the kind, so `1` and `"1"` are two patterns rather
    /// than one. They are two, and calling them duplicates would be wrong even
    /// though one of them is also a type error against an integer scrutinee.
    fn pattern_key(expr: &Expr) -> (String, String) {
        match &expr.kind {
            ExprKind::Number(n) => (format!("int:{n}"), n.to_string()),
            ExprKind::U64(n) => (format!("u64:{n}"), format!("{n}u64")),
            ExprKind::String(s) => (format!("str:{s}"), format!("\"{s}\"")),
            ExprKind::Bool(b) => (format!("bool:{b}"), b.to_string()),
            // The parser puts nothing else in a pattern, but the AST allows it,
            // so an unrecognised kind gets a key of its own rather than being
            // made to equal something it does not.
            other => (format!("other:{other:?}"), "<pattern>".to_string()),
        }
    }

    /// The type a literal pattern matches against.
    ///
    /// `Unknown` for a kind this does not recognise, which the caller reads as
    /// "nothing to check here" rather than as a mismatch with everything.
    fn pattern_type(expr: &Expr) -> Type {
        match &expr.kind {
            ExprKind::Number(_) => Type::Int,
            ExprKind::U64(_) => Type::U64,
            ExprKind::String(_) => Type::String,
            ExprKind::Bool(_) => Type::Bool,
            _ => Type::Unknown,
        }
    }

    fn check_int_literal_range(&mut self, expr: &Expr) {
        let ExprKind::Number(n) = &expr.kind else {
            return;
        };
        if *n < i32::MIN as i64 || *n > i32::MAX as i64 {
            self.errors.push(
                CompileError::type_error(
                    &format!(
                        "integer literal {} is outside supported Int range ({} to {})",
                        n,
                        i32::MIN,
                        i32::MAX
                    ),
                    self.file.clone(),
                    expr.span.start.line,
                    expr.span.start.column,
                )
                .with_code("AX-TYP-0001")
                .with_stage(crate::error::DiagnosticStage::TypeChecking)
                .help("ASTRIXA Int is currently i32-backed (32-bit). Use a value in range."),
            );
        }
    }

    /// The element type of an array base, for a read or a write.
    ///
    /// `None` means "this array's elements are not known", which is an error in
    /// its own right and is reported here: `a[i]` and `a[i] = v` ask the same
    /// question for the same reason, and both refuse for it. One way to arrive
    /// is a literal with no elements to read; the other is an array that came
    /// from one. Either way the read has no honest type: guessing `Int` prints a
    /// text pointer as a number, and guessing `String` does the reverse, both
    /// from a program that compiled.
    ///
    /// An `array` annotation is not one of them. It is an array of `Int`, so
    /// indexing it reads integers — which is what every annotated parameter in
    /// this repository already did before there was an element type to read.
    fn pinned_element(&mut self, base_type: &Type, span: Span) -> Option<Type> {
        let element = base_type.element()?.clone();
        if element == Type::Unknown {
            self.errors.push(CompileError::type_error(
                "cannot index this array: nothing has said what is in it. An empty \
                 literal has no elements to infer from, and guessing would decide \
                 whether the value is printed and compared as a number or as text",
                self.file.clone(),
                span.start.line,
                span.start.column,
            ));
            return None;
        }
        Some(element)
    }

    /// What a type is called in a diagnostic.
    ///
    /// An array names its elements when it knows them — `Array of Int`,
    /// `Array of String` — and says only `Array` when nothing has pinned them,
    /// which is an empty literal. The element matters: two arrays of *different*
    /// elements can meet in one message, and `expects Array, got Array` would say
    /// nothing about which half was wrong.
    ///
    /// Returns a `String` rather than `&'static str` because the element's name
    /// is computed. Every one of the 36 uses is inside a `format!`, so nothing
    /// has to hold on to it.
    fn type_to_readable_name(t: &Type) -> String {
        match t {
            Type::Int => "Int".to_string(),
            Type::Array(element) => match element.as_ref() {
                Type::Unknown => "Array".to_string(),
                other => format!("Array of {}", Self::type_to_readable_name(other)),
            },
            Type::Float => "Float".to_string(),
            Type::Bool => "Bool".to_string(),
            Type::String => "String".to_string(),
            Type::Record(name) => name.clone(),
            Type::Address => "Address".to_string(),
            Type::U256 => "U256".to_string(),
            Type::U64 => "U64".to_string(),
            Type::Bytes32 => "Bytes32".to_string(),
            Type::Bytes => "Bytes".to_string(),
            Type::Map => "Map".to_string(),
            Type::Void => "Void".to_string(),
            Type::Unknown => "Unknown".to_string(),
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
            // An `Unknown` operand was already reported for its own sake; a
            // second error about it here is the cascade every other operator
            // in this checker avoids (`zz && true` was two errors, `zz == 1`
            // one).
            if *operand_type == Type::Unknown {
                continue;
            }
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
    fn check_equality(&mut self, left: &Expr, right: &Expr, operator: &str) -> Type {
        let span = Span {
            start: left.span.start,
            end: right.span.end,
        };
        let left_type = self.check_expr(left);
        let right_type = self.check_expr(right);

        if left_type == Type::Unknown || right_type == Type::Unknown {
            Type::Bool
        } else if left_type == Type::U64 && right_type == Type::U64 {
            if self.abi_target != crate::abi::AbiTarget::V1 {
                self.errors.push(
                    CompileError::type_error(
                        "U64 comparisons require ABI v1 U64 execution support",
                        self.file.clone(),
                        span.start.line,
                        span.start.column,
                    )
                    .with_code("AX-TYP-0202")
                    .with_stage(crate::error::DiagnosticStage::TypeChecking)
                    .help("Select ABI v1 explicitly for supported U64 comparisons."),
                );
            }
            Type::Bool
        } else if (left_type == Type::U64 || right_type == Type::U64)
            && is_numeric(&left_type)
            && is_numeric(&right_type)
        {
            if self.abi_target == crate::abi::AbiTarget::V1 {
                self.errors.push(
                    CompileError::type_error(
                        &format!(
                            "mixed numeric operands in '{}' comparison involving U64 are not supported (got {} and {})",
                            operator,
                            Self::type_to_readable_name(&left_type),
                            Self::type_to_readable_name(&right_type)
                        ),
                        self.file.clone(),
                        span.start.line,
                        span.start.column,
                    )
                    .with_code("AX-TYP-0201")
                    .with_stage(crate::error::DiagnosticStage::TypeChecking)
                    .help("Use the same numeric type on both sides. Explicit numeric conversions are not implemented yet."),
                );
            }
            Type::Bool
        } else if (left_type == Type::Int && right_type == Type::Int)
            || (left_type == Type::Bool && right_type == Type::Bool)
            || (left_type == Type::Address && right_type == Type::Address)
            || (left_type == Type::Bytes32 && right_type == Type::Bytes32)
            || (left_type == Type::U256 && right_type == Type::U256)
            || ((left_type == Type::Int && right_type == Type::U256)
                || (left_type == Type::U256 && right_type == Type::Int))
            || (left_type.is_text() && right_type.is_text())
        {
            Type::Bool
        } else {
            self.errors.push(CompileError::type_error(
                &format!(
                    "'{}' requires compatible Int, Bool, Address, Bytes32, U64, U256, or text operands, got {} and {}",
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
        let function_params = self
            .functions
            .iter()
            .map(|(name, sig)| (name.clone(), sig.params.clone()))
            .collect();
        TypeEnv {
            scopes: self.scopes.clone(),
            function_returns,
            function_params,
            records: self.records.clone(),
            loop_bindings: self.loop_bindings.clone(),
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
    /// Declared or inferred parameter types of each function (ordered).
    pub function_params: HashMap<String, Vec<Type>>,
    /// The element type and shadow-restoration behavior for each desugared loop,
    /// keyed by function and source position.
    pub loop_bindings: HashMap<(String, usize, usize), LoopBindingInfo>,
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
    /// Type and shadowing behavior for a parser-generated `for` loop.
    pub fn loop_binding(&self, function: Option<&str>, span: Span) -> Option<&LoopBindingInfo> {
        self.loop_bindings
            .get(&(function?.to_string(), span.start.line, span.start.column))
    }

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
/// two-argument form remains for callers who have no function to hand — it
/// answers only for names a function's own scope does not define.
///
/// Every `ExprKind` has an arm, so a new variant is a compile error here rather
/// than a silent `Unknown` that lowering would read as "might be text". That is
/// the reason `check_expr` has no catch-all either.
pub fn infer_type_in(env: &TypeEnv, function: Option<&str>, expr: &Expr) -> Type {
    match &expr.kind {
        // An index reads out what the array holds, which is its element type —
        // the same answer the checker gave, because the array's type came from
        // the checker and this only looks at it again. An array whose elements
        // nothing pinned was refused before lowering ran, so the `Int` fallback
        // is for a caller asking about a program that does not compile, and it
        // is the answer that stops such a caller from guessing text.
        ExprKind::Index(base, _) => match infer_type_in(env, function, base) {
            Type::Array(element) if *element != Type::Unknown => *element,
            _ => Type::Int,
        },
        ExprKind::Array(items) => {
            // The element type, read the same way the checker reads it: the
            // items have to agree. An unreadable or disagreeing item leaves
            // `Unknown`, which is an answer this function is allowed to give —
            // it records no diagnostics, and the checker has already said what
            // is wrong with a literal that mixes types.
            let mut element = Type::Unknown;
            for item in items {
                let item_type = infer_type_in(env, function, item);
                if item_type == Type::Unknown {
                    element = Type::Unknown;
                    break;
                }
                if let Some(merged) = merge_array_element_types(&element, &item_type) {
                    element = merged;
                } else {
                    element = Type::Unknown;
                    break;
                }
            }
            Type::Array(Box::new(element))
        }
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
        ExprKind::U64(_) => Type::U64,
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
        ExprKind::Add(l, r)
        | ExprKind::Sub(l, r)
        | ExprKind::Mul(l, r)
        | ExprKind::Div(l, r)
        | ExprKind::Mod(l, r) => {
            // Numeric if either side is; string concatenation is a separate
            // case that the type checker already validates.
            //
            // `Div` belongs here rather than falling through to `Unknown`: the
            // checker requires `Int` operands for it (see the `check_expr` arm),
            // so `println(a / b)` was given the text import and printed whatever
            // sat at the quotient's address. The string branch is unreachable
            // for `Div`, and is what the other four share.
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
        // The arm bodies decide, folded the way the `Array` arm above folds its
        // items. The checker has already required that every arm has the same
        // type, so this asks them again without recording anything.
        //
        // Without this a `match` came back `Unknown`, which lowering reads as
        // "might be text" — so `println(match x { 1 => 10, _ => 20 })` chose the
        // text import for an integer and printed whatever sat at that address.
        // An empty `match` and one whose arms disagree both stay `Unknown`, for
        // the same reason `Array`'s do.
        ExprKind::Match(_, arms) => {
            let mut result = Type::Unknown;
            for arm in arms {
                let arm_type = infer_type_in(env, function, &arm.body);
                if arm_type == Type::Unknown {
                    return Type::Unknown;
                }
                if result == Type::Unknown {
                    result = arm_type;
                } else if result != arm_type {
                    return Type::Unknown;
                }
            }
            result
        }
    }
}

/// Every call in a function body, with its arguments, in the order written.
///
/// Every bare call target in `stmts`, at any depth, as names borrowed from the AST.
///
/// Exhaustive on purpose, and not shared with `collect_calls` below: that one
/// answers "which function is called, with what arguments" for parameter
/// inference, and it leaves the comparison operators, `match`, and several
/// statement forms out of its traversal. This one has to miss nothing, because a
/// call the collector cannot see is a builtin collision the declaration check
/// cannot report.
fn collect_called_names<'a>(stmts: &'a [Stmt], out: &mut HashSet<&'a str>) {
    for stmt in stmts {
        match &stmt.kind {
            StmtKind::Import(_)
            | StmtKind::Struct { .. }
            | StmtKind::Break
            | StmtKind::Continue => {}
            StmtKind::Block(inner) | StmtKind::ForScope { body: inner, .. } => {
                collect_called_names(inner, out)
            }
            StmtKind::Function { body, .. } => collect_called_names(body, out),
            StmtKind::If {
                condition,
                then_body,
                else_body,
            } => {
                collect_called_names_in_expr(condition, out);
                collect_called_names(then_body, out);
                if let Some(else_body) = else_body {
                    collect_called_names(else_body, out);
                }
            }
            StmtKind::While { condition, body } => {
                collect_called_names_in_expr(condition, out);
                collect_called_names(body, out);
            }
            StmtKind::TryCatch {
                try_body,
                catch_body,
                ..
            } => {
                collect_called_names(try_body, out);
                collect_called_names(catch_body, out);
            }
            StmtKind::Expression(expr)
            | StmtKind::Panic(expr)
            | StmtKind::Let { value: expr, .. }
            | StmtKind::Assign { value: expr, .. } => collect_called_names_in_expr(expr, out),
            // A bare `return` calls nothing. One that carries a value calls
            // whatever the value does.
            StmtKind::Return(Some(expr)) => collect_called_names_in_expr(expr, out),
            StmtKind::Return(None) => {}
            StmtKind::IndexAssign { base, index, value } => {
                collect_called_names_in_expr(base, out);
                collect_called_names_in_expr(index, out);
                collect_called_names_in_expr(value, out);
            }
            StmtKind::FieldAssign { base, value, .. } => {
                collect_called_names_in_expr(base, out);
                collect_called_names_in_expr(value, out);
            }
        }
    }
}

fn collect_called_names_in_expr<'a>(expr: &'a Expr, out: &mut HashSet<&'a str>) {
    match &expr.kind {
        ExprKind::Number(_)
        | ExprKind::U64(_)
        | ExprKind::Float(_)
        | ExprKind::Bool(_)
        | ExprKind::String(_)
        | ExprKind::Identifier(_) => {}
        ExprKind::Call(name, args) => {
            out.insert(name);
            for arg in args {
                collect_called_names_in_expr(arg, out);
            }
        }
        // A module call carries a dotted name, and a declared function cannot
        // be written with one, so it can never collide with a bare builtin.
        ExprKind::ModuleCall(_, _, args) => {
            for arg in args {
                collect_called_names_in_expr(arg, out);
            }
        }
        ExprKind::Add(a, b)
        | ExprKind::Sub(a, b)
        | ExprKind::Mul(a, b)
        | ExprKind::Div(a, b)
        | ExprKind::Mod(a, b)
        | ExprKind::Index(a, b)
        | ExprKind::And(a, b)
        | ExprKind::Or(a, b)
        | ExprKind::Eq(a, b)
        | ExprKind::Ne(a, b)
        | ExprKind::Lt(a, b)
        | ExprKind::Le(a, b)
        | ExprKind::Gt(a, b)
        | ExprKind::Ge(a, b) => {
            collect_called_names_in_expr(a, out);
            collect_called_names_in_expr(b, out);
        }
        ExprKind::Array(items) => {
            for item in items {
                collect_called_names_in_expr(item, out);
            }
        }
        ExprKind::RecordLit(_, fields) => {
            for (_, value) in fields {
                collect_called_names_in_expr(value, out);
            }
        }
        ExprKind::Field(base, _) | ExprKind::Neg(base) | ExprKind::Not(base) => {
            collect_called_names_in_expr(base, out);
        }
        ExprKind::Match(scrutinee, arms) => {
            collect_called_names_in_expr(scrutinee, out);
            for arm in arms {
                if let PatternKind::Literal(literal) = &arm.pattern.kind {
                    collect_called_names_in_expr(literal, out);
                }
                collect_called_names_in_expr(&arm.body, out);
            }
        }
    }
}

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
            StmtKind::Block(inner) | StmtKind::ForScope { body: inner, .. } => {
                collect_calls_into(inner, out)
            }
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
            StmtKind::Expression(e) => collect_calls_in_expr(e, out),
            // A bare `return` calls nothing.
            StmtKind::Return(Some(e)) => collect_calls_in_expr(e, out),
            StmtKind::Return(None) => {}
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
        ExprKind::ModuleCall(module, name, args) => {
            out.push((format!("{module}.{name}"), args));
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
        ExprKind::RecordLit(_, fields) => {
            for (_, value) in fields {
                collect_calls_in_expr(value, out);
            }
        }
        _ => {}
    }
}

/// What a `let` expression's type can be determined to be before checking.
enum LetBinding {
    Expression(Expr),
}

/// The `let` bindings of a body, in source order.
///
/// Types visible from literals, aliases, nested arrays, and array indexing are
/// tracked. Anything else remains the type checker's responsibility.
fn collect_let_bindings(stmts: &[Stmt]) -> Vec<(String, LetBinding)> {
    let mut out = Vec::new();
    collect_let_bindings_into(stmts, &mut out);
    out
}

fn collect_let_bindings_into(stmts: &[Stmt], out: &mut Vec<(String, LetBinding)>) {
    for stmt in stmts {
        match &stmt.kind {
            StmtKind::Function { body, .. } => collect_let_bindings_into(body, out),
            StmtKind::Block(inner) | StmtKind::ForScope { body: inner, .. } => {
                collect_let_bindings_into(inner, out)
            }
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
            StmtKind::Let { name, value, .. } => {
                out.push((name.clone(), LetBinding::Expression(value.clone())))
            }
            _ => {}
        }
    }
}

/// The element type of an array literal, read without checking its items.
///
/// `Unknown` when an item has no visible type or the items disagree. The
/// checker reports errors; this helper only answers the parameter-inference
/// pass's narrower question.
fn literal_element_type(items: &[Expr], locals: &HashMap<String, Type>) -> Type {
    let mut element = Type::Unknown;
    for item in items {
        let item_type = literal_expression_type(item, locals);
        if item_type == Type::Unknown {
            return Type::Unknown;
        }
        element = match merge_array_element_types(&element, &item_type) {
            Some(merged) => merged,
            None => return Type::Unknown,
        };
    }
    element
}

/// The type of a literal-shaped expression, read without checking it.
///
/// `Unknown` when the answer is not visible here: an empty literal, a literal
/// whose items disagree, a call, or a name this pass has not seen bound.
fn literal_expression_type(expr: &Expr, locals: &HashMap<String, Type>) -> Type {
    match &expr.kind {
        ExprKind::Number(_) => Type::Int,
        ExprKind::U64(_) => Type::U64,
        ExprKind::String(_) => Type::String,
        ExprKind::Float(_) => Type::Float,
        ExprKind::Bool(_) => Type::Bool,
        ExprKind::Identifier(name) => locals.get(name).cloned().unwrap_or(Type::Unknown),
        ExprKind::Array(items) => Type::Array(Box::new(literal_element_type(items, locals))),
        ExprKind::Index(base, _) => match literal_expression_type(base, locals) {
            Type::Array(element) => *element,
            _ => Type::Unknown,
        },
        ExprKind::RecordLit(name, _) => Type::Record(name.clone()),
        _ => Type::Unknown,
    }
}

fn merge_array_element_types(existing: &Type, incoming: &Type) -> Option<Type> {
    if existing == incoming {
        return Some(existing.clone());
    }
    match (existing, incoming) {
        (Type::Unknown, other) | (other, Type::Unknown) => Some(other.clone()),
        (Type::Array(existing), Type::Array(incoming)) => {
            merge_array_element_types(existing, incoming)
                .map(|element| Type::Array(Box::new(element)))
        }
        _ => None,
    }
}

/// Whether a value of `value` may be stored where `declared` is expected.
///
/// Exact agreement counts, with one wildcard: an array whose element type
/// nothing has pinned agrees with an array of anything. That is what lets an
/// empty literal be written where an array is expected — `let a: array = []`,
/// and `fn log(xs: array)` called with `[]` — because there is no element type
/// to disagree with. Anything that *does* carry an element type is compared
/// exactly: `fn log(xs: array)` called with `["a"]` is a type error naming both
/// element types, which is the whole point of carrying them. See RFC 0010.
///
/// The wildcard needs both sides to be arrays: `takes_int([])` still says
/// `expects Int, got Array`, because an array of unknown elements is not closer
/// to an integer than an array of known ones.
///
/// The tempting candidates for widening further are all wrong here. `Bool` and
/// `Int` are both `i32` and a program that assigns one to the other has made a
/// mistake the checker can still catch. And `Float` is not `Int` even though
/// both are numbers, because the value stored would be read back through the
/// wrong one.
///
/// The candidate RFC 0009 removed is the interesting one. `String` and
/// `HostString` were both text to a reader and different things on the stack, so a
/// host string was not a string, and `fn s(m: string)` could not be called with
/// `ai.classify(...)` even though both were text. Making a literal NUL-terminated
/// left one representation and the distinction had nothing left to distinguish.
fn is_numeric(t: &Type) -> bool {
    matches!(t, Type::Int | Type::U256 | Type::U64)
}

fn types_agree(value: &Type, declared: &Type, abi_target: crate::abi::AbiTarget) -> bool {
    if value == declared {
        return true;
    }
    match (value, declared) {
        (Type::Array(value_element), Type::Array(declared_element)) => {
            merge_array_element_types(value_element, declared_element).is_some()
        }
        // MVP: allow Int literals/ints where u256/u64/Address are expected (Astrixcoin contract subset).
        (Type::Int, Type::U256) | (Type::U256, Type::Int) => true,
        // ABI v0 retains its historical nominal-U64 compatibility; ABI v1
        // requires the explicit checked conversion intrinsics.
        (Type::Int, Type::U64) | (Type::U64, Type::Int) => abi_target == crate::abi::AbiTarget::V0,
        (Type::Int, Type::Address) | (Type::Address, Type::Int) => true,
        (Type::Int, Type::Bytes32) | (Type::Bytes32, Type::Int) => true,
        _ => false,
    }
}
