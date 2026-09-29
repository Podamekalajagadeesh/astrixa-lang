(module
  (import "env" "print_int" (func $print_int (param i32)))

  (memory (export "memory") 1)

  (func $square (param i32) (result i32)
    local.get 0  ;; load from slot 0
    local.get 0  ;; load from slot 0
    i32.mul
    return
  )
  (export "square" (func $square))

  (func $main (result i32)
    (local i32 i32)
    i32.const 6
    local.set 1  ;; store to slot 1
    local.get 1  ;; load from slot 1
    local.get 1  ;; load from slot 1
    i32.mul
    local.set 0  ;; store to slot 0
    local.get 0  ;; load from slot 0
    call $print_int
    i32.const 0
    return
  )
  (export "main" (func $main))

)
