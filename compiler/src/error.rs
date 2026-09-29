/// Represents different kinds of compilation errors
#[derive(Debug, Clone)]
pub enum ErrorKind {
    SyntaxError,
    TypeError,
    NameError,
    ImportError,
    Other,
}

/// Represents a compilation error with location and helpful information
#[derive(Debug, Clone)]
pub struct CompileError {
    pub kind: ErrorKind,
    pub message: String,
    pub file: Option<String>,
    pub line: usize,
    pub column: usize,
    pub help: Option<String>,
}

impl CompileError {
    /// Create a new compile error
    pub fn new(
        kind: ErrorKind,
        msg: &str,
        file: Option<String>,
        line: usize,
        column: usize,
    ) -> Self {
        Self {
            kind,
            message: msg.to_string(),
            file,
            line,
            column,
            help: None,
        }
    }

    /// Create a syntax error
    pub fn syntax_error(msg: &str, file: Option<String>, line: usize, column: usize) -> Self {
        Self::new(ErrorKind::SyntaxError, msg, file, line, column)
    }

    /// Create a type error
    pub fn type_error(msg: &str, file: Option<String>, line: usize, column: usize) -> Self {
        Self::new(ErrorKind::TypeError, msg, file, line, column)
    }

    /// Create a name error
    pub fn name_error(msg: &str, file: Option<String>, line: usize, column: usize) -> Self {
        Self::new(ErrorKind::NameError, msg, file, line, column)
    }

    /// Add helpful context to the error
    pub fn help(mut self, text: &str) -> Self {
        self.help = Some(text.to_string());
        self
    }
}

impl std::fmt::Display for CompileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let kind_str = match self.kind {
            ErrorKind::SyntaxError => "SyntaxError",
            ErrorKind::TypeError => "TypeError",
            ErrorKind::NameError => "NameError",
            ErrorKind::ImportError => "ImportError",
            ErrorKind::Other => "Error",
        };

        let location = match &self.file {
            Some(file) => format!(" in {file}:{}", self.line),
            None => format!(
                ": {}\n → line {}, column {}",
                self.message, self.line, self.column
            ),
        };

        match (&self.file, &self.help) {
            (Some(_), Some(help)) => {
                write!(f, "{kind_str}{location}\n{}\nhelp: {help}", self.message)
            }
            (Some(_), None) => write!(f, "{kind_str}{location}\n{}", self.message),
            // With no file, `location` already carries the message.
            (None, Some(help)) => write!(f, "{kind_str}{location}\nhelp: {help}"),
            (None, None) => write!(f, "{kind_str}{location}"),
        }
    }
}

/// Errors that carry the same message, collapsed into one.
///
/// Grouping rather than deduplication, and the difference is the whole design.
/// `tests/ai_test.ax` calls `ai.model` on six lines and `ai.infer` on six, which
/// the checker reports as twelve separate diagnostics. Deduplicating would show
/// one error and hide five lines a user still has to fix — which is the one thing
/// a compiler must not do. Grouping shows the first occurrence *and names the
/// rest*, so a user opening the file at the reported line learns about the other
/// five without scrolling, and none of them disappears.
///
/// A single occurrence is a group of one and is reported exactly as before. The
/// transformation is only visible when a message repeats, so this cannot change
/// what the compiler says about any program that has one error.
#[derive(Debug, Clone)]
pub struct ErrorGroup {
    /// The first occurrence, reported as the group's diagnostic.
    pub first: CompileError,
    /// How many occurrences in total, including `first`.
    pub count: usize,
    /// The lines of every occurrence after the first, ascending.
    pub other_lines: Vec<usize>,
}

impl ErrorGroup {
    /// `true` when the message occurred more than once.
    pub fn is_repeated(&self) -> bool {
        self.count > 1
    }

    /// A suffix naming where else this happened, for appending to a message.
    ///
    /// Empty for a group of one, so a caller can always append it and a message
    /// that happens once is unchanged.
    pub fn continuation(&self) -> String {
        if !self.is_repeated() {
            return String::new();
        }
        let lines: Vec<String> = self.other_lines.iter().map(|l| l.to_string()).collect();
        let plural = if self.other_lines.len() == 1 {
            "line"
        } else {
            "lines"
        };
        format!(
            "\n  and {} more on {}: {}",
            self.other_lines.len(),
            plural,
            lines.join(", ")
        )
    }
}

/// Collapse errors that share a message, preserving the order of first occurrence.
///
/// Keyed on kind, message and help together: two errors with the same text but
/// different help are different advice, and merging them would lose one.
pub fn group_by_message(errors: &[CompileError]) -> Vec<ErrorGroup> {
    let mut groups: Vec<ErrorGroup> = Vec::new();

    for error in errors {
        match groups.iter_mut().find(|g| {
            g.first.kind_tag() == error.kind_tag()
                && g.first.message == error.message
                && g.first.help == error.help
        }) {
            Some(group) => {
                group.count += 1;
                group.other_lines.push(error.line);
            }
            None => groups.push(ErrorGroup {
                first: error.clone(),
                count: 1,
                other_lines: Vec::new(),
            }),
        }
    }

    groups
}

impl CompileError {
    /// A comparable stand-in for `ErrorKind`, which is not `PartialEq`.
    fn kind_tag(&self) -> &'static str {
        match self.kind {
            ErrorKind::SyntaxError => "syntax",
            ErrorKind::TypeError => "type",
            ErrorKind::NameError => "name",
            ErrorKind::ImportError => "import",
            ErrorKind::Other => "other",
        }
    }
}
