(module
  (import "env" "print_int" (func $print_int (param i32)))

  (memory (export "memory") 1)

  (func $count_to_five (result i32)
    (local i32)
    i32.const 0
    local.set 0  ;; store to slot 0
    block
    loop
    local.get 0  ;; load from slot 0
    i32.const 5
    i32.lt_s
    i32.eqz
    br_if 1
    local.get 0  ;; load from slot 0
    call $print_int
    local.get 0  ;; load from slot 0
    i32.const 1
    i32.add
    local.set 0  ;; store to slot 0
    br 0
    end
    end
    i32.const 0
    return
  )
  (export "count_to_five" (func $count_to_five))

  (func $sum_to_ten (result i32)
    (local i32 i32)
    i32.const 0
    local.set 0  ;; store to slot 0
    i32.const 1
    local.set 1  ;; store to slot 1
    block
    loop
    local.get 1  ;; load from slot 1
    i32.const 10
    i32.le_s
    i32.eqz
    br_if 1
    local.get 0  ;; load from slot 0
    local.get 1  ;; load from slot 1
    i32.add
    local.set 0  ;; store to slot 0
    local.get 1  ;; load from slot 1
    i32.const 1
    i32.add
    local.set 1  ;; store to slot 1
    br 0
    end
    end
    local.get 0  ;; load from slot 0
    call $print_int
    i32.const 0
    return
  )
  (export "sum_to_ten" (func $sum_to_ten))

  (func $countdown (result i32)
    (local i32)
    i32.const 5
    local.set 0  ;; store to slot 0
    block
    loop
    local.get 0  ;; load from slot 0
    i32.const 0
    i32.gt_s
    i32.eqz
    br_if 1
    local.get 0  ;; load from slot 0
    call $print_int
    local.get 0  ;; load from slot 0
    i32.const 1
    i32.sub
    local.set 0  ;; store to slot 0
    br 0
    end
    end
    i32.const 0
    call $print_int
    i32.const 0
    return
  )
  (export "countdown" (func $countdown))

  (func $nested_loops (result i32)
    (local i32 i32)
    i32.const 0
    local.set 0  ;; store to slot 0
    block
    loop
    local.get 0  ;; load from slot 0
    i32.const 3
    i32.lt_s
    i32.eqz
    br_if 1
    i32.const 0
    local.set 1  ;; store to slot 1
    block
    loop
    local.get 1  ;; load from slot 1
    i32.const 2
    i32.lt_s
    i32.eqz
    br_if 1
    local.get 0  ;; load from slot 0
    call $print_int
    local.get 1  ;; load from slot 1
    call $print_int
    local.get 1  ;; load from slot 1
    i32.const 1
    i32.add
    local.set 1  ;; store to slot 1
    br 0
    end
    end
    local.get 0  ;; load from slot 0
    i32.const 1
    i32.add
    local.set 0  ;; store to slot 0
    br 0
    end
    end
    i32.const 0
    return
  )
  (export "nested_loops" (func $nested_loops))

  (func $power_of_two (result i32)
    (local i32 i32)
    i32.const 1
    local.set 0  ;; store to slot 0
    i32.const 0
    local.set 1  ;; store to slot 1
    block
    loop
    local.get 1  ;; load from slot 1
    i32.const 4
    i32.lt_s
    i32.eqz
    br_if 1
    local.get 0  ;; load from slot 0
    i32.const 2
    i32.mul
    local.set 0  ;; store to slot 0
    local.get 1  ;; load from slot 1
    i32.const 1
    i32.add
    local.set 1  ;; store to slot 1
    br 0
    end
    end
    local.get 0  ;; load from slot 0
    call $print_int
    i32.const 0
    return
  )
  (export "power_of_two" (func $power_of_two))

  (func $main (result i32)
    i32.const 1
    call $print_int
    call $count_to_five
    i32.const 2
    call $print_int
    call $sum_to_ten
    i32.const 3
    call $print_int
    call $countdown
    i32.const 4
    call $print_int
    call $nested_loops
    i32.const 5
    call $print_int
    call $power_of_two
    i32.const 0
    return
  )
  (export "main" (func $main))

)
