/// Represents different kinds of compilation errors
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorKind {
    SyntaxError,
    TypeError,
    NameError,
    ImportError,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagnosticStage {
    Lexer,
    Parser,
    ImportResolution,
    NameResolution,
    TypeChecking,
    Lowering,
    Codegen,
    Runtime,
    Internal,
    Other,
}

impl DiagnosticStage {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Lexer => "lexer",
            Self::Parser => "parser",
            Self::ImportResolution => "import-resolution",
            Self::NameResolution => "name-resolution",
            Self::TypeChecking => "type-checking",
            Self::Lowering => "lowering",
            Self::Codegen => "codegen",
            Self::Runtime => "runtime",
            Self::Internal => "internal",
            Self::Other => "other",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagnosticLabel {
    pub message: String,
    pub file: Option<String>,
    pub line: usize,
    pub column: usize,
    pub end_line: usize,
    pub end_column: usize,
}

/// Represents a compilation error with location and helpful information
#[derive(Debug, Clone)]
pub struct CompileError {
    pub kind: ErrorKind,
    pub message: String,
    pub file: Option<String>,
    pub line: usize,
    pub column: usize,
    pub end_line: usize,
    pub end_column: usize,
    pub help: Option<String>,
    pub code: String,
    pub stage: DiagnosticStage,
    pub labels: Vec<DiagnosticLabel>,
}

impl CompileError {
    fn default_code(kind: &ErrorKind) -> &'static str {
        match kind {
            ErrorKind::SyntaxError => "AX-SYN-0000",
            ErrorKind::TypeError => "AX-TYP-0000",
            ErrorKind::NameError => "AX-NAM-0000",
            ErrorKind::ImportError => "AX-IMP-0000",
            ErrorKind::Other => "AX-GEN-0000",
        }
    }

    fn default_stage(kind: &ErrorKind) -> DiagnosticStage {
        match kind {
            ErrorKind::SyntaxError => DiagnosticStage::Parser,
            ErrorKind::TypeError => DiagnosticStage::TypeChecking,
            ErrorKind::NameError => DiagnosticStage::NameResolution,
            ErrorKind::ImportError => DiagnosticStage::ImportResolution,
            ErrorKind::Other => DiagnosticStage::Other,
        }
    }

    /// Create a new compile error
    pub fn new(
        kind: ErrorKind,
        msg: &str,
        file: Option<String>,
        line: usize,
        column: usize,
    ) -> Self {
        let code = Self::default_code(&kind).to_string();
        let stage = Self::default_stage(&kind);
        Self {
            kind,
            message: msg.to_string(),
            file,
            line,
            column,
            end_line: line,
            end_column: column,
            help: None,
            code,
            stage,
            labels: Vec::new(),
        }
    }

    pub fn with_code(mut self, code: &str) -> Self {
        self.code = code.to_string();
        self
    }

    pub fn with_stage(mut self, stage: DiagnosticStage) -> Self {
        self.stage = stage;
        self
    }

    pub fn with_span_end(mut self, line: usize, column: usize) -> Self {
        self.end_line = line;
        self.end_column = column;
        self
    }

    pub fn with_label(mut self, label: DiagnosticLabel) -> Self {
        self.labels.push(label);
        self
    }

    pub fn is_synthetic(&self) -> bool {
        self.file.is_none() && self.line == 0 && self.column == 0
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

        if self.is_synthetic() {
            match &self.help {
                Some(help) => write!(f, "{kind_str}: {}\nhelp: {help}", self.message),
                None => write!(f, "{kind_str}: {}", self.message),
            }
        } else {
            let location = match &self.file {
                Some(file) => format!(" in {file}:{}:{}", self.line, self.column),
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
                (None, Some(help)) => write!(f, "{kind_str}{location}\nhelp: {help}"),
                (None, None) => write!(f, "{kind_str}{location}"),
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct ErrorGroup {
    pub first: CompileError,
    pub count: usize,
    pub other_lines: Vec<usize>,
}

impl ErrorGroup {
    pub fn is_repeated(&self) -> bool {
        self.count > 1
    }

    pub fn continuation(&self) -> String {
        if !self.is_repeated() {
            return String::new();
        }
        let mut lines = self.other_lines.clone();
        lines.sort_unstable();
        lines.dedup();
        if lines.is_empty() {
            return format!("  (repeated {} times)", self.count);
        }
        let shown: Vec<String> = lines.iter().take(6).map(|l| l.to_string()).collect();
        let more = if lines.len() > 6 {
            format!(", +{} more", lines.len() - 6)
        } else {
            String::new()
        };
        format!("  also at lines: {}{}", shown.join(", "), more)
    }
}

fn group_key(e: &CompileError) -> String {
    // Identity: kind + code + file + primary span + message + help.
    // Different primary source locations must not collapse.
    format!(
        "{:?}|{}|{}|{}|{}|{}|{}",
        e.kind,
        e.code,
        e.file.clone().unwrap_or_else(|| "<none>".into()),
        e.line,
        e.column,
        e.message,
        e.help.clone().unwrap_or_default()
    )
}

pub fn group_by_message(errors: &[CompileError]) -> Vec<ErrorGroup> {
    let mut groups: Vec<ErrorGroup> = Vec::new();
    let mut index: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for e in errors {
        let key = group_key(e);
        if let Some(i) = index.get(&key).copied() {
            groups[i].count += 1;
            groups[i].other_lines.push(e.line);
        } else {
            index.insert(key, groups.len());
            groups.push(ErrorGroup {
                first: e.clone(),
                count: 1,
                other_lines: Vec::new(),
            });
        }
    }
    groups
}

impl std::fmt::Display for ErrorGroup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.is_repeated() {
            write!(f, "{}\n{}", self.first, self.continuation())
        } else {
            write!(f, "{}", self.first)
        }
    }
}

#[cfg(test)]
mod diagnostic_api_tests {
    use super::{CompileError, DiagnosticLabel, DiagnosticStage, ErrorKind};

    #[test]
    fn compile_error_defaults_and_builder_apis_preserve_structured_fields() {
        let error = CompileError::type_error("bad type", Some("test.ax".into()), 2, 3)
            .with_code("AX-TYP-0007")
            .with_stage(DiagnosticStage::TypeChecking)
            .with_span_end(2, 8)
            .with_label(DiagnosticLabel {
                message: "related".into(),
                file: Some("other.ax".into()),
                line: 4,
                column: 1,
                end_line: 4,
                end_column: 5,
            });

        assert_eq!(error.kind, ErrorKind::TypeError);
        assert_eq!(error.code, "AX-TYP-0007");
        assert_eq!(error.stage, DiagnosticStage::TypeChecking);
        assert_eq!((error.line, error.column), (2, 3));
        assert_eq!((error.end_line, error.end_column), (2, 8));
        assert_eq!(error.labels.len(), 1);
        assert_eq!(error.labels[0].message, "related");
    }

    #[test]
    fn default_codes_and_stages_follow_error_kind() {
        let syntax = CompileError::syntax_error("bad syntax", None, 1, 1);
        let import = CompileError::new(ErrorKind::ImportError, "missing", None, 1, 1);

        assert!(syntax.code.starts_with("AX-SYN-"));
        assert_eq!(syntax.stage, DiagnosticStage::Parser);
        assert!(import.code.starts_with("AX-IMP-"));
        assert_eq!(import.stage, DiagnosticStage::ImportResolution);
    }
}
