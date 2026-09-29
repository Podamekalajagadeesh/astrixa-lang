(module
  (import "env" "print_int" (func $print_int (param i32)))
  (import "env" "print_str" (func $print (param i32 i32)))

  (memory (export "memory") 1)

  (data (i32.const 0) "Hello")

  (func $test_basic_int (result i32)
    (local i32)
    i32.const 42
    local.set 0  ;; store to slot 0
    local.get 0  ;; load from slot 0
    call $print_int
    i32.const 0
    return
  )
  (export "test_basic_int" (func $test_basic_int))

  (func $test_multiple_vars (result i32)
    (local i32 i32 i32)
    i32.const 10
    local.set 0  ;; store to slot 0
    i32.const 20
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
  (export "test_multiple_vars" (func $test_multiple_vars))

  (func $test_string_var (result i32)
    (local i32)
    i32.const 0  ;; ptr to "Hello"
    i32.const 5  ;; len
    local.set 0  ;; store to slot 0
    local.get 0  ;; load from slot 0
    call $print
    i32.const 0
    return
  )
  (export "test_string_var" (func $test_string_var))

  (func $test_arithmetic_with_vars (result i32)
    (local i32 i32 i32 i32)
    i32.const 100
    local.set 0  ;; store to slot 0
    i32.const 50
    local.set 1  ;; store to slot 1
    local.get 0  ;; load from slot 0
    local.get 1  ;; load from slot 1
    i32.mul
    local.set 2  ;; store to slot 2
    local.get 0  ;; load from slot 0
    local.get 1  ;; load from slot 1
    i32.div_s
    local.set 3  ;; store to slot 3
    local.get 2  ;; load from slot 2
    call $print_int
    local.get 3  ;; load from slot 3
    call $print_int
    i32.const 0
    return
  )
  (export "test_arithmetic_with_vars" (func $test_arithmetic_with_vars))

)
