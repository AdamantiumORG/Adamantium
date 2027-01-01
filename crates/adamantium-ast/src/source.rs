#[derive(Clone, Copy, Debug)]
pub struct Position {
    pub module: usize,
    pub span: adamantium_ir::Span,
    pub line: usize,
    pub column: usize,
    pub syntax_context: u64,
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
