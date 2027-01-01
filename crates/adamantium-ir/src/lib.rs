use adamantium_types::PrimitiveType;
use std::collections::HashMap;

pub use adamantium_lexer::Span;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Instruction {
    Constant { value: i64, ty: PrimitiveType },
    Return,
}

pub fn integer(value: i64) -> Instruction {
    Instruction::Constant {
        value,
        ty: PrimitiveType::Int,
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SpannedInstruction {
    pub instruction: Instruction,
    pub span: Span,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Program {
    pub span: Span,
    pub instructions: Vec<SpannedInstruction>,
}

pub mod typed {
    use super::HashMap;

    fn empty_enum_layouts<T>() -> Vec<Vec<Vec<T>>> {
        Vec::new()
    }

    #[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Eq, PartialEq)]
    pub enum ValueTest {
        Truthy,
        Present,
    }

    #[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Eq, PartialEq)]
    pub enum ArithmeticOperator {
        Add,
        Subtract,
        Multiply,
        Divide,
        Remainder,
        Power,
    }

    #[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Eq, PartialEq)]
    pub enum ComparisonOperator {
        Equal,
        NotEqual,
        Less,
        LessEqual,
        Greater,
        GreaterEqual,
    }

    #[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Eq, PartialEq)]
    pub enum LogicalOperator {
        And,
        Or,
    }

    #[derive(serde::Serialize, serde::Deserialize, Clone)]
    pub struct Expression<T, V> {
        pub ty: T,
        pub kind: ExpressionKind<T, V>,
    }

    pub type SwitchArm<T, V> = (
        Expression<T, V>,
        Vec<Statement<T, V>>,
        Option<Expression<T, V>>,
        Expression<T, V>,
    );

    #[derive(serde::Serialize, serde::Deserialize, Clone)]
    pub enum ExpressionKind<T, V> {
        Constant(V),
        String(Vec<u8>),
        Variable(usize),
        Negate(Box<Expression<T, V>>),
        Not(Box<Expression<T, V>>),
        Test(ValueTest, Box<Expression<T, V>>),
        Binary(
            ArithmeticOperator,
            Box<Expression<T, V>>,
            Box<Expression<T, V>>,
        ),
        Compare(
            ComparisonOperator,
            Box<Expression<T, V>>,
            Box<Expression<T, V>>,
        ),
        Logical(
            LogicalOperator,
            Box<Expression<T, V>>,
            Box<Expression<T, V>>,
        ),
        Convert(Box<Expression<T, V>>),
        Unwrap(Box<Expression<T, V>>, usize),
        Call(String, Vec<Expression<T, V>>),
        Collection(
            adamantium_types::collections::CollectionOperation,
            T,
            T,
            Vec<Expression<T, V>>,
            usize,
        ),
        Construct(u32, Vec<Expression<T, V>>, Option<String>),
        EnumConstruct(u32, u32, Vec<Expression<T, V>>),
        List(Vec<Expression<T, V>>),
        ListLength(Box<Expression<T, V>>, u32, usize),
        Index(Box<Expression<T, V>>, Box<Expression<T, V>>, usize),
        Field(Box<Expression<T, V>>, usize),
        EnumField(Box<Expression<T, V>>, u32, usize),
        EnumTag(Box<Expression<T, V>>),
        MethodCall(String, Box<Expression<T, V>>, Vec<Expression<T, V>>),
        Block(Vec<Statement<T, V>>, Box<Expression<T, V>>, Vec<usize>),
        Switch(
            Box<Expression<T, V>>,
            usize,
            Vec<SwitchArm<T, V>>,
            Option<Box<Expression<T, V>>>,
        ),
        Try(Vec<Statement<T, V>>),
        Address(usize),
        Dereference(Box<Expression<T, V>>),
    }

    pub type MatchBranch<T, V> = (Expression<T, V>, Vec<Statement<T, V>>);

    #[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
    pub enum RangeEnd {
        Exclusive,
        Inclusive,
    }

    #[derive(serde::Serialize, serde::Deserialize, Clone)]
    pub enum Statement<T, V> {
        Noop,
        Assign(usize, Expression<T, V>),
        Disconnect(usize, usize),
        /// Transfer storage and clear the dead source root.
        Move(usize, usize),
        /// End a dead local root without invoking source-level lifecycle hooks.
        Release(usize),
        Remove(Expression<T, V>, Option<String>),
        Clamp(usize, Expression<T, V>, Expression<T, V>),
        Print(Expression<T, V>, bool),
        Call(Expression<T, V>),
        SetField(Expression<T, V>, usize, Expression<T, V>, Option<String>),
        SetIndex(Expression<T, V>, Expression<T, V>, Expression<T, V>, usize),
        Message(Expression<T, V>, bool, usize),
        If(Expression<T, V>, Vec<Statement<T, V>>, Vec<Statement<T, V>>),
        While(Expression<T, V>, Vec<Statement<T, V>>),
        Until(Expression<T, V>, Vec<Statement<T, V>>),
        Loop(Vec<Statement<T, V>>),
        For(
            usize,
            Expression<T, V>,
            Expression<T, V>,
            Vec<Statement<T, V>>,
            RangeEnd,
        ),
        ForEach(usize, Expression<T, V>, Vec<Statement<T, V>>),
        Match(
            Expression<T, V>,
            Vec<MatchBranch<T, V>>,
            Option<Vec<Statement<T, V>>>,
        ),
        Break,
        Continue,
        Exit(Option<Expression<T, V>>),
        Return,
    }

    #[derive(serde::Serialize, serde::Deserialize, Clone)]
    pub struct Function<T, V> {
        pub name: String,
        pub parameters: usize,
        pub result: Option<usize>,
        pub types: Vec<T>,
        pub instructions: Vec<Statement<T, V>>,
        pub parameter_names: Vec<String>,
    }

    #[derive(serde::Serialize, serde::Deserialize, Clone)]
    pub struct Program<T, V> {
        pub functions: Vec<Function<T, V>>,
        pub class_sizes: Vec<usize>,
        pub classes: Vec<Class<T>>,
        #[serde(default = "empty_enum_layouts")]
        pub enum_layouts: Vec<Vec<Vec<T>>>,
        pub package_functions: HashMap<String, PackageFunction<T>>,
    }

    #[derive(serde::Serialize, serde::Deserialize, Clone)]
    pub struct PackageFunction<T> {
        pub wasm_path: String,
        pub command: String,
        pub result: T,
        pub filesystem: u32,
    }

    #[derive(serde::Serialize, serde::Deserialize, Clone)]
    pub struct Class<T> {
        pub name: String,
        #[serde(default)]
        pub remove_hook: Option<String>,
        pub fields: Vec<ClassField<T>>,
    }

    #[derive(serde::Serialize, serde::Deserialize, Clone)]
    pub struct ClassField<T> {
        pub name: String,
        pub ty: T,
        pub public: bool,
    }
}

impl typed::Program<adamantium_types::Type, adamantium_types::Value> {
    pub fn async_image(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("typed IR serializes without pointers")
    }
    pub fn async_image_for_ownership(&self, ownership: bool) -> Vec<u8> {
        if ownership {
            return self.async_image();
        }
        let mut image = self.clone();
        for class in &mut image.classes {
            class.remove_hook = None;
        }
        image.async_image()
    }
    pub fn from_async_image(bytes: &[u8]) -> Result<Self, String> {
        serde_json::from_slice(bytes).map_err(|error| format!("invalid async IR image: {error}"))
    }
}
