# Standard Library: String

`string.*` provides text predicates and trimming as compiler builtins. No
`import` is needed, and no host import is added: the operations are implemented
as internal WebAssembly helpers over NUL-terminated UTF-8 buffers (RFC 0009).

| Builtin | Returns | Notes |
|---|---|---|
| `string.contains(text, needle)` | `bool` | true when `needle` occurs in `text` |
| `string.starts_with(text, prefix)` | `bool` | true when `text` begins with `prefix` |
| `string.ends_with(text, suffix)` | `bool` | true when `text` ends with `suffix` |
| `string.trim(text)` | `string` | strips leading and trailing ASCII whitespace |

```astrixa
fn main {
  let text = "  hello world  "
  if string.contains(text, "world") {
    println("contains")
  }
  if string.starts_with("astrixa", "ast") {
    println("starts")
  }
  if string.ends_with("astrixa", "ixa") {
    println("ends")
  }
  println(string.trim(text))
}
```

Prints:

```text
contains
starts
ends
hello world
```

The empty string is a substring, prefix, and suffix of every string. Matching is
byte-oriented over UTF-8, so ASCII delimiters are safe and non-ASCII bytes are
never split. `string.trim` strips only ASCII whitespace (`0x09`..`0x0D` and `0x20`);
Unicode whitespace such as a non-breaking space is preserved. Trimming allocates
a new NUL-terminated buffer and does not mutate its argument. All four operations
trap if an input pointer is outside memory or is not NUL-terminated.
