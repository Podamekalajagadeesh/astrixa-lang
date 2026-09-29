use crate::ast::{Expr, MatchArm, Param, Pattern, Stmt};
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
        let error = CompileError::syntax_error(
            &format!("function '{name}' has no body"),
            self.file.clone(),
            self.lexer.line,
            self.lexer.column,
        );

        if self.current == Token::FatArrow || self.current == Token::Minus {
            error.help(
                "a function's return type cannot be written: parameters take `name: type`, but \
                 there is no `-> type`. Delete the annotation and the body follows the parameters",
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
                "there is no contract language: 'contract', 'state' and 'msg.sender' are not \
                 implemented, so a contract body is not read as declarations. \
                 The examples that need them are in examples/wip/, each with what it waits on",
            )
        } else {
            error.help(
                "a file is a list of declarations: 'import', 'export fn', 'fn', and ';' between \
                 them. Anything else at the top level is a typo",
            )
        };

        error
    }

    fn parse_import(&mut self) -> Result<Stmt, CompileError> {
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

        Ok(Stmt::Import(module_name))
    }

    fn parse_export_function(&mut self) -> Result<Stmt, CompileError> {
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

        let return_type = Type::Void;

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

        Ok(Stmt::Function {
            name,
            params,
            return_type,
            body,
            exported,
        })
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

                Ok(Stmt::Let {
                    name,
                    ty: declared.flatten(),
                    value,
                })
            }
            Token::While => self.parse_while(),
            Token::For => self.parse_for(),
            Token::Break => {
                self.advance();
                Ok(Stmt::Break)
            }
            Token::Continue => {
                self.advance();
                Ok(Stmt::Continue)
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

                    if self.current != Token::LBrace {
                        return Err(CompileError::syntax_error(
                            "Expected '{' after else",
                            self.file.clone(),
                            self.lexer.line,
                            self.lexer.column,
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
                } else {
                    None
                };

                Ok(Stmt::If {
                    condition,
                    then_body,
                    else_body,
                })
            }
            Token::Return => {
                self.advance();
                let expr = self.parse_expression()?;
                Ok(Stmt::Return(expr))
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

                Ok(Stmt::Panic(expr))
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

                Ok(Stmt::TryCatch {
                    try_body,
                    catch_var,
                    catch_body,
                })
            }
            Token::Identifier(_) => {
                // Could be assignment: name = value, or just an expression (function call, etc.)
                // We need to peek ahead to distinguish
                // For now, parse as expression and it will handle function calls
                let expr = self.parse_expression()?;

                // Check if it's an assignment we just parsed
                if let Expr::Identifier(name) = &expr {
                    if let Token::Assign = self.current {
                        self.advance(); // consume '='
                        let value = self.parse_expression()?;
                        return Ok(Stmt::Assign {
                            name: name.clone(),
                            value,
                        });
                    }
                }

                // An index is a postfix, so `a[i] = v` arrives here with the
                // `a[i]` already parsed. Catching it here rather than as an
                // assignment expression keeps assignment a statement, which is
                // what it already is for plain names.
                if let Expr::Index(base, index) = &expr {
                    if let Token::Assign = self.current {
                        self.advance();
                        let value = self.parse_expression()?;
                        return Ok(Stmt::IndexAssign {
                            base: base.clone(),
                            index: index.clone(),
                            value: Box::new(value),
                        });
                    }
                }

                Ok(Stmt::Expression(expr))
            }
            _ => {
                let expr = self.parse_expression()?;
                Ok(Stmt::Expression(expr))
            }
        }
    }

    /// Parse `for name in start..end { body }`.
    ///
    /// Rewritten here into what it means - a binding, a `while`, and an
    /// increment - so the type checker and lowering learn nothing new:
    ///
    /// ```text
    /// let name = start
    /// while name < end {
    ///   body
    ///   name = name + 1
    /// }
    /// ```
    ///
    /// The increment goes after the body, so a `return` from inside the body
    /// leaves the loop the way it would in any other language. The range is
    /// half-open, matching `0..10` being ten iterations.
    fn parse_for(&mut self) -> Result<Stmt, CompileError> {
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

        let start = self.parse_additive()?;

        if self.current != Token::DotDot {
            return Err(CompileError::syntax_error(
                "Expected '..' in a for loop range",
                self.file.clone(),
                self.lexer.line,
                self.lexer.column,
            )
            .help("The range is half-open: `for i in 0..10` runs ten times."));
        }
        self.advance();

        let end = self.parse_additive()?;

        if self.current != Token::LBrace {
            return Err(CompileError::syntax_error(
                "Expected '{' after the for loop range",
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
        let mut inner = vec![
            Stmt::Assign {
                name: name.clone(),
                value: Expr::Add(
                    Box::new(Expr::Identifier(name.clone())),
                    Box::new(Expr::Number(1)),
                ),
            },
            Stmt::If {
                condition: Expr::Ge(Box::new(Expr::Identifier(name.clone())), Box::new(end)),
                then_body: vec![Stmt::Break],
                else_body: None,
            },
        ];
        inner.extend(body);

        let block = vec![
            Stmt::Let {
                name: name.clone(),
                ty: None,
                value: Expr::Sub(Box::new(start), Box::new(Expr::Number(1))),
            },
            Stmt::While {
                // `true`, because leaving is the `break` above rather than a
                // condition. A `continue` skips that test too, which is right:
                // it should get straight to the next value.
                condition: Expr::Bool(true),
                body: inner,
            },
        ];

        Ok(Stmt::Block(block))
    }

    fn parse_while(&mut self) -> Result<Stmt, CompileError> {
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

        Ok(Stmt::While { condition, body })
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
            left = Expr::Or(Box::new(left), Box::new(right));
        }

        Ok(left)
    }

    /// Parse `a && b`, and a leading `!a`.
    fn parse_and(&mut self) -> Result<Expr, CompileError> {
        let mut left = self.parse_not()?;

        while self.current == Token::AndAnd {
            self.advance();
            let right = self.parse_not()?;
            left = Expr::And(Box::new(left), Box::new(right));
        }

        Ok(left)
    }

    /// Parse `!a`.
    ///
    /// Bound tighter than `&&`, which is what makes `!a && b` mean
    /// `(!a) && b` - the reading every language that has these uses.
    fn parse_not(&mut self) -> Result<Expr, CompileError> {
        if self.current == Token::Bang {
            self.advance();
            let operand = self.parse_not()?;
            return Ok(Expr::Not(Box::new(operand)));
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

            left = match op {
                Token::Greater => Expr::Gt(Box::new(left), Box::new(right)),
                Token::Less => Expr::Lt(Box::new(left), Box::new(right)),
                Token::GreaterEqual => Expr::Ge(Box::new(left), Box::new(right)),
                Token::LessEqual => Expr::Le(Box::new(left), Box::new(right)),
                Token::EqualEqual => Expr::Eq(Box::new(left), Box::new(right)),
                Token::NotEqual => Expr::Ne(Box::new(left), Box::new(right)),
                _ => unreachable!(),
            };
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

            left = match op {
                Token::Plus => Expr::Add(Box::new(left), Box::new(right)),
                Token::Minus => Expr::Sub(Box::new(left), Box::new(right)),
                _ => unreachable!(),
            };
        }

        Ok(left)
    }

    /// Parse multiplicative expressions (higher precedence): a * b / c % d
    fn parse_multiplicative(&mut self) -> Result<Expr, CompileError> {
        let mut left = self.parse_call()?;

        while matches!(self.current, Token::Star | Token::Slash | Token::Percent) {
            let op = self.current.clone();
            self.advance();
            let right = self.parse_call()?;

            left = match op {
                Token::Star => Expr::Mul(Box::new(left), Box::new(right)),
                Token::Slash => Expr::Div(Box::new(left), Box::new(right)),
                Token::Percent => Expr::Mod(Box::new(left), Box::new(right)),
                _ => unreachable!(),
            };
        }

        Ok(left)
    }

    fn parse_call(&mut self) -> Result<Expr, CompileError> {
        let mut expr = self.parse_primary()?;

        // Check for module-qualified call: module.function(args)
        if let Expr::Identifier(ref name) = expr {
            // Check for dot notation (module access)
            if let Token::Dot = self.current {
                let module_name = name.clone();
                self.advance(); // consume '.'

                let function_name = match &self.current {
                    Token::Identifier(func) => func.clone(),
                    _ => {
                        return Err(CompileError::syntax_error(
                            "Expected function name after '.'",
                            self.file.clone(),
                            self.lexer.line,
                            self.lexer.column,
                        ));
                    }
                };
                self.advance(); // consume function name

                // Parse arguments
                if let Token::LParen = self.current {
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

                    return Ok(Expr::ModuleCall(module_name, function_name, args));
                } else {
                    return Err(CompileError::syntax_error(
                        "Expected '(' after module function name",
                        self.file.clone(),
                        self.lexer.line,
                        self.lexer.column,
                    ));
                }
            }

            // Regular function call
            if let Token::LParen = self.current {
                let name_clone = name.clone();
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

                expr = Expr::Call(name_clone, args);
            }
        }

        // Postfix indexing, applied to whatever the primary produced so that
        // `a[0]`, `[1, 2][1]` and `f()[0]` all work. Looped rather than
        // single-shot so `a[0][1]` parses the way it reads.
        while let Token::LBracket = self.current {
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
            expr = Expr::Index(Box::new(expr), Box::new(index));
        }

        Ok(expr)
    }

    fn parse_match_expression(&mut self) -> Result<Expr, CompileError> {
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

        Ok(Expr::Match(Box::new(scrutinee), arms))
    }

    fn parse_pattern(&mut self) -> Result<Pattern, CompileError> {
        match &self.current.clone() {
            Token::Identifier(id) if id == "_" => {
                self.advance();
                Ok(Pattern::Wildcard)
            }
            Token::Identifier(id) => {
                let name = id.clone();
                self.advance();
                Ok(Pattern::Variable(name))
            }
            Token::Number(n) => {
                let n = *n;
                self.advance();
                Ok(Pattern::Literal(Expr::Number(n)))
            }
            Token::String(s) => {
                let s = s.clone();
                self.advance();
                Ok(Pattern::Literal(Expr::String(s)))
            }
            Token::True => {
                self.advance();
                Ok(Pattern::Literal(Expr::Bool(true)))
            }
            Token::False => {
                self.advance();
                Ok(Pattern::Literal(Expr::Bool(false)))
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

        let type_name = match &self.current {
            Token::Identifier(t) => t.clone(),
            _ => {
                return Err(CompileError::syntax_error(
                    "Expected a type name after ':'",
                    self.file.clone(),
                    self.lexer.line,
                    self.lexer.column,
                ))
            }
        };
        self.advance();

        let ty = Type::parse(&type_name).map_err(|message| {
            CompileError::syntax_error(
                &message,
                self.file.clone(),
                self.lexer.line,
                self.lexer.column,
            )
        })?;

        Ok(Param { name, ty: Some(ty) })
    }

    fn parse_primary(&mut self) -> Result<Expr, CompileError> {
        let expr = match &self.current.clone() {
            Token::Number(n) => {
                let n = *n;
                self.advance();
                Expr::Number(n)
            }
            Token::Float(f) => {
                let f = *f;
                self.advance();
                Expr::Float(f)
            }
            Token::True => {
                self.advance();
                Expr::Bool(true)
            }
            Token::False => {
                self.advance();
                Expr::Bool(false)
            }
            Token::String(s) => {
                let s = s.clone();
                self.advance();
                Expr::String(s)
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
                Expr::Array(items)
            }
            Token::Identifier(id) => {
                let id = id.clone();
                self.advance();
                Expr::Identifier(id)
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
                expr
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

        Ok(expr)
    }
}
