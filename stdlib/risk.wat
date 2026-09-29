(module
  (memory (export "memory") 1)

  (func $penalise (param i32) (param i32) (result i32)
    local.get 0  ;; load from slot 0
    local.get 1  ;; load from slot 1
    i32.gt_s
    if
    local.get 0  ;; load from slot 0
    local.get 1  ;; load from slot 1
    i32.sub
    return
    end
    i32.const 0
    return
  )
  (export "penalise" (func $penalise))

  (func $approves (param i32) (result i32)
    local.get 0  ;; load from slot 0
    i32.const 75
    i32.gt_s
    if
    i32.const 1
    return
    end
    i32.const 0
    return
  )
  (export "approves" (func $approves))

  (func $decide (param i32) (param i32) (result i32)
    (local i32)
    local.get 0  ;; load from slot 0
    local.set 2  ;; store to slot 2
    local.get 1  ;; load from slot 1
    i32.const 1
    i32.eq
    if
    local.get 0  ;; load from slot 0
    i32.const 30
    i32.sub
    local.set 2  ;; store to slot 2
    end
    local.get 2  ;; load from slot 2
    i32.const 75
    i32.gt_s
    if
    i32.const 1
    return
    end
    i32.const 0
    return
  )
  (export "decide" (func $decide))

  (func $band (param i32) (result i32)
    local.get 0  ;; load from slot 0
    i32.const 75
    i32.gt_s
    if
    i32.const 2
    return
    end
    local.get 0  ;; load from slot 0
    i32.const 40
    i32.gt_s
    if
    i32.const 1
    return
    end
    i32.const 0
    return
  )
  (export "band" (func $band))

)
