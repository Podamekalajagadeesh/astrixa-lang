(module
  (import "env" "panic" (func $panic (param i32 i32)))
  (import "env" "println_int" (func $println_int (param i32)))
  (import "env" "println_str" (func $println (param i32 i32)))

  (memory (export "memory") 1)

  (data (i32.const 0) "Division by zero is not allowed")
  (data (i32.const 31) "Testing conditional panic...")
  (data (i32.const 59) "10 / 2 = ")
  (data (i32.const 68) "This should never print")

  (func $divide (param i32) (param i32) (result i32)
    local.get 1  ;; load from slot 1
    i32.const 0
    i32.eq
    if
    i32.const 0  ;; ptr to "Division by zero is not allowed"
    i32.const 31  ;; len
    call $panic
    unreachable
    end
    local.get 0  ;; load from slot 0
    local.get 1  ;; load from slot 1
    i32.div_s
    return
  )
  (export "divide" (func $divide))

  (func $main (result i32)
    (local i32 i32)
    i32.const 31  ;; ptr to "Testing conditional panic..."
    i32.const 28  ;; len
    call $println
    i32.const 10
    i32.const 2
    call $divide
    local.set 0  ;; store to slot 0
    i32.const 59  ;; ptr to "10 / 2 = "
    i32.const 9  ;; len
    call $println
    local.get 0  ;; load from slot 0
    call $println_int
    i32.const 10
    i32.const 0
    call $divide
    local.set 1  ;; store to slot 1
    i32.const 68  ;; ptr to "This should never print"
    i32.const 23  ;; len
    call $println
    i32.const 0
    return
  )
  (export "main" (func $main))

)
