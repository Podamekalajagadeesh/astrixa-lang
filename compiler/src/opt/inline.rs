use std::collections::HashMap;

use crate::ir::{IRFunction, IRInstr, IRModule};

/// Inline small, branch-free functions directly at call sites.
pub fn inline_small_functions(module: &mut IRModule) {
    let candidates = collect_candidates(module);

    for function in module.functions.iter_mut() {
        inline_in_function(function, &candidates);
    }
}

#[derive(Clone)]
struct InlineCandidate {
    instrs: Vec<IRInstr>,
    param_count: usize,
    local_count: usize,
    param_types: Vec<crate::ir::IRValueType>,
    result_type: crate::ir::IRValueType,
    local_types: Vec<crate::ir::IRValueType>,
}

fn collect_candidates(module: &IRModule) -> HashMap<String, InlineCandidate> {
    let mut candidates = HashMap::new();

    for func in &module.functions {
        if is_inline_candidate(func) {
            candidates.insert(
                func.name.clone(),
                InlineCandidate {
                    instrs: func.instructions.clone(),
                    param_count: func.param_count,
                    local_count: func.local_count,
                    param_types: func.param_types.clone(),
                    result_type: func.result_type,
                    local_types: func.local_types.clone(),
                },
            );
        }
    }

    candidates
}

fn is_inline_candidate(func: &IRFunction) -> bool {
    // Conservative: skip inlining when typed metadata is non-i32 or inconsistent.
    let has_non_i32 = func.param_types.iter().any(|t| !t.is_i32())
        || !func.result_type.is_i32()
        || func.local_types.iter().any(|t| !t.is_i32());
    if has_non_i32 {
        return false;
    }
    if (!func.param_types.is_empty() && func.param_types.len() != func.param_count)
        || (!func.local_types.is_empty() && func.local_types.len() != func.local_count)
    {
        return false;
    }
    // Require consistent metadata when present.
    if (!func.param_types.is_empty() && func.param_types.len() != func.param_count)
        || (!func.local_types.is_empty() && func.local_types.len() != func.local_count)
    {
        return false;
    }

    if func.instructions.len() > 5 {
        return false;
    }

    if func.param_count > 5 {
        return false;
    }

    let mut return_count = 0;
    for instr in &func.instructions {
        match instr {
            // Control flow of any kind disqualifies a candidate. The inliner
            // strips the single trailing `Return` and splices the body
            // verbatim, which is only sound for a straight-line body: a
            // structured construct could lose its closing `end`, and `br`
            // depths are relative to the construct nesting around them.
            IRInstr::Jump(_)
            | IRInstr::JumpIfFalse(_)
            | IRInstr::BlockStart
            | IRInstr::BlockEnd
            | IRInstr::IfStart
            | IRInstr::ElseStart
            | IRInstr::IfEnd
            | IRInstr::LoopStart
            | IRInstr::LoopEnd
            | IRInstr::Br(_)
            | IRInstr::BrIfFalse(_) => return false,
            IRInstr::Call { .. } | IRInstr::CallStd(_) | IRInstr::CallAI(_) => return false,
            IRInstr::Return => return_count += 1,
            _ => {}
        }
    }

    return_count == 1
        && func
            .instructions
            .last()
            .map(|i| matches!(i, IRInstr::Return))
            .unwrap_or(false)
}

fn inline_in_function(function: &mut IRFunction, candidates: &HashMap<String, InlineCandidate>) {
    let mut new_instrs = Vec::new();
    let mut i = 0;

    while i < function.instructions.len() {
        match &function.instructions[i] {
            IRInstr::Call {
                name,
                param_types,
                arg_types,
                result_type,
            } => {
                let arg_count = param_types.len();
                if arg_types.len() != arg_count || param_types != arg_types {
                    new_instrs.push(function.instructions[i].clone());
                    i += 1;
                    continue;
                }
                if let Some(callee) = candidates.get(name) {
                    if callee.param_count == arg_count {
                        // Metadata safety: only inline when both sides have consistent i32 layouts.
                        let caller_meta_ok = (function.param_types.is_empty()
                            || function.param_types.len() == function.param_count)
                            && (function.local_types.is_empty()
                                || function.local_types.len() == function.local_count);
                        let callee_meta_ok = (callee.param_types.is_empty()
                            || callee.param_types.len() == callee.param_count)
                            && (callee.local_types.is_empty()
                                || callee.local_types.len() == callee.local_count);
                        // Call-site metadata must match callee signature to preserve typed semantics.
                        if *param_types != callee.param_types
                            || *result_type != callee.result_type
                            || *param_types != *arg_types
                        {
                            new_instrs.push(function.instructions[i].clone());
                            i += 1;
                            continue;
                        }
                        if !caller_meta_ok || !callee_meta_ok {
                            new_instrs.push(function.instructions[i].clone());
                            i += 1;
                            continue;
                        }

                        let base = function.local_count;
                        let added_locals = callee.local_count;
                        function.local_count += added_locals;
                        if function.local_types.is_empty() && base > 0 {
                            function.local_types = vec![crate::ir::IRValueType::I32; base];
                        }
                        if !callee.local_types.is_empty() {
                            function
                                .local_types
                                .extend(callee.local_types.iter().copied());
                        } else if added_locals > 0 {
                            let target_len = function.local_types.len() + added_locals;
                            function
                                .local_types
                                .resize(target_len, crate::ir::IRValueType::I32);
                        }
                        if function.param_types.is_empty() {
                            function.param_types =
                                vec![crate::ir::IRValueType::I32; function.param_count];
                        }

                        // Store arguments into the newly reserved local slots (reverse order to pop correctly)
                        for idx in (0..arg_count).rev() {
                            new_instrs.push(IRInstr::StoreLocal((base + idx) as u32));
                        }

                        // Emit callee body with local indices shifted
                        for instr in &callee.instrs {
                            match instr {
                                IRInstr::Return => {}
                                IRInstr::LoadLocal(slot) => {
                                    new_instrs.push(IRInstr::LoadLocal(base as u32 + slot));
                                }
                                IRInstr::StoreLocal(slot) => {
                                    new_instrs.push(IRInstr::StoreLocal(base as u32 + slot));
                                }
                                other => new_instrs.push(other.clone()),
                            }
                        }

                        i += 1;
                        continue;
                    }
                }

                new_instrs.push(function.instructions[i].clone());
                i += 1;
            }
            _ => {
                new_instrs.push(function.instructions[i].clone());
                i += 1;
            }
        }
    }

    function.instructions = new_instrs;
}
