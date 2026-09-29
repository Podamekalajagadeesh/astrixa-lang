(module
  (memory (export "memory") 1)

  (func $add (param i32) (param i32) (result i32)
    local.get 0  ;; load from slot 0
    local.get 1  ;; load from slot 1
    i32.add
    return
  )
  (export "add" (func $add))

  (func $subtract (param i32) (param i32) (result i32)
    local.get 0  ;; load from slot 0
    local.get 1  ;; load from slot 1
    i32.sub
    return
  )
  (export "subtract" (func $subtract))

  (func $multiply (param i32) (param i32) (result i32)
    local.get 0  ;; load from slot 0
    local.get 1  ;; load from slot 1
    i32.mul
    return
  )
  (export "multiply" (func $multiply))

  (func $divide (param i32) (param i32) (result i32)
    local.get 1  ;; load from slot 1
    i32.const 0
    i32.eq
    if
    i32.const 0
    return
    end
    local.get 0  ;; load from slot 0
    local.get 1  ;; load from slot 1
    i32.div_s
    return
  )
  (export "divide" (func $divide))

  (func $power (param i32) (param i32) (result i32)
    (local i32 i32)
    i32.const 1
    local.set 2  ;; store to slot 2
    i32.const 0
    local.set 3  ;; store to slot 3
    block
    loop
    local.get 3  ;; load from slot 3
    local.get 1  ;; load from slot 1
    i32.lt_s
    i32.eqz
    br_if 1
    local.get 2  ;; load from slot 2
    local.get 0  ;; load from slot 0
    i32.mul
    local.set 2  ;; store to slot 2
    local.get 3  ;; load from slot 3
    i32.const 1
    i32.add
    local.set 3  ;; store to slot 3
    br 0
    end
    end
    local.get 2  ;; load from slot 2
    return
  )
  (export "power" (func $power))

)
