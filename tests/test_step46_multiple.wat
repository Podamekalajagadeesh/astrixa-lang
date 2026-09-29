(module
  (import "env" "print_int" (func $print_int (param i32)))

  (memory (export "memory") 1)

  (func $add (param i32) (param i32) (result i32)
    local.get 0  ;; load from slot 0
    local.get 1  ;; load from slot 1
    i32.add
    return
  )
  (export "add" (func $add))

  (func $multiply (param i32) (param i32) (result i32)
    local.get 0  ;; load from slot 0
    local.get 1  ;; load from slot 1
    i32.mul
    return
  )
  (export "multiply" (func $multiply))

  (func $calculate (param i32) (param i32) (result i32)
    (local i32 i32 i32 i32 i32 i32)
    local.get 0  ;; load from slot 0
    local.get 1  ;; load from slot 1
    local.set 5  ;; store to slot 5
    local.set 4  ;; store to slot 4
    local.get 4  ;; load from slot 4
    local.get 5  ;; load from slot 5
    i32.add
    local.set 2  ;; store to slot 2
    local.get 0  ;; load from slot 0
    local.get 1  ;; load from slot 1
    local.set 7  ;; store to slot 7
    local.set 6  ;; store to slot 6
    local.get 6  ;; load from slot 6
    local.get 7  ;; load from slot 7
    i32.mul
    local.set 3  ;; store to slot 3
    local.get 2  ;; load from slot 2
    local.get 3  ;; load from slot 3
    i32.add
    return
  )
  (export "calculate" (func $calculate))

  (func $main (result i32)
    (local i32)
    i32.const 5
    i32.const 3
    call $calculate
    local.set 0  ;; store to slot 0
    local.get 0  ;; load from slot 0
    call $print_int
    i32.const 0
    return
  )
  (export "main" (func $main))

)
