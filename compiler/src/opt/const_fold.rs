use crate::ir::IRInstr;

fn as_i32(v: i64) -> Option<i32> {
    i32::try_from(v).ok()
}

fn folded_i32(v: i32) -> IRInstr {
    IRInstr::LoadConstInt(i64::from(v))
}

/// Fold constant arithmetic and comparison patterns inside a linear IR stream.
///
/// Semantics match ASTRIXA Int (signed i32, WASM-backed):
/// - add/sub/mul wrap in two's-complement i32
/// - div/rem trap on division by zero; div traps on i32::MIN / -1
/// - rem is signed and i32::MIN % -1 == 0 (WASM behavior)
/// - comparisons are signed i32
///
/// Out-of-i32 constants are not folded (they are invalid Int values).
pub fn const_fold(ir: &mut Vec<IRInstr>) {
    let mut i = 0;
    while i + 2 < ir.len() {
        let replaced = match (&ir[i], &ir[i + 1], &ir[i + 2]) {
            // Exact lowering pattern for source literal `-2147483648`:
            // `0 - 2147483648` (magnitude is one above i32::MAX in IR).
            (IRInstr::LoadConstInt(0), IRInstr::LoadConstInt(n), IRInstr::Sub)
                if *n == (i32::MAX as i64 + 1) =>
            {
                Some(folded_i32(i32::MIN))
            }
            (IRInstr::LoadConstInt(a), IRInstr::LoadConstInt(b), IRInstr::Add) => {
                match (as_i32(*a), as_i32(*b)) {
                    (Some(a), Some(b)) => Some(folded_i32(a.wrapping_add(b))),
                    _ => None,
                }
            }
            (IRInstr::LoadConstInt(a), IRInstr::LoadConstInt(b), IRInstr::Sub) => {
                match (as_i32(*a), as_i32(*b)) {
                    (Some(a), Some(b)) => Some(folded_i32(a.wrapping_sub(b))),
                    _ => None,
                }
            }
            (IRInstr::LoadConstInt(a), IRInstr::LoadConstInt(b), IRInstr::Mul) => {
                match (as_i32(*a), as_i32(*b)) {
                    (Some(a), Some(b)) => Some(folded_i32(a.wrapping_mul(b))),
                    _ => None,
                }
            }
            (IRInstr::LoadConstInt(a), IRInstr::LoadConstInt(b), IRInstr::Div) => {
                match (as_i32(*a), as_i32(*b)) {
                    (Some(_), Some(0)) => None,
                    (Some(a), Some(b)) if a == i32::MIN && b == -1 => None,
                    (Some(a), Some(b)) => Some(folded_i32(a / b)),
                    _ => None,
                }
            }
            (IRInstr::LoadConstInt(a), IRInstr::LoadConstInt(b), IRInstr::Mod) => {
                match (as_i32(*a), as_i32(*b)) {
                    (Some(_), Some(0)) => None,
                    (Some(a), Some(b)) if a == i32::MIN && b == -1 => Some(folded_i32(0)),
                    (Some(a), Some(b)) => Some(folded_i32(a % b)),
                    _ => None,
                }
            }
            (IRInstr::LoadConstInt(a), IRInstr::LoadConstInt(b), IRInstr::Eq) => {
                match (as_i32(*a), as_i32(*b)) {
                    (Some(a), Some(b)) => Some(folded_i32(if a == b { 1 } else { 0 })),
                    _ => None,
                }
            }
            (IRInstr::LoadConstInt(a), IRInstr::LoadConstInt(b), IRInstr::Ne) => {
                match (as_i32(*a), as_i32(*b)) {
                    (Some(a), Some(b)) => Some(folded_i32(if a != b { 1 } else { 0 })),
                    _ => None,
                }
            }
            (IRInstr::LoadConstInt(a), IRInstr::LoadConstInt(b), IRInstr::Lt) => {
                match (as_i32(*a), as_i32(*b)) {
                    (Some(a), Some(b)) => Some(folded_i32(if a < b { 1 } else { 0 })),
                    _ => None,
                }
            }
            (IRInstr::LoadConstInt(a), IRInstr::LoadConstInt(b), IRInstr::Le) => {
                match (as_i32(*a), as_i32(*b)) {
                    (Some(a), Some(b)) => Some(folded_i32(if a <= b { 1 } else { 0 })),
                    _ => None,
                }
            }
            (IRInstr::LoadConstInt(a), IRInstr::LoadConstInt(b), IRInstr::Gt) => {
                match (as_i32(*a), as_i32(*b)) {
                    (Some(a), Some(b)) => Some(folded_i32(if a > b { 1 } else { 0 })),
                    _ => None,
                }
            }
            (IRInstr::LoadConstInt(a), IRInstr::LoadConstInt(b), IRInstr::Ge) => {
                match (as_i32(*a), as_i32(*b)) {
                    (Some(a), Some(b)) => Some(folded_i32(if a >= b { 1 } else { 0 })),
                    _ => None,
                }
            }
            _ => None,
        };

        if let Some(replacement) = replaced {
            ir.splice(i..i + 3, [replacement]);
        } else {
            i += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fold(instrs: Vec<IRInstr>) -> Vec<IRInstr> {
        let mut ir = instrs;
        const_fold(&mut ir);
        ir
    }

    #[test]
    fn wraps_addition() {
        let ir = fold(vec![
            IRInstr::LoadConstInt(2147483647),
            IRInstr::LoadConstInt(1),
            IRInstr::Add,
        ]);
        assert_eq!(ir, vec![IRInstr::LoadConstInt(-2147483648)]);
    }

    #[test]
    fn wraps_subtraction() {
        let ir = fold(vec![
            IRInstr::LoadConstInt(-2147483648),
            IRInstr::LoadConstInt(1),
            IRInstr::Sub,
        ]);
        assert_eq!(ir, vec![IRInstr::LoadConstInt(2147483647)]);
    }

    #[test]
    fn wraps_multiplication() {
        let ir = fold(vec![
            IRInstr::LoadConstInt(1073741824),
            IRInstr::LoadConstInt(2),
            IRInstr::Mul,
        ]);
        assert_eq!(ir, vec![IRInstr::LoadConstInt(-2147483648)]);
    }

    #[test]
    fn does_not_fold_div_by_zero() {
        let ir = fold(vec![
            IRInstr::LoadConstInt(1),
            IRInstr::LoadConstInt(0),
            IRInstr::Div,
        ]);
        assert_eq!(
            ir,
            vec![
                IRInstr::LoadConstInt(1),
                IRInstr::LoadConstInt(0),
                IRInstr::Div
            ]
        );
    }

    #[test]
    fn does_not_fold_int_min_div_neg_one() {
        let ir = fold(vec![
            IRInstr::LoadConstInt(-2147483648),
            IRInstr::LoadConstInt(-1),
            IRInstr::Div,
        ]);
        assert_eq!(
            ir,
            vec![
                IRInstr::LoadConstInt(-2147483648),
                IRInstr::LoadConstInt(-1),
                IRInstr::Div
            ]
        );
    }

    #[test]
    fn folds_int_min_rem_neg_one_to_zero() {
        let ir = fold(vec![
            IRInstr::LoadConstInt(-2147483648),
            IRInstr::LoadConstInt(-1),
            IRInstr::Mod,
        ]);
        assert_eq!(ir, vec![IRInstr::LoadConstInt(0)]);
    }

    #[test]
    fn folds_signed_div_and_rem() {
        let div = fold(vec![
            IRInstr::LoadConstInt(-5),
            IRInstr::LoadConstInt(2),
            IRInstr::Div,
        ]);
        let rem = fold(vec![
            IRInstr::LoadConstInt(-5),
            IRInstr::LoadConstInt(2),
            IRInstr::Mod,
        ]);
        assert_eq!(div, vec![IRInstr::LoadConstInt(-2)]);
        assert_eq!(rem, vec![IRInstr::LoadConstInt(-1)]);
    }

    #[test]
    fn folds_signed_comparisons() {
        let lt = fold(vec![
            IRInstr::LoadConstInt(-1),
            IRInstr::LoadConstInt(0),
            IRInstr::Lt,
        ]);
        let gt = fold(vec![
            IRInstr::LoadConstInt(-2147483648),
            IRInstr::LoadConstInt(0),
            IRInstr::Gt,
        ]);
        assert_eq!(lt, vec![IRInstr::LoadConstInt(1)]);
        assert_eq!(gt, vec![IRInstr::LoadConstInt(0)]);
    }

    #[test]
    fn does_not_fold_out_of_i32_constants() {
        let ir = fold(vec![
            IRInstr::LoadConstInt(i64::from(i32::MAX) + 1),
            IRInstr::LoadConstInt(1),
            IRInstr::Add,
        ]);
        assert_eq!(
            ir,
            vec![
                IRInstr::LoadConstInt(i64::from(i32::MAX) + 1),
                IRInstr::LoadConstInt(1),
                IRInstr::Add
            ]
        );
    }

    #[test]
    fn folds_only_i32_min_negation_lowering_pattern() {
        let ir = fold(vec![
            IRInstr::LoadConstInt(0),
            IRInstr::LoadConstInt(i64::from(i32::MAX) + 1),
            IRInstr::Sub,
        ]);
        assert_eq!(ir, vec![IRInstr::LoadConstInt(i64::from(i32::MIN))]);
    }
}
