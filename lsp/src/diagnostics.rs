use tower_lsp::lsp_types::*;
use tower_lsp::Client;

/// DiagnosticsEngine provides human-friendly, actionable error messages
/// Philosophy: Errors should be calm, clear, and helpful
pub struct DiagnosticsEngine;

/// `new` with no arguments, so `Default` and `new` cannot disagree about what
/// this type is. Expressed by construction rather than by delegation, because a
/// delegated `Default` calling `new` and a `new` calling `Default` is a cycle
/// waiting to happen.
impl Default for DiagnosticsEngine {
    fn default() -> Self {
        Self
    }
}

impl DiagnosticsEngine {
    pub fn new() -> Self {
        DiagnosticsEngine
    }

    /// Every diagnostic for a document, without publishing them anywhere.
    ///
    /// [`DiagnosticsEngine::check`] is the same analysis followed by a push to
    /// the client, which is what the server needs and what a test cannot use: it
    /// takes a `tower_lsp::Client`, and standing one up means speaking the
    /// protocol over a channel to ask a question that takes a `&str`.
    ///
    /// Separating them also means the two cannot drift: `check` is now three
    /// lines, so the checks that run for a user and the checks a test asserts on
    /// are the same checks by construction rather than by a promise.
    pub fn analyse(&self, text: &str) -> Vec<Diagnostic> {
        let mut diagnostics = Vec::new();

        // Lexical and syntax analysis
        if let Some(syntax_errors) = self.check_syntax(text) {
            diagnostics.extend(syntax_errors);
        }

        // Semantic analysis - type checking and undefined variables
        if let Some(semantic_errors) = self.check_semantics(text) {
            diagnostics.extend(semantic_errors);
        }

        // Best practices and warnings
        if let Some(warnings) = self.check_best_practices(text) {
            diagnostics.extend(warnings);
        }

        diagnostics
    }

    /// Check document for errors and send diagnostics to client
    pub async fn check(&self, uri: &str, text: &str, client: &Client) {
        let diagnostics = self.analyse(text);

        // Send diagnostics to client
        let uri_parsed: Url = uri
            .parse()
            .unwrap_or_else(|_| Url::from_file_path("/dev/null").unwrap());

        client
            .publish_diagnostics(uri_parsed, diagnostics, None)
            .await;
    }

    /// Check for syntax errors with helpful messages
    fn check_syntax(&self, text: &str) -> Option<Vec<Diagnostic>> {
        let mut errors = Vec::new();
        let lines: Vec<&str> = text.lines().collect();

        for (line_idx, line) in lines.iter().enumerate() {
            let line_num = line_idx as u32;
            let trimmed = line.trim();

            // Malformed function definitions
            //
            // This used to fire on any `fn ` line without a `(`, reporting
            // "Function needs parentheses". But a parameter list is optional: the
            // parser reads `fn main {` as a function with no parameters, and that
            // is the dominant way it is written in this repository — 21 of the 35
            // `.ax` files use `fn main {` and 14 use `fn main()`. So the rule
            // reported an error on most of the language's own code, and a user who
            // wrote `fn main {` — the form every example uses — got a red squiggle
            // on a valid program.
            //
            // What is actually wrong is a declaration with nothing after the name:
            // no parameter list *and* no body. That is a truncated line, and the
            // message says which half is missing.
            if trimmed.starts_with("fn ") {
                if !trimmed.contains('(') && !trimmed.contains('{') {
                    let col = line.find("fn ").unwrap_or(0) as u32;
                    errors.push(self.create_diagnostic(
                        line_num,
                        col,
                        line.len() as u32,
                        "Function needs a body. Try: fn name() { } — or fn name { } for no parameters"
                            .to_string(),
                        DiagnosticSeverity::ERROR,
                    ));
                } else if trimmed.contains('(') && !trimmed.contains(')') && !trimmed.ends_with(',')
                {
                    let col = line.find('(').unwrap_or(0) as u32;
                    errors.push(self.create_diagnostic(
                        line_num,
                        col,
                        line.len() as u32,
                        "Missing closing parenthesis ')' in function definition".to_string(),
                        DiagnosticSeverity::ERROR,
                    ));
                }
            }

            // Incomplete let statements
            if trimmed.starts_with("let ") && !trimmed.contains('=') && !line_idx + 1 < lines.len()
            {
                let col = line.find("let ").unwrap_or(0) as u32;
                errors.push(self.create_diagnostic(
                    line_num,
                    col,
                    5,
                    "Let binding needs assignment. Try: let name = value".to_string(),
                    DiagnosticSeverity::ERROR,
                ));
            }

            // Type annotation mismatches
            if trimmed.contains(": string") && trimmed.contains("= ") {
                if let Some(value_part) = trimmed.split("= ").nth(1) {
                    let value_clean = value_part.trim().trim_end_matches(';');
                    if value_clean.parse::<i64>().is_ok() {
                        let col = line.find(value_clean).unwrap_or(0) as u32;
                        errors.push(self.create_diagnostic(
                            line_num,
                            col,
                            value_clean.len() as u32,
                            "Cannot assign number to string. Remove ': string' or wrap in quotes".to_string(),
                            DiagnosticSeverity::ERROR,
                        ));
                    }
                }
            }

            // Missing semicolons in certain contexts
            if (trimmed.starts_with("let ") || trimmed.starts_with("return "))
                && !trimmed.ends_with(';')
                && !trimmed.ends_with('{')
                && !trimmed.ends_with('}')
                && !trimmed.is_empty()
            {
                // This is a warning, not an error (ASTRIXA may allow optional semicolons)
                errors.push(self.create_diagnostic(
                    line_num,
                    line.len() as u32,
                    line.len() as u32,
                    "Consider adding semicolon for clarity".to_string(),
                    DiagnosticSeverity::HINT,
                ));
            }

            // Unmatched quotes
            let quote_count = trimmed.matches('"').count();
            if quote_count % 2 != 0 {
                if let Some(col) = line.rfind('"') {
                    errors.push(self.create_diagnostic(
                        line_num,
                        col as u32,
                        (col + 1) as u32,
                        "Unclosed string literal. Missing closing quote".to_string(),
                        DiagnosticSeverity::ERROR,
                    ));
                }
            }

            // Common typos in keywords
            if trimmed.starts_with("fucntion ") || trimmed.starts_with("funct ") {
                errors.push(self.create_diagnostic(
                    line_num,
                    0,
                    8,
                    "Did you mean 'fn'? ASTRIXA uses 'fn' for functions".to_string(),
                    DiagnosticSeverity::ERROR,
                ));
            }

            if trimmed.contains(" var ") && !trimmed.starts_with("//") {
                if let Some(col) = line.find(" var ") {
                    errors.push(self.create_diagnostic(
                        line_num,
                        col as u32,
                        (col + 4) as u32,
                        "Use 'let' instead of 'var' in ASTRIXA".to_string(),
                        DiagnosticSeverity::WARNING,
                    ));
                }
            }
        }

        if errors.is_empty() {
            None
        } else {
            Some(errors)
        }
    }

    /// Check for semantic errors (types, undefined variables)
    fn check_semantics(&self, text: &str) -> Option<Vec<Diagnostic>> {
        let mut errors = Vec::new();
        let lines: Vec<&str> = text.lines().collect();

        for (line_idx, line) in lines.iter().enumerate() {
            let line_num = line_idx as u32;
            let trimmed = line.trim();

            // `chain`, `msg` and `tx` are not defined by anything.
            //
            // They used to be seeded into a set of "defined variables" on the
            // reasoning that they are ambient names a contract would supply. They
            // are not: there is no `msg` in the language, no module to import one
            // from, and the compiler rejects `msg.sender` with "'msg' is not
            // declared". Seeding them made the editor silent about the one thing a
            // person writing a contract most wants to be told — that the name they
            // are relying on does not exist yet.
            //
            // So a program mentioning them is not correct, it is unfinished, and
            // the useful thing to say is which. A hint rather than an error: the
            // compiler's verdict is the authoritative one, and this analysis has no
            // source positions to make a precise claim with.
            for ambient in ["chain", "msg", "tx"] {
                let dotted = format!("{ambient}.");
                if trimmed.contains(&dotted) {
                    if let Some(col) = line.find(&dotted) {
                        errors.push(self.create_diagnostic(
                            line_num,
                            col as u32,
                            col as u32 + dotted.len() as u32,
                            format!(
                                "'{ambient}' is not defined in ASTRIXA. Ambient values like it are \
                                 designed but not implemented, and the compiler will reject it"
                            ),
                            DiagnosticSeverity::HINT,
                        ));
                    }
                }
            }

            // There is deliberately no undefined-name check here, and there used
            // to be a set collecting `let` bindings and parameters that nothing
            // ever read. The code looked like a scope analysis and was not one:
            // a line-by-line pass cannot know which function a name belongs to, so
            // "is `total` defined?" has no answer without real scope tracking.
            //
            // The compiler answers it properly — "'y' is not declared" — and this
            // analysis cannot see any of its errors, which is the honest shape of
            // the limitation rather than a guess at it. The root cause is on the
            // compiler side and is recorded in docs/ROADMAP.md: type errors carry
            // no line number and the AST has no source positions, so there is
            // nowhere for a delegating editor check to put a squiggle.

            // Type mismatch: String + Int
            //
            // Split on the operator, but look at the *code* either side of it
            // rather than the whole line. This used to read
            // `parts[1].contains('"')` on the raw line, so a quote in a trailing
            // comment counted:
            //
            //     let total = a + b // add "x" later
            //
            // has a quote only on the right, so it was reported as "Cannot mix
            // strings and numbers" on a line that is entirely valid — and the
            // error sits on the `+`, nowhere near the comment that caused it.
            //
            // The compiler's rule is also different in kind: it rejects *all*
            // string `+`, because string concatenation is not implemented, and
            // accepts integer `+`. So the only disagreement worth reporting from
            // here is a genuine mixed pair, with a comment first taken out of
            // account.
            if trimmed.contains(" + ") {
                let code = trimmed.split("//").next().unwrap_or(trimmed);
                let parts: Vec<&str> = code.split(" + ").collect();
                if parts.len() >= 2 {
                    let left_has_quote = parts[0].contains('"');
                    let right_has_quote = parts[1].contains('"');

                    if left_has_quote != right_has_quote {
                        if let Some(col) = line.find(" + ") {
                            errors.push(self.create_diagnostic(
                                line_num,
                                col as u32,
                                col as u32 + 3,
                                "Cannot mix strings and numbers. Convert one to match the other".to_string(),
                                DiagnosticSeverity::ERROR,
                            ));
                        }
                    }
                }
            }

            // Division by zero check
            if trimmed.contains(" / 0") {
                if let Some(col) = line.find(" / 0") {
                    errors.push(self.create_diagnostic(
                        line_num,
                        col as u32 + 3,
                        col as u32 + 4,
                        "Division by zero will cause a runtime error".to_string(),
                        DiagnosticSeverity::WARNING,
                    ));
                }
            }

            // AI operations validation.
            //
            // This used to read:
            //
            //     "ai.infer() needs a model. Use ai.infer(ai.model(\"name\"), text)"
            //
            // Neither `ai.infer` nor `ai.model` is a builtin. The three that exist
            // are `ai.generate`, `ai.embed` and `ai.classify`, and a program
            // written to that advice cannot compile — so this was not a wrong
            // diagnostic but an instruction to write code that does not exist,
            // delivered to the user on every save. The examples/ai_test.ax
            // program in the corpus is written that way, which is how it is
            // recorded as uncompilable.
            //
            // What is checked instead is the thing that can be checked from the
            // text: `ai.classify` has a `classify` counterpart, and the classifier
            // answers one of a configured label set. A call with two arguments is
            // a mismatch against a builtin that takes one.
            if trimmed.contains("ai.classify(") {
                let args = trimmed
                    .split("ai.classify(")
                    .nth(1)
                    .and_then(|rest| rest.split(')').next())
                    .unwrap_or("");

                if args.contains(',') {
                    if let Some(col) = line.find("ai.classify") {
                        errors.push(
                            self.create_diagnostic(
                                line_num,
                                col as u32,
                                col as u32 + 11,
                                "ai.classify() takes one argument. For a model, use ai.generate() or ai.embed()"
                                    .to_string(),
                                DiagnosticSeverity::ERROR,
                            ),
                        );
                    }
                }
            }
        }

        if errors.is_empty() {
            None
        } else {
            Some(errors)
        }
    }

    /// Check for best practices and provide helpful hints
    fn check_best_practices(&self, text: &str) -> Option<Vec<Diagnostic>> {
        let mut warnings = Vec::new();
        let lines: Vec<&str> = text.lines().collect();

        for (line_idx, line) in lines.iter().enumerate() {
            let line_num = line_idx as u32;
            let trimmed = line.trim();

            // Unused imports
            if trimmed.starts_with("import ") {
                // Future enhancement: track import usage for unused import hints
            }

            // Long function detection
            if trimmed.starts_with("fn ") {
                // Count through to the closing brace, including it, and fall
                // back to the rest of the file when the brace never arrives.
                let fn_lines = match lines[line_idx..].iter().position(|line| line.trim() == "}") {
                    Some(offset) => offset + 1,
                    None => lines.len() - line_idx,
                };
                if fn_lines > 50 {
                    warnings.push(self.create_diagnostic(
                        line_num,
                        0,
                        line.len() as u32,
                        "Consider breaking this function into smaller pieces".to_string(),
                        DiagnosticSeverity::HINT,
                    ));
                }
            }

            // Naming conventions
            if trimmed.starts_with("fn ") {
                if let Some(name_start) = trimmed.find("fn ") {
                    if let Some(name_end) = trimmed.find('(') {
                        let fn_name = &trimmed[name_start + 3..name_end].trim();
                        if fn_name
                            .chars()
                            .next()
                            .map(|c| c.is_uppercase())
                            .unwrap_or(false)
                        {
                            warnings.push(self.create_diagnostic(
                                line_num,
                                (name_start + 3) as u32,
                                name_end as u32,
                                "Function names should start with lowercase in ASTRIXA".to_string(),
                                DiagnosticSeverity::HINT,
                            ));
                        }
                    }
                }
            }
        }

        if warnings.is_empty() {
            None
        } else {
            Some(warnings)
        }
    }

    /// Create a diagnostic with proper range
    fn create_diagnostic(
        &self,
        line: u32,
        start_char: u32,
        end_char: u32,
        message: String,
        severity: DiagnosticSeverity,
    ) -> Diagnostic {
        Diagnostic {
            range: Range {
                start: Position {
                    line,
                    character: start_char,
                },
                end: Position {
                    line,
                    character: end_char,
                },
            },
            severity: Some(severity),
            message,
            source: Some("astrixa".to_string()),
            ..Default::default()
        }
    }
}
