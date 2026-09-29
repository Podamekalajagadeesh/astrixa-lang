(module
  (import "env" "print_str" (func $print (param i32 i32)))

  (memory (export "memory") 1)

  (data (i32.const 0) "Hello ASTRIXA")

  (func $main (result i32)
    i32.const 0  ;; ptr to "Hello ASTRIXA"
    i32.const 13  ;; len
    call $print
    i32.const 0
    return
  )
  (export "main" (func $main))

)
