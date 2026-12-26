#[derive(Debug, Clone, PartialEq)]
pub enum Type {
    Int,
    Float,
    Bool,
    /// A string: one `i32` pointing at NUL-terminated bytes in linear memory.
    ///
    /// One representation, at rest, in a variable, in a parameter and in a return
    /// value. That is the whole of RFC 0009, and it is why there is no second text
    /// type here any more: a literal is materialised NUL-terminated in the data
    /// section (`codegen/wasm.rs`), so its address is a complete string and a host
    /// builtin returning a pointer to a NUL-terminated buffer produces the same
    /// shape. The two used to be `String` and `HostString` — a `(ptr, len)` pair and
    /// a lone pointer — and the pair could not be stored anywhere, so every value
    /// typed `String` that was not a literal supplied one value where the type
    /// claimed two.
    ///
    /// `(ptr, len)` still exists, but as a lowering detail: the host builtins that
    /// want a length are handed one, materialised on the stack and never stored.
    String,
    /// An array of one element type, referenced by the address of its header.
    ///
    /// The element type is carried rather than assumed, which is RFC 0010: an
    /// index reads out the element type, so `println(a[0])` picks the host import
    /// that matches what was stored instead of always picking the integer one.
    /// `Int` and `String` are what a literal may contain, and both are one `i32`
    /// in a slot — a pointer is an integer wide, so the representation never
    /// changed; only what the checker knows about it did.
    ///
    /// `Unknown` as the element type means *this array's elements are not pinned
    /// by anything*: a literal with nothing in it, which is the only way to get
    /// one — an `array` annotation is an array of `Int`. Reading such an array is
    /// a compile error rather than a guess — see `typechecker.rs`, the
    /// `ExprKind::Index` arm.
    Array(Box<Type>),
    /// A declared record, referenced by the address of its first field.
    ///
    /// Carrying the name makes this nominal: two declarations with identical
    /// fields are still different types, so a record cannot be passed where a
    /// structurally equal one is wanted without saying so.
    ///
    /// One slot however many fields it has, which is what lets a record cross a
    /// function boundary, be stored in a local, and be an array element without
    /// any change to the calling convention — and what lets a field hold text:
    /// a field is one slot and RFC 0009 made a string one pointer. The refusal
    /// that said otherwise cited a `(ptr, len)` pair, which RFC 0009 deleted;
    /// RFC 0010 removed the line that outlived it. See RFC 0004 for the record
    /// and RFC 0009 for the representation.
    Record(String),
    /// An account/contract address (Astrixcoin). Represented as an i32 handle for now.
    Address,
    /// An unsigned 256-bit integer (Astrixcoin). Represented as i64 in current WASM MVP.
    U256,
    U64,
    Bytes32,
    /// Dynamic bytes/blob value (MVP: pointer-sized handle).
    Bytes,
    /// Opaque storage map handle (Astrixcoin MVP). Backed by i32 handle/slot id.
    Map,
    Void,
    Unknown,
}

impl Type {
    /// Whether this is a text type.
    ///
    /// One case rather than two since RFC 0009. It was `matches!(self, Type::String
    /// | Type::HostString)` for as long as both existed, and every caller had to
    /// know which of the two it had before it could pick an import.
    pub fn is_text(&self) -> bool {
        matches!(self, Type::String)
    }

    /// Whether this is an array, whatever its elements are.
    ///
    /// Every "is this an array?" question asks here rather than comparing with
    /// `Type::Array`, which now carries an element type and so compares unequal
    /// to any array with a different one. An `array` annotation is an array of
    /// `Int` and still answers true.
    pub fn is_array(&self) -> bool {
        matches!(self, Type::Array(_))
    }

    /// The element type of an array, or `None` if this is not an array.
    ///
    /// The element type itself may be `Unknown` — that is an array whose
    /// elements nothing has pinned, and the caller decides what to do about it
    /// (an index refuses; a pass-through accepts).
    pub fn element(&self) -> Option<&Type> {
        match self {
            Type::Array(element) => Some(element),
            _ => None,
        }
    }

    /// The name this type is written with in source, or `None` for a type a
    /// program cannot name.
    ///
    /// Borrowed rather than `'static` because `Record` carries the name it was
    /// declared with.
    pub fn name(&self) -> Option<&str> {
        match self {
            Type::Int => Some("Int"),
            Type::Float => Some("Float"),
            Type::Bool => Some("Bool"),
            Type::String => Some("String"),
            Type::Array(_) => Some("Array"),
            Type::Record(name) => Some(name),
            Type::Address => Some("Address"),
            Type::U256 => Some("U256"),
            Type::U64 => Some("U64"),
            Type::Bytes32 => Some("Bytes32"),
            Type::Bytes => Some("Bytes"),
            Type::Map => Some("Map"),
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
            // An array of integers. That is what every array in this language
            // is until array elements carry a type as records will; so the
            // annotation means exactly that, and an array of text is not something
            // this name promises.
            "array" => Some(Type::Array(Box::new(Type::Int))),
            "address" => Some(Type::Address),
            "u256" => Some(Type::U256),
            "u64" => Some(Type::U64),
            "bytes32" => Some(Type::Bytes32),
            "bytes" => Some(Type::Bytes),
            "map" => Some(Type::Map),
            _ => None,
        }
    }

    /// Parse a written type name, or say which name was not understood.
    pub fn parse(name: &str) -> Result<Type, String> {
        Type::from_name(name).ok_or_else(|| {
            let mut known = String::new();
            for candidate in [
                "int", "float", "bool", "string", "array", "address", "u256", "u64", "bytes32",
                "bytes", "map",
            ] {
                if !known.is_empty() {
                    known.push_str(", ");
                }
                known.push_str(candidate);
            }
            format!("unknown type '{name}'; expected one of {known}")
        })
    }

    /// Parse a type written in an annotation position - a field, a parameter, or a
    /// `let`.
    ///
    /// A name may be a record, and the parser has no way to know which identifiers
    /// are records: a record may be declared after the annotation that names it, and
    /// two files can declare the same name. So an unrecognised name becomes
    /// `Record(name)` here, and the type checker rejects it if no such record was
    /// declared - see `resolve_record_refs`.
    ///
    /// This is the only path that can produce `Record`. Everything else goes
    /// through [`Type::parse`], and `let x: Bogus = 1` still says `unknown type
    /// 'Bogus'` and lists the five, because the checker's message for an
    /// unresolvable annotation names the same five.
    pub fn parse_annotation(name: &str) -> Type {
        Type::from_name(name).unwrap_or_else(|| Type::Record(name.to_string()))
    }

    /// The names a program may write as a type, for a diagnostic.
    ///
    /// The five primitives, plus any declared record. Kept here so the list in an
    /// "unknown type" message is written once, and so adding a primitive is a
    /// single change.
    pub fn known_type_names(records: &[String]) -> String {
        let mut names: Vec<&str> = vec![
            "int", "float", "bool", "string", "array", "address", "u256", "u64", "bytes32",
            "bytes", "map",
        ];
        names.extend(records.iter().map(String::as_str));
        names.join(", ")
    }
}
