(module
  (import "env" "print_int" (func $print_int (param i32)))

  (memory (export "memory") 1)

  (func $test_basic_arithmetic (result i32)
    (local i32 i32 i32)
    i32.const 5
    local.set 0  ;; store to slot 0
    i32.const 6
    local.set 1  ;; store to slot 1
    local.get 0  ;; load from slot 0
    local.get 1  ;; load from slot 1
    i32.add
    local.set 2  ;; store to slot 2
    local.get 2  ;; load from slot 2
    call $print_int
    i32.const 0
    return
  )
  (export "test_basic_arithmetic" (func $test_basic_arithmetic))

  (func $test_precedence (result i32)
    (local i32 i32 i32)
    i32.const 5
    local.set 0  ;; store to slot 0
    i32.const 6
    local.set 1  ;; store to slot 1
    local.get 0  ;; load from slot 0
    local.get 1  ;; load from slot 1
    i32.const 3
    i32.mul
    i32.add
    local.set 2  ;; store to slot 2
    local.get 2  ;; load from slot 2
    call $print_int
    i32.const 0
    return
  )
  (export "test_precedence" (func $test_precedence))

  (func $test_multiple_ops (result i32)
    (local i32 i32 i32 i32)
    i32.const 10
    local.set 0  ;; store to slot 0
    i32.const 20
    local.set 1  ;; store to slot 1
    i32.const 30
    local.set 2  ;; store to slot 2
    local.get 0  ;; load from slot 0
    local.get 1  ;; load from slot 1
    local.get 2  ;; load from slot 2
    i32.mul
    i32.add
    i32.const 100
    i32.sub
    local.set 3  ;; store to slot 3
    local.get 3  ;; load from slot 3
    call $print_int
    i32.const 0
    return
  )
  (export "test_multiple_ops" (func $test_multiple_ops))

  (func $test_division (result i32)
    (local i32 i32 i32)
    i32.const 100
    local.set 0  ;; store to slot 0
    i32.const 10
    local.set 1  ;; store to slot 1
    local.get 0  ;; load from slot 0
    local.get 1  ;; load from slot 1
    i32.div_s
    local.set 2  ;; store to slot 2
    local.get 2  ;; load from slot 2
    call $print_int
    i32.const 0
    return
  )
  (export "test_division" (func $test_division))

  (func $main (result i32)
    local.get $test_basic_arithmetic
    local.get $test_precedence
    local.get $test_multiple_ops
    local.get $test_division
    i32.const 0
    return
  )
  (export "main" (func $main))

)
