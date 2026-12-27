//! AST to IR Lowering
//!
//! This module converts the Abstract Syntax Tree (AST) into the
//! Intermediate Representation (IR).
//!
//! The lowering process:
//! 1. Traverses the AST
//! 2. Generates linear instruction sequences
//! 3. Resolves control flow to jump targets
//! 4. Produces optimizable IR

// Keep the public structured diagnostic type by value for API compatibility.
#![allow(clippy::result_large_err)]
//! 5. Maps stdlib calls to CallStd instructions

use crate::abi::{AbiTarget, CompileOptions};
use crate::ast::{Expr, ExprKind, Param, PatternKind, Span, Stmt, StmtKind};
use crate::ir::{IRFunction, IRInstr, IRModule, IRValueType};
use std::collections::HashMap;

/// Context for lowering - tracks variables and their stack slots
#[derive(Debug, Clone)]
pub struct LowerCtx {
    locals: HashMap<String, u32>,
    next_slot: u32,
    /// Explicit IR value type for every allocated local slot index.
    local_types: Vec<IRValueType>,
    /// Number of control-flow constructs currently open at this point in the
    /// instruction stream. WASM `br` depths are relative to the innermost
    /// enclosing construct, so lowering records the depth it wants and codegen
    /// emits it directly.
    depth: usize,
    /// Counter used to mint collision-free names for compiler-generated
    /// temporaries (currently only `match` result slots).
    next_temp: u32,
    /// Types of names in scope, supplied by the type checker. Used only to
    /// decide which host import a `print` call needs; empty when the compiler
    /// is run without type information, in which case everything is treated as
    /// a string and the previous behaviour is preserved.
    types: crate::typechecker::TypeEnv,
    /// The function being lowered, for resolving a name against the right scope.
    ///
    /// A local is only in scope in the function that bound it, so a question
    /// about an identifier is a question about a function as much as about a
    /// name. Without this, `print`/`println` could only consult the type checker's
    /// leftovers and a local's type was a guess.
    scope: Option<String>,
    /// The innermost enclosing loop: the label depth `break` and `continue`
    /// resolve to, and the depth at which the loop was entered.
    ///
    /// Both are relative because a `break` inside an `if` inside a loop is two
    /// labels further out than the loop's own back edge. Resolving against the
    /// depth recorded at entry is what makes nesting work: an `if` opens a label
    /// of its own, so a hard-coded `br 1` from inside it would target the loop
    /// and jump backwards instead of leaving.
    loop_target: Option<(usize, usize)>,
    /// Explicit compile target. Default is ABI v0.
    options: CompileOptions,
}

impl LowerCtx {
    pub fn new() -> Self {
        Self::new_with_options(CompileOptions::default())
    }

    pub fn new_with_options(options: CompileOptions) -> Self {
        Self {
            locals: HashMap::new(),
            next_slot: 0,
            local_types: Vec::new(),
            depth: 0,
            next_temp: 0,
            types: crate::typechecker::TypeEnv::default(),
            scope: None,
            loop_target: None,
            options,
        }
    }

    /// The label a `break` should reach from here, or `None` outside a loop.
    ///
    /// `continue_rel` is the label depth, measured from the loop, of the place a
    /// `continue` goes; `break_rel` likewise for `break`. A `while` opens a
    /// `loop` inside a `block`, so inside the body `continue` is 0 and `break`
    /// is 1.
    fn loop_rel(&self, which: usize) -> Option<usize> {
        let (_, entered_at) = self.loop_target?;
        let base = self.depth.saturating_sub(entered_at);
        Some(base + which)
    }

    /// How many fields `name` declares.
    fn record_arity(&self, name: &str) -> usize {
        self.types.records.get(name).map_or(0, Vec::len)
    }

    /// The offset of `field` in the record `base` holds.
    ///
    /// Asked the same way the type checker answered it, so the two cannot
    /// disagree: the base's type comes from this function's own scope, and the
    /// offset from the record's declaration.
    fn record_field_offset(&self, base: &Expr, field: &str) -> Option<u32> {
        let record = self.record_name_of(base)?;
        self.types.field_offset(&record, field)
    }

    /// As [`LowerCtx::record_field_offset`], but from a record's name, for the
    /// construction path where the type is known from the literal.
    fn record_field_offset_by_name(&self, record: &str, field: &str) -> Option<u32> {
        self.types.field_offset(record, field)
    }

    /// The record a base expression evaluates to, if it is one.
    fn record_name_of(&self, base: &Expr) -> Option<String> {
        match crate::typechecker::infer_type_in(&self.types, self.scope.as_deref(), base) {
            crate::types::Type::Record(name) => Some(name),
            _ => None,
        }
    }

    /// Whether an expression leaves a value on the stack.
    ///
    /// Only the void builtins do not. Every other form in the language pushes
    /// exactly one value, and that includes a user function with no `return`:
    /// every generated function is declared `(result i32)`, and lowering appends
    /// `i32.const 0; return` when the body does not end in a return, so a void
    /// function still hands back a zero.
    ///
    /// A host call is different because it consumes its arguments and produces
    /// nothing. `println(1)` leaves the stack exactly as it found it.
    ///
    /// The registry already records `return_type` as the string `"void"`, and
    /// `builtin_return_type` deliberately maps that to `Unknown` rather than
    /// `Void` because lowering asks it a different question. So this reads the
    /// field directly rather than going through a type that would lose the
    /// distinction.
    fn leaves_value(&self, expr: &Expr) -> bool {
        match &expr.kind {
            ExprKind::Call(name, _) => !matches!(
                crate::stdlib::get_stdlib_info(name).map(|f| f.return_type),
                Some("void")
            ),
            _ => true,
        }
    }

    pub fn with_types(types: crate::typechecker::TypeEnv) -> Self {
        Self::with_types_and_options(types, CompileOptions::default())
    }

    pub fn with_types_and_options(
        types: crate::typechecker::TypeEnv,
        options: CompileOptions,
    ) -> Self {
        Self {
            types,
            options,
            ..Self::new_with_options(options)
        }
    }

    /// Allocate a new local variable slot (defaults to i32 for existing ABI v0 paths).
    pub fn alloc(&mut self, name: String) -> u32 {
        self.alloc_typed(name, IRValueType::I32)
    }

    /// Allocate a new local variable slot with an explicit IR value type.
    /// Slots are never reused; rebinding a name allocates a fresh slot/index.
    pub fn alloc_typed(&mut self, name: String, ty: IRValueType) -> u32 {
        let slot = self.next_slot;
        debug_assert_eq!(self.local_types.len(), self.next_slot as usize);
        self.locals.insert(name, slot);
        self.local_types.push(ty);
        self.next_slot += 1;
        slot
    }

    /// Allocate an anonymous typed slot (temps/scratch).
    pub fn alloc_temp_typed(&mut self, kind: &str, ty: IRValueType) -> u32 {
        self.next_temp += 1;
        let name = format!("__astrixa_{}{}", kind, self.next_temp);
        self.alloc_typed(name, ty)
    }

    /// Get the slot for a variable
    pub fn get(&self, name: &str) -> Option<u32> {
        self.locals.get(name).copied()
    }

    pub fn local_types(&self) -> &[IRValueType] {
        &self.local_types
    }

    /// Bind `name` to a fresh slot, returning the new slot and what the name
    /// was bound to before.
    ///
    /// A `match` arm's variable pattern is the one binding whose scope is the
    /// arm and not the whole function. The name map is one flat table keyed by
    /// name, so binding it the way `let` does rebinds the name for every
    /// statement after the match as well — `let x = 1  match x { x => 2 }  x`
    /// would read the pattern's slot, and a pattern that shadowed an unrelated
    /// name would read whatever the pattern bound instead.
    ///
    /// The caller puts the previous binding back with [`LowerCtx::unshadow`]
    /// once the arm body has been lowered. A prior of `None` means the name was
    /// not bound at all, which is what `unshadow` removes again.
    pub fn shadow(&mut self, name: String) -> (u32, Option<u32>) {
        let prior = self.locals.get(&name).copied();
        let slot = self.alloc(name);
        (slot, prior)
    }

    /// Put `name` back the way [`LowerCtx::shadow`] found it.
    pub fn unshadow(&mut self, name: &str, prior: Option<u32>) {
        match prior {
            Some(slot) => {
                self.locals.insert(name.to_string(), slot);
            }
            None => {
                self.locals.remove(name);
            }
        }
    }

    /// Number of scratch slots to reserve at the end of the function.
    ///
    /// Codegen computes the indices of its scratch locals as `local_count - 5`,
    /// so the count is fixed and these must stay the last five slots.
    pub const SCRATCH_SLOTS: usize = 5;

    /// Allocate a compiler-generated temporary that cannot collide with a
    /// user-written name.
    pub fn alloc_temp(&mut self, kind: &str) -> u32 {
        self.alloc_temp_typed(kind, IRValueType::I32)
    }

    /// Get the number of local slots used
    pub fn num_locals(&self) -> u32 {
        self.next_slot
    }

    /// Current control-flow nesting depth.
    pub fn depth(&self) -> usize {
        self.depth
    }

    /// Open a construct that opens exactly `n` WASM labels (`block` is 1,
    /// `if` is 1, `loop` is 2 because it is emitted inside a `block`).
    pub fn open(&mut self, n: usize) {
        self.depth += n;
    }

    /// Close a construct opened by `open`.
    pub fn close(&mut self, n: usize) {
        self.depth = self.depth.saturating_sub(n);
    }
}

impl Default for LowerCtx {
    fn default() -> Self {
        Self::new()
    }
}

/// Lower an AST into IR without type information.
///
/// String arguments to `print`/`println` are assumed, which is the only
/// behaviour available before the type checker runs.
pub fn lower(stmts: &[Stmt]) -> Result<IRModule, crate::error::CompileError> {
    lower_with_types(stmts, crate::typechecker::TypeEnv::default())
}

/// Lower an AST into IR using types gathered by the type checker.
///
/// The symbol table lets `print`/`println` pick between the string and integer
/// host imports.
pub fn lower_with_types(
    stmts: &[Stmt],
    types: crate::typechecker::TypeEnv,
) -> Result<IRModule, crate::error::CompileError> {
    lower_with_types_and_options(stmts, types, CompileOptions::default())
}

/// Same as [`lower_with_types`] with explicit compile options (ABI target selection).
pub fn lower_with_types_and_options(
    stmts: &[Stmt],
    types: crate::typechecker::TypeEnv,
    options: CompileOptions,
) -> Result<IRModule, crate::error::CompileError> {
    let mut module = IRModule::new();

    for stmt in stmts {
        match &stmt.kind {
            StmtKind::Import(_) => {
                // Imports are handled at compilation level, not lowered to IR
            }
            StmtKind::Function {
                name,
                params,
                body,
                exported: _,
                return_type: _,
            } => {
                let function = lower_function(name, params, body, &types, options)?;
                module.add_function(function);
                // Note: `exported` flag is tracked in AST but doesn't affect IR
            }
            _ => {
                // Other statements not allowed at module level
            }
        }
    }

    Ok(module)
}

/// Lower a single function to IR
#[derive(Clone)]
struct ResolvedInternalCallSig {
    param_types: Vec<IRValueType>,
    result_type: IRValueType,
}

fn ir_type_for_source_type(ty: &crate::types::Type) -> IRValueType {
    match ty {
        // U64 is the only source type that maps to an i64 slot/signature lane.
        // ABI v0 does not execute U64, but typed metadata must represent it.
        crate::types::Type::U64 => IRValueType::I64,
        // Current ABI/runtime representation is i32 for these (including handles/pointers/bools/void).
        _ => IRValueType::I32,
    }
}

fn resolve_internal_call_sig(
    name: &str,
    arg_count: usize,
    ctx: &LowerCtx,
) -> ResolvedInternalCallSig {
    // Prefer checked function signature metadata when available.
    if let Some(params) = ctx.types.function_params.get(name) {
        let result = ctx
            .types
            .function_returns
            .get(name)
            .cloned()
            .unwrap_or(crate::types::Type::Unknown);
        return ResolvedInternalCallSig {
            param_types: params.iter().map(ir_type_for_source_type).collect(),
            result_type: ir_type_for_source_type(&result),
        };
    }
    // No known signature (legacy/unresolved). Preserve old i32-only convention.
    ResolvedInternalCallSig {
        param_types: vec![IRValueType::I32; arg_count],
        result_type: IRValueType::I32,
    }
}

fn lower_function(
    name: &str,
    params: &[Param],
    body: &[Stmt],
    types: &crate::typechecker::TypeEnv,
    options: CompileOptions,
) -> Result<IRFunction, crate::error::CompileError> {
    let mut function = IRFunction::new(name.to_string());
    let mut ctx = LowerCtx::with_types_and_options(types.clone(), options);
    ctx.scope = Some(name.to_string());

    // STEP 46: Allocate slots for parameters first (typed metadata).
    let param_source_types = types.function_params.get(name).cloned().unwrap_or_default();
    let mut param_types = Vec::with_capacity(params.len());
    for (i, param) in params.iter().enumerate() {
        let src_ty = param_source_types
            .get(i)
            .cloned()
            .unwrap_or(crate::types::Type::Unknown);
        let ir_ty = ir_type_for_source_type(&src_ty);
        ctx.alloc_typed(param.name.clone(), ir_ty);
        param_types.push(ir_ty);
    }
    function.param_count = params.len();
    function.param_types = param_types;
    function.result_type = ir_type_for_source_type(
        types
            .function_returns
            .get(name)
            .unwrap_or(&crate::types::Type::Int),
    );

    // Lower function body
    for stmt in body {
        lower_statement(stmt, &mut function, &mut ctx)?;
    }

    // Ensure function ends with return
    if function.instructions.is_empty()
        || !matches!(function.instructions.last(), Some(IRInstr::Return))
    {
        function.add_instruction(IRInstr::LoadConstInt(0));
        function.add_instruction(IRInstr::Return);
    }

    // `StoreElem` needs three scratch locals to get the value, index and base in
    // the order `i32.store` wants; `Dup` needs a fourth to copy the top of the
    // stack, and `NewArray` a fifth to keep the element count. They are allocated
    // here rather than where they are lowered so that they are genuinely the last
    // five slots, which is what codegen assumes when it computes their indices.
    //
    // `StoreField` needs the value one of these too, for the same reason: the
    // value is on top of the address and `i32.store` wants the address on top.
    //
    // `LoadElem` is here for a different reason: it has to hold the base and the
    // index still long enough to read the length out of the header and compare,
    // which is what the bounds check does. Without it in this list a function
    // that only ever *reads* an element would reserve none of these, and codegen
    // would still compute its scratch indices as `local_count - 5` - landing on
    // the function's own variable slots and clobbering them.
    if function.instructions.iter().any(|i| {
        matches!(
            i,
            IRInstr::StoreElem
                | IRInstr::LoadElem
                | IRInstr::Dup
                | IRInstr::NewArray
                | IRInstr::StoreField { .. }
        )
    }) {
        // Scratch slots are always i32 (addresses/indexes/values in current i32 ABI).
        for _ in 0..LowerCtx::SCRATCH_SLOTS {
            ctx.alloc_temp_typed("array", IRValueType::I32);
        }
    }

    // Store the number of locals in the function
    function.local_count = ctx.num_locals() as usize;
    function.local_types = ctx.local_types().to_vec();
    debug_assert_eq!(function.local_count, function.local_types.len());
    debug_assert_eq!(function.param_count, function.param_types.len());

    Ok(function)
}

/// Lower a single statement
fn lower_statement(
    stmt: &Stmt,
    function: &mut IRFunction,
    ctx: &mut LowerCtx,
) -> Result<(), crate::error::CompileError> {
    match &stmt.kind {
        StmtKind::Struct { .. } => {
            // A declaration, not a runtime event. Lowering a function that
            // declares one produces nothing for it, and a declaration outside a
            // function is a type checker error, so this is only reached for a
            // nested one.
        }

        StmtKind::Import(_) => {
            // Resolved before lowering; the import resolver put the module's
            // functions into the program already.
        }
        StmtKind::Block(stmts) => {
            for inner in stmts {
                lower_statement(inner, function, ctx)?;
            }
        }
        StmtKind::ForScope { name, body } => {
            let binding = ctx
                .types
                .loop_binding(ctx.scope.as_deref(), stmt.span)
                .cloned();
            let prior_slot = ctx.get(name);
            let restore_previous = binding
                .as_ref()
                .map_or(prior_slot.is_some(), |info| info.restore_previous);

            let mut prior_type = None;
            if let (Some(binding), Some(scope_name)) = (&binding, ctx.scope.as_deref()) {
                if let Some(scope) = ctx.types.scopes.get_mut(scope_name) {
                    prior_type = Some(scope.insert(name.clone(), binding.ty.clone()));
                }
            }

            let result = (|| {
                for inner in body {
                    lower_statement(inner, function, ctx)?;
                }
                Ok::<(), crate::error::CompileError>(())
            })();

            if restore_previous {
                ctx.unshadow(name, prior_slot);
            }
            if let Some(prior_type) = prior_type {
                if let Some(scope_name) = ctx.scope.as_deref() {
                    if let Some(scope) = ctx.types.scopes.get_mut(scope_name) {
                        match prior_type {
                            Some(ty) => {
                                scope.insert(name.clone(), ty);
                            }
                            None => {
                                scope.remove(name);
                            }
                        }
                    }
                }
            }
            result?;
        }

        StmtKind::Break => {
            // Resolved against the depth recorded when the loop was entered, so
            // a `break` inside a nested `if` still leaves the loop rather than
            // the `if`. A `break` with no enclosing loop is a type error, so
            // there is always a target.
            if let Some(target) = ctx.loop_rel(1) {
                function.add_instruction(IRInstr::Br(target));
            }
        }

        StmtKind::Continue => {
            if let Some(target) = ctx.loop_rel(0) {
                function.add_instruction(IRInstr::Br(target));
            }
        }

        StmtKind::Expression(expr) => {
            lower_expression(expr, function, ctx)?;
            // An `if` is a bare `if` with no result type, so its body has to
            // leave the operand stack exactly as it found it. The void builtins
            // do; everything else in the language pushes one value, and the only
            // instruction that takes it away is `Pop` — which lowering never
            // emitted, so `if c { helper(1) }` assembled a module the validator
            // rejected with "expected 0 elements on the stack for fallthru".
            //
            // A value at the top level of a function is tolerated by `return`
            // and inside a `loop` is discarded by the back edge, which is why
            // this was invisible until it sat inside an `if`.
            if ctx.leaves_value(expr) {
                function.add_instruction(IRInstr::Pop);
            }
        }
        StmtKind::Let { name, value, .. } => {
            // Allocate a new local variable slot with metadata from checked types.
            let src_ty = crate::typechecker::infer_type_in(&ctx.types, ctx.scope.as_deref(), value);
            let slot = ctx.alloc_typed(name.clone(), ir_type_for_source_type(&src_ty));

            // Lower the initializer expression
            lower_expression(value, function, ctx)?;

            // Store to the local slot
            function.add_instruction(IRInstr::StoreLocal(slot));
        }
        StmtKind::Function { .. } => {
            // Nested functions not supported yet
        }
        StmtKind::If {
            condition,
            then_body,
            else_body,
        } => {
            // The condition leaves an i32 on the stack which `if` consumes.
            lower_expression(condition, function, ctx)?;

            function.add_instruction(IRInstr::IfStart);
            ctx.open(1);

            for stmt in then_body {
                lower_statement(stmt, function, ctx)?;
            }

            if let Some(else_body) = else_body {
                function.add_instruction(IRInstr::ElseStart);
                for stmt in else_body {
                    lower_statement(stmt, function, ctx)?;
                }
            }

            function.add_instruction(IRInstr::IfEnd);
            ctx.close(1);
        }
        StmtKind::IndexAssign { base, index, value } => {
            let base_type =
                crate::typechecker::infer_type_in(&ctx.types, ctx.scope.as_deref(), base);
            if base_type == crate::types::Type::Map {
                lower_expression(base, function, ctx)?;
                lower_expression(index, function, ctx)?;
                lower_expression(value, function, ctx)?;
                function.add_instruction(IRInstr::CallStd("storage_map_set".to_string()));
            } else {
                // Order matters: codegen's store reads base, then index, then
                // value, which is the order the three are pushed here.
                lower_expression(base, function, ctx)?;
                lower_expression(index, function, ctx)?;
                lower_expression(value, function, ctx)?;
                function.add_instruction(IRInstr::StoreElem);
            }
        }

        StmtKind::FieldAssign { base, field, value } => {
            // The base is lowered first and stays under the value, which is the
            // order `StoreField` reads them. The offset comes from the
            // declaration, so it is a constant here rather than a lookup at run
            // time; the type checker has already rejected a field the record does
            // not declare.
            let Some(offset) = ctx.record_field_offset(base, field) else {
                return Ok(());
            };

            lower_expression(base, function, ctx)?;
            lower_expression(value, function, ctx)?;
            function.add_instruction(IRInstr::StoreField { offset });
        }

        StmtKind::Assign { name, value } => {
            // Get the slot for the variable (must be already allocated)
            if let Some(slot) = ctx.get(name) {
                // Lower the right-hand side expression
                lower_expression(value, function, ctx)?;

                // Store to the local slot
                function.add_instruction(IRInstr::StoreLocal(slot));
            }
            // If variable not found, the type checker should have caught this
        }
        StmtKind::While { condition, body } => {
            // `LoopStart` emits a `block` immediately outside the `loop`. That
            // block is what a false condition must target in order to exit,
            // because in WASM `br` targeting a `loop` jumps back to its start
            // rather than past its end. So inside the loop:
            //   - the back edge is `br 0`  (re-tests the condition)
            //   - the exit is     `br_if 1` (leaves the loop and the block)
            function.add_instruction(IRInstr::LoopStart);
            ctx.open(2);

            lower_expression(condition, function, ctx)?;
            function.add_instruction(IRInstr::BrIfFalse(1));

            // MVP gas metering: charge per loop iteration (prevents unbounded loops).
            function.add_instruction(IRInstr::LoadConstInt(1));
            function.add_instruction(IRInstr::CallStd("gas_charge".to_string()));

            // A nested loop records its own target, and this one is restored
            // after, so `break` inside the inner loop leaves the inner one.
            let outer_loop = ctx.loop_target;
            ctx.loop_target = Some((0, ctx.depth()));

            for stmt in body {
                lower_statement(stmt, function, ctx)?;
            }

            ctx.loop_target = outer_loop;

            function.add_instruction(IRInstr::Br(0));

            function.add_instruction(IRInstr::LoopEnd);
            ctx.close(2);
        }
        StmtKind::Return(expr) => {
            // STEP 46: Lower return statement
            //
            // A bare `return` has nothing to evaluate and arrives here with no
            // expression at all. The padding below is emitted for it, and it is
            // not a fabricated *result*: every generated function is declared
            // `(result i32)`, so a `return` with an empty stack is a module the
            // validator rejects. The zero is the same one `return println(1)`
            // already gets for a void call and the same one `lower_function`
            // appends to a body that falls off its end — a value nothing reads,
            // because the checker refuses a bare `return` against a declared
            // non-void type before anything is emitted.
            let leaves_value = match expr {
                None => false,
                Some(expr) => {
                    lower_expression(expr, function, ctx)?;
                    // A void builtin leaves the stack as it found it, but every
                    // generated function is declared `(result i32)` — so `return
                    // println(1)` reached the validator as a `return` with nothing
                    // to return. The zero a void function hands back anyway (the
                    // same one `lower_function` appends when a body falls off its
                    // end) is what this returns. The checker's job is to refuse a
                    // *value* the backend cannot represent; a void expression in
                    // return position is representable and stays accepted.
                    ctx.leaves_value(expr)
                }
            };
            if !leaves_value {
                function.add_instruction(IRInstr::LoadConstInt(0));
            }
            function.add_instruction(IRInstr::Return);
        }
        StmtKind::Panic(expr) => {
            // STEP 48: Lower panic statement
            // Evaluate the error message expression
            lower_expression(expr, function, ctx)?;
            // Emit panic instruction (message is on stack)
            function.add_instruction(IRInstr::Panic);
        }
        StmtKind::TryCatch {
            try_body,
            catch_var,
            catch_body,
        } => {
            // Control transfer out of a `try` body is not implemented: a WASM
            // call cannot be resumed, so a real implementation needs either an
            // exception-handling proposal or lowering panics to a status code
            // and tail-dispatching in the caller. What is emitted here is the
            // "fall through the try body" edge only, so the catch body is
            // skipped when the try body completes normally.
            //
            //   block            <- depth+0, branch target for the skip
            //     block          <- depth+1
            //       <try body>
            //       br 1          <- exits both blocks, skipping the catch body
            //     end
            //     <catch body>
            //   end
            function.add_instruction(IRInstr::BlockStart);
            ctx.open(1);
            function.add_instruction(IRInstr::BlockStart);
            ctx.open(1);

            for stmt in try_body {
                lower_statement(stmt, function, ctx)?;
            }

            // Skip the catch body on normal completion.
            function.add_instruction(IRInstr::Br(1));

            function.add_instruction(IRInstr::BlockEnd);
            ctx.close(1);

            if let Some(var_name) = catch_var {
                ctx.alloc(var_name.clone());
            }
            for stmt in catch_body {
                lower_statement(stmt, function, ctx)?;
            }

            function.add_instruction(IRInstr::BlockEnd);
            ctx.close(1);
        }
    }
    Ok(())
}

/// Lower an expression
/// Map a `print`/`println` call to the host import that matches its argument.
///
/// `None` means "not a print call", in which case the caller lowers it normally.
fn print_host_import(name: &str, arg: Option<&Expr>, ctx: &LowerCtx) -> Option<&'static str> {
    // Two imports, not three. `print` and `println` each reach the runtime as
    // either "a number" or "a pointer to NUL-terminated bytes", and since RFC 0009
    // every text value is the pointer: a literal is stored NUL-terminated in the
    // data section and a host builtin returns a pointer to a NUL-terminated
    // buffer. The `print_str`/`print_cstr` pair this replaces existed only to serve
    // two representations of the same thing.
    let (text_import, int_import) = match name {
        "print" => ("print_text", "print_int"),
        "println" => ("println_text", "println_int"),
        _ => return None,
    };

    match arg {
        Some(arg) => match crate::typechecker::infer_type_in(&ctx.types, ctx.scope.as_deref(), arg)
        {
            // `Bool` for the same reason as `Int`: a true is `i32.const 1`, so the
            // one-value import matches the value the compiler already produces.
            // Without it this fell to the text import and `println(flag)` produced a
            // module that failed validation with one value on the stack.
            crate::types::Type::Int | crate::types::Type::Bool => Some(int_import),
            // Anything else is text. An unknown type lands here too, which is the
            // one guess left in this function: an unannotated parameter reaches
            // codegen as `Int` or as whatever its callers pinned it to, and a
            // name the checker never saw is more likely text than a number.
            _ => Some(text_import),
        },
        None => Some(text_import),
    }
}

/// Lower `left`/`right` as a text comparison, leaving a 1/0 equality flag.
///
/// Returns:
/// - `Ok(false)` when text comparison is not applicable (caller should use numeric fallback).
/// - `Ok(true)` when text comparison was lowered successfully.
/// - `Err(e)` when text comparison is applicable but lowering failed (propagate; do not fallback/re-lower).
fn lower_text_comparison(
    left: &Expr,
    right: &Expr,
    function: &mut IRFunction,
    ctx: &mut LowerCtx,
) -> Result<bool, crate::error::CompileError> {
    let left_type = crate::typechecker::infer_type_in(&ctx.types, ctx.scope.as_deref(), left);
    let right_type = crate::typechecker::infer_type_in(&ctx.types, ctx.scope.as_deref(), right);
    if !left_type.is_text() || !right_type.is_text() {
        return Ok(false);
    }

    // Applicable text comparison: lower operands once and propagate any structured error.
    lower_expression(left, function, ctx)?;
    lower_expression(right, function, ctx)?;
    function.add_instruction(IRInstr::CallStd("string_eq".to_string()));
    Ok(true)
}

/// Lower `left && right` to a short-circuiting 0/1.
///
/// The IR's `And` is `i32.and`, which is bitwise: it evaluates both sides, and
/// neither one is a logical operator in the sense a programmer means.
/// `x != 0 && 10 / x > 2` has to skip the division, and `found || risky()` has
/// to skip the call. So this branches instead of using `And`.
///
/// Both the result and the left operand go to temporaries, because the stack
/// has to be empty at both ends of the block. Leaving the left value on the
/// stack across `block` puts it into the block's base, and by `end` it has been
/// consumed, so the block would not balance:
/// ```text
///     i32.const 0            ; the answer, if the left side settles it
///     store <result>
///     <left>
///     store <left>            ; spill it, so the stack is empty at `block`
///     block                  ; branch depth 0 from inside exits here
///       local.get <left>
///       br_if 0              ; eqz, so this leaves when the left is false
///       <right>
///       i32.const 0
///       i32.ne               ; normalise, since an Int operand need not be 0/1
///       store <result>
///     end
///     local.get <result>
///
/// `BrIfFalse` emits the `i32.eqz` itself, so nothing is emitted before it.
/// ```
fn lower_and(
    left: &Expr,
    right: &Expr,
    function: &mut IRFunction,
    ctx: &mut LowerCtx,
) -> Result<(), crate::error::CompileError> {
    let result = ctx.alloc_temp("and");
    let left_slot = ctx.alloc_temp("and_left");

    function.add_instruction(IRInstr::LoadConstInt(0));
    function.add_instruction(IRInstr::StoreLocal(result));

    lower_expression(left, function, ctx)?;
    function.add_instruction(IRInstr::StoreLocal(left_slot));

    function.add_instruction(IRInstr::BlockStart);
    ctx.open(1);

    function.add_instruction(IRInstr::LoadLocal(left_slot));
    function.add_instruction(IRInstr::BrIfFalse(0));

    lower_expression(right, function, ctx)?;
    function.add_instruction(IRInstr::LoadConstInt(0));
    function.add_instruction(IRInstr::Ne);
    function.add_instruction(IRInstr::StoreLocal(result));

    function.add_instruction(IRInstr::BlockEnd);
    ctx.close(1);

    function.add_instruction(IRInstr::LoadLocal(result));
    Ok(())
}

/// Lower `left || right` as `!(!left && !right)`.
///
/// There is no branch that fires on a *non-zero* value - `BrIfFalse` emits
/// `i32.eqz` first - and adding a second kind of branch for one operator is more
/// machinery than De Morgan is worth. The rewrite keeps the short-circuit where
/// it matters: `!left` is false exactly when `left` is truthy, and that is
/// precisely when the rewritten `&&` skips `!right`, so the right operand is
/// still evaluated only when it has to be.
fn lower_or(
    left: &Expr,
    right: &Expr,
    function: &mut IRFunction,
    ctx: &mut LowerCtx,
) -> Result<(), crate::error::CompileError> {
    // The rewritten tree covers both operands, so its span is theirs: from the
    // start of the left to the end of the right. Nothing reads it — lowering
    // reports no errors and runs after the checker — but a synthesised node
    // carrying `Span::default()` would put a line 0 in the tree, and the next
    // pass to use spans should not have to wonder whether a zero here means
    // "unknown" or "synthesised".
    let span = Span {
        start: left.span.start,
        end: right.span.end,
    };

    let negated_left = Expr::new(ExprKind::Not(Box::new(left.clone())), span);
    let negated_right = Expr::new(ExprKind::Not(Box::new(right.clone())), span);
    let conjunction = Expr::new(
        ExprKind::And(Box::new(negated_left), Box::new(negated_right)),
        span,
    );

    lower_expression(
        &Expr::new(ExprKind::Not(Box::new(conjunction)), span),
        function,
        ctx,
    )?;
    Ok(())
}

fn lower_expression(
    expr: &Expr,
    function: &mut IRFunction,
    ctx: &mut LowerCtx,
) -> Result<(), crate::error::CompileError> {
    match &expr.kind {
        ExprKind::Number(n) => {
            function.add_instruction(IRInstr::LoadConstInt(*n));
        }
        ExprKind::U64(n) => {
            if ctx.options.abi_target != AbiTarget::V1 {
                return Err(crate::error::CompileError::new(
                    crate::error::ErrorKind::TypeError,
                    "U64 lowering requires ABI v1 execution support, which is not implemented yet",
                    None,
                    expr.span.start.line,
                    expr.span.start.column,
                )
                .with_code("AX-TYP-0202")
                .with_stage(crate::error::DiagnosticStage::Lowering)
                .help("U64 values cannot be lowered to the current i32 backend. Keep U64 blocked until ABI v1 typed lowering/codegen is implemented."));
            }
            // ABI v1 subset: U64 constant values are supported (no arithmetic/comparisons/conversions).
            function.add_instruction(IRInstr::LoadConstU64(*n));
        }
        ExprKind::Float(f) => {
            function.add_instruction(IRInstr::LoadConstFloat(*f));
        }
        ExprKind::Bool(b) => {
            function.add_instruction(IRInstr::LoadConstBool(*b));
        }
        ExprKind::String(s) => {
            function.add_instruction(IRInstr::LoadConstString(s.clone()));
        }
        ExprKind::Identifier(name) => {
            // Check if it's a local variable first
            if let Some(slot) = ctx.get(name) {
                function.add_instruction(IRInstr::LoadLocal(slot));
            } else {
                // Fallback to named variable (for backward compatibility)
                function.add_instruction(IRInstr::LoadVar(name.clone()));
            }
        }
        ExprKind::Call(name, args) => {
            // `len` is one host import and two meanings. The runtime's is a
            // NUL-terminated cstring reader, which is right for a host string and
            // wrong for an array: the array's header is a length word followed by
            // the elements, so scanning that memory for a zero byte reads the
            // high bytes of the length and stops almost immediately.
            //
            // `len([1, 2, 3])` returned 1, and the reason is arithmetic rather
            // than subtle - the header is `03 00 00 00`, so byte 1 is a zero and
            // the scan ends one byte in. Every array length in a program was
            // wrong by an amount that depended on the length itself, and a loop
            // bounded by one therefore ran once.
            //
            // The compiler knows which of the two it is holding, and the module
            // already has the instruction for the other reading: `ArrayLen` reads
            // the length word. It was written with the array instructions and
            // never emitted, so this is the dead half being used rather than a
            // host import being added - no runtime change, no new import, and
            // the emitted code is one `i32.load offset=0`.
            if name == "len" {
                if let Some(arg) = args.first() {
                    let arg_type =
                        crate::typechecker::infer_type_in(&ctx.types, ctx.scope.as_deref(), arg);
                    if arg_type.is_array() {
                        lower_expression(arg, function, ctx)?;
                        function.add_instruction(IRInstr::ArrayLen);
                        return Ok(());
                    }
                }
            }

            // Contract guard: require(cond, msg) => if not cond { panic(msg) }
            // Also supports require(cond) / assert(cond) with default message.
            if (name == "require" && (args.len() == 1 || args.len() == 2))
                || (name == "assert" && args.len() == 1)
            {
                lower_expression(&args[0], function, ctx)?;
                function.add_instruction(IRInstr::IfStart);
                // condition true => no-op
                function.add_instruction(IRInstr::ElseStart);
                if args.len() == 2 {
                    lower_expression(&args[1], function, ctx)?;
                } else {
                    function
                        .add_instruction(IRInstr::LoadConstString("require failed".to_string()));
                }
                function.add_instruction(IRInstr::Panic);
                function.add_instruction(IRInstr::IfEnd);
                return Ok(());
            }
            // revert(msg?) => panic(msg/default)
            if name == "revert" && (args.is_empty() || args.len() == 1) {
                if let Some(arg) = args.first() {
                    lower_expression(arg, function, ctx)?;
                } else {
                    function.add_instruction(IRInstr::LoadConstString("revert".to_string()));
                }
                function.add_instruction(IRInstr::Panic);
                return Ok(());
            }
            // emit(event_value) => call host hook (runtime may log; ABI carries event metadata)
            if name == "emit" && args.len() == 1 {
                lower_expression(&args[0], function, ctx)?;
                function.add_instruction(IRInstr::CallStd("emit".to_string()));
                return Ok(());
            }

            // ABI v1 checked conversion intrinsics (compile-time-constant path only).
            // Runtime execution is intentionally not implemented because InvalidConversion
            // transport is not specified in the current compiler/runtime ABI.
            if (name == "int_to_u64" || name == "u64_to_int")
                && ctx.options.abi_target == crate::abi::AbiTarget::V1
                && args.len() == 1
            {
                match (name.as_str(), &args[0].kind) {
                    ("int_to_u64", ExprKind::Number(n)) if *n >= 0 && *n <= i32::MAX as i64 => {
                        function.add_instruction(IRInstr::LoadConstU64(*n as u64));
                        return Ok(());
                    }
                    ("int_to_u64", ExprKind::Neg(inner))
                        if matches!(&inner.kind, ExprKind::Number(0)) =>
                    {
                        function.add_instruction(IRInstr::LoadConstU64(0));
                        return Ok(());
                    }
                    ("int_to_u64", ExprKind::Neg(inner))
                        if matches!(inner.kind, ExprKind::Number(_)) =>
                    {
                        return Err(crate::error::CompileError::new(
                            crate::error::ErrorKind::TypeError,
                            "int_to_u64 invalid conversion: negative Int constant",
                            None,
                            expr.span.start.line,
                            expr.span.start.column,
                        )
                        .with_code("AX-TYP-0201")
                        .with_stage(crate::error::DiagnosticStage::Lowering));
                    }
                    ("int_to_u64", ExprKind::Number(n)) => {
                        return Err(crate::error::CompileError::new(
                            crate::error::ErrorKind::TypeError,
                            &format!(
                                "int_to_u64 invalid conversion: Int {} is outside 0..=2147483647",
                                n
                            ),
                            None,
                            expr.span.start.line,
                            expr.span.start.column,
                        )
                        .with_code("AX-TYP-0201")
                        .with_stage(crate::error::DiagnosticStage::Lowering));
                    }
                    ("u64_to_int", ExprKind::U64(v)) if *v <= i32::MAX as u64 => {
                        function.add_instruction(IRInstr::LoadConstInt(*v as i64));
                        return Ok(());
                    }
                    ("u64_to_int", ExprKind::U64(v)) => {
                        return Err(crate::error::CompileError::new(
                            crate::error::ErrorKind::TypeError,
                            &format!(
                                "u64_to_int invalid conversion: U64 {} is outside 0..=2147483647",
                                v
                            ),
                            None,
                            expr.span.start.line,
                            expr.span.start.column,
                        )
                        .with_code("AX-TYP-0201")
                        .with_stage(crate::error::DiagnosticStage::Lowering));
                    }
                    _ => {
                        return Err(crate::error::CompileError::new(crate::error::ErrorKind::TypeError, &format!("runtime {} conversion is not implemented (InvalidConversion transport unspecified)", name), None, expr.span.start.line, expr.span.start.column).with_code("AX-TYP-0201").with_stage(crate::error::DiagnosticStage::Lowering));
                    }
                }
            }

            // Lower arguments first (left to right)
            for arg in args {
                lower_expression(arg, function, ctx)?;
            }

            // `print`/`println` reach the host as two different imports: text is
            // a pointer to NUL-terminated bytes, an integer is a single value.
            // Pick the import from the argument type so the operand stack matches
            // the declared signature.
            if let Some(host) = print_host_import(name, args.first(), ctx) {
                function.add_instruction(IRInstr::CallStd(host.to_string()));
                return Ok(());
            }

            // STEP 53: Check if this is a Web3 function
            if is_web3_function(name) {
                function.add_instruction(IRInstr::CallWeb3(name.clone()));
            }
            // STEP 52: Check if this is an AI function
            else if is_ai_function(name) {
                function.add_instruction(IRInstr::CallAI(name.clone()));
            }
            // Check if this is a stdlib function
            else if is_stdlib_function(name) {
                function.add_instruction(IRInstr::CallStd(name.clone()));
            } else {
                let callee = resolve_internal_call_sig(name, args.len(), ctx);
                let arg_types = args
                    .iter()
                    .map(|a| {
                        ir_type_for_source_type(&crate::typechecker::infer_type_in(
                            &ctx.types,
                            ctx.scope.as_deref(),
                            a,
                        ))
                    })
                    .collect::<Vec<_>>();
                if callee.param_types.len() != arg_types.len()
                    || callee
                        .param_types
                        .iter()
                        .zip(arg_types.iter())
                        .any(|(p, a)| p != a)
                {
                    return Err(crate::error::CompileError::new(
                        crate::error::ErrorKind::TypeError,
                        &format!(
                            "internal typed call mismatch for '{}': expected {:?}, got {:?}",
                            name, callee.param_types, arg_types
                        ),
                        None,
                        expr.span.start.line,
                        expr.span.start.column,
                    )
                    .with_code("AX-TYP-0300")
                    .with_stage(crate::error::DiagnosticStage::Lowering));
                }
                function.add_instruction(IRInstr::Call {
                    name: name.clone(),
                    param_types: callee.param_types,
                    arg_types,
                    result_type: callee.result_type,
                });
            }
        }

        // STEP 49: Module-qualified function call: module.function(args)
        ExprKind::ModuleCall(module_name, func_name, args) => {
            // Lower arguments first (left to right)
            for arg in args {
                lower_expression(arg, function, ctx)?;
            }

            // Generate fully qualified function name: module.func
            let qualified_name = format!("{}.{}", module_name, func_name);

            // `string.*` utilities lower to internal WASM helper calls injected
            // by codegen, not to host imports. Imported functions take
            // precedence over builtins, matching the type checker: a module can
            // export its own `string.contains`, `string.trim`, and so on.
            if !ctx.types.function_returns.contains_key(&qualified_name) {
                if let Some(helper_name) = crate::stdlib::string_helper_symbol(&qualified_name) {
                    let helper_arity =
                        crate::stdlib::builtin_arity(&qualified_name).unwrap_or(args.len());
                    if args.len() != helper_arity {
                        return Err(crate::error::CompileError::new(
                            crate::error::ErrorKind::TypeError,
                            &format!(
                                "'{}' expects {} arguments, got {}",
                                qualified_name,
                                helper_arity,
                                args.len()
                            ),
                            None,
                            expr.span.start.line,
                            expr.span.start.column,
                        )
                        .with_code("AX-TYP-0301")
                        .with_stage(crate::error::DiagnosticStage::Lowering));
                    }
                    let arg_types = args.iter().map(|_| IRValueType::I32).collect::<Vec<_>>();
                    function.add_instruction(IRInstr::Call {
                        name: helper_name.to_string(),
                        param_types: arg_types.clone(),
                        arg_types,
                        result_type: IRValueType::I32,
                    });
                    return Ok(());
                }
            }

            // STEP 52: Check if this is an AI function
            if is_ai_function(&qualified_name) {
                function.add_instruction(IRInstr::CallAI(qualified_name));
            }
            // STEP 53: Check if this is a Web3 function
            else if is_web3_function(&qualified_name) {
                function.add_instruction(IRInstr::CallWeb3(qualified_name));
            }
            // STEP 54: Check if this is a file system function
            else if is_fs_function(&qualified_name) {
                function.add_instruction(IRInstr::CallFS(qualified_name));
            } else {
                let callee = resolve_internal_call_sig(&qualified_name, args.len(), ctx);
                let arg_types = args
                    .iter()
                    .map(|a| {
                        ir_type_for_source_type(&crate::typechecker::infer_type_in(
                            &ctx.types,
                            ctx.scope.as_deref(),
                            a,
                        ))
                    })
                    .collect::<Vec<_>>();
                if callee.param_types.len() != arg_types.len()
                    || callee
                        .param_types
                        .iter()
                        .zip(arg_types.iter())
                        .any(|(p, a)| p != a)
                {
                    return Err(crate::error::CompileError::new(
                        crate::error::ErrorKind::TypeError,
                        &format!(
                            "internal typed call mismatch for '{}': expected {:?}, got {:?}",
                            qualified_name, callee.param_types, arg_types
                        ),
                        None,
                        expr.span.start.line,
                        expr.span.start.column,
                    )
                    .with_code("AX-TYP-0300")
                    .with_stage(crate::error::DiagnosticStage::Lowering));
                }
                function.add_instruction(IRInstr::Call {
                    name: qualified_name,
                    param_types: callee.param_types,
                    arg_types,
                    result_type: callee.result_type,
                });
            }
        }

        ExprKind::Array(items) => {
            // The header first, then each element stored into it. The base
            // address is duplicated per element so one allocation serves the
            // whole literal.
            let len = items.len() as i64;
            function.add_instruction(IRInstr::LoadConstInt(len));
            function.add_instruction(IRInstr::NewArray);

            for (i, item) in items.iter().enumerate() {
                function.add_instruction(IRInstr::Dup);
                function.add_instruction(IRInstr::LoadConstInt(i as i64));
                lower_expression(item, function, ctx)?;
                function.add_instruction(IRInstr::StoreElem);
            }
        }
        ExprKind::Index(base, index) => {
            let base_type =
                crate::typechecker::infer_type_in(&ctx.types, ctx.scope.as_deref(), base);
            if base_type == crate::types::Type::Map {
                lower_expression(base, function, ctx)?;
                lower_expression(index, function, ctx)?;
                function.add_instruction(IRInstr::CallStd("storage_map_get".to_string()));
            } else {
                lower_expression(base, function, ctx)?;
                lower_expression(index, function, ctx)?;
                function.add_instruction(IRInstr::LoadElem);
            }
        }
        ExprKind::RecordLit(name, fields) => {
            // Allocate, then store each field, then leave the address on the
            // stack as the record's value.
            //
            // The address goes in a temp local because every store needs it and
            // the block has to be allocated exactly once - allocating per field
            // would produce a record with a different block in every slot, which
            // validates and is wrong.
            let arity = ctx.record_arity(name);
            let addr = ctx.alloc_temp("record");

            // `NewRecord` carries the arity, so it emits the size itself. Pushing
            // the arity here as well left it on the stack underneath the
            // allocation, and every `StoreField` below then consumed the wrong
            // operands - which validated and produced a record whose fields held
            // the wrong addresses.
            function.add_instruction(IRInstr::NewRecord {
                name: name.clone(),
                arity: arity as u32,
            });
            function.add_instruction(IRInstr::StoreLocal(addr));

            // Stored in declaration order rather than the order written, so the
            // offsets do not depend on how the literal is spelled. Two literals
            // naming the same fields in different orders produce the same block.
            for (field, value) in fields.iter() {
                let Some(offset) = ctx.record_field_offset_by_name(name, field) else {
                    continue;
                };

                function.add_instruction(IRInstr::LoadLocal(addr));
                lower_expression(value, function, ctx)?;
                function.add_instruction(IRInstr::StoreField { offset });
            }

            function.add_instruction(IRInstr::LoadLocal(addr));
        }
        ExprKind::Field(base, field) => {
            let Some(offset) = ctx.record_field_offset(base, field) else {
                return Ok(());
            };

            lower_expression(base, function, ctx)?;
            function.add_instruction(IRInstr::LoadField { offset });
        }

        ExprKind::Neg(inner) => {
            // `-a` as `0 - a`.
            //
            // Not a dedicated instruction. `i32.sub` is the same speed as a negate
            // and the zero costs one `i32.const` in the instruction stream, so a
            // separate `Negate` would be an IR variant, a codegen case and a test
            // in exchange for nothing — this language has no optimiser to recover
            // the difference. See RFC 0005.
            function.add_instruction(IRInstr::LoadConstInt(0));
            lower_expression(inner, function, ctx)?;
            function.add_instruction(IRInstr::Sub);
        }

        ExprKind::And(left, right) => {
            lower_and(left, right, function, ctx)?;
        }
        ExprKind::Or(left, right) => {
            lower_or(left, right, function, ctx)?;
        }
        ExprKind::Not(inner) => {
            lower_expression(inner, function, ctx)?;
            function.add_instruction(IRInstr::LoadConstInt(0));
            function.add_instruction(IRInstr::Eq);
        }

        // Binary arithmetic operators (STEP 43)
        ExprKind::Add(left, right) => {
            let lt = crate::typechecker::infer_type_in(&ctx.types, ctx.scope.as_deref(), left);
            let rt = crate::typechecker::infer_type_in(&ctx.types, ctx.scope.as_deref(), right);
            lower_expression(left, function, ctx)?;
            lower_expression(right, function, ctx)?;
            if lt == crate::types::Type::String && rt == crate::types::Type::String {
                function.add_instruction(IRInstr::StringConcat);
            } else if lt == crate::types::Type::U64
                && rt == crate::types::Type::U64
                && ctx.options.abi_target == AbiTarget::V1
            {
                function.add_instruction(IRInstr::AddU64);
            } else {
                function.add_instruction(IRInstr::Add);
            }
        }
        ExprKind::Sub(left, right) => {
            let lt = crate::typechecker::infer_type_in(&ctx.types, ctx.scope.as_deref(), left);
            let rt = crate::typechecker::infer_type_in(&ctx.types, ctx.scope.as_deref(), right);
            lower_expression(left, function, ctx)?;
            lower_expression(right, function, ctx)?;
            if lt == crate::types::Type::U64
                && rt == crate::types::Type::U64
                && ctx.options.abi_target == AbiTarget::V1
            {
                function.add_instruction(IRInstr::SubU64);
            } else {
                function.add_instruction(IRInstr::Sub);
            }
        }
        ExprKind::Mul(left, right) => {
            let lt = crate::typechecker::infer_type_in(&ctx.types, ctx.scope.as_deref(), left);
            let rt = crate::typechecker::infer_type_in(&ctx.types, ctx.scope.as_deref(), right);
            lower_expression(left, function, ctx)?;
            lower_expression(right, function, ctx)?;
            if lt == crate::types::Type::U64
                && rt == crate::types::Type::U64
                && ctx.options.abi_target == AbiTarget::V1
            {
                function.add_instruction(IRInstr::MulU64);
            } else {
                function.add_instruction(IRInstr::Mul);
            }
        }
        ExprKind::Div(left, right) => {
            let lt = crate::typechecker::infer_type_in(&ctx.types, ctx.scope.as_deref(), left);
            let rt = crate::typechecker::infer_type_in(&ctx.types, ctx.scope.as_deref(), right);
            lower_expression(left, function, ctx)?;
            lower_expression(right, function, ctx)?;
            if lt == crate::types::Type::U64
                && rt == crate::types::Type::U64
                && ctx.options.abi_target == AbiTarget::V1
            {
                function.add_instruction(IRInstr::DivU64);
            } else {
                function.add_instruction(IRInstr::Div);
            }
        }
        ExprKind::Mod(left, right) => {
            let lt = crate::typechecker::infer_type_in(&ctx.types, ctx.scope.as_deref(), left);
            let rt = crate::typechecker::infer_type_in(&ctx.types, ctx.scope.as_deref(), right);
            lower_expression(left, function, ctx)?;
            lower_expression(right, function, ctx)?;
            if lt == crate::types::Type::U64
                && rt == crate::types::Type::U64
                && ctx.options.abi_target == AbiTarget::V1
            {
                function.add_instruction(IRInstr::RemU64);
            } else {
                function.add_instruction(IRInstr::Mod);
            }
        }

        // Binary comparison operators (STEP 43)
        //
        // `==` and `!=` on text need a host call, because the two operand
        // shapes are different: a literal is a `(ptr, len)` pair, a host string
        // is a bare pointer to a NUL-terminated buffer. A host string's length
        // is not known at compile time, so it is asked for with the `len`
        // builtin and the four values are handed to `string_eq` as two pairs.
        ExprKind::Eq(left, right) => {
            if lower_text_comparison(left, right, function, ctx)? {
                return Ok(());
            }
            let lt = crate::typechecker::infer_type_in(&ctx.types, ctx.scope.as_deref(), left);
            let rt = crate::typechecker::infer_type_in(&ctx.types, ctx.scope.as_deref(), right);
            lower_expression(left, function, ctx)?;
            lower_expression(right, function, ctx)?;
            if lt == crate::types::Type::U64
                && rt == crate::types::Type::U64
                && ctx.options.abi_target == AbiTarget::V1
            {
                function.add_instruction(IRInstr::EqU64);
            } else {
                function.add_instruction(IRInstr::Eq);
            }
        }
        ExprKind::Ne(left, right) => {
            if lower_text_comparison(left, right, function, ctx)? {
                // `string_eq` reports 1 for equal; `!=` is the negation of
                // `==`, so the result is used as a condition rather than
                // returned as a number. Lowering `a != b` as
                // `string_eq(a, b) == 0` needs the equal flag in a temporary.
                function.add_instruction(IRInstr::EqZero);
                return Ok(());
            }
            let lt = crate::typechecker::infer_type_in(&ctx.types, ctx.scope.as_deref(), left);
            let rt = crate::typechecker::infer_type_in(&ctx.types, ctx.scope.as_deref(), right);
            lower_expression(left, function, ctx)?;
            lower_expression(right, function, ctx)?;
            if lt == crate::types::Type::U64
                && rt == crate::types::Type::U64
                && ctx.options.abi_target == AbiTarget::V1
            {
                function.add_instruction(IRInstr::NeU64);
            } else {
                function.add_instruction(IRInstr::Ne);
            }
        }
        ExprKind::Lt(left, right) => {
            let lt = crate::typechecker::infer_type_in(&ctx.types, ctx.scope.as_deref(), left);
            let rt = crate::typechecker::infer_type_in(&ctx.types, ctx.scope.as_deref(), right);
            lower_expression(left, function, ctx)?;
            lower_expression(right, function, ctx)?;
            if lt == crate::types::Type::U64
                && rt == crate::types::Type::U64
                && ctx.options.abi_target == AbiTarget::V1
            {
                function.add_instruction(IRInstr::LtU64);
            } else {
                function.add_instruction(IRInstr::Lt);
            }
        }
        ExprKind::Le(left, right) => {
            let lt = crate::typechecker::infer_type_in(&ctx.types, ctx.scope.as_deref(), left);
            let rt = crate::typechecker::infer_type_in(&ctx.types, ctx.scope.as_deref(), right);
            lower_expression(left, function, ctx)?;
            lower_expression(right, function, ctx)?;
            if lt == crate::types::Type::U64
                && rt == crate::types::Type::U64
                && ctx.options.abi_target == AbiTarget::V1
            {
                function.add_instruction(IRInstr::LeU64);
            } else {
                function.add_instruction(IRInstr::Le);
            }
        }
        ExprKind::Gt(left, right) => {
            let lt = crate::typechecker::infer_type_in(&ctx.types, ctx.scope.as_deref(), left);
            let rt = crate::typechecker::infer_type_in(&ctx.types, ctx.scope.as_deref(), right);
            lower_expression(left, function, ctx)?;
            lower_expression(right, function, ctx)?;
            if lt == crate::types::Type::U64
                && rt == crate::types::Type::U64
                && ctx.options.abi_target == AbiTarget::V1
            {
                function.add_instruction(IRInstr::GtU64);
            } else {
                function.add_instruction(IRInstr::Gt);
            }
        }
        ExprKind::Ge(left, right) => {
            let lt = crate::typechecker::infer_type_in(&ctx.types, ctx.scope.as_deref(), left);
            let rt = crate::typechecker::infer_type_in(&ctx.types, ctx.scope.as_deref(), right);
            lower_expression(left, function, ctx)?;
            lower_expression(right, function, ctx)?;
            if lt == crate::types::Type::U64
                && rt == crate::types::Type::U64
                && ctx.options.abi_target == AbiTarget::V1
            {
                function.add_instruction(IRInstr::GeU64);
            } else {
                function.add_instruction(IRInstr::Ge);
            }
        }
        // `match` lowers to an if/else-if/else chain, which needs no branches
        // at all. Because every arm must leave the same value behind and WASM
        // `if` here is a statement (no result type), the arm value is written
        // to a temporary local and reloaded once after the chain.
        ExprKind::Match(scrutinee, arms) => {
            if arms.is_empty() {
                // No arms: the match has no value. Leave 0 so the enclosing
                // expression still has a well-defined operand.
                function.add_instruction(IRInstr::LoadConstInt(0));
                return Ok(());
            }

            let scrutinee_slot = ctx.alloc_temp("scrutinee");
            let result_slot = ctx.alloc_temp("match");

            // Evaluate the scrutinee once, up front, so repeated comparisons
            // do not re-evaluate side effects.
            lower_expression(scrutinee, function, ctx)?;
            function.add_instruction(IRInstr::StoreLocal(scrutinee_slot));

            let mut depth = 0usize;

            for arm in arms.iter() {
                match &arm.pattern.kind {
                    // A catch-all arm needs no condition and terminates the
                    // chain; any arms after it are unreachable.
                    PatternKind::Wildcard => {
                        lower_arm_result(arm, function, ctx, result_slot)?;
                        break;
                    }
                    // The same catch-all, and it also binds: the name is the
                    // scrutinee, so the body's reads of it have somewhere to
                    // read from.
                    //
                    // The binding was missing, which meant the type checker
                    // registered the name (see the `Variable` arm in its
                    // `check_expr`) and lowering never did. The body then
                    // emitted a `local.get` for a slot that did not exist, so
                    // `match 5 { n => n + 1 }` built successfully and failed
                    // afterwards with "undefined local variable `$n`" - an
                    // error naming a compiler-generated local, after a build
                    // that had said the program was fine.
                    //
                    // A fresh slot, rather than the scrutinee's own: the
                    // scrutinee stays in its temporary for the comparisons the
                    // literal arms above made, and rebinding it would put a
                    // name on a slot the compiler still calls `scrutinee`.
                    //
                    // The binding belongs to the arm alone, so it is put back
                    // afterwards. Leaving it would rebind the name for every
                    // statement after the match, which is how a pattern that
                    // shadowed an outer `x` went on to make `println(x)` read
                    // the pattern's slot.
                    PatternKind::Variable(name) => {
                        let (slot, prior) = ctx.shadow(name.clone());
                        function.add_instruction(IRInstr::LoadLocal(scrutinee_slot));
                        function.add_instruction(IRInstr::StoreLocal(slot));
                        lower_arm_result(arm, function, ctx, result_slot)?;
                        ctx.unshadow(name, prior);
                        break;
                    }
                    PatternKind::Literal(pattern_expr) => {
                        function.add_instruction(IRInstr::LoadLocal(scrutinee_slot));
                        lower_expression(pattern_expr, function, ctx)?;
                        function.add_instruction(IRInstr::Eq);

                        function.add_instruction(IRInstr::IfStart);
                        depth += 1;

                        lower_arm_result(arm, function, ctx, result_slot)?;

                        function.add_instruction(IRInstr::ElseStart);
                    }
                }
            }

            // Every `if` still needs its `end`. If the chain ended on a
            // catch-all there is exactly one unterminated `if`, which closes
            // here and runs the catch-all as the final else.
            for _ in 0..depth {
                function.add_instruction(IRInstr::IfEnd);
            }
            ctx.close(depth);

            function.add_instruction(IRInstr::LoadLocal(result_slot));
        }
    }
    Ok(())
}

/// Lower a `match` arm's body and store the arm's result.
///
/// An arm whose body leaves no value is given a zero first, because the store
/// needs an operand.
///
/// This used to emit `local.set` on an empty stack for an arm like
/// `2 => println(1)`, which no WebAssembly assembler accepts — so `match x { 2 =>
/// println(1) }` compiled, reported success, and produced a module that failed to
/// assemble with "type mismatch in local.set, expected [i32] but got []". The
/// error named a local rather than the `match`, so it read as a codegen fault
/// rather than a program that had been wrongly accepted.
///
/// A `match` used as a statement - which is what an arm holding a void call is -
/// has no result anyone reads, so the zero is only there to keep the module
/// well formed. Where the `match` *is* used for its value, the arms produce
/// values and nothing is added.
fn lower_arm_result(
    arm: &crate::ast::MatchArm,
    function: &mut IRFunction,
    ctx: &mut LowerCtx,
    result_slot: u32,
) -> Result<(), crate::error::CompileError> {
    lower_expression(&arm.body, function, ctx)?;
    if !ctx.leaves_value(&arm.body) {
        function.add_instruction(IRInstr::LoadConstInt(0));
    }
    function.add_instruction(IRInstr::StoreLocal(result_slot));
    Ok(())
}

/// Check if a function is a standard library function
fn is_stdlib_function(name: &str) -> bool {
    crate::stdlib::is_stdlib(name)
}

/// Check if a function is an AI function (STEP 52)
fn is_ai_function(name: &str) -> bool {
    crate::stdlib::is_ai(name)
}

/// Check if a function is a Web3 function (STEP 53)
fn is_web3_function(name: &str) -> bool {
    crate::stdlib::is_web3(name)
}

/// Check if a function is a file system function (STEP 54)
fn is_fs_function(name: &str) -> bool {
    crate::stdlib::is_fs_function(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_lower_empty_function() {
        let stmts = vec![Stmt::new(
            StmtKind::Function {
                name: "test".to_string(),
                params: vec![],
                // An unannotated function: `None`, and the type checker infers.
                return_type: None,
                body: vec![],
                exported: false,
            },
            Span::default(),
        )];

        let module = lower(&stmts).unwrap();
        assert_eq!(module.functions.len(), 1);
        assert_eq!(module.functions[0].name, "test");
        assert_eq!(module.functions[0].instructions.len(), 2); // LoadConstInt(0) + Return
        assert!(matches!(
            module.functions[0].instructions[1],
            IRInstr::Return
        ));
    }

    #[test]
    fn test_lower_multiple_functions() {
        let stmts = vec![
            Stmt::new(
                StmtKind::Function {
                    name: "foo".to_string(),
                    params: vec![],
                    // An unannotated function: `None`, and the type checker infers.
                    return_type: None,
                    body: vec![],
                    exported: false,
                },
                Span::default(),
            ),
            Stmt::new(
                StmtKind::Function {
                    name: "bar".to_string(),
                    params: vec![],
                    // An unannotated function: `None`, and the type checker infers.
                    return_type: None,
                    body: vec![],
                    exported: false,
                },
                Span::default(),
            ),
        ];

        let module = lower(&stmts).unwrap();
        assert_eq!(module.functions.len(), 2);
        assert_eq!(module.functions[0].name, "foo");
        assert_eq!(module.functions[1].name, "bar");
    }
}
