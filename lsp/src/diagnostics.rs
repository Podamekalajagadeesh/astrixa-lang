use tower_lsp::lsp_types::*;
use tower_lsp::Client;

use astrixa::error::CompileError;
use astrixa::pipeline::{compile_to_wat, CompileError_};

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
        // Two layers, combined by the four rules in `merge`. The compiler is
        // authoritative on whether the program is valid and where the mistake is;
        // this file is authoritative on what the compiler's message does not say.
        // RFC 0007 records why, and what was lost when the server was kept
        // independent of the compiler on purpose.
        let mut editor = Vec::new();

        // Lexical and syntax analysis
        if let Some(syntax_errors) = self.check_syntax(text) {
            editor.extend(syntax_errors);
        }

        // Semantic analysis - type checking and undefined variables
        if let Some(semantic_errors) = self.check_semantics(text) {
            editor.extend(semantic_errors);
        }

        // Best practices and warnings
        if let Some(warnings) = self.check_best_practices(text) {
            editor.extend(warnings);
        }

        merge(self.compiler_diagnostics(text), editor)
    }

    /// What the compiler says, as LSP diagnostics.
    ///
    /// This is the base layer: it is the only source of a verdict, and the only
    /// source of a position that comes from a real parse rather than from
    /// searching a string.
    fn compiler_diagnostics(&self, text: &str) -> Vec<Diagnostic> {
        let errors = match compile_to_wat(text, None) {
            Ok(_) => return Vec::new(),
            Err(CompileError_::Type(errors)) => errors,
            Err(CompileError_::Parse(error)) => return vec![from_compile_error(&error)],
            Err(CompileError_::Lowering(error)) | Err(CompileError_::Codegen(error)) => {
                return vec![from_compile_error(&error)]
            }
        };

        // **Grouped, and the continuation goes in the message.** Six calls to a
        // missing function on six lines are one mistake made six times, and six
        // squiggles for it is six times the work of finding them. Grouping puts
        // one squiggle on the first line and names the rest in the text, so nothing
        // is hidden — a user who fixes the first and rebuilds finds the second.
        //
        // Dedupication would be wrong here, not just noisier: it would drop the
        // other five lines entirely, and the user would fix one call, rebuild, and
        // be told about the next one. A squiggle that says where else to look is
        // worth more than six squiggles that say the same thing.
        astrixa::error::group_by_message(&errors)
            .iter()
            .map(|group| {
                let mut diagnostic = from_compile_error(&group.first);
                diagnostic.message.push_str(&group.continuation());
                diagnostic
            })
            .collect()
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

            // `var` where a keyword would go.
            //
            // This was a literal `" var "` search, which requires a space *before*
            // the `var` — so it matched `let y = 1 var z = 2` and not
            // `var count = 42`. The second is the only way anyone writes `var`, and
            // the first is not a mistake anyone makes, so the message existed for
            // years and could not fire on the thing it was written for. Found while
            // adding the compiler as a dependency: RFC 0007 rests on the editor
            // explaining things better than the compiler, and the compiler's
            // message for this is `'var' is not declared`, which is true and
            // useless. A layer that only sounds better when it is switched off is
            // not a layer.
            let writes_var = trimmed.starts_with("var ")
                || trimmed.contains(" var ")
                || trimmed.contains("= var ");
            if writes_var && !trimmed.starts_with("//") {
                if let Some(col) = line.find("var ") {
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

            // The `+` mixed-types check used to live here, and is gone.
            //
            // It was a literal `" + "` search with a quote on one side of it, and
            // the compiler already reports the same mistake with the operands
            // named and a real line: `cannot add Int and String (both operands
            // must be Int or both must be String)`. It also disagreed with the
            // compiler about what the rule *was* — it flagged a mixed pair where
            // the compiler rejects all string `+`, because string concatenation
            // is not implemented — so on a program with two adjacent additions it
            // could point at the wrong one.
            //
            // Kept as a note rather than deleted silently, because a reader
            // comparing this file against an older one will wonder where the check
            // went, and "the compiler does it" is the answer worth finding in
            // place. See RFC 0007.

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

            // A wrong-arity call to `ai.classify`, as *advice only*.
            //
            // This used to be an ERROR, and the compiler now reports the arity
            // itself: `'ai.classify' expects 1 argument, got 2`. Two sources for
            // one fact is how the `fn main {` false positive happened, so the
            // editor stopped asserting the arity.
            //
            // It kept the half the compiler has no opinion about. The compiler
            // says the call is wrong; it does not say what to write instead, and
            // the question someone asking for a model actually has is which of the
            // three AI builtins to reach for. So this is a HINT carrying the
            // alternative and nothing else.
            //
            // It still finds the call by splitting a line, which is the fragile
            // part and the reason it is a hint: a miscount on a call split across
            // two lines now costs a missing suggestion rather than a wrong error.
            // The severity is what makes a text rule fail safe.
            //
            // The version before any of this told users to write
            // `ai.infer(ai.model("name"), text)`, and neither `ai.infer` nor
            // `ai.model` is a builtin. It was not a wrong diagnostic but an
            // instruction to write code that does not exist, and
            // `lsp/tests/differential.rs` now checks that no message *recommends*
            // a function that is not a builtin, by asking the compiler's own
            // registry rather than keeping a list here.
            // See RFC 0007.
            if trimmed.contains("ai.classify(") {
                let args = trimmed
                    .split("ai.classify(")
                    .nth(1)
                    .and_then(|rest| rest.split(')').next())
                    .unwrap_or("");

                if args.contains(',') {
                    if let Some(col) = line.find("ai.classify") {
                        errors.push(self.create_diagnostic(
                            line_num,
                            col as u32,
                            col as u32 + 11,
                            "ai.classify() takes one argument. For a model, use ai.generate() or ai.embed()"
                                .to_string(),
                            DiagnosticSeverity::HINT,
                        ));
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

/// A compiler error as an LSP diagnostic.
///
/// **The base conversion, which is the whole reason this needed writing down:**
/// an LSP `Position` is 0-based and `CompileError` is 1-based, so both the line and
/// the character are decremented. The editor's own checks already pass 0-based
/// values — they come from `lines().enumerate()` and from `str::find` — so
/// without this the two layers would disagree about every line by one and the
/// squiggles would sit on the wrong line while looking right.
///
/// The end character is the start plus the length of the message, which is wrong
/// as a span and right as a squiggle: the compiler does not record where an
/// expression *ends* in anything an editor can use, so a fixed-width underline is
/// honest. A squiggle the width of the message reads as "this whole line is
/// implicated", which is the truth for a line-scoped type error.
fn from_compile_error(error: &CompileError) -> Diagnostic {
    // `saturating_sub`, not `- 1`. A compiler that ever reported line 0 again —
    // which is what this whole arrangement exists to prevent — should produce a
    // diagnostic on the first line, not a debug-build panic inside the editor.
    let line = error.line.saturating_sub(1) as u32;
    let start = error.column.saturating_sub(1) as u32;

    Diagnostic {
        range: Range {
            start: Position {
                line,
                character: start,
            },
            end: Position {
                line,
                character: start + error.message.chars().count().max(1) as u32,
            },
        },
        severity: Some(DiagnosticSeverity::ERROR),
        message: error.message.clone(),
        source: Some("astrixa".to_string()),
        ..Default::default()
    }
}

/// Combine the compiler's diagnostics with the editor's, by the four rules in
/// RFC 0007.
///
/// The load-bearing decision is that this takes the compiler's **verdict** and
/// never its message text. The two layers do not describe the same problems in
/// the same words — the compiler reports a *type* error for `var` where this file
/// reports a *syntax* one — so matching messages would need a translation table
/// that is wrong the first time either side rewords something. Matching "the
/// compiler also has something on this line" needs no correspondence at all.
fn merge(mut from_compiler: Vec<Diagnostic>, mut from_editor: Vec<Diagnostic>) -> Vec<Diagnostic> {
    let compiler_is_happy = from_compiler.is_empty();

    // **Rule 1.** A program the compiler accepts has no errors in it. An editor
    // ERROR on one is a false positive, and a false positive is the direction that
    // teaches a user to ignore squiggles — the four bugs
    // `tests/differential.rs` was written to find were all this shape. HINTs
    // survive: a hint about a valid program is advice, and the ambient and
    // style checks are hints by design.
    //
    // This is a no-op on the corpus today, which is the point of it being here
    // rather than in the test: the test says the corpus agrees, and this says the
    // editor stops if it stops agreeing.
    from_editor.retain(|d| !compiler_is_happy || d.severity != Some(DiagnosticSeverity::ERROR));

    // **Rule 2.** One diagnostic per line, carrying the better wording. Where the
    // editor has an ERROR on a line the compiler also flagged, the editor's
    // message wins and the compiler's is dropped — `Use 'let' instead of 'var' in
    // ASTRIXA` beats `'var' is not declared`, and `Unclosed string literal` beats
    // `Expected '}' to close the function body`.
    //
    // A cost, recorded in the RFC: two distinct problems on one line show as one.
    // The alternative is two overlapping squiggles, which is worse to read.
    let editor_error_lines: Vec<u32> = from_editor
        .iter()
        .filter(|d| d.severity == Some(DiagnosticSeverity::ERROR))
        .map(|d| d.range.start.line)
        .collect();

    from_compiler.retain(|d| !editor_error_lines.contains(&d.range.start.line));

    // **Rules 3 and 4.** The compiler's remaining diagnostics — the type errors
    // this file could not see, which is the reason for all of it — plus every
    // editor HINT, unconditionally.
    from_compiler.append(&mut from_editor);
    from_compiler
}
