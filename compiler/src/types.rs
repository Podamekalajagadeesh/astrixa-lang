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

    /// The name this type is written with in source, or `None` for a type a
    /// program cannot name.
    pub fn name(&self) -> Option<&'static str> {
        match self {
            Type::Int => Some("Int"),
            Type::Float => Some("Float"),
            Type::Bool => Some("Bool"),
            Type::String | Type::HostString => Some("String"),
            Type::Array => Some("Array"),
            Type::Void => Some("Void"),
            Type::Unknown => None,
        }
    }

    /// Parse a written type name, ignoring case.
    ///
    /// Only the types a value can actually have are accepted. `Void` is not: it
    /// is what a function with no meaningful return gets, and there is no value
    /// to declare as one. Accepting it would let `let x: Void = 5` reach codegen
    /// and produce a module that validates and does nothing.
    ///
    /// Case is ignored because the examples in this repository write `int` and
    /// `string`, so accepting only one spelling would make a type name the only
    /// place a capital letter matters, which is a trap rather than a convention.
    pub fn from_name(name: &str) -> Option<Type> {
        match name.to_ascii_lowercase().as_str() {
            "int" => Some(Type::Int),
            "float" => Some(Type::Float),
            "bool" => Some(Type::Bool),
            "string" => Some(Type::String),
            "array" => Some(Type::Array),
            _ => None,
        }
    }

    /// Parse a written type name, or say which name was not understood.
    pub fn parse(name: &str) -> Result<Type, String> {
        Type::from_name(name).ok_or_else(|| {
            let mut known = String::new();
            for candidate in ["int", "float", "bool", "string", "array"] {
                if !known.is_empty() {
                    known.push_str(", ");
                }
                known.push_str(candidate);
            }
            format!("unknown type '{}'; expected one of {known}", name)
        })
    }
}
