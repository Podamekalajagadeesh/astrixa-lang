use crate::types::Type;

/// A place in a source file, 1-based.
///
/// 1-based because that is what a person reading `file.ax:9:16` counts, and every
/// diagnostic in this compiler is read by a person.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Pos {
    pub line: usize,
    pub column: usize,
}

/// A range in a source file, `start` inclusive and `end` exclusive.
///
/// `end` is the position just past the last character, so `end - start` is a
/// length and adjacent spans tile rather than overlap.
///
/// `Default` is line 0, column 0 — the position this compiler used to report for
/// every type error, and what a synthesised node gets. That is a deliberate
/// lesser evil against `Option<Span>`: with an `Option`, a consumer that forgets
/// to handle absence gets a type error at build time, and with `Default` it gets
/// a diagnostic that points at the top of the file, which is exactly the bug
/// RFC 0006 fixes. A missing span should look like a missing span, and a line 0
/// does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Span {
    pub start: Pos,
    pub end: Pos,
}

impl Span {
    /// A zero-width span at one position, used where only a point is known.
    pub fn at(pos: Pos) -> Self {
        Span {
            start: pos,
            end: pos,
        }
    }
}

impl From<Pos> for Span {
    fn from(pos: Pos) -> Self {
        Span::at(pos)
    }
}

// STEP 49: Module structure
#[derive(Debug, Clone)]
pub struct Module {
    pub name: String,
    pub imports: Vec<String>,
    pub statements: Vec<Stmt>,
}

/// An expression: a kind, and where it was written.
///
/// The wrapper is what RFC 0006 asks for. `Expr` was an enum, which left nowhere
/// to put a position, and every one of the 52 type errors reported line 0 as a
/// result. `ExprKind` is the enum that used to be `Expr`, unchanged.
#[derive(Debug, Clone)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

impl Expr {
    /// An expression at a known span.
    pub fn new(kind: ExprKind, span: Span) -> Self {
        Expr { kind, span }
    }
}

#[derive(Debug, Clone)]
pub enum ExprKind {
    Number(i64),
    /// Unsigned 64-bit integer literal (`...u64`). Lossless; not representable via `Number(i64)`.
    U64(u64),
    Float(f64),
    Bool(bool),
    String(String),
    Identifier(String),
    Call(String, Vec<Expr>),               // Function call: name, arguments
    ModuleCall(String, String, Vec<Expr>), // STEP 49: module.function(args)

    // Binary operators (STEP 43)
    Add(Box<Expr>, Box<Expr>),
    Sub(Box<Expr>, Box<Expr>),
    Mul(Box<Expr>, Box<Expr>),
    Div(Box<Expr>, Box<Expr>),
    Mod(Box<Expr>, Box<Expr>),

    /// `[1, 2, 3]`
    Array(Vec<Expr>),
    /// `base[index]`
    Index(Box<Expr>, Box<Expr>),

    /// `Name { field: value, ... }`
    ///
    /// A record is built by naming every field, so a missing one is a missing
    /// name rather than a value that quietly defaults. See RFC 0004.
    RecordLit(String, Vec<(String, Expr)>),

    /// `base.field`
    ///
    /// A field read. Distinct from `ModuleCall`, which is `a.b(...)` with a
    /// parenthesis; the parenthesis is what tells them apart, and it is
    /// unambiguous because the language has no function values, so a field can
    /// never be called.
    Field(Box<Expr>, String),

    /// `-a`
    ///
    /// A prefix minus, and not a negative literal: the lexer rejects a leading `-`
    /// on a number, so `-42` is this applied to `42`. Which means a negated
    /// literal and a negated variable are the same expression, and neither needs a
    /// constant of its own. See RFC 0005.
    Neg(Box<Expr>),

    // Logical operators.
    //
    // `And` and `Or` short-circuit: the right operand is not evaluated when the
    // left settles the answer. That is the whole point of them, and `i32.and`
    // would not do it - `x != 0 && 10 / x > 2` has to skip the division.
    And(Box<Expr>, Box<Expr>),
    Or(Box<Expr>, Box<Expr>),
    Not(Box<Expr>),

    // Comparison operators (STEP 43)
    Eq(Box<Expr>, Box<Expr>),
    Ne(Box<Expr>, Box<Expr>),
    Lt(Box<Expr>, Box<Expr>),
    Le(Box<Expr>, Box<Expr>),
    Gt(Box<Expr>, Box<Expr>),
    Ge(Box<Expr>, Box<Expr>),
    Match(Box<Expr>, Vec<MatchArm>), // match scrutinee { arms }
}

/// Match arm: pattern => body
#[derive(Debug, Clone)]
pub struct MatchArm {
    pub pattern: Pattern,
    pub body: Expr,
}

/// Pattern for match expressions
/// A match pattern: a kind, and where it was written.
#[derive(Debug, Clone)]
pub struct Pattern {
    pub kind: PatternKind,
    pub span: Span,
}

impl Pattern {
    pub fn new(kind: PatternKind, span: Span) -> Self {
        Pattern { kind, span }
    }
}

#[derive(Debug, Clone)]
pub enum PatternKind {
    Wildcard,
    Literal(Expr),
    Variable(String),
}

/// A function parameter, with the type written after the colon if there is one.
///
/// The type is optional because a program that predates annotations still has
/// to compile: a parameter with no annotation is inferred from the calls that
/// reach it, which is why the type of one depends on where it is called from.
#[derive(Debug, Clone)]
pub struct Param {
    pub name: String,
    pub ty: Option<Type>,
}

/// A statement: a kind, and where it was written.
///
/// Same shape as `Expr`, and for the same reason. Fifteen of the 52 type-error
/// sites are reported from `check_stmt`, so leaving `Stmt` without a span would
/// fix the expression errors and leave the statement ones at line 0 — a fix that
/// cannot be told apart from no fix by someone hitting one.
#[derive(Debug, Clone)]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
}

impl Stmt {
    pub fn new(kind: StmtKind, span: Span) -> Self {
        Stmt { kind, span }
    }
}

#[derive(Debug, Clone)]
pub enum StmtKind {
    Import(String), // STEP 49: import module_name

    /// `struct Name { field: type, ... }`
    ///
    /// The first declaration in the language that groups values under a name.
    /// Every field is annotated, because the block's layout is fixed by
    /// declaration order and a field's offset has to be known before any value
    /// of the record exists.
    Struct {
        name: String,
        /// Field name and declared type, in declaration order. The position *is*
        /// the offset, so this is never reordered.
        fields: Vec<(String, Type)>,
    },
    /// A nested sequence of statements produced by parser transformations.
    ///
    /// This does not create a variable scope; loop-binding scope is represented
    /// by `ForScope` so ordinary block handling keeps its existing behavior.
    Block(Vec<Stmt>),

    /// A desugared `for` loop whose source binding may shadow an existing name.
    ///
    /// The parser still expresses the loop body with ordinary `let` and `while`
    /// statements. This wrapper lets checking and lowering restore only the
    /// loop variable after the loop, without introducing general block scope.
    ForScope {
        name: String,
        body: Vec<Stmt>,
    },

    /// Leave the innermost loop, or skip to its next iteration.
    ///
    /// The type checker rejects either outside a loop, so a stray `break` is an
    /// error rather than a branch to a label that is not there.
    Break,
    Continue,

    /// `base[index] = value`
    IndexAssign {
        base: Box<Expr>,
        index: Box<Expr>,
        value: Box<Expr>,
    },
    Function {
        name: String,
        params: Vec<Param>, // STEP 46: Function parameters
        /// `Some` when the declaration says `-> type`, `None` when it does not.
        ///
        /// `Option` rather than a `Type::Void` sentinel, because `void` is not a
        /// type a program can write today and the day it is, "not annotated" and
        /// "declared to return nothing" would be the same value — and a function
        /// returning nothing would silently stop being checked. RFC 0008.
        return_type: Option<Type>,
        body: Vec<Stmt>,
        exported: bool, // STEP 49: export fn
    },
    Expression(Expr), // Expression statement
    Let {
        // Variable declaration
        name: String,
        /// A written `let x: T`, when the declaration gives one. `None` is the
        /// common case, and the type is then whatever the value turns out to be.
        ty: Option<Type>,
        value: Expr,
    },
    Assign {
        // Variable assignment (NEW)
        name: String,
        value: Expr,
    },
    /// `base.field = value`
    ///
    /// A field is not a name in the enclosing scope, so it cannot go through
    /// `Assign`. Kept as its own form rather than folded into `Assign` so that
    /// the base expression is evaluated once.
    FieldAssign {
        base: Box<Expr>,
        field: String,
        value: Expr,
    },
    If {
        // If/Else statement
        condition: Expr,
        then_body: Vec<Stmt>,
        else_body: Option<Vec<Stmt>>,
    },
    While {
        // While loop (NEW)
        condition: Expr,
        body: Vec<Stmt>,
    },
    /// `return`, with or without a value.
    ///
    /// `None` is a bare `return`: control leaves the function carrying
    /// nothing. It is still a `return` on every path that reaches it, and it
    /// still ends the path — what it does not do is contribute a value for
    /// the declared-type comparison to measure. Written without an
    /// expression because there is no expression to write.
    Return(Option<Expr>), // STEP 46: Return statement
    Panic(Expr), // STEP 48: Panic statement - explicit failure
    TryCatch {
        // try/catch error handling
        try_body: Vec<Stmt>,
        catch_var: Option<String>, // Optional variable binding for caught error
        catch_body: Vec<Stmt>,
    },
}
