(module
  (import "env" "println_int" (func $println_int (param i32)))

  (memory (export "memory") 1)

  (func $main (result i32)
    (local i32 i32 i32 i32)
    i32.const 10
    local.set 0  ;; store to slot 0
    i32.const 3
    local.set 1  ;; store to slot 1
    local.get 0  ;; load from slot 0
    local.get 1  ;; load from slot 1
    i32.rem_s
    local.set 2  ;; store to slot 2
    local.get 2  ;; load from slot 2
    call $println_int
    i32.const 0
    local.set 3  ;; store to slot 3
    local.get 3  ;; load from slot 3
    call $println_int
    i32.const 0
    return
  )
  (export "main" (func $main))

)
