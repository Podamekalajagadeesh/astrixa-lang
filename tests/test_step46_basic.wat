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

  (func $main (result i32)
    (local i32 i32 i32)
    i32.const 10
    i32.const 20
    local.set 2  ;; store to slot 2
    local.set 1  ;; store to slot 1
    local.get 1  ;; load from slot 1
    local.get 2  ;; load from slot 2
    i32.add
    local.set 0  ;; store to slot 0
    local.get 0  ;; load from slot 0
    call $print_int
    i32.const 0
    return
  )
  (export "main" (func $main))

)
