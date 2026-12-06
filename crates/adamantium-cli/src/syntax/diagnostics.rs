#[derive(Clone, Copy, Debug)]
pub struct Position {
    pub(super) module: usize,
    pub span: adamantium_ir::Span,
    pub(super) line: usize,
    pub(super) column: usize,
}
impl Position {
    pub fn error(self, message: impl std::fmt::Display) -> String {
        format!("{}:{}: {message}", self.line, self.column)
    }
    pub fn module(self) -> usize {
        self.module
    }
    pub fn line(self) -> usize {
        self.line
    }
}

/// A semantic parser diagnostic retains the module that owns its byte spans.
pub struct LocatedDiagnostic {
    pub module: String,
    pub diagnostic: adamantium_diagnostics::Diagnostic,
}

pub type DiagnosticReport = std::cell::RefCell<Option<LocatedDiagnostic>>;

/// Suggest only a uniquely closest, nearby name from the actual lexical scope.
pub fn similar_name<'a>(name: &str, candidates: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let mut best = None;
    let mut minimum = 3;
    let mut tied = false;
    for candidate in candidates {
        let distance = edit_distance(name, candidate);
        if distance < minimum {
            minimum = distance;
            best = Some(candidate);
            tied = false;
        } else if distance == minimum {
            tied = true;
        }
    }
    if tied || name.len() < 3 { None } else { best }
}

fn edit_distance(left: &str, right: &str) -> usize {
    let right = right.chars().collect::<Vec<_>>();
    let mut row = (0..=right.len()).collect::<Vec<_>>();
    for (index, left) in left.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = index + 1;
        for (column, right) in right.iter().enumerate() {
            let above = row[column + 1];
            row[column + 1] = (diagonal + usize::from(left != *right))
                .min(row[column] + 1)
                .min(above + 1);
            diagonal = above;
        }
    }
    row[right.len()]
}
