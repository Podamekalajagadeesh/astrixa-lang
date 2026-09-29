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
