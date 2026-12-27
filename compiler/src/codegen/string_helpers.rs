//! Internal WASM helpers for the `string.*` utility builtins.
//!
//! Strings in ASTRIXA are NUL-terminated UTF-8 buffers represented by one `i32`
//! pointer (RFC 0009). These helpers run entirely inside the module so the
//! string utilities need no new host imports: the compiler lowers each source
//! call to a typed `IRInstr::Call` against one of the helper names below, and
//! this module appends the matching WAT function definitions before the final
//! module close.

use crate::ir::{IRInstr, IRModule};

pub const STR_CONTAINS_HELPER: &str = "__astrixa$internal$str_contains";
pub const STR_STARTS_WITH_HELPER: &str = "__astrixa$internal$str_starts_with";
pub const STR_ENDS_WITH_HELPER: &str = "__astrixa$internal$str_ends_with";
pub const STR_TRIM_HELPER: &str = "__astrixa$internal$str_trim";

pub const STRING_HELPER_NAMES: &[&str] = &[
    STR_CONTAINS_HELPER,
    STR_STARTS_WITH_HELPER,
    STR_ENDS_WITH_HELPER,
    STR_TRIM_HELPER,
];

/// Whether an IR call targets one of the internal string utility helpers.
pub fn is_string_helper_name(name: &str) -> bool {
    STRING_HELPER_NAMES.contains(&name)
}

/// Whether `module` contains any lowered call to a string utility helper.
pub fn uses_string_helpers(module: &IRModule) -> bool {
    module.functions.iter().any(|function| {
        function.instructions.iter().any(|instruction| {
            matches!(instruction, IRInstr::Call { name, .. } if is_string_helper_name(name))
        })
    })
}

/// Append the internal string helper definitions to a generated WAT module.
///
/// Byte scanning is used for UTF-8 safety: NUL never appears inside a multi-byte
/// sequence, so matching on bytes never splits a UTF-8 scalar value. `trim`
/// strips ASCII whitespace only (HT, LF, VT, FF, CR, and space), matching the
/// documented contract.
pub fn inject_string_helpers(mut wat: String, module: &IRModule) -> String {
    if !uses_string_helpers(module) || has_string_helper_definitions(&wat) {
        return wat;
    }

    if let Some(close) = wat.rfind(")\n") {
        wat.insert_str(close, WAT_STRING_HELPERS);
    }
    wat
}

/// Whether the WAT already contains an actual declaration of the helper group.
///
/// A string literal containing the declaration text is escaped onto a data
/// segment line, never a line starting with `(func`, so this cannot be spoofed
/// by program data.
fn has_string_helper_definitions(wat: &str) -> bool {
    wat.lines().any(|line| {
        line.trim_start()
            .starts_with("(func $__astrixa$internal$str_measure ")
    })
}

const WAT_STRING_HELPERS: &str = r#"  ;; Internal string utilities. Strings are NUL-terminated UTF-8; byte operations
  ;; are UTF-8 safe because NUL and ASCII whitespace bytes never occur inside a
  ;; multi-byte UTF-8 sequence.
  (func $__astrixa$internal$str_measure (param $ptr i32) (result i32)
    (local $length i32)
    (block $done
      (loop $scan
        local.get $ptr
        i32.const 16
        i32.shr_u
        memory.size
        i32.ge_u
        if
          unreachable
        end
        local.get $ptr
        i32.load8_u
        i32.eqz
        br_if $done
        local.get $length
        i32.const 2147483643
        i32.ge_u
        if
          unreachable
        end
        local.get $ptr
        i32.const -1
        i32.eq
        if
          unreachable
        end
        local.get $length
        i32.const 1
        i32.add
        local.set $length
        local.get $ptr
        i32.const 1
        i32.add
        local.set $ptr
        br $scan
      )
    )
    local.get $length
  )

  (func $__astrixa$internal$str_is_ascii_space (param $byte i32) (result i32)
    local.get $byte
    i32.const 32
    i32.eq
    local.get $byte
    i32.const 9
    i32.ge_u
    local.get $byte
    i32.const 13
    i32.le_u
    i32.and
    i32.or
  )

  (func $__astrixa$internal$str_contains (param $haystack i32) (param $needle i32) (result i32)
    (local $hay_len i32)
    (local $needle_len i32)
    (local $limit i32)
    (local $i i32)
    (local $j i32)
    local.get $haystack
    call $__astrixa$internal$str_measure
    local.set $hay_len
    local.get $needle
    call $__astrixa$internal$str_measure
    local.set $needle_len
    local.get $needle_len
    i32.eqz
    if
      i32.const 1
      return
    end
    local.get $needle_len
    local.get $hay_len
    i32.gt_u
    if
      i32.const 0
      return
    end
    local.get $hay_len
    local.get $needle_len
    i32.sub
    local.set $limit
    i32.const 0
    local.set $i
    (block $not_found
      (loop $outer
        local.get $i
        local.get $limit
        i32.gt_u
        br_if $not_found
        i32.const 0
        local.set $j
        (block $mismatch
          (loop $inner
            local.get $j
            local.get $needle_len
            i32.ge_u
            if
              i32.const 1
              return
            end
            local.get $haystack
            local.get $i
            i32.add
            local.get $j
            i32.add
            i32.load8_u
            local.get $needle
            local.get $j
            i32.add
            i32.load8_u
            i32.ne
            br_if $mismatch
            local.get $j
            i32.const 1
            i32.add
            local.set $j
            br $inner
          )
        )
        local.get $i
        i32.const 1
        i32.add
        local.set $i
        br $outer
      )
    )
    i32.const 0
  )

  (func $__astrixa$internal$str_starts_with (param $text i32) (param $prefix i32) (result i32)
    (local $text_len i32)
    (local $prefix_len i32)
    (local $i i32)
    local.get $text
    call $__astrixa$internal$str_measure
    local.set $text_len
    local.get $prefix
    call $__astrixa$internal$str_measure
    local.set $prefix_len
    local.get $prefix_len
    local.get $text_len
    i32.gt_u
    if
      i32.const 0
      return
    end
    i32.const 0
    local.set $i
    (block $done
      (loop $compare
        local.get $i
        local.get $prefix_len
        i32.ge_u
        br_if $done
        local.get $text
        local.get $i
        i32.add
        i32.load8_u
        local.get $prefix
        local.get $i
        i32.add
        i32.load8_u
        i32.ne
        if
          i32.const 0
          return
        end
        local.get $i
        i32.const 1
        i32.add
        local.set $i
        br $compare
      )
    )
    i32.const 1
  )

  (func $__astrixa$internal$str_ends_with (param $text i32) (param $suffix i32) (result i32)
    (local $text_len i32)
    (local $suffix_len i32)
    (local $start i32)
    (local $i i32)
    local.get $text
    call $__astrixa$internal$str_measure
    local.set $text_len
    local.get $suffix
    call $__astrixa$internal$str_measure
    local.set $suffix_len
    local.get $suffix_len
    local.get $text_len
    i32.gt_u
    if
      i32.const 0
      return
    end
    local.get $text_len
    local.get $suffix_len
    i32.sub
    local.set $start
    i32.const 0
    local.set $i
    (block $done
      (loop $compare
        local.get $i
        local.get $suffix_len
        i32.ge_u
        br_if $done
        local.get $text
        local.get $start
        i32.add
        local.get $i
        i32.add
        i32.load8_u
        local.get $suffix
        local.get $i
        i32.add
        i32.load8_u
        i32.ne
        if
          i32.const 0
          return
        end
        local.get $i
        i32.const 1
        i32.add
        local.set $i
        br $compare
      )
    )
    i32.const 1
  )

  (func $__astrixa$internal$str_trim (param $text i32) (result i32)
    (local $len i32)
    (local $start i32)
    (local $end i32)
    (local $trimmed i32)
    (local $dest i32)
    (local $i i32)
    local.get $text
    call $__astrixa$internal$str_measure
    local.set $len
    i32.const 0
    local.set $start
    (block $start_done
      (loop $trim_start
        local.get $start
        local.get $len
        i32.ge_u
        br_if $start_done
        local.get $text
        local.get $start
        i32.add
        i32.load8_u
        call $__astrixa$internal$str_is_ascii_space
        i32.eqz
        br_if $start_done
        local.get $start
        i32.const 1
        i32.add
        local.set $start
        br $trim_start
      )
    )
    local.get $len
    local.set $end
    (block $end_done
      (loop $trim_end
        local.get $end
        local.get $start
        i32.le_u
        br_if $end_done
        local.get $text
        local.get $end
        i32.const 1
        i32.sub
        i32.add
        i32.load8_u
        call $__astrixa$internal$str_is_ascii_space
        i32.eqz
        br_if $end_done
        local.get $end
        i32.const 1
        i32.sub
        local.set $end
        br $trim_end
      )
    )
    local.get $end
    local.get $start
    i32.sub
    local.set $trimmed
    local.get $trimmed
    i32.const 2147483643
    i32.ge_u
    if
      unreachable
    end
    local.get $trimmed
    i32.const 1
    i32.add
    call $__alloc
    local.set $dest
    i32.const 0
    local.set $i
    (block $copy_done
      (loop $copy
        local.get $i
        local.get $trimmed
        i32.ge_u
        br_if $copy_done
        local.get $dest
        local.get $i
        i32.add
        local.get $text
        local.get $start
        i32.add
        local.get $i
        i32.add
        i32.load8_u
        i32.store8
        local.get $i
        i32.const 1
        i32.add
        local.set $i
        br $copy
      )
    )
    local.get $dest
    local.get $trimmed
    i32.add
    i32.const 0
    i32.store8
    local.get $dest
  )

"#;
