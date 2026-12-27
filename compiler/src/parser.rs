// Keep the public structured diagnostic type by value for API compatibility.
#![allow(clippy::result_large_err)]

use crate::ast::{
    Expr, ExprKind, MatchArm, Param, Pattern, PatternKind, Pos, Span, Stmt, StmtKind,
};
use crate::error::CompileError;
use crate::lexer::Lexer;
use crate::token::Token;
use crate::types::Type;

pub struct Parser {
    lexer: Lexer,
    current: Token,
    file: Option<String>,
}

impl Parser {
    pub fn new(mut lexer: Lexer, file: Option<String>) -> Self {
        let current = lexer.next_token();
        Self {
            lexer,
            current,
            file,
        }
    }

    fn advance(&mut self) {
        self.current = self.lexer.next_token();
    }

    /// The token `n` positions after `current`, without consuming anything.
    ///
    /// `peek_ahead(1)` is the next token. Used to tell a record literal from a
    /// block: `Point { x: 1 }` and `if ok { println(..) }` both have an
    /// identifier followed by a brace, so it takes a colon two tokens on to tell
    /// them apart, and one token of lookahead cannot.
    fn peek_ahead(&self, n: usize) -> Token {
        let mut lexer = self.lexer.clone();
        // The lexer is already positioned *after* `current`, so the first
        // `next_token` is the token immediately following it.
        for _ in 0..n.saturating_sub(1) {
            lexer.next_token();
        }
        lexer.next_token()
    }

    /// Whether the brace in `current` opens a record literal rather than a block.
    ///
    /// That means a field name and a colon after the brace. The name cannot be
    /// checked against a list of records - a record may be declared after the
    /// literal that builds it, and the parser has no declarations to consult - so
    /// the shape is the most it can do.
    ///
    /// Both halves are needed. The name alone still matches a block whose first
    /// statement is a call, which is most of them: `if ok { println(..) }` is an
    /// identifier, a brace, and a name. The colon is what nothing in a block
    /// produces.
    fn at_record_literal(&self) -> bool {
        self.current == Token::LBrace
            && matches!(self.peek_ahead(1), Token::Identifier(_))
            && self.peek_ahead(2) == Token::Colon
    }

    pub fn parse(&mut self) -> Result<Vec<Stmt>, CompileError> {
        let mut stmts = Vec::new();

        while self.current != Token::Eof {
            match &self.current {
                Token::Import => {
                    stmts.push(self.parse_import()?);
                }
                Token::Export => {
                    stmts.push(self.parse_export_function()?);
                }
                Token::Fn => {
                    stmts.push(self.parse_function(false)?);
                }
                Token::Struct => {
                    stmts.push(self.parse_struct()?);
                }
                Token::Identifier(name) if name == "contract" => {
                    stmts.extend(self.parse_contract_as_decls()?);
                }
                Token::Semi => {
                    // A terminator between top-level declarations. Handled
                    // rather than left to the catch-all below, which skips
                    // tokens it does not recognise - that silence is how a
                    // mistake at the top level goes unnoticed.
                    self.advance();
                }
                Token::Unknown(ch) => {
                    return Err(CompileError::syntax_error(
                        &format!("Unexpected character '{}'", ch),
                        self.file.clone(),
                        self.lexer.line,
                        self.lexer.column,
                    )
                    .help("If this is inside a /* ... */ comment, the comment is supported"));
                }
                _ => {
                    // A token that is not a declaration, reported rather than
                    // skipped.
                    //
                    // This arm used to advance and continue, which made the
                    // parser indifferent to anything it did not recognise at the
                    // top level. That is not a neutral choice: a misspelled
                    // declaration vanished, and — because `contract` is not a
                    // keyword and a block is not a declaration — a whole
                    // contract-shaped program compiled to a module made of the
                    // `fn`s inside it, with no error and no contract. Reading
                    // that output as a compiled contract is worse than a
                    // failure, so the token that starts the mistake is named.
                    return Err(self.unexpected_top_level());
                }
            }
        }

        Ok(stmts)
    }

    /// The error for a function declaration with no `{` after its parameters.
    ///
    /// The overwhelmingly common cause is a return type annotation, because the
    /// language has parameters that can be annotated but no way to annotate a
    /// return, and `-> T` reads like something that ought to work. Saying so
    /// saves hunting for a missing brace somewhere further along.
    fn missing_function_body(&self, name: &str) -> CompileError {
        // `fn Server::new()` reaches here with `:` where the body should be, and
        // the message says so. Reported in the *message* rather than only in the
        // help, because "function 'Server' has no body" is true and useless for a
        // reader who wrote a body: the problem is the `::` two characters after
        // the name. `stdlib/web.ax` and `stdlib/web3.ax` are both written this
        // way, and until this was distinct from a missing arrow the acceptance
        // test for RFC 0008 could not tell the two apart.
        let about_a_path = self.current == Token::Colon;
        let headline = if about_a_path {
            format!("a function name cannot contain '::' (in '{name}')")
        } else {
            format!("function '{name}' has no body")
        };
        let error = CompileError::syntax_error(
            &headline,
            self.file.clone(),
            self.lexer.line,
            self.lexer.column,
        );

        if about_a_path {
            // `fn Server::new() -> Server { ... }`, as `stdlib/web.ax` and
            // `stdlib/web3.ax` are written. The language has no associated
            // functions and no `::`, so the name is read as `Server` and the two
            // colons are found where a body should be.
            //
            // This used to be reported as "expected `{` to open the body of
            // 'Server', found Colon", which is true and tells a reader nothing
            // about the `::` two characters earlier that caused it. Found by the
            // acceptance test for RFC 0008: it checks that no file fails *because
            // of* a return annotation, and this message was the same as the
            // annotation error, so the two could not be told apart.
            error.help(
                "a function name cannot contain '::'. There are no associated functions in \
                 this language, so `fn Server::new()` is read as a function called 'Server' \
                 followed by a stray colon. Give it one name: `fn server_new()`",
            )
        } else if self.current == Token::FatArrow || self.current == Token::Minus {
            error.help(
                "a return annotation is `-> type`: parameters take `name: type` and a return \
                 takes `-> type`. The annotation is expected here, so either the type name is \
                 missing or the `->` is not followed by one",
            )
        } else {
            error.help(&format!(
                "expected '{{' to open the body of '{name}', found {}",
                self.current.describe()
            ))
        }
    }

    /// The error for a token that cannot begin a top-level declaration.
    ///
    /// `contract` gets its own message because it is the one word with a
    /// documented example behind it that this parser has no rule for, and the
    /// failure it used to produce was a silent success.
    fn unexpected_top_level(&self) -> CompileError {
        let found = match &self.current {
            Token::Identifier(name) => format!("'{}'", name),
            Token::LBrace => "'{'".to_string(),
            Token::RBrace => "'}'".to_string(),
            other => format!("'{}'", other.describe()),
        };

        let mut error = CompileError::syntax_error(
            &format!("{found} cannot start a declaration"),
            self.file.clone(),
            self.lexer.line,
            self.lexer.column,
        );

        error = if matches!(&self.current, Token::Identifier(n) if n == "contract") {
            error.help(
                "contract syntax is supported in the Astrixcoin language subset (RFC 0013 draft): \
                 `contract Name { state x: u256  fn f() { ... } }`. Use `state.field` and `msg.sender` inside methods.",
            )
        } else {
            error.help(
                "a file is a list of declarations: 'import', 'export fn', 'fn', 'struct', 'contract', and ';' between \
                 them. Anything else at the top level is a typo",
            )
        };

        error
    }

    fn parse_import(&mut self) -> Result<Stmt, CompileError> {
        // Where this statement began, for its span. See RFC 0006.
        let stmt_start = self.lexer.token_start;
        self.advance();

        // Both spellings are accepted, because both are in the examples and in
        // the documentation: `import math` and `import "math"`. The quotes carry
        // no meaning, so a path is taken the same way either way.
        let module_name = match &self.current {
            Token::Identifier(name) => name.clone(),
            Token::String(name) => name.clone(),
            _ => {
                return Err(CompileError::syntax_error(
                    "Expected module name after 'import'",
                    self.file.clone(),
                    self.lexer.line,
                    self.lexer.column,
                )
                .help("Example: import math, or import \"math\""));
            }
        };

        self.advance();

        Ok(Stmt::new(
            StmtKind::Import(module_name),
            self.span_from(stmt_start),
        ))
    }

    /// Parse `struct Name { field: type, ... }`.
    ///
    /// Every field carries a type. The parser cannot infer one: a field's offset
    /// is its position in the block, and the block's size is fixed before any
    /// value of the record exists. A parameter's type is inferred from its call
    /// sites because a parameter is one whole slot; a field is a position.
    fn parse_struct(&mut self) -> Result<Stmt, CompileError> {
        // Where this statement began, for its span. See RFC 0006.
        let stmt_start = self.lexer.token_start;
        self.advance(); // consume 'struct'

        let name = match &self.current {
            Token::Identifier(name) => name.clone(),
            _ => {
                return Err(CompileError::syntax_error(
                    "Expected a record name after 'struct'",
                    self.file.clone(),
                    self.lexer.line,
                    self.lexer.column,
                )
                .help("Example: struct Point { x: int, y: int }"));
            }
        };
        self.advance();

        if self.current != Token::LBrace {
            return Err(CompileError::syntax_error(
                &format!("Expected '{{' to open the fields of '{}'", name),
                self.file.clone(),
                self.lexer.line,
                self.lexer.column,
            ));
        }
        self.advance(); // consume '{'

        let mut fields: Vec<(String, Type)> = Vec::new();

        while self.current != Token::RBrace && self.current != Token::Eof {
            let field_name = match &self.current {
                Token::Identifier(field) => field.clone(),
                _ => {
                    return Err(CompileError::syntax_error(
                        &format!("Expected a field name in 'struct {}'", name),
                        self.file.clone(),
                        self.lexer.line,
                        self.lexer.column,
                    )
                    .help("Each field is 'name: type', for example `x: int`"));
                }
            };
            self.advance();

            if self.current != Token::Colon {
                return Err(CompileError::syntax_error(
                    &format!("Expected ':' and a type after field '{}'", field_name),
                    self.file.clone(),
                    self.lexer.line,
                    self.lexer.column,
                )
                .help(&format!(
                    "Every field is annotated: `{}: int`. A field's type cannot be inferred, \
                     because its position in the record is what gives it an address",
                    field_name
                )));
            }
            self.advance(); // consume ':'

            let field_type = self
                .parse_type_annotation(&format!("Expected a type name after '{}:'", field_name))?;

            if fields.iter().any(|(existing, _)| *existing == field_name) {
                return Err(CompileError::syntax_error(
                    &format!("'{}' declares field '{}' more than once", name, field_name),
                    self.file.clone(),
                    self.lexer.line,
                    self.lexer.column,
                )
                .help("A field's position is its address, so two fields of one name have no distinct offsets"));
            }

            // A field may name another record, and a record may be declared after
            // the field that uses it, so an unrecognised name is left for the type
            // checker to accept or reject.
            fields.push((field_name, field_type));

            if let Token::Comma = self.current {
                self.advance(); // consume ','
            }
        }

        if self.current != Token::RBrace {
            return Err(CompileError::syntax_error(
                &format!("Expected '}}' to close 'struct {}'", name),
                self.file.clone(),
                self.lexer.line,
                self.lexer.column,
            ));
        }
        self.advance(); // consume '}'

        Ok(Stmt::new(
            StmtKind::Struct { name, fields },
            self.span_from(stmt_start),
        ))
    }

    fn parse_contract_as_decls(&mut self) -> Result<Vec<Stmt>, CompileError> {
        let stmt_start = self.lexer.token_start;
        self.advance(); // consume 'contract'

        let name = match &self.current {
            Token::Identifier(name) => name.clone(),
            _ => {
                return Err(CompileError::syntax_error(
                    "Expected a contract name after 'contract'",
                    self.file.clone(),
                    self.lexer.line,
                    self.lexer.column,
                ).help("Example: contract Counter { state value: u256 fn inc() { value = value + 1 } }"));
            }
        };
        self.advance();

        if self.current != Token::LBrace {
            return Err(CompileError::syntax_error(
                &format!("Expected '{{' to open contract '{}'", name),
                self.file.clone(),
                self.lexer.line,
                self.lexer.column,
            ));
        }
        self.advance(); // '{'

        let mut state_fields: Vec<(String, Type)> = Vec::new();
        let mut methods: Vec<Stmt> = Vec::new();

        let mut events: Vec<(String, Vec<(String, Type)>)> = Vec::new();
        while self.current != Token::RBrace && self.current != Token::Eof {
            match &self.current {
                Token::Identifier(id) if id == "state" => {
                    self.advance();
                    let field_name = match &self.current {
                        Token::Identifier(field) => field.clone(),
                        _ => {
                            return Err(CompileError::syntax_error(
                                &format!("Expected a state field name in contract '{}'", name),
                                self.file.clone(),
                                self.lexer.line,
                                self.lexer.column,
                            ))
                        }
                    };
                    self.advance();
                    if self.current != Token::Colon {
                        return Err(CompileError::syntax_error(
                            &format!("Expected ':' after state field '{}'", field_name),
                            self.file.clone(),
                            self.lexer.line,
                            self.lexer.column,
                        ));
                    }
                    self.advance();
                    let type_name = match &self.current {
                        Token::Identifier(t) => t.clone(),
                        _ => {
                            return Err(CompileError::syntax_error(
                                &format!("Expected a type for state field '{}'", field_name),
                                self.file.clone(),
                                self.lexer.line,
                                self.lexer.column,
                            ))
                        }
                    };
                    self.advance();
                    let type_name = self.finish_qualified_type_name(type_name)?;
                    if state_fields.iter().any(|(n, _)| n == &field_name) {
                        return Err(CompileError::syntax_error(
                            &format!(
                                "contract '{}' declares state '{}' more than once",
                                name, field_name
                            ),
                            self.file.clone(),
                            self.lexer.line,
                            self.lexer.column,
                        ));
                    }
                    state_fields.push((field_name, Type::parse_annotation(&type_name)));
                    if let Token::Comma = self.current {
                        self.advance();
                    }
                    while matches!(self.current, Token::Semi) {
                        self.advance();
                    }
                }
                Token::Identifier(id) if id == "event" => {
                    self.advance(); // consume 'event'
                    let ev_name = match &self.current {
                        Token::Identifier(n) => n.clone(),
                        _ => {
                            return Err(CompileError::syntax_error(
                                &format!("Expected an event name in contract '{}'", name),
                                self.file.clone(),
                                self.lexer.line,
                                self.lexer.column,
                            ))
                        }
                    };
                    self.advance();
                    if self.current != Token::LParen {
                        return Err(CompileError::syntax_error(
                            &format!("Expected '(' after event '{}'", ev_name),
                            self.file.clone(),
                            self.lexer.line,
                            self.lexer.column,
                        ));
                    }
                    self.advance();
                    let mut fields: Vec<(String, Type)> = Vec::new();
                    while self.current != Token::RParen && self.current != Token::Eof {
                        let fname = match &self.current {
                            Token::Identifier(f) => f.clone(),
                            _ => {
                                return Err(CompileError::syntax_error(
                                    "Expected event field name",
                                    self.file.clone(),
                                    self.lexer.line,
                                    self.lexer.column,
                                ));
                            }
                        };
                        self.advance();
                        if self.current != Token::Colon {
                            return Err(CompileError::syntax_error(
                                &format!("Expected ':' after event field '{}'", fname),
                                self.file.clone(),
                                self.lexer.line,
                                self.lexer.column,
                            ));
                        }
                        self.advance();
                        let tname = match &self.current {
                            Token::Identifier(t) => t.clone(),
                            _ => {
                                return Err(CompileError::syntax_error(
                                    "Expected event field type",
                                    self.file.clone(),
                                    self.lexer.line,
                                    self.lexer.column,
                                ));
                            }
                        };
                        self.advance();
                        let tname = self.finish_qualified_type_name(tname)?;
                        fields.push((fname, Type::parse_annotation(&tname)));
                        if let Token::Comma = self.current {
                            self.advance();
                        }
                    }
                    if self.current != Token::RParen {
                        return Err(CompileError::syntax_error(
                            "Expected ')' to close event",
                            self.file.clone(),
                            self.lexer.line,
                            self.lexer.column,
                        ));
                    }
                    self.advance();
                    while matches!(self.current, Token::Semi) {
                        self.advance();
                    }
                    events.push((ev_name, fields));
                }
                Token::Fn => {
                    methods.push(self.parse_function(false)?);
                }
                Token::Export => {
                    methods.push(self.parse_export_function()?);
                }
                Token::Semi => {
                    self.advance();
                }
                _ => {
                    return Err(CompileError::syntax_error(
                        &format!("Expected 'state', 'event', 'fn', or 'export fn' inside contract '{}'", name),
                        self.file.clone(), self.lexer.line, self.lexer.column,
                    ).help("Astrixcoin contract subset (RFC 0013 draft): `contract Name { state x: u256  event E(a: u256)  fn f() { ... } }`"));
                }
            }
        }
        if self.current != Token::RBrace {
            return Err(CompileError::syntax_error(
                &format!("Expected '}}' to close contract '{}'", name),
                self.file.clone(),
                self.lexer.line,
                self.lexer.column,
            ));
        }
        self.advance();

        let mut out: Vec<Stmt> = Vec::new();
        let state_name = format!("{}__State", name);
        out.push(Stmt::new(
            StmtKind::Struct {
                name: state_name.clone(),
                fields: state_fields.clone(),
            },
            self.span_from(stmt_start),
        ));
        // Events are represented as synthetic structs for ABI extraction: Contract__Event__Name
        let mut event_map: Vec<(String, String)> = Vec::new();
        for (ev_name, ev_fields) in &events {
            let full = format!("{}__Event__{}", name, ev_name);
            event_map.push((ev_name.clone(), full.clone()));
            out.push(Stmt::new(
                StmtKind::Struct {
                    name: full,
                    fields: ev_fields.clone(),
                },
                self.span_from(stmt_start),
            ));
        }
        let state_field_names: Vec<String> = state_fields.iter().map(|(n, _)| n.clone()).collect();
        let method_names: Vec<String> = methods
            .iter()
            .filter_map(|m| {
                if let StmtKind::Function { name: fname, .. } = &m.kind {
                    Some(fname.clone())
                } else {
                    None
                }
            })
            .collect();
        for m in methods {
            if let StmtKind::Function {
                name: fname,
                params,
                return_type,
                body,
                exported,
            } = m.kind
            {
                let param_names: Vec<String> = params.iter().map(|p| p.name.clone()).collect();
                let mut new_params = vec![
                    Param {
                        name: "state".to_string(),
                        ty: Some(Type::Record(state_name.clone())),
                    },
                    Param {
                        name: "msg_sender".to_string(),
                        ty: Some(Type::Address),
                    },
                    Param {
                        name: "msg_value".to_string(),
                        ty: Some(Type::U256),
                    },
                    Param {
                        name: "tx_origin".to_string(),
                        ty: Some(Type::Address),
                    },
                    Param {
                        name: "tx_gas_price".to_string(),
                        ty: Some(Type::U256),
                    },
                    Param {
                        name: "block_number".to_string(),
                        ty: Some(Type::U256),
                    },
                    Param {
                        name: "block_timestamp".to_string(),
                        ty: Some(Type::U256),
                    },
                    Param {
                        name: "block_coinbase".to_string(),
                        ty: Some(Type::Address),
                    },
                ];
                new_params.extend(params);
                let body = Self::rewrite_contract_body(
                    body,
                    &name,
                    &state_field_names,
                    &param_names,
                    &event_map,
                    &method_names,
                );
                out.push(Stmt::new(
                    StmtKind::Function {
                        name: format!("{}__{}", name, fname),
                        params: new_params,
                        return_type,
                        body,
                        exported,
                    },
                    m.span,
                ));
            }
        }
        Ok(out)
    }

    fn rewrite_contract_expr(
        expr: Expr,
        contract_name: &str,
        state_fields: &[String],
        locals: &[String],
        event_map: &[(String, String)],
        method_names: &[String],
    ) -> Expr {
        use crate::ast::ExprKind;
        let span = expr.span;
        match expr.kind {
            ExprKind::Field(base, field) => {
                if let ExprKind::Identifier(ref name) = base.kind {
                    if name == "msg" && field == "sender" {
                        return Expr::new(ExprKind::Identifier("msg_sender".to_string()), span);
                    }
                    if name == "msg" && field == "value" {
                        return Expr::new(ExprKind::Identifier("msg_value".to_string()), span);
                    }
                    if name == "tx" && field == "origin" {
                        return Expr::new(ExprKind::Identifier("tx_origin".to_string()), span);
                    }
                    if name == "tx" && field == "gas_price" {
                        return Expr::new(ExprKind::Identifier("tx_gas_price".to_string()), span);
                    }
                    if name == "block" && field == "number" {
                        return Expr::new(ExprKind::Identifier("block_number".to_string()), span);
                    }
                    if name == "block" && field == "timestamp" {
                        return Expr::new(
                            ExprKind::Identifier("block_timestamp".to_string()),
                            span,
                        );
                    }
                    if name == "block" && field == "coinbase" {
                        return Expr::new(ExprKind::Identifier("block_coinbase".to_string()), span);
                    }
                }
                Expr::new(
                    ExprKind::Field(
                        Box::new(Self::rewrite_contract_expr(
                            *base,
                            contract_name,
                            state_fields,
                            locals,
                            event_map,
                            method_names,
                        )),
                        field,
                    ),
                    span,
                )
            }
            ExprKind::Identifier(name) => {
                if state_fields.iter().any(|f| f == &name) && !locals.iter().any(|l| l == &name) {
                    Expr::new(
                        ExprKind::Field(
                            Box::new(Expr::new(ExprKind::Identifier("state".to_string()), span)),
                            name,
                        ),
                        span,
                    )
                } else {
                    Expr::new(ExprKind::Identifier(name), span)
                }
            }
            ExprKind::Number(_)
            | ExprKind::U64(_)
            | ExprKind::Float(_)
            | ExprKind::Bool(_)
            | ExprKind::String(_) => expr,
            ExprKind::Call(n, args) => {
                let args = args
                    .into_iter()
                    .map(|a| {
                        Self::rewrite_contract_expr(
                            a,
                            contract_name,
                            state_fields,
                            locals,
                            event_map,
                            method_names,
                        )
                    })
                    .collect::<Vec<_>>();
                if method_names.iter().any(|m| m == &n) {
                    let mut full_args = vec![
                        Expr::new(ExprKind::Identifier("state".to_string()), span),
                        Expr::new(ExprKind::Identifier("msg_sender".to_string()), span),
                        Expr::new(ExprKind::Identifier("msg_value".to_string()), span),
                        Expr::new(ExprKind::Identifier("tx_origin".to_string()), span),
                        Expr::new(ExprKind::Identifier("tx_gas_price".to_string()), span),
                        Expr::new(ExprKind::Identifier("block_number".to_string()), span),
                        Expr::new(ExprKind::Identifier("block_timestamp".to_string()), span),
                        Expr::new(ExprKind::Identifier("block_coinbase".to_string()), span),
                    ];
                    full_args.extend(args);
                    return Expr::new(
                        ExprKind::Call(format!("{}__{}", contract_name, n), full_args),
                        span,
                    );
                }
                Expr::new(ExprKind::Call(n, args), span)
            }
            ExprKind::ModuleCall(m, n, args) => Expr::new(
                ExprKind::ModuleCall(
                    m,
                    n,
                    args.into_iter()
                        .map(|a| {
                            Self::rewrite_contract_expr(
                                a,
                                contract_name,
                                state_fields,
                                locals,
                                event_map,
                                method_names,
                            )
                        })
                        .collect(),
                ),
                span,
            ),
            ExprKind::Add(a, b) => Expr::new(
                ExprKind::Add(
                    Box::new(Self::rewrite_contract_expr(
                        *a,
                        contract_name,
                        state_fields,
                        locals,
                        event_map,
                        method_names,
                    )),
                    Box::new(Self::rewrite_contract_expr(
                        *b,
                        contract_name,
                        state_fields,
                        locals,
                        event_map,
                        method_names,
                    )),
                ),
                span,
            ),
            ExprKind::Sub(a, b) => Expr::new(
                ExprKind::Sub(
                    Box::new(Self::rewrite_contract_expr(
                        *a,
                        contract_name,
                        state_fields,
                        locals,
                        event_map,
                        method_names,
                    )),
                    Box::new(Self::rewrite_contract_expr(
                        *b,
                        contract_name,
                        state_fields,
                        locals,
                        event_map,
                        method_names,
                    )),
                ),
                span,
            ),
            ExprKind::Mul(a, b) => Expr::new(
                ExprKind::Mul(
                    Box::new(Self::rewrite_contract_expr(
                        *a,
                        contract_name,
                        state_fields,
                        locals,
                        event_map,
                        method_names,
                    )),
                    Box::new(Self::rewrite_contract_expr(
                        *b,
                        contract_name,
                        state_fields,
                        locals,
                        event_map,
                        method_names,
                    )),
                ),
                span,
            ),
            ExprKind::Div(a, b) => Expr::new(
                ExprKind::Div(
                    Box::new(Self::rewrite_contract_expr(
                        *a,
                        contract_name,
                        state_fields,
                        locals,
                        event_map,
                        method_names,
                    )),
                    Box::new(Self::rewrite_contract_expr(
                        *b,
                        contract_name,
                        state_fields,
                        locals,
                        event_map,
                        method_names,
                    )),
                ),
                span,
            ),
            ExprKind::Mod(a, b) => Expr::new(
                ExprKind::Mod(
                    Box::new(Self::rewrite_contract_expr(
                        *a,
                        contract_name,
                        state_fields,
                        locals,
                        event_map,
                        method_names,
                    )),
                    Box::new(Self::rewrite_contract_expr(
                        *b,
                        contract_name,
                        state_fields,
                        locals,
                        event_map,
                        method_names,
                    )),
                ),
                span,
            ),
            ExprKind::Array(items) => Expr::new(
                ExprKind::Array(
                    items
                        .into_iter()
                        .map(|e| {
                            Self::rewrite_contract_expr(
                                e,
                                contract_name,
                                state_fields,
                                locals,
                                event_map,
                                method_names,
                            )
                        })
                        .collect(),
                ),
                span,
            ),
            ExprKind::Index(a, b) => Expr::new(
                ExprKind::Index(
                    Box::new(Self::rewrite_contract_expr(
                        *a,
                        contract_name,
                        state_fields,
                        locals,
                        event_map,
                        method_names,
                    )),
                    Box::new(Self::rewrite_contract_expr(
                        *b,
                        contract_name,
                        state_fields,
                        locals,
                        event_map,
                        method_names,
                    )),
                ),
                span,
            ),
            ExprKind::RecordLit(n, fields) => {
                let mapped = event_map
                    .iter()
                    .find(|(e, _)| e == &n)
                    .map(|(_, full)| full.clone())
                    .unwrap_or(n);
                Expr::new(
                    ExprKind::RecordLit(
                        mapped,
                        fields
                            .into_iter()
                            .map(|(k, v)| {
                                (
                                    k,
                                    Self::rewrite_contract_expr(
                                        v,
                                        contract_name,
                                        state_fields,
                                        locals,
                                        event_map,
                                        method_names,
                                    ),
                                )
                            })
                            .collect(),
                    ),
                    span,
                )
            }
            ExprKind::Neg(a) => Expr::new(
                ExprKind::Neg(Box::new(Self::rewrite_contract_expr(
                    *a,
                    contract_name,
                    state_fields,
                    locals,
                    event_map,
                    method_names,
                ))),
                span,
            ),
            ExprKind::And(a, b) => Expr::new(
                ExprKind::And(
                    Box::new(Self::rewrite_contract_expr(
                        *a,
                        contract_name,
                        state_fields,
                        locals,
                        event_map,
                        method_names,
                    )),
                    Box::new(Self::rewrite_contract_expr(
                        *b,
                        contract_name,
                        state_fields,
                        locals,
                        event_map,
                        method_names,
                    )),
                ),
                span,
            ),
            ExprKind::Or(a, b) => Expr::new(
                ExprKind::Or(
                    Box::new(Self::rewrite_contract_expr(
                        *a,
                        contract_name,
                        state_fields,
                        locals,
                        event_map,
                        method_names,
                    )),
                    Box::new(Self::rewrite_contract_expr(
                        *b,
                        contract_name,
                        state_fields,
                        locals,
                        event_map,
                        method_names,
                    )),
                ),
                span,
            ),
            ExprKind::Not(a) => Expr::new(
                ExprKind::Not(Box::new(Self::rewrite_contract_expr(
                    *a,
                    contract_name,
                    state_fields,
                    locals,
                    event_map,
                    method_names,
                ))),
                span,
            ),
            ExprKind::Eq(a, b) => Expr::new(
                ExprKind::Eq(
                    Box::new(Self::rewrite_contract_expr(
                        *a,
                        contract_name,
                        state_fields,
                        locals,
                        event_map,
                        method_names,
                    )),
                    Box::new(Self::rewrite_contract_expr(
                        *b,
                        contract_name,
                        state_fields,
                        locals,
                        event_map,
                        method_names,
                    )),
                ),
                span,
            ),
            ExprKind::Ne(a, b) => Expr::new(
                ExprKind::Ne(
                    Box::new(Self::rewrite_contract_expr(
                        *a,
                        contract_name,
                        state_fields,
                        locals,
                        event_map,
                        method_names,
                    )),
                    Box::new(Self::rewrite_contract_expr(
                        *b,
                        contract_name,
                        state_fields,
                        locals,
                        event_map,
                        method_names,
                    )),
                ),
                span,
            ),
            ExprKind::Lt(a, b) => Expr::new(
                ExprKind::Lt(
                    Box::new(Self::rewrite_contract_expr(
                        *a,
                        contract_name,
                        state_fields,
                        locals,
                        event_map,
                        method_names,
                    )),
                    Box::new(Self::rewrite_contract_expr(
                        *b,
                        contract_name,
                        state_fields,
                        locals,
                        event_map,
                        method_names,
                    )),
                ),
                span,
            ),
            ExprKind::Le(a, b) => Expr::new(
                ExprKind::Le(
                    Box::new(Self::rewrite_contract_expr(
                        *a,
                        contract_name,
                        state_fields,
                        locals,
                        event_map,
                        method_names,
                    )),
                    Box::new(Self::rewrite_contract_expr(
                        *b,
                        contract_name,
                        state_fields,
                        locals,
                        event_map,
                        method_names,
                    )),
                ),
                span,
            ),
            ExprKind::Gt(a, b) => Expr::new(
                ExprKind::Gt(
                    Box::new(Self::rewrite_contract_expr(
                        *a,
                        contract_name,
                        state_fields,
                        locals,
                        event_map,
                        method_names,
                    )),
                    Box::new(Self::rewrite_contract_expr(
                        *b,
                        contract_name,
                        state_fields,
                        locals,
                        event_map,
                        method_names,
                    )),
                ),
                span,
            ),
            ExprKind::Ge(a, b) => Expr::new(
                ExprKind::Ge(
                    Box::new(Self::rewrite_contract_expr(
                        *a,
                        contract_name,
                        state_fields,
                        locals,
                        event_map,
                        method_names,
                    )),
                    Box::new(Self::rewrite_contract_expr(
                        *b,
                        contract_name,
                        state_fields,
                        locals,
                        event_map,
                        method_names,
                    )),
                ),
                span,
            ),
            ExprKind::Match(scrut, arms) => Expr::new(
                ExprKind::Match(
                    Box::new(Self::rewrite_contract_expr(
                        *scrut,
                        contract_name,
                        state_fields,
                        locals,
                        event_map,
                        method_names,
                    )),
                    arms.into_iter()
                        .map(|mut arm| {
                            arm.body = Self::rewrite_contract_expr(
                                arm.body,
                                contract_name,
                                state_fields,
                                locals,
                                event_map,
                                method_names,
                            );
                            arm
                        })
                        .collect(),
                ),
                span,
            ),
        }
    }

    fn rewrite_contract_stmt(
        stmt: Stmt,
        contract_name: &str,
        state_fields: &[String],
        locals: &mut Vec<String>,
        event_map: &[(String, String)],
        method_names: &[String],
    ) -> Stmt {
        use crate::ast::StmtKind;
        let span = stmt.span;
        let kind = match stmt.kind {
            StmtKind::Let { name, ty, value } => {
                let value = Self::rewrite_contract_expr(
                    value,
                    contract_name,
                    state_fields,
                    locals,
                    event_map,
                    method_names,
                );
                locals.push(name.clone());
                StmtKind::Let { name, ty, value }
            }
            StmtKind::Assign { name, value }
                if state_fields.iter().any(|f| f == &name)
                    && !locals.iter().any(|l| l == &name) =>
            {
                StmtKind::FieldAssign {
                    base: Box::new(Expr::new(
                        crate::ast::ExprKind::Identifier("state".to_string()),
                        span,
                    )),
                    field: name,
                    value: Self::rewrite_contract_expr(
                        value,
                        contract_name,
                        state_fields,
                        locals,
                        event_map,
                        method_names,
                    ),
                }
            }
            StmtKind::Assign { name, value } => StmtKind::Assign {
                name,
                value: Self::rewrite_contract_expr(
                    value,
                    contract_name,
                    state_fields,
                    locals,
                    event_map,
                    method_names,
                ),
            },
            StmtKind::FieldAssign { base, field, value } => StmtKind::FieldAssign {
                base: Box::new(Self::rewrite_contract_expr(
                    *base,
                    contract_name,
                    state_fields,
                    locals,
                    event_map,
                    method_names,
                )),
                field,
                value: Self::rewrite_contract_expr(
                    value,
                    contract_name,
                    state_fields,
                    locals,
                    event_map,
                    method_names,
                ),
            },
            StmtKind::IndexAssign { base, index, value } => StmtKind::IndexAssign {
                base: Box::new(Self::rewrite_contract_expr(
                    *base,
                    contract_name,
                    state_fields,
                    locals,
                    event_map,
                    method_names,
                )),
                index: Box::new(Self::rewrite_contract_expr(
                    *index,
                    contract_name,
                    state_fields,
                    locals,
                    event_map,
                    method_names,
                )),
                value: Box::new(Self::rewrite_contract_expr(
                    *value,
                    contract_name,
                    state_fields,
                    locals,
                    event_map,
                    method_names,
                )),
            },
            StmtKind::Expression(e) => StmtKind::Expression(Self::rewrite_contract_expr(
                e,
                contract_name,
                state_fields,
                locals,
                event_map,
                method_names,
            )),
            StmtKind::If {
                condition,
                then_body,
                else_body,
            } => {
                let condition = Self::rewrite_contract_expr(
                    condition,
                    contract_name,
                    state_fields,
                    locals,
                    event_map,
                    method_names,
                );
                let mut then_locals = locals.clone();
                let then_body = then_body
                    .into_iter()
                    .map(|s| {
                        Self::rewrite_contract_stmt(
                            s,
                            contract_name,
                            state_fields,
                            &mut then_locals,
                            event_map,
                            method_names,
                        )
                    })
                    .collect();
                let else_body = else_body.map(|b| {
                    let mut else_locals = locals.clone();
                    b.into_iter()
                        .map(|s| {
                            Self::rewrite_contract_stmt(
                                s,
                                contract_name,
                                state_fields,
                                &mut else_locals,
                                event_map,
                                method_names,
                            )
                        })
                        .collect()
                });
                StmtKind::If {
                    condition,
                    then_body,
                    else_body,
                }
            }
            StmtKind::While { condition, body } => {
                let condition = Self::rewrite_contract_expr(
                    condition,
                    contract_name,
                    state_fields,
                    locals,
                    event_map,
                    method_names,
                );
                let mut body_locals = locals.clone();
                let body = body
                    .into_iter()
                    .map(|s| {
                        Self::rewrite_contract_stmt(
                            s,
                            contract_name,
                            state_fields,
                            &mut body_locals,
                            event_map,
                            method_names,
                        )
                    })
                    .collect();
                StmtKind::While { condition, body }
            }
            StmtKind::Return(Some(e)) => StmtKind::Return(Some(Self::rewrite_contract_expr(
                e,
                contract_name,
                state_fields,
                locals,
                event_map,
                method_names,
            ))),
            StmtKind::Panic(e) => StmtKind::Panic(Self::rewrite_contract_expr(
                e,
                contract_name,
                state_fields,
                locals,
                event_map,
                method_names,
            )),
            StmtKind::Block(stmts) => {
                let mut block_locals = locals.clone();
                StmtKind::Block(
                    stmts
                        .into_iter()
                        .map(|s| {
                            Self::rewrite_contract_stmt(
                                s,
                                contract_name,
                                state_fields,
                                &mut block_locals,
                                event_map,
                                method_names,
                            )
                        })
                        .collect(),
                )
            }
            StmtKind::ForScope { name, body } => {
                let mut loop_locals = locals.clone();
                StmtKind::ForScope {
                    name,
                    body: body
                        .into_iter()
                        .map(|s| {
                            Self::rewrite_contract_stmt(
                                s,
                                contract_name,
                                state_fields,
                                &mut loop_locals,
                                event_map,
                                method_names,
                            )
                        })
                        .collect(),
                }
            }
            StmtKind::TryCatch {
                try_body,
                catch_var,
                catch_body,
            } => {
                let mut try_locals = locals.clone();
                let try_body = try_body
                    .into_iter()
                    .map(|s| {
                        Self::rewrite_contract_stmt(
                            s,
                            contract_name,
                            state_fields,
                            &mut try_locals,
                            event_map,
                            method_names,
                        )
                    })
                    .collect();
                let mut catch_locals = locals.clone();
                if let Some(ref v) = catch_var {
                    catch_locals.push(v.clone());
                }
                let catch_body = catch_body
                    .into_iter()
                    .map(|s| {
                        Self::rewrite_contract_stmt(
                            s,
                            contract_name,
                            state_fields,
                            &mut catch_locals,
                            event_map,
                            method_names,
                        )
                    })
                    .collect();
                StmtKind::TryCatch {
                    try_body,
                    catch_var,
                    catch_body,
                }
            }
            other => other,
        };
        Stmt::new(kind, span)
    }

    fn rewrite_contract_body(
        body: Vec<Stmt>,
        contract_name: &str,
        state_fields: &[String],
        param_names: &[String],
        event_map: &[(String, String)],
        method_names: &[String],
    ) -> Vec<Stmt> {
        let mut locals = param_names.to_vec();
        locals.push("state".to_string());
        locals.push("msg_sender".to_string());
        locals.push("msg_value".to_string());
        locals.push("tx_origin".to_string());
        locals.push("tx_gas_price".to_string());
        locals.push("block_number".to_string());
        locals.push("block_timestamp".to_string());
        locals.push("block_coinbase".to_string());
        let mut out: Vec<Stmt> = Vec::new();
        // MVP intrinsic gas hook (host/runtime charged; deterministic amount).
        out.push(Stmt::new(
            StmtKind::Expression(Expr::new(
                ExprKind::Call(
                    "gas_charge".to_string(),
                    vec![Expr::new(ExprKind::Number(1), Span::default())],
                ),
                Span::default(),
            )),
            Span::default(),
        ));
        out.extend(body.into_iter().map(|s| {
            Self::rewrite_contract_stmt(
                s,
                contract_name,
                state_fields,
                &mut locals,
                event_map,
                method_names,
            )
        }));
        out
    }

    fn parse_export_function(&mut self) -> Result<Stmt, CompileError> {
        // No span captured here: `parse_function` records the `fn` keyword, which
        // is where the declaration it produces actually starts, and this function
        // only checks that the `fn` is there at all.
        self.advance();

        if self.current != Token::Fn {
            return Err(CompileError::syntax_error(
                "Expected 'fn' after 'export'",
                self.file.clone(),
                self.lexer.line,
                self.lexer.column,
            )
            .help("Only functions can be exported. Example: export fn add(a, b) { }"));
        }

        self.parse_function(true)
    }

    fn parse_function(&mut self, exported: bool) -> Result<Stmt, CompileError> {
        // Where this statement began, for its span. See RFC 0006.
        let stmt_start = self.lexer.token_start;
        self.advance();

        let name = match &self.current {
            Token::Identifier(name) => name.clone(),
            _ => {
                return Err(CompileError::syntax_error(
                    "Expected function name",
                    self.file.clone(),
                    self.lexer.line,
                    self.lexer.column,
                )
                .help("Function names must be valid identifiers"));
            }
        };

        self.advance();

        let mut params = Vec::new();
        if let Token::LParen = self.current {
            self.advance();

            while self.current != Token::RParen && self.current != Token::Eof {
                if let Token::Identifier(param) = &self.current {
                    let param = param.clone();
                    self.advance();
                    params.push(self.parse_optional_type(param)?);

                    if let Token::Comma = self.current {
                        self.advance();
                    }
                } else {
                    return Err(CompileError::syntax_error(
                        "Expected parameter name",
                        self.file.clone(),
                        self.lexer.line,
                        self.lexer.column,
                    ));
                }
            }

            if let Token::RParen = self.current {
                self.advance();
            }
        }

        // `-> type`, if it is there. RFC 0008.
        //
        // Lexed as `Minus` then `Greater` because the lexer has no `->` token and
        // adding one would have to not collide with `=>` for a match arm. It is
        // the only two-token operator in the grammar, and the help text below
        // says so rather than leaving a reader to guess why `-` and `>` are
        // separate.
        let return_type = if self.current == Token::Minus {
            // Two tokens: `-` then `>`. The first `advance` consumes the minus, the
            // second the greater-than, and only then is the type name in front of
            // us. Written as one advance the type name is read as the `>`, which
            // is the mistake that made the first version of this reject every
            // annotation with "Expected a type name after '->'".
            self.advance();
            if self.current == Token::Greater {
                self.advance();
            }

            match &self.current {
                Token::Identifier(_) => {
                    Some(self.parse_type_annotation("Expected a type name after '->'")?)
                }
                // `-> (string, string)`, as `stdlib/crypto.ax` is written. A
                // tuple is a separate feature and reporting it as a missing type
                // name points a reader at the wrong problem entirely.
                Token::LParen => {
                    return Err(CompileError::syntax_error(
                        "a tuple return type is not supported",
                        self.file.clone(),
                        self.lexer.line,
                        self.lexer.column,
                    )
                    .help(
                        "A function returns one value, so `-> (string, string)` has nowhere \
                         to put the second. Return a record, or return one value and write \
                         the other somewhere else",
                    ));
                }
                _ => {
                    return Err(CompileError::syntax_error(
                        "Expected a type name after '->'",
                        self.file.clone(),
                        self.lexer.line,
                        self.lexer.column,
                    )
                    .help(
                        "A return annotation is `-> type`: `-> int`, `-> string`, \
                         `-> array<array<int>>`, or the name of a record. An arrow with nothing \
                         after it is a typo rather than an intent",
                    ));
                }
            }
        } else {
            None
        };

        // A body is required. This used to fall back to an empty one, which was
        // not a harmless default: a function written with a return type
        // annotation - `fn add(a: int, b: int) -> int { ... }` - left the `->`
        // unconsumed here, so the body was dropped and the top-level loop went
        // on to skip `->`, `int` and the rest of the block as unrecognised
        // tokens. Every such function compiled to `i32.const 0; return`, so
        // `examples/math-package` and `examples/ai-tools-package` built cleanly
        // and every function in them returned zero. The body is the program;
        // reading a function without one and carrying on cannot be right.
        if self.current != Token::LBrace {
            return Err(self.missing_function_body(&name));
        }

        self.advance();
        let body = self.parse_block()?;
        // The closing brace is required, not assumed. `parse_block` stops at
        // end of input as well as at `}`, so an unclosed body returned
        // whatever it had read and the rest of the file was swallowed by
        // the top-level loop - a program missing its `}` compiled to a
        // valid, near-empty module that ran and printed nothing. `if` and
        // `while` have always checked; a function body did not.
        if self.current != Token::RBrace {
            return Err(CompileError::syntax_error(
                "Expected '}' to close the function body",
                self.file.clone(),
                self.lexer.line,
                self.lexer.column,
            ));
        }
        self.advance();

        Ok(Stmt::new(
            StmtKind::Function {
                name,
                params,
                return_type,
                body,
                exported,
            },
            self.span_from(stmt_start),
        ))
    }

    /// Whether `token` can begin an expression.
    ///
    /// Written as the complement — the tokens that provably cannot start one —
    /// so that an expression head is never named here by accident. `return`
    /// reads this to decide whether it has a value.
    ///
    /// Excluded on purpose: `Match`, which is an expression (`return match n {
    /// ... }`), and `True`/`False`. Also every operator, since `return -1` and
    /// `return !flag` are expressions and `Minus`/`Bang` lead them.
    ///
    /// Failing to list a token that cannot start an expression only restores
    /// the behaviour this predicate replaced: `return <token>` is rejected by
    /// `parse_expression` with the same message as before. Accepting a token
    /// that cannot start one is the failure that would take a working program
    /// away, and that direction is closed by writing the list from the tokens
    /// that cannot appear.
    fn starts_expression(token: &Token) -> bool {
        !matches!(
            token,
            // Block and call delimiters, the optional statement terminator, and
            // end of input: nothing follows a `return` here, so there is no
            // value to parse. This is the `return }` and `return;` case.
            Token::RBrace
                | Token::RParen
                | Token::RBracket
                | Token::Semi
                | Token::Eof
                // Every keyword that introduces a statement or a declaration.
                // The grammar has no `if` or `let` expressions, so none of them
                // is an expression head — `return` before one of these is a
                // bare return followed by that statement.
                | Token::Let
                | Token::Return
                | Token::If
                | Token::Else
                | Token::While
                | Token::For
                | Token::Break
                | Token::Continue
                | Token::Panic
                | Token::Try
                | Token::Catch
                | Token::Fn
                | Token::Import
                | Token::Export
                | Token::Struct
                // Punctuation that can only appear after something else.
                | Token::Colon
                | Token::Comma
        )
    }

    fn parse_block(&mut self) -> Result<Vec<Stmt>, CompileError> {
        let mut stmts = Vec::new();

        while self.current != Token::RBrace && self.current != Token::Eof {
            stmts.push(self.parse_statement()?);
            // An optional terminator. Skipping a run of them keeps a stray `;;`
            // from producing a statement with no expression in it.
            while matches!(self.current, Token::Semi) {
                self.advance();
            }
        }

        Ok(stmts)
    }

    fn parse_statement(&mut self) -> Result<Stmt, CompileError> {
        // Where this statement began, for its span. See RFC 0006.
        let stmt_start = self.lexer.token_start;
        match &self.current {
            Token::Let => {
                self.advance();

                let name = match &self.current {
                    Token::Identifier(n) => n.clone(),
                    _ => {
                        return Err(CompileError::syntax_error(
                            "Expected variable name after 'let'",
                            self.file.clone(),
                            self.lexer.line,
                            self.lexer.column,
                        ));
                    }
                };

                self.advance();

                // `let x: T = v`, with the type optional.
                let declared = if matches!(self.current, Token::Colon) {
                    Some(self.parse_optional_type(name.clone())?.ty)
                } else {
                    None
                };

                if let Token::Assign = self.current {
                    self.advance();
                } else {
                    return Err(CompileError::syntax_error(
                        "Expected '=' after variable name",
                        self.file.clone(),
                        self.lexer.line,
                        self.lexer.column,
                    ));
                }

                let value = self.parse_expression()?;

                Ok(Stmt::new(
                    StmtKind::Let {
                        name,
                        ty: declared.flatten(),
                        value,
                    },
                    self.span_from(stmt_start),
                ))
            }
            Token::While => self.parse_while(),
            Token::For => self.parse_for(),
            Token::Break => {
                self.advance();
                Ok(Stmt::new(StmtKind::Break, self.span_from(stmt_start)))
            }
            Token::Continue => {
                self.advance();
                Ok(Stmt::new(StmtKind::Continue, self.span_from(stmt_start)))
            }
            Token::If => {
                self.advance();

                let condition = self.parse_expression()?;

                if self.current != Token::LBrace {
                    return Err(CompileError::syntax_error(
                        "Expected '{' after if condition",
                        self.file.clone(),
                        self.lexer.line,
                        self.lexer.column,
                    ));
                }
                self.advance();

                let then_body = self.parse_block()?;

                if self.current != Token::RBrace {
                    return Err(CompileError::syntax_error(
                        "Expected '}' after if body",
                        self.file.clone(),
                        self.lexer.line,
                        self.lexer.column,
                    ));
                }
                self.advance();

                let else_body = if self.current == Token::Else {
                    self.advance();

                    // `else if cond { ... }` — the chain form, written as the
                    // nested `else { if cond { ... } }` the AST already models.
                    //
                    // Desugared here rather than added to the grammar so that
                    // nothing downstream sees a shape it did not already answer
                    // for: the return-path analysis, lowering, and codegen all
                    // keep treating an `if` inside an `else` exactly as they
                    // did, and the chain inherits their existing behaviour
                    // instead of needing a second implementation of it. A chain
                    // of any length recurses through this same branch.
                    if self.current == Token::If {
                        let nested = self.parse_statement()?;
                        Some(vec![nested])
                    } else {
                        if self.current != Token::LBrace {
                            return Err(CompileError::syntax_error(
                                "Expected '{' or 'if' after else",
                                self.file.clone(),
                                self.lexer.line,
                                self.lexer.column,
                            )
                            .help(
                                "An else ends with a block, or continues the chain with \
                                 another condition: `else { ... }` or `else if cond { ... }`",
                            ));
                        }
                        self.advance();

                        let body = self.parse_block()?;

                        if self.current != Token::RBrace {
                            return Err(CompileError::syntax_error(
                                "Expected '}' after else body",
                                self.file.clone(),
                                self.lexer.line,
                                self.lexer.column,
                            ));
                        }
                        self.advance();

                        Some(body)
                    }
                } else {
                    None
                };

                Ok(Stmt::new(
                    StmtKind::If {
                        condition,
                        then_body,
                        else_body,
                    },
                    self.span_from(stmt_start),
                ))
            }
            Token::Return => {
                // Read before the advance: `token_start` is the start of the
                // token produced last, which at this point is the `return`, and
                // `advance` moves it to the one after it.
                let return_line = self.lexer.token_start.line;
                self.advance();
                // A `return` with no value: `fn f() { return }`, and the
                // early-return form `if c { return }`. Decided by looking at
                // what follows rather than by a new keyword, because there is
                // nothing to distinguish a bare return from a valued one except
                // whether a value is there.
                //
                // Two conditions, both required (RFC 0011 §1.2): the value must
                // begin on the `return`'s own line, and it must be a token that
                // can begin an expression. The second is the old test, so a
                // valued return is unaffected — `return x`, `return -1`,
                // `return f(1)` and `return match n { ... }` still parse the
                // expression they always did. Only the first token's line is
                // asked about, so a value that wraps keeps working:
                // `return add(` with the arguments below it is still valued.
                // A token missing from the list keeps the old behaviour exactly
                // — `parse_expression` rejects it — which is the direction that
                // cannot accept a program wrongly.
                //
                // The first condition is what stops a statement written after a
                // bare `return` from being read as its value. Whitespace and
                // comments are skipped before a token is produced, so a comment
                // or a blank line between them leaves the next token on a later
                // line and the `return` stays bare.
                let same_line = self.lexer.token_start.line == return_line;
                let expr = if same_line && Self::starts_expression(&self.current) {
                    Some(self.parse_expression()?)
                } else {
                    None
                };
                Ok(Stmt::new(
                    StmtKind::Return(expr),
                    self.span_from(stmt_start),
                ))
            }
            Token::Panic => {
                // STEP 48: Parse panic statement: panic("message")
                self.advance(); // consume 'panic'

                // Expect (
                if self.current != Token::LParen {
                    return Err(CompileError::syntax_error(
                        "Expected '(' after 'panic'",
                        self.file.clone(),
                        self.lexer.line,
                        self.lexer.column,
                    ));
                }
                self.advance(); // consume '('

                // Parse the error message expression
                let expr = self.parse_expression()?;

                // Expect )
                if self.current != Token::RParen {
                    return Err(CompileError::syntax_error(
                        "Expected ')' after panic message",
                        self.file.clone(),
                        self.lexer.line,
                        self.lexer.column,
                    ));
                }
                self.advance(); // consume ')'

                Ok(Stmt::new(StmtKind::Panic(expr), self.span_from(stmt_start)))
            }
            Token::Try => {
                self.advance(); // consume 'try'

                // Expect {
                if self.current != Token::LBrace {
                    return Err(CompileError::syntax_error(
                        "Expected '{' after try",
                        self.file.clone(),
                        self.lexer.line,
                        self.lexer.column,
                    ));
                }
                self.advance(); // consume '{'

                let try_body = self.parse_block()?;

                // Expect }
                if self.current != Token::RBrace {
                    return Err(CompileError::syntax_error(
                        "Expected '}' after try body",
                        self.file.clone(),
                        self.lexer.line,
                        self.lexer.column,
                    ));
                }
                self.advance(); // consume '}'

                // Expect 'catch'
                if self.current != Token::Catch {
                    return Err(CompileError::syntax_error(
                        "Expected 'catch' after try block",
                        self.file.clone(),
                        self.lexer.line,
                        self.lexer.column,
                    ));
                }
                self.advance(); // consume 'catch'

                // Optional error variable: catch(error)
                let catch_var = if self.current == Token::LParen {
                    self.advance(); // consume '('
                    let var_name = match &self.current {
                        Token::Identifier(name) => name.clone(),
                        _ => {
                            return Err(CompileError::syntax_error(
                                "Expected variable name after '(' in catch",
                                self.file.clone(),
                                self.lexer.line,
                                self.lexer.column,
                            ));
                        }
                    };
                    self.advance(); // consume variable name
                    if self.current != Token::RParen {
                        return Err(CompileError::syntax_error(
                            "Expected ')' after catch variable",
                            self.file.clone(),
                            self.lexer.line,
                            self.lexer.column,
                        ));
                    }
                    self.advance(); // consume ')'
                    Some(var_name)
                } else {
                    None
                };

                // Expect {
                if self.current != Token::LBrace {
                    return Err(CompileError::syntax_error(
                        "Expected '{' after catch",
                        self.file.clone(),
                        self.lexer.line,
                        self.lexer.column,
                    ));
                }
                self.advance(); // consume '{'

                let catch_body = self.parse_block()?;

                // Expect }
                if self.current != Token::RBrace {
                    return Err(CompileError::syntax_error(
                        "Expected '}' after catch body",
                        self.file.clone(),
                        self.lexer.line,
                        self.lexer.column,
                    ));
                }
                self.advance(); // consume '}'

                Ok(Stmt::new(
                    StmtKind::TryCatch {
                        try_body,
                        catch_var,
                        catch_body,
                    },
                    self.span_from(stmt_start),
                ))
            }
            Token::Identifier(_) => {
                // Could be assignment: name = value, or just an expression (function call, etc.)
                // We need to peek ahead to distinguish
                // For now, parse as expression and it will handle function calls
                let expr = self.parse_expression()?;

                // Check if it's an assignment we just parsed
                if let ExprKind::Identifier(name) = &expr.kind {
                    if let Token::Assign = self.current {
                        self.advance(); // consume '='
                        let value = self.parse_expression()?;
                        return Ok(Stmt::new(
                            StmtKind::Assign {
                                name: name.clone(),
                                value,
                            },
                            self.span_from(stmt_start),
                        ));
                    }
                }

                // An index is a postfix, so `a[i] = v` arrives here with the
                // `a[i]` already parsed. Catching it here rather than as an
                // assignment expression keeps assignment a statement, which is
                // what it already is for plain names.
                if let ExprKind::Index(base, index) = &expr.kind {
                    if let Token::Assign = self.current {
                        self.advance();
                        let value = self.parse_expression()?;
                        return Ok(Stmt::new(
                            StmtKind::IndexAssign {
                                base: base.clone(),
                                index: index.clone(),
                                value: Box::new(value),
                            },
                            self.span_from(stmt_start),
                        ));
                    }
                }

                // A field read is a postfix too, so `p.x = v` arrives with the
                // `p.x` already parsed. Kept as its own statement rather than
                // folded into `Assign`, because a field is not a name in this
                // scope and the base has to be evaluated once.
                if let ExprKind::Field(base, field) = &expr.kind {
                    if let Token::Assign = self.current {
                        self.advance();
                        let value = self.parse_expression()?;
                        return Ok(Stmt::new(
                            StmtKind::FieldAssign {
                                base: base.clone(),
                                field: field.clone(),
                                value,
                            },
                            self.span_from(stmt_start),
                        ));
                    }
                }

                Ok(Stmt::new(
                    StmtKind::Expression(expr),
                    self.span_from(stmt_start),
                ))
            }
            _ => {
                let expr = self.parse_expression()?;
                Ok(Stmt::new(
                    StmtKind::Expression(expr),
                    self.span_from(stmt_start),
                ))
            }
        }
    }

    /// Parse `for name in start..end { body }` or `for name in array { body }`.
    ///
    /// The loop body is rewritten into ordinary bindings and a `while`, while
    /// `ForScope` preserves the source loop variable when it shadows a name:
    ///
    /// ```text
    /// let name = start - 1
    /// while true {
    ///   name = name + 1
    ///   if name >= end { break }
    ///   body
    /// }
    /// ```
    ///
    /// Incrementing at the top means `continue` advances to the next value.
    /// The range is half-open, matching `0..10` being ten iterations. Array
    /// loops similarly bind the array once, then index it until `len` is reached.
    fn parse_for(&mut self) -> Result<Stmt, CompileError> {
        // Every node the desugaring below invents - the `i = i + 1` increment, the
        // `i >= end` test, the `i = start - 1` - is given the span of the whole
        // `for` loop. That is not where the increment is written, because the
        // increment is not written at all: it does not exist in the source. The
        // `for` loop is the thing a user typed and the thing these nodes belong
        // to, so a diagnostic about one of them points at the loop, which is a
        // line the user can find.
        let for_span_start = self.lexer.token_start;
        self.advance(); // consume 'for'

        let name = match &self.current {
            Token::Identifier(n) => n.clone(),
            _ => {
                return Err(CompileError::syntax_error(
                    "Expected loop variable after 'for'",
                    self.file.clone(),
                    self.lexer.line,
                    self.lexer.column,
                )
                .help("Example: for i in 0..10 { ... }"));
            }
        };
        self.advance();

        let is_in = matches!(&self.current, Token::Identifier(word) if word == "in");
        if !is_in {
            return Err(CompileError::syntax_error(
                "Expected 'in' after the loop variable",
                self.file.clone(),
                self.lexer.line,
                self.lexer.column,
            )
            .help("Example: for i in 0..10 { ... }"));
        }
        self.advance();

        let start_or_array = self.parse_additive()?;
        let range_end = if self.current == Token::DotDot {
            self.advance();
            Some(self.parse_additive()?)
        } else {
            None
        };

        if self.current != Token::LBrace {
            return Err(CompileError::syntax_error(
                "Expected '{' after the for loop range or array",
                self.file.clone(),
                self.lexer.line,
                self.lexer.column,
            ));
        }
        self.advance();

        let body = self.parse_block()?;

        if self.current != Token::RBrace {
            return Err(CompileError::syntax_error(
                "Expected '}' after for loop body",
                self.file.clone(),
                self.lexer.line,
                self.lexer.column,
            ));
        }
        self.advance();

        // The increment goes at the *top* of the body and the bound is tested
        // after it, with the variable starting one below `start`. That is what
        // makes `continue` work: it branches back to the top of the loop, so an
        // increment at the bottom would be skipped and the loop would never
        // end. Starting from `start - 1` keeps the first iteration at `start`
        // while putting the increment on the path `continue` takes.
        // Closed after the body, so a synthetic node covers the whole loop.
        let for_span = self.span_from(for_span_start);
        // Both closures carry the whole loop's span, for the reason given where
        // `for_span_start` is captured: the increment, the bound test and the
        // starting assignment are not written anywhere, so the loop is the only
        // place a diagnostic about one of them can point.
        let synth = |kind: ExprKind| Expr::new(kind, for_span);
        let synth_stmt = |kind: StmtKind| Stmt::new(kind, for_span);

        let block = if let Some(end) = range_end {
            let mut inner = vec![
                synth_stmt(StmtKind::Assign {
                    name: name.clone(),
                    value: synth(ExprKind::Add(
                        Box::new(synth(ExprKind::Identifier(name.clone()))),
                        Box::new(synth(ExprKind::Number(1))),
                    )),
                }),
                synth_stmt(StmtKind::If {
                    condition: synth(ExprKind::Ge(
                        Box::new(synth(ExprKind::Identifier(name.clone()))),
                        Box::new(end),
                    )),
                    then_body: vec![synth_stmt(StmtKind::Break)],
                    else_body: None,
                }),
            ];
            inner.extend(body);

            vec![
                synth_stmt(StmtKind::Let {
                    name: name.clone(),
                    ty: None,
                    value: synth(ExprKind::Sub(
                        Box::new(start_or_array),
                        Box::new(synth(ExprKind::Number(1))),
                    )),
                }),
                synth_stmt(StmtKind::While {
                    // A continue returns to the increment before testing the bound.
                    condition: synth(ExprKind::Bool(true)),
                    body: inner,
                }),
            ]
        } else {
            // These names cannot collide with source identifiers: the lexer
            // cannot produce a NUL byte inside an identifier.
            let array_name = format!(
                "\0__astrixa_for_array_{}_{}",
                for_span_start.line, for_span_start.column
            );
            let index_name = format!(
                "\0__astrixa_for_index_{}_{}",
                for_span_start.line, for_span_start.column
            );
            let array = || synth(ExprKind::Identifier(array_name.clone()));
            let index = || synth(ExprKind::Identifier(index_name.clone()));

            let mut inner = vec![
                synth_stmt(StmtKind::Assign {
                    name: index_name.clone(),
                    value: synth(ExprKind::Add(
                        Box::new(index()),
                        Box::new(synth(ExprKind::Number(1))),
                    )),
                }),
                synth_stmt(StmtKind::If {
                    condition: synth(ExprKind::Ge(
                        Box::new(index()),
                        Box::new(synth(ExprKind::Call("len".to_string(), vec![array()]))),
                    )),
                    then_body: vec![synth_stmt(StmtKind::Break)],
                    else_body: None,
                }),
                synth_stmt(StmtKind::Let {
                    name: name.clone(),
                    ty: None,
                    value: synth(ExprKind::Index(Box::new(array()), Box::new(index()))),
                }),
            ];
            inner.extend(body);

            vec![
                synth_stmt(StmtKind::Let {
                    name: array_name,
                    ty: None,
                    value: start_or_array,
                }),
                synth_stmt(StmtKind::Let {
                    name: index_name,
                    ty: None,
                    value: synth(ExprKind::Sub(
                        Box::new(synth(ExprKind::Number(0))),
                        Box::new(synth(ExprKind::Number(1))),
                    )),
                }),
                synth_stmt(StmtKind::While {
                    condition: synth(ExprKind::Bool(true)),
                    body: inner,
                }),
            ]
        };

        Ok(Stmt::new(
            StmtKind::ForScope { name, body: block },
            self.span_from(for_span_start),
        ))
    }

    fn parse_while(&mut self) -> Result<Stmt, CompileError> {
        // Where this statement began, for its span. See RFC 0006.
        let stmt_start = self.lexer.token_start;
        self.advance(); // consume 'while'

        let condition = self.parse_expression()?;

        if self.current != Token::LBrace {
            return Err(CompileError::syntax_error(
                "Expected '{' after while condition",
                self.file.clone(),
                self.lexer.line,
                self.lexer.column,
            ));
        }
        self.advance(); // consume '{'

        let body = self.parse_block()?;

        if self.current != Token::RBrace {
            return Err(CompileError::syntax_error(
                "Expected '}' after while body",
                self.file.clone(),
                self.lexer.line,
                self.lexer.column,
            ));
        }
        self.advance(); // consume '}'

        Ok(Stmt::new(
            StmtKind::While { condition, body },
            self.span_from(stmt_start),
        ))
    }

    /// A span from `start` to wherever the lexer has reached.
    ///
    /// The parser records `self.lexer.token_start` on entry to a production and
    /// closes the span on the way out, so a span always runs from the first
    /// character of the expression to just past its last. For a binary operator
    /// that is from the start of the left operand to the end of the right, which
    /// is the whole expression rather than the operator in the middle — a squiggle
    /// under `count + name` is more use to a reader than one under `+`.
    fn span_from(&self, start: Pos) -> Span {
        Span {
            start,
            end: self.end_pos(),
        }
    }

    /// The position just past the token in `self.current`.
    ///
    /// `lexer.line`/`column` describe the character after the token that was last
    /// read, which is exactly the end of what has been parsed so far.
    fn end_pos(&self) -> Pos {
        Pos {
            line: self.lexer.line,
            column: self.lexer.column,
        }
    }

    fn parse_expression(&mut self) -> Result<Expr, CompileError> {
        self.parse_or()
    }

    /// Parse `a || b`. Lowest precedence of the operators here, so
    /// `a || b && c` reads as `a || (b && c)`.
    fn parse_or(&mut self) -> Result<Expr, CompileError> {
        let mut left = self.parse_and()?;

        while self.current == Token::OrOr {
            self.advance();
            let right = self.parse_and()?;
            let start = left.span.start;
            left = Expr::new(
                ExprKind::Or(Box::new(left), Box::new(right)),
                self.span_from(start),
            );
        }

        Ok(left)
    }

    /// Parse `a && b`, and a leading `!a`.
    fn parse_and(&mut self) -> Result<Expr, CompileError> {
        let mut left = self.parse_not()?;

        while self.current == Token::AndAnd {
            self.advance();
            let right = self.parse_not()?;
            let start = left.span.start;
            left = Expr::new(
                ExprKind::And(Box::new(left), Box::new(right)),
                self.span_from(start),
            );
        }

        Ok(left)
    }

    /// Parse `!a`.
    ///
    /// Bound tighter than `&&`, which is what makes `!a && b` mean
    /// `(!a) && b` - the reading every language that has these uses.
    fn parse_not(&mut self) -> Result<Expr, CompileError> {
        let start = self.lexer.token_start;

        if self.current == Token::Bang {
            self.advance();
            let operand = self.parse_not()?;
            return Ok(Expr::new(
                ExprKind::Not(Box::new(operand)),
                self.span_from(start),
            ));
        }

        self.parse_comparison()
    }

    /// Parse comparison expressions: a > b, a < b, etc.
    fn parse_comparison(&mut self) -> Result<Expr, CompileError> {
        let mut left = self.parse_additive()?;

        while matches!(
            self.current,
            Token::Greater
                | Token::Less
                | Token::GreaterEqual
                | Token::LessEqual
                | Token::EqualEqual
                | Token::NotEqual
        ) {
            let op = self.current.clone();
            self.advance();
            let right = self.parse_additive()?;

            let start = left.span.start;
            let kind = match op {
                Token::Greater => ExprKind::Gt(Box::new(left), Box::new(right)),
                Token::Less => ExprKind::Lt(Box::new(left), Box::new(right)),
                Token::GreaterEqual => ExprKind::Ge(Box::new(left), Box::new(right)),
                Token::LessEqual => ExprKind::Le(Box::new(left), Box::new(right)),
                Token::EqualEqual => ExprKind::Eq(Box::new(left), Box::new(right)),
                Token::NotEqual => ExprKind::Ne(Box::new(left), Box::new(right)),
                _ => unreachable!(),
            };
            left = Expr::new(kind, self.span_from(start));
        }

        Ok(left)
    }

    /// Parse additive expressions (lowest precedence): a + b - c
    fn parse_additive(&mut self) -> Result<Expr, CompileError> {
        let mut left = self.parse_multiplicative()?;

        while matches!(self.current, Token::Plus | Token::Minus) {
            let op = self.current.clone();
            self.advance();
            let right = self.parse_multiplicative()?;

            let start = left.span.start;
            let kind = match op {
                Token::Plus => ExprKind::Add(Box::new(left), Box::new(right)),
                Token::Minus => ExprKind::Sub(Box::new(left), Box::new(right)),
                _ => unreachable!(),
            };
            left = Expr::new(kind, self.span_from(start));
        }

        Ok(left)
    }

    /// Parse a unary minus: `-a`.
    ///
    /// Sits between the multiplicative operators and `parse_call`, so it binds
    /// tighter than every binary operator. `-a * b` is `(-a) * b` and `a * -b` is
    /// `a * (-b)`, which is what a reader expects from a `-` in any language that
    /// has one — and it needs no precedence rule of its own, because a production
    /// further up the chain binds tighter by construction.
    ///
    /// It recurses on itself, which is what makes `-a * -b` parse. Without the
    /// recursion the right-hand side of a binary operator could not begin with a
    /// minus, so `a - -b` would be a syntax error — the usual reason
    /// implementations leave unary minus out, and the reason a reader meets it as
    /// an inconsistency rather than a missing feature.
    ///
    /// A negative integer literal is *not* a thing: the lexer rejects a leading
    /// `-` on a number, so `-42` is this applied to `42`. That is the right
    /// decomposition — the same one every other language makes — and it means a
    /// negated literal and a negated variable are the same expression.
    fn parse_unary(&mut self) -> Result<Expr, CompileError> {
        let start = self.lexer.token_start;

        if self.current == Token::Minus {
            self.advance();
            let operand = self.parse_unary()?;
            return Ok(Expr::new(
                ExprKind::Neg(Box::new(operand)),
                self.span_from(start),
            ));
        }

        self.parse_call()
    }

    /// Parse multiplicative expressions (higher precedence): a * b / c % d
    fn parse_multiplicative(&mut self) -> Result<Expr, CompileError> {
        let mut left = self.parse_unary()?;

        while matches!(self.current, Token::Star | Token::Slash | Token::Percent) {
            let op = self.current.clone();
            self.advance();
            let right = self.parse_unary()?;

            let start = left.span.start;
            let kind = match op {
                Token::Star => ExprKind::Mul(Box::new(left), Box::new(right)),
                Token::Slash => ExprKind::Div(Box::new(left), Box::new(right)),
                Token::Percent => ExprKind::Mod(Box::new(left), Box::new(right)),
                _ => unreachable!(),
            };
            left = Expr::new(kind, self.span_from(start));
        }

        Ok(left)
    }

    fn parse_call(&mut self) -> Result<Expr, CompileError> {
        let mut expr = self.parse_primary()?;
        // Where the whole call starts - the callee, not the `(`. Captured before
        // the arguments are parsed, because a module-qualified call rebuilds the
        // base name and a record literal has no base at all.
        let call_start = expr.span.start;

        // A bare name can be a callee or a record being built. Copied out rather
        // than borrowed from `expr`, because both arms below replace `expr` and a
        // borrow held across that would not compile.
        let bare_name = match &expr.kind {
            ExprKind::Identifier(name) => Some(name.clone()),
            _ => None,
        };

        if let Some(name) = bare_name {
            // A dot followed by a name is one of three things, and what follows the
            // second name decides which. See RFC 0004.
            if let Token::Dot = self.current {
                let base_name = name.clone();
                self.advance(); // consume '.'

                let after_dot = match &self.current {
                    Token::Identifier(after) => after.clone(),
                    _ => {
                        return Err(CompileError::syntax_error(
                            "Expected a name after '.'",
                            self.file.clone(),
                            self.lexer.line,
                            self.lexer.column,
                        )
                        .help("Either a field: `record.field`, or a function in a module: `module.function(...)`"));
                    }
                };
                self.advance(); // consume the name

                if let Token::LParen = self.current {
                    // A module-qualified call: `module.function(args)`.
                    self.advance(); // consume (
                    let mut args = Vec::new();

                    while self.current != Token::RParen && self.current != Token::Eof {
                        args.push(self.parse_expression()?);
                        if let Token::Comma = self.current {
                            self.advance(); // consume ,
                        }
                    }

                    if let Token::RParen = self.current {
                        self.advance(); // consume )
                    }

                    expr = Expr::new(
                        ExprKind::ModuleCall(base_name, after_dot, args),
                        self.span_from(call_start),
                    );
                } else if !self.at_record_literal() {
                    // A field read. The parenthesis is what separates the two
                    // readings, and it is enough because the language has no
                    // function values, so a field can never be called. This form
                    // was a syntax error before: the dot and the name were
                    // consumed and then a `(` was demanded.
                    expr = Expr::new(
                        ExprKind::Field(
                            Box::new(Expr::new(
                                ExprKind::Identifier(base_name),
                                self.span_from(call_start),
                            )),
                            after_dot,
                        ),
                        self.span_from(call_start),
                    );
                } else {
                    // A record built from another module: `shapes.Point { x: 1 }`.
                    //
                    // The brace is what tells the two readings apart, and it is
                    // the same lookahead `at_record_literal` already uses for a
                    // bare name: a `{` followed by `name:` is a record, and a `{`
                    // followed by anything else is a block.
                    self.advance(); // consume '{'
                    let mut fields = Vec::new();

                    while self.current != Token::RBrace && self.current != Token::Eof {
                        let field_name = match &self.current {
                            Token::Identifier(field) => field.clone(),
                            _ => {
                                return Err(CompileError::syntax_error(
                                    &format!(
                                        "Expected a field name in '{}.{} {{ ... }}'",
                                        base_name, after_dot
                                    ),
                                    self.file.clone(),
                                    self.lexer.line,
                                    self.lexer.column,
                                )
                                .help("Every field is named: `shapes.Point { x: 1, y: 2 }`"));
                            }
                        };
                        self.advance();

                        if self.current != Token::Colon {
                            return Err(CompileError::syntax_error(
                                &format!("Expected ':' after field '{}'", field_name),
                                self.file.clone(),
                                self.lexer.line,
                                self.lexer.column,
                            ));
                        }
                        self.advance(); // consume ':'

                        let value = self.parse_expression()?;
                        fields.push((field_name, value));

                        if self.current == Token::Comma {
                            self.advance(); // consume ,
                        }
                    }

                    if self.current != Token::RBrace {
                        return Err(CompileError::syntax_error(
                            &format!(
                                "Expected '}}' to close '{}.{} {{ ... }}'",
                                base_name, after_dot
                            ),
                            self.file.clone(),
                            self.lexer.line,
                            self.lexer.column,
                        ));
                    }
                    self.advance(); // consume '}'

                    // The loader registers an imported record under the joined
                    // name, so the two halves are joined here rather than being
                    // kept apart for a later pass to find each other in.
                    expr = Expr::new(
                        ExprKind::RecordLit(format!("{base_name}.{after_dot}"), fields),
                        self.span_from(call_start),
                    );
                }
            } else if let Token::LParen = self.current {
                // A regular function call.
                self.advance(); // consume (
                let mut args = Vec::new();

                while self.current != Token::RParen && self.current != Token::Eof {
                    args.push(self.parse_expression()?);
                    if let Token::Comma = self.current {
                        self.advance(); // consume ,
                    }
                }

                if let Token::RParen = self.current {
                    self.advance(); // consume )
                }

                expr = Expr::new(ExprKind::Call(name, args), self.span_from(call_start));
            } else if self.at_record_literal() {
                // A record being built: `Name { field: value, ... }`.
                //
                // Not simply "a brace follows", because that is also `if ok {`,
                // `while ok {` and `match x {` - a condition is a bare identifier
                // and the block's brace follows it directly. `at_record_literal`
                // looks past the brace for the field name.
                self.advance(); // consume '{'
                let mut fields = Vec::new();

                while self.current != Token::RBrace && self.current != Token::Eof {
                    let field_name = match &self.current {
                        Token::Identifier(field) => field.clone(),
                        _ => {
                            return Err(CompileError::syntax_error(
                                &format!("Expected a field name in '{} {{ ... }}'", name),
                                self.file.clone(),
                                self.lexer.line,
                                self.lexer.column,
                            )
                            .help("Every field is named: `Point { x: 1, y: 2 }`"));
                        }
                    };
                    self.advance();

                    if self.current != Token::Colon {
                        return Err(CompileError::syntax_error(
                            &format!("Expected ':' after field '{}'", field_name),
                            self.file.clone(),
                            self.lexer.line,
                            self.lexer.column,
                        )
                        .help(&format!(
                            "A field is given as 'name: value', so `{}` needs one",
                            field_name
                        )));
                    }
                    self.advance(); // consume ':'

                    let value = self.parse_expression()?;
                    fields.push((field_name, value));

                    if let Token::Comma = self.current {
                        self.advance(); // consume ,
                    }
                }

                if self.current != Token::RBrace {
                    return Err(CompileError::syntax_error(
                        &format!("Expected '}}' to close '{} {{ ... }}'", name),
                        self.file.clone(),
                        self.lexer.line,
                        self.lexer.column,
                    ));
                }
                self.advance(); // consume '}'

                expr = Expr::new(
                    ExprKind::RecordLit(name, fields),
                    self.span_from(call_start),
                );
            }
        }

        // Postfix indexing, applied to whatever the primary produced so that
        // `a[0]`, `[1, 2][1]` and `f()[0]` all work. Looped rather than
        // single-shot so `a[0][1]` parses the way it reads.
        while let Token::LBracket = self.current {
            let postfix_start = expr.span.start;
            self.advance();
            let index = self.parse_expression()?;
            if self.current != Token::RBracket {
                return Err(CompileError::syntax_error(
                    "Expected ']' to close index",
                    self.file.clone(),
                    self.lexer.line,
                    self.lexer.column,
                ));
            }
            self.advance();
            expr = Expr::new(
                ExprKind::Index(Box::new(expr), Box::new(index)),
                self.span_from(postfix_start),
            );
        }

        // Postfix field reads on anything, so `f().x` and `pairs[0].first` work
        // as well as `p.x`. Only reached when the base is not a bare name, since
        // the `a.b` case is settled above where a parenthesis can still be seen.
        //
        // `p.x.y` chains: the loop re-reads the dot each time round.
        while let Token::Dot = self.current {
            let postfix_start = expr.span.start;
            self.advance();

            let field = match &self.current {
                Token::Identifier(field) => field.clone(),
                _ => {
                    return Err(CompileError::syntax_error(
                        "Expected a field name after '.'",
                        self.file.clone(),
                        self.lexer.line,
                        self.lexer.column,
                    )
                    .help("A field read is `record.field`"));
                }
            };
            self.advance();

            if self.current == Token::LParen {
                return Err(CompileError::syntax_error(
                    &format!("'{}' is not a function", field),
                    self.file.clone(),
                    self.lexer.line,
                    self.lexer.column,
                )
                .help("Functions cannot be passed as values in this language yet, so a field is never callable"));
            }

            expr = Expr::new(
                ExprKind::Field(Box::new(expr), field),
                self.span_from(postfix_start),
            );
        }

        Ok(expr)
    }

    fn parse_match_expression(&mut self) -> Result<Expr, CompileError> {
        let start = self.lexer.token_start;
        self.advance(); // consume 'match'

        // Parse the scrutinee expression
        let scrutinee = self.parse_expression()?;

        // Expect {
        if self.current != Token::LBrace {
            return Err(CompileError::syntax_error(
                "Expected '{' after match expression",
                self.file.clone(),
                self.lexer.line,
                self.lexer.column,
            ));
        }
        self.advance(); // consume '{'

        let mut arms = Vec::new();

        while self.current != Token::RBrace && self.current != Token::Eof {
            // Parse pattern
            let pattern = self.parse_pattern()?;

            // Expect =>
            if self.current != Token::FatArrow {
                return Err(CompileError::syntax_error(
                    "Expected '=>' after match arm pattern",
                    self.file.clone(),
                    self.lexer.line,
                    self.lexer.column,
                ));
            }
            self.advance(); // consume '=>'

            // Parse arm body expression
            let body = self.parse_expression()?;

            arms.push(MatchArm { pattern, body });
        }

        // Expect }
        if self.current != Token::RBrace {
            return Err(CompileError::syntax_error(
                "Expected '}' after match arms",
                self.file.clone(),
                self.lexer.line,
                self.lexer.column,
            ));
        }
        self.advance(); // consume '}'

        Ok(Expr::new(
            ExprKind::Match(Box::new(scrutinee), arms),
            self.span_from(start),
        ))
    }

    fn parse_pattern(&mut self) -> Result<Pattern, CompileError> {
        // A pattern carries a span for the same reason an expression does: a
        // pattern that cannot match, repeats an earlier one, or comes after an
        // arm that matches everything is reported against the arm, and the arm
        // is where the pattern was written. Non-exhaustiveness is about the
        // `match` as a whole and is reported there.
        let start = self.lexer.token_start;
        match &self.current.clone() {
            Token::Identifier(id) if id == "_" => {
                self.advance();
                Ok(Pattern::new(PatternKind::Wildcard, self.span_from(start)))
            }
            Token::Identifier(id) => {
                let name = id.clone();
                self.advance();
                Ok(Pattern::new(
                    PatternKind::Variable(name),
                    self.span_from(start),
                ))
            }
            Token::Number(n) => {
                let n = *n;
                let start = self.lexer.token_start;
                self.advance();
                Ok(Pattern::new(
                    PatternKind::Literal(Expr::new(ExprKind::Number(n), self.span_from(start))),
                    self.span_from(start),
                ))
            }
            Token::U64(n) => {
                let n = *n;
                let start = self.lexer.token_start;
                self.advance();
                Ok(Pattern::new(
                    PatternKind::Literal(Expr::new(ExprKind::U64(n), self.span_from(start))),
                    self.span_from(start),
                ))
            }
            Token::InvalidNumber(msg) => {
                let msg = msg.clone();
                Err(CompileError::syntax_error(
                    &msg,
                    self.file.clone(),
                    start.line,
                    start.column,
                ))
            }
            Token::String(s) => {
                let s = s.clone();
                let start = self.lexer.token_start;
                self.advance();
                // The same NUL check an expression literal runs: a match arm
                // comparing against `"a<NUL>b"` would otherwise match `"a"`,
                // for the same truncation reason.
                let kind = self.string_literal(s, start)?;
                Ok(Pattern::new(
                    PatternKind::Literal(Expr::new(kind, self.span_from(start))),
                    self.span_from(start),
                ))
            }
            Token::True => {
                let start = self.lexer.token_start;
                self.advance();
                Ok(Pattern::new(
                    PatternKind::Literal(Expr::new(ExprKind::Bool(true), self.span_from(start))),
                    self.span_from(start),
                ))
            }
            Token::False => {
                let start = self.lexer.token_start;
                self.advance();
                Ok(Pattern::new(
                    PatternKind::Literal(Expr::new(ExprKind::Bool(false), self.span_from(start))),
                    self.span_from(start),
                ))
            }
            _ => Err(CompileError::syntax_error(
                "Invalid pattern in match arm",
                self.file.clone(),
                self.lexer.line,
                self.lexer.column,
            )),
        }
    }

    /// Read a `: Type` if one is there, and produce a parameter with it.
    ///
    /// The annotation is optional in both positions. Where it is given it is
    /// what the type is - an unannotated parameter is inferred from its calls,
    /// which is a different and weaker thing.
    fn parse_optional_type(&mut self, name: String) -> Result<Param, CompileError> {
        if !matches!(self.current, Token::Colon) {
            return Ok(Param { name, ty: None });
        }
        self.advance(); // consume ':'

        let ty = self.parse_type_annotation("Expected a type name after ':'")?;

        Ok(Param { name, ty: Some(ty) })
    }

    /// Read a type name, including recursive array annotations such as
    /// `array<array<int>>`. Bare `array` remains the historical integer-array
    /// shorthand.
    fn parse_type_annotation(&mut self, expected: &str) -> Result<Type, CompileError> {
        let name = match &self.current {
            Token::Identifier(name) => name.clone(),
            _ => {
                return Err(CompileError::syntax_error(
                    expected,
                    self.file.clone(),
                    self.lexer.line,
                    self.lexer.column,
                ))
            }
        };
        self.advance();

        if name.eq_ignore_ascii_case("array") && self.current == Token::Less {
            self.advance();
            let element = self
                .parse_type_annotation("Expected a type name after '<' in an array annotation")?;
            if self.current != Token::Greater {
                return Err(CompileError::syntax_error(
                    "Expected '>' to close array type annotation",
                    self.file.clone(),
                    self.lexer.line,
                    self.lexer.column,
                )
                .help(
                    "Write an array annotation as `array<int>`, `array<string>`, or a nested form",
                ));
            }
            self.advance();

            if !Self::supported_array_annotation_element(&element) {
                return Err(CompileError::syntax_error(
                    "array type annotations support int, string, or declared record types, including nested arrays",
                    self.file.clone(),
                    self.lexer.line,
                    self.lexer.column,
                )
                .help("Use `array<int>`, `array<string>`, `array<RecordName>`, or nest a supported element type"));
            }

            Ok(Type::Array(Box::new(element)))
        } else {
            // `module.Struct` is the only way to name a record another module
            // declares, so a dot after the type name is part of the type rather
            // than a syntax error.
            let qualified_name = self.finish_qualified_type_name(name)?;
            Ok(Type::parse_annotation(&qualified_name))
        }
    }

    fn supported_array_annotation_element(ty: &Type) -> bool {
        match ty {
            Type::Int | Type::String | Type::Record(_) => true,
            Type::Array(element) => Self::supported_array_annotation_element(element),
            _ => false,
        }
    }

    /// Read the rest of a type name that may be written `module.Struct`.
    ///
    /// The first identifier is already consumed, so this only has to decide
    /// whether a dot follows and, if so, take the name after it. The two are
    /// joined with a dot because that is the form the loader registers an
    /// imported record under, and because it is the only spelling a program
    /// can write for a record it does not declare itself.
    fn finish_qualified_type_name(&mut self, first: String) -> Result<String, CompileError> {
        if self.current != Token::Dot {
            return Ok(first);
        }
        self.advance(); // consume '.'
        let rest = match &self.current {
            Token::Identifier(t) => t.clone(),
            _ => {
                return Err(CompileError::syntax_error(
                    &format!("Expected a name after '{}.'", first),
                    self.file.clone(),
                    self.lexer.line,
                    self.lexer.column,
                )
                .help("A record from another module is written `module.Struct`"));
            }
        };
        self.advance();
        Ok(format!("{first}.{rest}"))
    }

    /// Build the expression for a source string literal, refusing one that
    /// contains a NUL character.
    ///
    /// A string is one pointer to NUL-terminated bytes (RFC 0009), so a
    /// literal containing a NUL is not the string it appears to be: `len` and
    /// `string_eq` stop at the first terminator, and a literal written
    /// `"a<NUL>b"` compared equal to `"a"` — a validation check could then
    /// accept text the source did not write. There is no escape that produces
    /// a NUL (`\0` in source is a backslash and a zero, two characters), so
    /// the only way one gets into a literal is a raw NUL byte in the source
    /// file, and that is refused here rather than silently truncated
    /// downstream. Every source literal reaches one of the two callers of
    /// this function — an expression or a match-pattern literal — so imported
    /// modules and the playground's in-page compiler are covered by the same
    /// check.
    ///
    /// This is about *source* literals only. A host builtin returns a pointer
    /// to whatever bytes the host wrote, and nothing here claims to police
    /// that: the host is trusted with its own buffers in a way source text is
    /// not.
    fn string_literal(&self, s: String, start: Pos) -> Result<ExprKind, CompileError> {
        if s.contains('\0') {
            return Err(CompileError::syntax_error(
                "string literal contains a NUL character",
                self.file.clone(),
                start.line,
                start.column,
            )
            .help(
                "a string is NUL-terminated at runtime, so an embedded NUL truncates it: \
                 this literal would be read as its bytes before the NUL by `len` and `==`. \
                 There is no escape for NUL (`\\0` is a backslash and a zero); write the \
                 literal without NUL bytes.",
            ));
        }
        Ok(ExprKind::String(s))
    }

    fn parse_primary(&mut self) -> Result<Expr, CompileError> {
        // Captured before the token in `self.current` is consumed, and closed
        // after the whole primary is read - so an array literal spans from its
        // `[` to its `]` rather than to the end of its last element.
        let start = self.lexer.token_start;
        let kind = match &self.current.clone() {
            Token::Number(n) => {
                let n = *n;
                self.advance();
                ExprKind::Number(n)
            }
            Token::U64(n) => {
                let n = *n;
                self.advance();
                ExprKind::U64(n)
            }
            Token::InvalidNumber(msg) => {
                let msg = msg.clone();
                return Err(CompileError::syntax_error(
                    &msg,
                    self.file.clone(),
                    start.line,
                    start.column,
                )
                .help("Use a decimal/hex integer with optional `u64` suffix (e.g. 42, 0xff, 42u64, 0xffffffffffffffffu64)."));
            }
            Token::Float(f) => {
                let f = *f;
                self.advance();
                ExprKind::Float(f)
            }
            Token::True => {
                self.advance();
                ExprKind::Bool(true)
            }
            Token::False => {
                self.advance();
                ExprKind::Bool(false)
            }
            Token::String(s) => {
                let s = s.clone();
                self.advance();
                self.string_literal(s, start)?
            }
            Token::LBracket => {
                self.advance();
                let mut items = Vec::new();
                if self.current != Token::RBracket {
                    loop {
                        items.push(self.parse_expression()?);
                        if self.current == Token::Comma {
                            self.advance();
                        } else {
                            break;
                        }
                    }
                }
                if self.current != Token::RBracket {
                    return Err(CompileError::syntax_error(
                        "Expected ']' to close array literal",
                        self.file.clone(),
                        self.lexer.line,
                        self.lexer.column,
                    ));
                }
                self.advance();
                ExprKind::Array(items)
            }
            Token::Identifier(id) => {
                let id = id.clone();
                self.advance();
                ExprKind::Identifier(id)
            }
            Token::Match => {
                return self.parse_match_expression();
            }
            Token::LParen => {
                self.advance();
                let expr = self.parse_expression()?;
                if let Token::RParen = self.current {
                    self.advance();
                }
                // The inner expression's kind, with the span of the whole
                // parenthesised form. The inner node keeps its own span, so a
                // diagnostic about the contents still points inside the
                // parentheses rather than at them.
                expr.kind
            }
            _ => {
                return Err(CompileError::syntax_error(
                    &format!("Unexpected token '{:?}' in expression", self.current),
                    self.file.clone(),
                    self.lexer.line,
                    self.lexer.column,
                ));
            }
        };

        Ok(Expr::new(kind, self.span_from(start)))
    }
}
