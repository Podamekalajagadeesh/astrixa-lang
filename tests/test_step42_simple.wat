(module
  (import "env" "print_int" (func $print_int (param i32)))

  (memory (export "memory") 1)

  (func $main (result i32)
    (local i32)
    i32.const 10
    local.set 0  ;; store to slot 0
    local.get 0  ;; load from slot 0
    call $print_int
    i32.const 0
    return
  )
  (export "main" (func $main))

)
