(module
  (import "env" "println_str" (func $println (param i32 i32)))
  (import "env" "time" (func $time (result i32)))
  (import "env" "println_int" (func $println_int (param i32)))

  (memory (export "memory") 1)

  (data (i32.const 0) "=== TIME STDLIB TEST ===")
  (data (i32.const 24) "Current Unix timestamp (ms):")
  (data (i32.const 52) "Getting timestamp again:")
  (data (i32.const 76) "Time elapsed check:")
  (data (i32.const 95) "Time difference (should be small):")
  (data (i32.const 129) "=== TIME TEST COMPLETE ===")

  (func $main (result i32)
    (local i32 i32)
    i32.const 0  ;; ptr to "=== TIME STDLIB TEST ==="
    i32.const 24  ;; len
    call $println
    i32.const 24  ;; ptr to "Current Unix timestamp (ms):"
    i32.const 28  ;; len
    call $println
    call $time
    call $println_int
    i32.const 52  ;; ptr to "Getting timestamp again:"
    i32.const 24  ;; len
    call $println
    call $time
    call $println_int
    i32.const 76  ;; ptr to "Time elapsed check:"
    i32.const 19  ;; len
    call $println
    call $time
    local.set 0  ;; store to slot 0
    call $time
    local.set 1  ;; store to slot 1
    i32.const 95  ;; ptr to "Time difference (should be small):"
    i32.const 34  ;; len
    call $println
    local.get 1  ;; load from slot 1
    local.get 0  ;; load from slot 0
    i32.sub
    call $println_int
    i32.const 129  ;; ptr to "=== TIME TEST COMPLETE ==="
    i32.const 26  ;; len
    call $println
    i32.const 0
    return
  )
  (export "main" (func $main))

)
