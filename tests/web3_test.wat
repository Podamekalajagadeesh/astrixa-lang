(module
  (import "env" "println_int" (func $println_int (param i32)))
  (import "env" "web3_wallet" (func $web3_wallet (result i32)))
  (import "env" "println_cstr" (func $println_cstr (param i32)))
  (import "env" "web3_balance" (func $web3_balance (param i32) (result i32)))
  (import "env" "println_str" (func $println (param i32 i32)))
  (import "env" "web3_keccak" (func $web3_keccak (param i32 i32) (result i32)))
  (import "env" "print_str" (func $print (param i32 i32)))
  (import "env" "web3_sign" (func $web3_sign (param i32 i32) (result i32)))

  (memory (export "memory") 1)

  (data (i32.const 0) "\f0\9f\8c\90 ASTRIXA Web3 Demo")
  (data (i32.const 22) "")
  (data (i32.const 22) "Test 1: Wallet")
  (data (i32.const 36) "Wallet: ")
  (data (i32.const 44) "Test 2: Keccak Hash")
  (data (i32.const 63) "Hello ASTRIXA")
  (data (i32.const 76) "Hash: ")
  (data (i32.const 82) "Test 3: Sign Message")
  (data (i32.const 102) "ASTRIXA is Web3-native")
  (data (i32.const 124) "Signature: ")
  (data (i32.const 135) "Test 4: Balance")
  (data (i32.const 150) "Balance: ")
  (data (i32.const 159) " wei")
  (data (i32.const 163) "\e2\9c\85 Web3 features working!")

  (func $main (result i32)
    (local i32 i32 i32 i32 i32 i32)
    i32.const 0  ;; ptr to "🌐 ASTRIXA Web3 Demo"
    i32.const 22  ;; len
    call $println
    i32.const 22  ;; ptr to ""
    i32.const 0  ;; len
    call $println
    i32.const 22  ;; ptr to "Test 1: Wallet"
    i32.const 14  ;; len
    call $println
    call $web3_wallet
    local.set 0  ;; store to slot 0
    i32.const 36  ;; ptr to "Wallet: "
    i32.const 8  ;; len
    call $print
    local.get 0  ;; load from slot 0
    call $println_cstr
    i32.const 22  ;; ptr to ""
    i32.const 0  ;; len
    call $println
    i32.const 44  ;; ptr to "Test 2: Keccak Hash"
    i32.const 19  ;; len
    call $println
    i32.const 63  ;; ptr to "Hello ASTRIXA"
    i32.const 13  ;; len
    local.set 1  ;; store to slot 1
    local.get 1  ;; load from slot 1
    call $web3_keccak
    local.set 2  ;; store to slot 2
    i32.const 76  ;; ptr to "Hash: "
    i32.const 6  ;; len
    call $print
    local.get 2  ;; load from slot 2
    call $println_cstr
    i32.const 22  ;; ptr to ""
    i32.const 0  ;; len
    call $println
    i32.const 82  ;; ptr to "Test 3: Sign Message"
    i32.const 20  ;; len
    call $println
    i32.const 102  ;; ptr to "ASTRIXA is Web3-native"
    i32.const 22  ;; len
    local.set 3  ;; store to slot 3
    local.get 3  ;; load from slot 3
    call $web3_sign
    local.set 4  ;; store to slot 4
    i32.const 124  ;; ptr to "Signature: "
    i32.const 11  ;; len
    call $print
    local.get 4  ;; load from slot 4
    call $println_cstr
    i32.const 22  ;; ptr to ""
    i32.const 0  ;; len
    call $println
    i32.const 135  ;; ptr to "Test 4: Balance"
    i32.const 15  ;; len
    call $println
    local.get 0  ;; load from slot 0
    call $web3_balance
    local.set 5  ;; store to slot 5
    i32.const 150  ;; ptr to "Balance: "
    i32.const 9  ;; len
    call $print
    local.get 5  ;; load from slot 5
    call $println_int
    i32.const 159  ;; ptr to " wei"
    i32.const 4  ;; len
    call $println
    i32.const 22  ;; ptr to ""
    i32.const 0  ;; len
    call $println
    i32.const 163  ;; ptr to "✅ Web3 features working!"
    i32.const 26  ;; len
    call $println
    i32.const 0
    return
  )
  (export "main" (func $main))

)
