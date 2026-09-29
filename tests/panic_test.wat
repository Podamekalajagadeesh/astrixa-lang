(module
  (import "env" "println_str" (func $println (param i32 i32)))
  (import "env" "panic" (func $panic (param i32 i32)))

  (memory (export "memory") 1)

  (data (i32.const 0) "Testing panic functionality...")
  (data (i32.const 30) "Fatal error occurred")

  (func $main (result i32)
    i32.const 0  ;; ptr to "Testing panic functionality..."
    i32.const 30  ;; len
    call $println
    i32.const 30  ;; ptr to "Fatal error occurred"
    i32.const 20  ;; len
    call $panic
    unreachable
  )
  (export "main" (func $main))

)
