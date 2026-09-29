(module
  (import "env" "print_int" (func $print_int (param i32)))

  (memory (export "memory") 1)

  (func $test_step49_math_add (param i32) (param i32) (result i32)
    local.get 0  ;; load from slot 0
    local.get 1  ;; load from slot 1
    i32.add
    return
  )
  (export "test_step49_math.add" (func $test_step49_math_add))

  (func $test_step49_math_mul (param i32) (param i32) (result i32)
    local.get 0  ;; load from slot 0
    local.get 1  ;; load from slot 1
    i32.mul
    return
  )
  (export "test_step49_math.mul" (func $test_step49_math_mul))

  (func $test_step49_math_square (param i32) (result i32)
    local.get 0  ;; load from slot 0
    local.get 0  ;; load from slot 0
    i32.mul
    return
  )
  (export "test_step49_math.square" (func $test_step49_math_square))

  (func $main (result i32)
    (local i32 i32 i32)
    i32.const 6
    i32.const 7
    local.set 2  ;; store to slot 2
    local.set 1  ;; store to slot 1
    local.get 1  ;; load from slot 1
    local.get 2  ;; load from slot 2
    i32.mul
    local.set 0  ;; store to slot 0
    local.get 0  ;; load from slot 0
    call $print_int
    local.get 0  ;; load from slot 0
    return
  )
  (export "main" (func $main))

)
