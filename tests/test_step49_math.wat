(module
  (memory (export "memory") 1)

  (func $add (param i32) (param i32) (result i32)
    local.get 0  ;; load from slot 0
    local.get 1  ;; load from slot 1
    i32.add
    return
  )
  (export "add" (func $add))

  (func $mul (param i32) (param i32) (result i32)
    local.get 0  ;; load from slot 0
    local.get 1  ;; load from slot 1
    i32.mul
    return
  )
  (export "mul" (func $mul))

  (func $square (param i32) (result i32)
    local.get 0  ;; load from slot 0
    local.get 0  ;; load from slot 0
    i32.mul
    return
  )
  (export "square" (func $square))

)
