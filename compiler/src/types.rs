#[derive(Debug, Clone, PartialEq)]
pub enum Type {
    Int,
    Float,
    Bool,
    String,
    /// A string that already lives in the host's linear memory, referenced by a
    /// single pointer to a NUL-terminated byte sequence.
    ///
    /// `String` and this are both "text" to a reader, but they are not
    /// interchangeable at the machine level. A `String` literal is materialised
    /// by the compiler as a `(ptr, len)` pair, so it is passed to the host as
    /// two `i32`s. A host function such as `ai.generate` returns one `i32`
    /// address and nothing else, so passing that value to a `(ptr, len)` import
    /// would leave the operand stack one value short and produce a module that
    /// fails WebAssembly validation. Keeping them apart lets lowering choose an
    /// import that matches the representation.
    HostString,
    /// An array of integers, referenced by the address of its header.
    ///
    /// Integers only, and that is a limit of the language rather than a choice:
    /// a string is compiled to a `(ptr, len)` pair, and a local or an element
    /// holds one slot, so there is no representation for text in an array yet.
    Array,
    Void,
    Unknown,
}

impl Type {
    /// Whether this is a string type in any of the two representations.
    pub fn is_text(&self) -> bool {
        matches!(self, Type::String | Type::HostString)
    }
}
