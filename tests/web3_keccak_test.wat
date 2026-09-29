(module
  (import "env" "println_cstr" (func $println_cstr (param i32)))
  (import "env" "web3_keccak" (func $web3_keccak (param i32 i32) (result i32)))

  (memory (export "memory") 1)

  (data (i32.const 0) "ASTRIXA")

  (func $main (result i32)
    (local i32)
    i32.const 0  ;; ptr to "ASTRIXA"
    i32.const 7  ;; len
    call $web3_keccak
    local.set 0  ;; store to slot 0
    local.get 0  ;; load from slot 0
    call $println_cstr
    i32.const 0
    return
  )
  (export "main" (func $main))

)
