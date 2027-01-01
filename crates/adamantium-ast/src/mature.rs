use crate::source::Position;
use adamantium_types::Type;

#[derive(Clone, Copy, Debug)]
pub enum Operator {
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
    Power,
}
#[derive(Clone, Copy, Debug)]
pub enum LogicalOperator {
    And,
    Or,
}
#[derive(Clone, Copy, Debug)]
pub enum Comparison {
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
}
#[derive(Debug)]
pub enum Expr {
    Spanned(Box<Expr>, Position),
    Comptime(Box<Expr>),
    NamedArgument(String, Box<Expr>),
    Integer(i128),
    Decimal(String),
    Char(char),
    String(Vec<u8>),
    Bool(bool),
    None,
    EnumVariant(Type, u32),
    EnumPayload(Type, u32, Vec<(String, Expr)>),
    PatternWildcard,
    Construct(u32, Vec<(String, Expr)>),
    List(Vec<Expr>),
    Index(Box<Expr>, Box<Expr>, Position),
    Annotated(Box<Expr>, Type),
    Cast(Box<Expr>, Type, Position),
    Variable(usize),
    Field(Box<Expr>, String, Position),
    MethodCall(Box<Expr>, String, Vec<Expr>, Position),
    Negate(Box<Expr>),
    Positive(Box<Expr>),
    Not(Box<Expr>),
    Present(Box<Expr>),
    Binary(Operator, Box<Expr>, Box<Expr>),
    Logical(LogicalOperator, Box<Expr>, Box<Expr>),
    Compare(Comparison, Box<Expr>, Box<Expr>),
    Call(Call),
    Block(Vec<Statement>, Box<Expr>, Vec<usize>),
    Switch(Box<Expr>, Vec<(MatchPattern, Expr)>, Option<Box<Expr>>),
    Try(Vec<Statement>),
    Offset(usize),
    Dereference(Box<Expr>, Position),
}
impl Expr {
    pub fn unspanned(&self) -> &Self {
        match self {
            Self::Spanned(value, _) => value.unspanned(),
            value => value,
        }
    }

    pub fn into_unspanned(self) -> Self {
        match self {
            Self::Spanned(value, _) => value.into_unspanned(),
            value => value,
        }
    }
}

#[derive(Debug)]
pub struct Call {
    pub name: String,
    pub arguments: Vec<Expr>,
    pub position: Position,
}
#[derive(Debug)]
pub struct MatchPattern {
    pub value: Expr,
    pub guard: Option<Expr>,
    pub bindings: Vec<(usize, usize)>,
    pub payload_tests: Vec<(usize, Expr)>,
    pub nested_patterns: Vec<(usize, Expr)>,
    pub nested_bindings: Vec<usize>,
}

#[derive(Debug)]
pub enum Statement {
    Noop(Option<String>),
    Assign(usize, Expr),
    Disconnect(usize, usize, Option<Position>),
    Remove(usize),
    Clamp(usize, Expr, Expr),
    Print(Expr, bool),
    Call(Call),
    SetField(Expr, String, Expr),
    SetIndex(Expr, Expr, Expr, Position),
    MethodCall(Expr),
    Message(Expr, bool, Position),
    Assert(Expr, Option<Expr>, Position),
    If(Expr, Vec<Statement>, Vec<Statement>),
    While(Expr, Vec<Statement>),
    Until(Expr, Vec<Statement>),
    Loop(Vec<Statement>),
    For(
        usize,
        Expr,
        Expr,
        Vec<Statement>,
        adamantium_ir::typed::RangeEnd,
    ),
    ForEach(usize, Expr, Vec<Statement>),
    Match(
        Expr,
        Vec<(MatchPattern, Vec<Statement>)>,
        Option<Vec<Statement>>,
    ),
    Break,
    Continue,
    Exit(Option<Expr>),
    Return,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AsyncKind {
    Ordinary,
    Function,
    Listener,
    HostOnly,
}

#[derive(Debug)]
pub struct Function {
    pub async_kind: AsyncKind,
    pub name: String,
    pub parameters: usize,
    pub parameter_defaults: Vec<Option<Expr>>,
    pub optional_parameters: Vec<bool>,
    pub result: Option<usize>,
    pub postconditions: Vec<(Statement, Position)>,
    pub statements: Vec<Statement>,
    pub positions: Vec<Position>,
    pub types: Vec<Option<Type>>,
    pub bindings: Vec<(String, Position)>,
    pub position: Position,
    pub owner: Option<Type>,
}
#[derive(Clone, Debug)]
pub struct ClassField {
    pub name: String,
    pub ty: Type,
    pub public: bool,
}
#[derive(Clone, Debug)]
pub struct ClassMethod {
    pub listener: bool,
    pub name: String,
    pub function: String,
    pub public: bool,
}
#[derive(Clone, Debug)]
pub struct ClassDefinition {
    pub async_class: bool,
    pub record: bool,
    pub id: u32,
    pub name: String,
    pub fields: Vec<ClassField>,
    pub methods: Vec<ClassMethod>,
    pub traits: Vec<String>,
}
#[derive(Debug)]
pub struct Program {
    pub constants: Vec<(Type, Expr)>,
    pub extensions: Vec<(Type, ClassMethod)>,
    pub functions: Vec<Function>,
    pub classes: Vec<ClassDefinition>,
    pub enum_variants: Vec<Vec<String>>,
    pub enum_payloads: Vec<Vec<Vec<ClassField>>>,
}

impl From<Operator> for adamantium_ir::typed::ArithmeticOperator {
    fn from(operator: Operator) -> Self {
        match operator {
            Operator::Add => Self::Add,
            Operator::Subtract => Self::Subtract,
            Operator::Multiply => Self::Multiply,
            Operator::Divide => Self::Divide,
            Operator::Remainder => Self::Remainder,
            Operator::Power => Self::Power,
        }
    }
}

impl From<Comparison> for adamantium_ir::typed::ComparisonOperator {
    fn from(operator: Comparison) -> Self {
        match operator {
            Comparison::Equal => Self::Equal,
            Comparison::NotEqual => Self::NotEqual,
            Comparison::Less => Self::Less,
            Comparison::LessEqual => Self::LessEqual,
            Comparison::Greater => Self::Greater,
            Comparison::GreaterEqual => Self::GreaterEqual,
        }
    }
}

impl From<LogicalOperator> for adamantium_ir::typed::LogicalOperator {
    fn from(operator: LogicalOperator) -> Self {
        match operator {
            LogicalOperator::And => Self::And,
            LogicalOperator::Or => Self::Or,
        }
    }
}
