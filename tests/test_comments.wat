(module
  (import "env" "println_int" (func $println_int (param i32)))

  (memory (export "memory") 1)

  (func $main (result i32)
    (local i32)
    i32.const 42
    local.set 0  ;; store to slot 0
    local.get 0  ;; load from slot 0
    call $println_int
    i32.const 0
    return
  )
  (export "main" (func $main))

)
