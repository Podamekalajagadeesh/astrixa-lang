(module
  (import "env" "print_str" (func $print (param i32 i32)))

  (memory (export "memory") 1)

  (data (i32.const 0) "X is greater")
  (data (i32.const 12) "Y is greater or equal")
  (data (i32.const 33) "A is greater than 10")
  (data (i32.const 53) "X is positive and less than Y")
  (data (i32.const 82) "A equals 10")
  (data (i32.const 93) "A not equal B")
  (data (i32.const 106) "A greater or equal B")

  (func $test_simple_if (result i32)
    (local i32 i32)
    i32.const 8
    local.set 0  ;; store to slot 0
    i32.const 10
    local.set 1  ;; store to slot 1
    local.get 0  ;; load from slot 0
    local.get 1  ;; load from slot 1
    i32.gt_s
    if
    i32.const 0  ;; ptr to "X is greater"
    i32.const 12  ;; len
    call $print
    else
    i32.const 12  ;; ptr to "Y is greater or equal"
    i32.const 21  ;; len
    call $print
    end
    i32.const 0
    return
  )
  (export "test_simple_if" (func $test_simple_if))

  (func $test_if_without_else (result i32)
    (local i32)
    i32.const 15
    local.set 0  ;; store to slot 0
    local.get 0  ;; load from slot 0
    i32.const 10
    i32.gt_s
    if
    i32.const 33  ;; ptr to "A is greater than 10"
    i32.const 20  ;; len
    call $print
    end
    i32.const 0
    return
  )
  (export "test_if_without_else" (func $test_if_without_else))

  (func $test_nested_if (result i32)
    (local i32 i32)
    i32.const 5
    local.set 0  ;; store to slot 0
    i32.const 10
    local.set 1  ;; store to slot 1
    local.get 0  ;; load from slot 0
    local.get 1  ;; load from slot 1
    i32.lt_s
    if
    local.get 0  ;; load from slot 0
    i32.const 0
    i32.gt_s
    if
    i32.const 53  ;; ptr to "X is positive and less than Y"
    i32.const 29  ;; len
    call $print
    end
    end
    i32.const 0
    return
  )
  (export "test_nested_if" (func $test_nested_if))

  (func $test_comparison_operators (result i32)
    (local i32 i32)
    i32.const 10
    local.set 0  ;; store to slot 0
    i32.const 5
    local.set 1  ;; store to slot 1
    local.get 0  ;; load from slot 0
    i32.const 10
    i32.eq
    if
    i32.const 82  ;; ptr to "A equals 10"
    i32.const 11  ;; len
    call $print
    end
    local.get 0  ;; load from slot 0
    local.get 1  ;; load from slot 1
    i32.ne
    if
    i32.const 93  ;; ptr to "A not equal B"
    i32.const 13  ;; len
    call $print
    end
    local.get 0  ;; load from slot 0
    local.get 1  ;; load from slot 1
    i32.ge_s
    if
    i32.const 106  ;; ptr to "A greater or equal B"
    i32.const 20  ;; len
    call $print
    end
    i32.const 0
    return
  )
  (export "test_comparison_operators" (func $test_comparison_operators))

  (func $main (result i32)
    local.get $test_simple_if
    local.get $test_if_without_else
    local.get $test_nested_if
    local.get $test_comparison_operators
    i32.const 0
    return
  )
  (export "main" (func $main))

)
