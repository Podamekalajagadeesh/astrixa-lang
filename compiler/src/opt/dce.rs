use crate::ir::IRInstr;

/// Truncate instructions that are unreachable after an early exit.
///
/// A `return` or `panic` only makes the rest of the function unreachable when
/// it sits at the top level. Nested inside an `if`/`block`/`loop` it merely
/// leaves the innermost construct, and other paths still fall through to the
/// code that follows. Truncating there would delete the construct's closing
/// `end` along with any live code, producing a module that does not validate.
pub fn dead_code_elim(ir: &mut Vec<IRInstr>) {
    let mut depth: i32 = 0;

    for (pos, instr) in ir.iter().enumerate() {
        match instr {
            IRInstr::BlockStart | IRInstr::IfStart | IRInstr::LoopStart => {
                depth += 1;
            }
            IRInstr::BlockEnd | IRInstr::IfEnd | IRInstr::LoopEnd => {
                depth -= 1;
            }
            IRInstr::Return | IRInstr::Panic if depth <= 0 => {
                ir.truncate(pos + 1);
                return;
            }
            _ => {}
        }
    }
}
