# Standard Library: Math

`import math` provides exported integer helpers from `stdlib/math.ax`.

## Clamp an Integer

`math.clamp(value, lower, upper)` returns `value` restricted to the inclusive
range `lower..=upper`:

```astrixa
import math

fn main {
    println(math.clamp(-5, 0, 10))  // 0
    println(math.clamp(5, 0, 10))   // 5
    println(math.clamp(15, 0, 10))  // 10
}
```

The lower bound must not exceed the upper bound. Reversed bounds panic with a
message instead of silently choosing an invalid range.

The module also exports `add`, `subtract`, `multiply`, `divide`, and `power`.
These helpers operate on integers; `divide` returns `0` when its divisor is
zero.
