pub mod aom;
#[path = "async_check.rs"]
mod async_check;
pub mod visit;
use adamantium_types::collections::{
    CollectionOperation, collection_types, hashable, supported_value,
};
use std::collections::{HashMap, HashSet};

use crate::{
    syntax::{self, ClassDefinition, Comparison, Expr, Operator, Statement},
    types::{self, Type, Value},
};

pub type Expression = adamantium_ir::typed::Expression<Type, Value>;
pub type Kind = adamantium_ir::typed::ExpressionKind<Type, Value>;
pub type Instruction = adamantium_ir::typed::Statement<Type, Value>;
pub type Function = adamantium_ir::typed::Function<Type, Value>;
pub type Program = adamantium_ir::typed::Program<Type, Value>;
pub type PackageFunction = adamantium_ir::typed::PackageFunction<Type>;
pub type ClassInfo = adamantium_ir::typed::Class<Type>;
pub type ClassFieldInfo = adamantium_ir::typed::ClassField<Type>;

pub fn check_diagnostic(
    program: &syntax::Program,
    source: &str,
) -> Result<Program, adamantium_diagnostics::Diagnostic> {
    check_located(program, |_| ("", source)).map_err(|located| located.diagnostic)
}

pub fn check_module_diagnostic(
    program: &syntax::Program,
    sources: &[(String, String)],
) -> Result<Program, syntax::LocatedDiagnostic> {
    check_located(program, |module| {
        sources
            .get(module)
            .map_or(("<generated>", ""), |(name, source)| {
                (name.as_str(), source.as_str())
            })
    })
}

#[derive(Clone, Copy)]
enum TypeErrorLocation {
    Expression(syntax::Position),
    Statement(syntax::Position),
    Reference(syntax::Position, syntax::Position),
}

impl TypeErrorLocation {
    fn position(self) -> syntax::Position {
        match self {
            Self::Expression(position)
            | Self::Statement(position)
            | Self::Reference(position, _) => position,
        }
    }
}

fn check_located<'src>(
    program: &syntax::Program,
    source_for_module: impl Fn(usize) -> (&'src str, &'src str),
) -> Result<Program, syntax::LocatedDiagnostic> {
    let mismatch = std::cell::Cell::new(None);
    let location = std::cell::Cell::new(None);
    check_with_mismatch(program, &mismatch, &location).map_err(|error| {
        let (module, source) = source_for_module(
            location
                .get()
                .map_or(0, |location| location.position().module()),
        );
        let mut diagnostic = type_diagnostic(source, &error);
        if let Some(TypeErrorLocation::Expression(position)) = location.get() {
            diagnostic.primary.span = position.span;
        }
        if let Some(TypeErrorLocation::Reference(position, origin)) = location.get() {
            diagnostic.primary.span = position.span;
            diagnostic =
                diagnostic.with_secondary(origin.span, "possible reference target declared here");
        }
        if let Some((expected, found)) = mismatch.get() {
            diagnostic.primary.message = Some(format!("expected `{expected}`, found `{found}`"));
        }
        syntax::LocatedDiagnostic {
            module: module.to_owned(),
            diagnostic,
        }
    })
}

fn type_diagnostic(source: &str, error: &str) -> adamantium_diagnostics::Diagnostic {
    let (mut span, mut message) =
        type_error_location(source, error).unwrap_or((adamantium_ir::Span::empty_at(0), error));
    while let Some((nested_span, nested)) = type_error_location(source, message) {
        span = nested_span;
        message = nested;
    }
    let mut diagnostic = adamantium_diagnostics::Diagnostic::at_stage(
        adamantium_diagnostics::Stage::TypeChecking,
        adamantium_diagnostics::Severity::Error,
        "E300",
        message,
        span,
    );
    if let Some((code, detail)) = message.split_once(": ")
        && matches!(code, "EASYNC001" | "EASYNC002")
    {
        diagnostic.code = if code == "EASYNC001" {
            "EASYNC001"
        } else {
            "EASYNC002"
        };
        diagnostic.message = detail.to_owned();
        diagnostic =
            diagnostic.with_help("pass owned values or use actor listeners and channels instead");
    }
    if message.contains("cannot assign or convert") {
        diagnostic = diagnostic
            .with_help("use a compatible value or an explicit supported `.as(Type)` conversion");
    } else if message.contains("ambiguous List type") {
        diagnostic = diagnostic.with_help("add an explicit element type to the empty List");
    } else if message.contains("not supported") {
        diagnostic = diagnostic.with_note("the operand types do not implement this operation");
    }
    diagnostic
}

fn type_error_location<'a>(source: &str, error: &'a str) -> Option<(adamantium_ir::Span, &'a str)> {
    let (line, rest) = error.split_once(':')?;
    let (column, message) = rest.split_once(':')?;
    let line = line.parse::<usize>().ok()?;
    let column = column.parse::<usize>().ok()?;
    if line == 0 || column == 0 {
        return None;
    }
    let line_start = source
        .split_inclusive('\n')
        .take(line - 1)
        .map(str::len)
        .sum::<usize>();
    let line_text = source.get(line_start..)?.split('\n').next()?;
    let column_offset = line_text
        .char_indices()
        .nth(column - 1)
        .map_or(line_text.len(), |(offset, _)| offset);
    let start = line_start.checked_add(column_offset)?;
    let end = source
        .get(start..)?
        .chars()
        .next()
        .map_or(start, |character| start + character.len_utf8());
    Some((
        adamantium_ir::Span {
            start: u32::try_from(start).ok()?,
            end: u32::try_from(end).ok()?,
        },
        message.trim(),
    ))
}

struct Signature {
    asynchronous: bool,
    parameters: Vec<Type>,
    result: Type,
}
pub(crate) struct Checker<'a> {
    empty_functions: &'a HashSet<String>,
    mismatch: &'a std::cell::Cell<Option<(Type, Type)>>,
    location: &'a std::cell::Cell<Option<TypeErrorLocation>>,
    pub(crate) types: Vec<Option<Type>>,
    signatures: &'a HashMap<String, Signature>,
    pub(crate) classes: &'a [ClassDefinition],
    enum_variants: &'a [Vec<String>],
    owner: Option<u32>,
    offset_origins: HashMap<usize, usize>,
    removed: HashSet<usize>,
}

pub fn check(program: &syntax::Program) -> Result<Program, String> {
    check_with_mismatch(
        program,
        &std::cell::Cell::new(None),
        &std::cell::Cell::new(None),
    )
}

fn check_with_mismatch(
    program: &syntax::Program,
    mismatch: &std::cell::Cell<Option<(Type, Type)>>,
    location: &std::cell::Cell<Option<TypeErrorLocation>>,
) -> Result<Program, String> {
    let empty_functions = program
        .functions
        .iter()
        .filter(|function| function.statements.is_empty())
        .map(|function| function.name.clone())
        .collect::<HashSet<_>>();
    let signatures = program
        .functions
        .iter()
        .map(|f| {
            (
                f.name.clone(),
                Signature {
                    asynchronous: f.async_kind == syntax::AsyncKind::Function,
                    parameters: f.types[..f.parameters].iter().map(|t| t.unwrap()).collect(),
                    result: f
                        .result
                        .map(|slot| f.types[slot].unwrap())
                        .unwrap_or(Type::None),
                },
            )
        })
        .collect();
    validate_operator_methods(program, &signatures)?;
    for class in &program.classes {
        if let Some((key, value)) = collection_types(&class.name, class.fields.iter().map(|f| f.ty))
        {
            if !hashable(key) {
                return Err(format!(
                    "HashMap/HashSet keys must be integers, string, bool, or enums; found {key}"
                ));
            }
            if !supported_value(value) {
                return Err(format!(
                    "HashMap values support primitive, enum, Optional, and List types; found {value}"
                ));
            }
        }
    }
    let mut functions = Vec::new();
    for function in &program.functions {
        let mut checker = Checker {
            empty_functions: &empty_functions,
            mismatch,
            location,
            types: function.types.clone(),
            signatures: &signatures,
            classes: &program.classes,
            enum_variants: &program.enum_variants,
            owner: function.owner,
            offset_origins: HashMap::new(),
            removed: HashSet::new(),
        };
        let mut instructions = Vec::new();
        for (statement, position) in function.statements.iter().zip(&function.positions) {
            let instruction = checker.statement(statement).map_err(|error| {
                if location.get().is_none() {
                    location.set(Some(TypeErrorLocation::Statement(*position)));
                }
                position.error(error)
            })?;
            instructions.push(instruction);
        }
        functions.push(Function {
            name: function.name.clone(),
            parameters: function.parameters,
            result: function.result,
            types: checker
                .types
                .into_iter()
                .map(|t| t.expect("every variable has an initializer or signature type"))
                .collect(),
            instructions,
            parameter_names: function.bindings[..function.parameters]
                .iter()
                .map(|(name, _)| name.clone())
                .collect(),
        });
        if let Err((statement, target)) = aom::validate_references(functions.last().unwrap()) {
            let position = function.positions[statement];
            let (name, origin) = &function.bindings[target];
            location.set(Some(TypeErrorLocation::Reference(position, *origin)));
            return Err(position.error(format!("reference may point to removed value `{name}` on another control-flow path; keep every possible target alive until its last reference is used")));
        }
    }
    async_check::validate_workers(program, &functions, location, false)?;
    for function in &mut functions {
        aom::infer_moves(function);
        aom::infer_releases(function);
    }
    let typed = Program {
        functions,
        class_sizes: program
            .classes
            .iter()
            .map(|class| class.fields.len())
            .collect(),
        classes: program
            .classes
            .iter()
            .map(|class| ClassInfo {
                name: class.name.clone(),
                remove_hook: class
                    .methods
                    .iter()
                    .find(|method| method.name == "__remove__")
                    .map(|method| method.function.clone()),
                fields: class
                    .fields
                    .iter()
                    .map(|field| ClassFieldInfo {
                        name: field.name.clone(),
                        ty: field.ty,
                        public: field.public,
                    })
                    .collect(),
            })
            .collect(),
        package_functions: HashMap::new(),
    };
    aom::validate_reference_calls(&typed)?;
    Ok(typed)
}

fn validate_operator_methods(
    program: &syntax::Program,
    signatures: &HashMap<String, Signature>,
) -> Result<(), String> {
    const ARITHMETIC: &[&str] = &["__add__", "__sub__", "__mul__", "__div__"];
    const COMPARISON: &[&str] = &["__eq__", "__ne__", "__lt__", "__le__", "__gt__", "__ge__"];
    for class in &program.classes {
        for method in &class.methods {
            if !ARITHMETIC.contains(&method.name.as_str())
                && !COMPARISON.contains(&method.name.as_str())
            {
                continue;
            }
            if !method.public {
                return Err(format!("operator method '{}' must be public", method.name));
            }
            let signature = &signatures[&method.function];
            if signature.parameters.len() != 2 || signature.parameters[1] != Type::Class(class.id) {
                return Err(format!(
                    "operator method '{}' must accept exactly one required '{}' operand",
                    method.name, class.name
                ));
            }
            if COMPARISON.contains(&method.name.as_str()) && signature.result != Type::Bool {
                return Err(format!(
                    "operator method '{}' must return bool",
                    method.name
                ));
            }
            if ARITHMETIC.contains(&method.name.as_str())
                && matches!(signature.result, Type::None | Type::Optional(_))
            {
                return Err(format!(
                    "operator method '{}' must return a non-optional value",
                    method.name
                ));
            }
        }
    }
    Ok(())
}

fn promoted(a: Type, b: Type) -> Result<Type, String> {
    if !a.numeric() || !b.numeric() {
        return Err(format!(
            "arithmetic requires numeric types, found {a} and {b}"
        ));
    }
    if a == b {
        return Ok(a);
    }
    if a.floating() || b.floating() {
        return Ok(if matches!(a, Type::F128) || matches!(b, Type::F128) {
            Type::F128
        } else if matches!(a, Type::F64) || matches!(b, Type::F64) {
            Type::F64
        } else {
            Type::F32
        });
    }
    let (al, ah) = a.bounds();
    let (bl, bh) = b.bounds();
    let low = al.min(bl);
    let high = ah.max(bh);
    let candidates = if low < 0 {
        vec![Type::I8, Type::I16, Type::I32, Type::I64]
    } else {
        vec![Type::U8, Type::U16, Type::U32, Type::U64]
    };
    candidates
        .into_iter()
        .find(|t| {
            let (l, h) = t.bounds();
            l <= low && h >= high
        })
        .ok_or_else(|| {
            format!("no integer type can represent both {a} and {b}; specify a floating-point type")
        })
}

impl Checker<'_> {
    fn operator_call(
        &mut self,
        left: &Expr,
        right: &Expr,
        method_name: &str,
    ) -> Result<Expression, String> {
        let object = self.expression(left, None)?;
        let Type::Class(id) = object.ty else {
            return Err(format!("operator '{method_name}' requires a class value"));
        };
        let class = &self.classes[id as usize];
        let method = class
            .methods
            .iter()
            .find(|method| method.name == method_name)
            .ok_or_else(|| {
                format!(
                    "class '{}' does not implement operator method '{method_name}'",
                    class.name
                )
            })?;
        let result_ty = self.signatures[&method.function].result;
        let function = method.function.clone();
        let argument = self.expression(right, Some(Type::Class(id)))?;
        Ok(Expression {
            ty: result_ty,
            kind: Kind::MethodCall(function, Box::new(object), vec![argument]),
        })
    }
    fn call_expression(&mut self, call: &syntax::Call) -> Result<Expression, String> {
        if let Some((mut op, _)) = adamantium_types::random::builtin(&call.name) {
            if op == 1100 && !call.arguments.is_empty() {
                if call.arguments.len() != 2 {
                    return Err("random expects zero or two arguments".into());
                }
                op = 1101;
            }
            let mut args = Vec::new();
            for arg in &call.arguments {
                args.push(self.expression(arg, None)?);
            }
            let ty = match op {
                1100 => Type::F64,
                1102 => Type::Bool,
                1101 => {
                    let ty = promoted(args[0].ty, args[1].ty)?;
                    if ty.floating() {
                        args = self.arguments(&call.arguments, &[Type::F64, Type::F64])?;
                        Type::F64
                    } else {
                        args = self.arguments(&call.arguments, &[ty, ty])?;
                        ty
                    }
                }
                1103 | 1104 => {
                    let Type::List(inner) = args[0].ty else {
                        return Err("random: expected a list".into());
                    };
                    if op == 1103 {
                        Type::from_id(inner).ok_or("invalid list element type")?
                    } else {
                        args[0].ty
                    }
                }
                _ => {
                    args = self.arguments(&call.arguments, &[Type::I64, Type::I64])?;
                    Type::Bool
                }
            };
            return Ok(Expression {
                ty,
                kind: Kind::Call(format!("$random.{op}.{}", ty.id()), args),
            });
        }
        if call.name.starts_with("$async_") {
            return self.async_expression(call, None);
        }
        if let Some(op) = CollectionOperation::builtin(&call.name) {
            let receiver = self.expression(&call.arguments[0], None)?;
            let Type::Class(id) = receiver.ty else {
                return Err(call
                    .position
                    .error("collection intrinsic requires a collection receiver"));
            };
            let class = &self.classes[id as usize];
            let (key, value) = collection_types(&class.name, class.fields.iter().map(|f| f.ty))
                .filter(|_| self.owner == Some(id))
                .ok_or_else(|| {
                    call.position
                        .error("collection intrinsics are private to std/collections")
                })?;
            let parameters = match op {
                CollectionOperation::Insert | CollectionOperation::GetOr => vec![key, value],
                CollectionOperation::Get
                | CollectionOperation::Contains
                | CollectionOperation::Remove => vec![key],
                _ => vec![],
            };
            let mut arguments = vec![receiver];
            arguments.extend(self.arguments(&call.arguments[1..], &parameters)?);
            let ty = match op {
                CollectionOperation::Get => Type::Optional(value.id()),
                CollectionOperation::GetOr => value,
                CollectionOperation::Insert
                | CollectionOperation::Contains
                | CollectionOperation::Remove => Type::Bool,
                CollectionOperation::Length => Type::U64,
                CollectionOperation::Keys => Type::List(key.id()),
                CollectionOperation::Values => Type::List(value.id()),
                _ => Type::None,
            };
            return Ok(Expression {
                ty,
                kind: Kind::Collection(op, key, value, arguments, call.position.line()),
            });
        }
        if call.name == "input" && !self.signatures.contains_key("input") {
            let prompt = match call.arguments.first() {
                Some(prompt) => self.expression(prompt, Some(Type::List(Type::CHAR_ID)))?,
                None => Expression {
                    ty: Type::List(Type::CHAR_ID),
                    kind: Kind::String(Vec::new()),
                },
            };
            return Ok(Expression {
                ty: Type::List(Type::CHAR_ID),
                kind: Kind::Call("$input".into(), vec![prompt]),
            });
        }
        let signature = self.signatures.get(&call.name).ok_or("unknown function")?;
        let parameters = signature.parameters.clone();
        let result = signature.result;
        let asynchronous = signature.asynchronous;
        let ty = if asynchronous {
            if result.id() > u32::MAX >> 3 {
                return Err(call
                    .position
                    .error("async result type nesting exceeds supported depth"));
            }
            Type::Task(result.id())
        } else {
            result
        };
        let arguments = self.arguments(&call.arguments, &parameters)?;
        if asynchronous {
            self.ensure_transferable(result)
                .map_err(|error| call.position.error(error))?;
            for parameter in &parameters {
                self.ensure_transferable(*parameter)
                    .map_err(|error| call.position.error(error))?;
            }
        }
        Ok(Expression {
            ty,
            kind: Kind::Call(
                if asynchronous {
                    format!("$async.create.{}", call.name)
                } else {
                    call.name.clone()
                },
                arguments,
            ),
        })
    }
    fn arguments(
        &mut self,
        arguments: &[Expr],
        parameters: &[Type],
    ) -> Result<Vec<Expression>, String> {
        if arguments.len() > parameters.len() {
            return Err("too many function arguments".into());
        }
        let mut result = arguments
            .iter()
            .zip(parameters)
            .map(|(argument, ty)| self.expression(argument, Some(*ty)))
            .collect::<Result<Vec<_>, _>>()?;
        for ty in &parameters[arguments.len()..] {
            if !matches!(ty, Type::Optional(_)) {
                return Err("missing required function argument".into());
            }
            result.push(Expression {
                ty: *ty,
                kind: Kind::Constant(Value::default()),
            });
        }
        Ok(result)
    }
    fn hint(&self, expr: &Expr) -> Option<Type> {
        match expr {
            Expr::Spanned(value, _) => self.hint(value),
            Expr::Variable(slot) => self.types[*slot],
            Expr::Annotated(_, ty) => Some(*ty),
            Expr::Cast(_, ty, _) => Some(*ty),
            Expr::Call(call) if adamantium_types::random::builtin(&call.name).is_some() => {
                let (op, _) = adamantium_types::random::builtin(&call.name)?;
                match op {
                    1100 if call.arguments.is_empty() => Some(Type::F64),
                    1100 | 1101 => {
                        let a = call.arguments.first().and_then(|a| self.hint(a));
                        let b = call.arguments.get(1).and_then(|a| self.hint(a));
                        if a.is_some_and(Type::floating) || b.is_some_and(Type::floating) {
                            Some(Type::F64)
                        } else {
                            a.or(b)
                        }
                    }
                    1102 | 1105 => Some(Type::Bool),
                    1103 => match self.hint(call.arguments.first()?)? {
                        Type::List(inner) => Type::from_id(inner),
                        _ => None,
                    },
                    1104 => self.hint(call.arguments.first()?),
                    _ => None,
                }
            }
            Expr::Call(call) => self
                .signatures
                .get(&call.name)
                .map(|s| {
                    if s.asynchronous {
                        Type::Task(s.result.id())
                    } else {
                        s.result
                    }
                })
                .or_else(|| (call.name == "input").then_some(Type::List(Type::CHAR_ID))),
            Expr::Decimal(_) => Some(Type::F64),
            Expr::Char(_) => Some(Type::Char),
            Expr::String(_) => Some(Type::List(Type::CHAR_ID)),
            Expr::Bool(_) => Some(Type::Bool),
            Expr::None => Some(Type::None),
            Expr::EnumVariant(ty, _) => Some(*ty),
            Expr::Construct(id, _) => Some(Type::Class(*id)),
            Expr::List(values) => values
                .first()
                .and_then(|value| self.hint(value))
                .map(|ty| Type::List(ty.id())),
            Expr::Index(list, _, _) => self.hint(list).and_then(|ty| match ty {
                Type::List(inner) => Type::from_id(inner),
                _ => None,
            }),
            Expr::Field(_, _, _) | Expr::MethodCall(_, _, _, _) => None,
            Expr::Negate(e) | Expr::Positive(e) => self.hint(e),
            Expr::Not(_) | Expr::Present(_) | Expr::Logical(_, _, _) => Some(Type::Bool),
            Expr::Binary(_, a, b) => match (self.hint(a), self.hint(b)) {
                (Some(Type::List(Type::CHAR_ID)), Some(Type::List(Type::CHAR_ID))) => {
                    Some(Type::List(Type::CHAR_ID))
                }
                (Some(a), Some(b)) => promoted(a, b).ok(),
                (a, b) => a.or(b),
            },
            Expr::Compare(_, _, _) => Some(Type::Bool),
            Expr::Try(_) => Some(Type::Optional(Type::List(Type::CHAR_ID).id())),
            Expr::Offset(slot) => self.types[*slot].map(|ty| Type::Offset(ty.id())),
            Expr::Dereference(value, _) => self.hint(value).and_then(|ty| match ty {
                Type::Offset(inner) => Type::from_id(inner),
                _ => None,
            }),
            _ => None,
        }
    }
    fn convert(&self, expr: Expression, to: Type) -> Result<Expression, String> {
        if expr.ty == to {
            return Ok(expr);
        }
        if matches!(to, Type::Optional(_)) {
            let wide = Type::from_id(match to {
                Type::Optional(inner) => inner,
                _ => unreachable!(),
            })
            .is_some_and(Type::wide_optional_value);
            if !wide && let Kind::Constant(value) = expr.kind {
                return Ok(Expression {
                    ty: to,
                    kind: Kind::Constant(types::convert(value, expr.ty, to)?),
                });
            }
            return Ok(Expression {
                ty: to,
                kind: Kind::Convert(Box::new(expr)),
            });
        }
        if !expr.ty.numeric() || !to.numeric() || (expr.ty.floating() && to.integer()) {
            self.mismatch.set(Some((to, expr.ty)));
            return Err(format!("cannot assign or convert {} to {to}", expr.ty));
        }
        if let Kind::Constant(value) = expr.kind {
            return Ok(Expression {
                ty: to,
                kind: Kind::Constant(types::convert(value, expr.ty, to)?),
            });
        }
        Ok(Expression {
            ty: to,
            kind: Kind::Convert(Box::new(expr)),
        })
    }
    pub(crate) fn expression(
        &mut self,
        expr: &Expr,
        expected: Option<Type>,
    ) -> Result<Expression, String> {
        if let Expr::Spanned(value, position) = expr {
            return self.expression(value, expected).inspect_err(|_| {
                if self.location.get().is_none() {
                    self.location
                        .set(Some(TypeErrorLocation::Expression(*position)));
                }
            });
        }
        let result = match expr {
            Expr::Spanned(_, _) => unreachable!("located expressions are checked above"),
            Expr::Present(value) => Expression {
                ty: Type::Bool,
                kind: Kind::Test(
                    adamantium_ir::typed::ValueTest::Present,
                    Box::new(self.expression(value, None)?),
                ),
            },
            Expr::Integer(value) => {
                let ty = expected.filter(|t| t.numeric()).unwrap_or(Type::I32);
                Expression {
                    ty,
                    kind: Kind::Constant(types::literal(&value.to_string(), ty)?),
                }
            }
            Expr::Decimal(text) => {
                let ty = expected.filter(|t| t.floating()).unwrap_or(Type::F64);
                Expression {
                    ty,
                    kind: Kind::Constant(types::literal(text, ty)?),
                }
            }
            Expr::Char(value) => Expression {
                ty: Type::Char,
                kind: Kind::Constant(Value {
                    lo: *value as u32 as u64,
                    hi: 0,
                }),
            },
            Expr::String(bytes) => Expression {
                ty: Type::List(Type::CHAR_ID),
                kind: Kind::String(bytes.clone()),
            },
            Expr::Bool(value) => Expression {
                ty: Type::Bool,
                kind: Kind::Constant(Value {
                    lo: *value as u64,
                    hi: 0,
                }),
            },
            Expr::None => Expression {
                ty: Type::None,
                kind: Kind::Constant(Value::default()),
            },
            Expr::EnumVariant(ty, variant) => Expression {
                ty: *ty,
                kind: Kind::Constant(Value {
                    lo: u64::from(*variant),
                    hi: 0,
                }),
            },
            Expr::Construct(id, provided) => {
                let class = &self.classes[*id as usize];
                let collection =
                    collection_types(&class.name, class.fields.iter().map(|f| f.ty)).is_some();
                if collection && !provided.is_empty() {
                    return Err("HashMap and HashSet constructors take no arguments".into());
                }
                let mut fields = Vec::new();
                for field in &class.fields {
                    let matching = provided
                        .iter()
                        .filter(|(name, _)| name == &field.name)
                        .collect::<Vec<_>>();
                    if matching.len() > 1
                        || (matching.is_empty()
                            && !collection
                            && !matches!(field.ty, Type::Optional(_)))
                    {
                        return Err(format!(
                            "class '{}' requires field '{}' exactly once unless it is optional",
                            class.name, field.name
                        ));
                    }
                    fields.push(if matching.is_empty() {
                        Expression {
                            ty: field.ty,
                            kind: Kind::Constant(Value::default()),
                        }
                    } else {
                        self.expression(&matching[0].1, Some(field.ty))?
                    });
                }
                if let Some(unknown) = provided
                    .iter()
                    .find(|(name, _)| !class.fields.iter().any(|field| field.name == *name))
                    .map(|(name, _)| name.as_str())
                {
                    return Err(format!(
                        "invalid field '{unknown}' for class '{}'",
                        class.name
                    ));
                }
                Expression {
                    ty: Type::Class(*id),
                    kind: Kind::Construct(
                        *id,
                        fields,
                        class
                            .methods
                            .iter()
                            .find(|method| {
                                method.name == "__new__"
                                    && !self.empty_functions.contains(&method.function)
                            })
                            .map(|method| method.function.clone()),
                    ),
                }
            }
            Expr::List(values) => {
                let expected_element = expected.and_then(|ty| match ty {
                    Type::List(inner) => Type::from_id(inner),
                    _ => None,
                });
                if values.is_empty() && expected_element.is_none() {
                    return Err("ambiguous List type: an empty List requires an explicit type, for example List[]:List[int]".into());
                }
                let (element_ty, checked) = if let Some(element_ty) = expected_element {
                    let checked = values
                        .iter()
                        .map(|value| self.expression(value, Some(element_ty)))
                        .collect::<Result<Vec<_>, _>>()?;
                    (element_ty, checked)
                } else {
                    let checked = values
                        .iter()
                        .map(|value| self.expression(value, None))
                        .collect::<Result<Vec<_>, _>>()?;
                    let mut element_ty = checked[0].ty;
                    for value in &checked[1..] {
                        element_ty = if element_ty == value.ty {
                            element_ty
                        } else if element_ty.numeric() && value.ty.numeric() {
                            promoted(element_ty, value.ty)?
                        } else {
                            return Err(format!(
                                "ambiguous List type: elements have incompatible types {element_ty} and {}; add :List[Type]",
                                value.ty
                            ));
                        };
                    }
                    let checked = checked
                        .into_iter()
                        .map(|value| self.convert(value, element_ty))
                        .collect::<Result<Vec<_>, _>>()?;
                    (element_ty, checked)
                };
                if element_ty.id() > u32::MAX >> 3 {
                    return Err("type nesting exceeds the supported depth".into());
                }
                if matches!(element_ty, Type::Offset(_)) {
                    return Err("offset values cannot be stored in Lists".into());
                }
                Expression {
                    ty: Type::List(element_ty.id()),
                    kind: Kind::List(checked),
                }
            }
            Expr::Index(list, index, position) => {
                let list = self.expression(list, None)?;
                let element_ty = match list.ty {
                    Type::List(inner) => Type::from_id(inner).ok_or("invalid List element type")?,
                    _ => {
                        return Err(position
                            .error(format!("invalid access: {} cannot be indexed", list.ty)));
                    }
                };
                Expression {
                    ty: element_ty,
                    kind: Kind::Index(
                        Box::new(list),
                        Box::new(self.expression(index, Some(Type::U64))?),
                        position.line(),
                    ),
                }
            }
            Expr::Variable(slot) => Expression {
                ty: self.types[*slot].ok_or("variable type is not known")?,
                kind: Kind::Variable(*slot),
            },
            Expr::Annotated(value, ty) => self.expression(value, Some(*ty))?,
            Expr::Cast(value, ty, position) => {
                let value = self.expression(value, None)?;
                if (*ty == Type::Char && value.ty.integer())
                    || (value.ty == Type::Char && ty.integer())
                {
                    if let Kind::Constant(v) = value.kind {
                        Expression {
                            ty: *ty,
                            kind: Kind::Constant(
                                types::convert(v, value.ty, *ty)
                                    .map_err(|error| position.error(error))?,
                            ),
                        }
                    } else {
                        Expression {
                            ty: *ty,
                            kind: Kind::Convert(Box::new(value)),
                        }
                    }
                } else {
                    self.convert(value, *ty)
                        .map_err(|error| position.error(error))?
                }
            }
            Expr::Call(call) if call.name.starts_with("$async_") => {
                self.async_expression(call, expected)?
            }
            Expr::Call(call) => self.call_expression(call)?,
            Expr::Field(object, field_name, position) => {
                let mut object = self.expression(object, None)?;
                if matches!(object.ty, Type::Actor(_)) {
                    return Err(position.error("EASYNC001: actor state is private to its worker; use an asynclistener message"));
                }
                if matches!(object.ty, Type::List(_)) && field_name == "length" {
                    return Ok(Expression {
                        ty: Type::U64,
                        kind: Kind::ListLength(Box::new(object), 14, position.line()),
                    });
                }
                if let Type::Optional(inner) = object.ty
                    && let Some(ty @ Type::Class(_)) = Type::from_id(inner)
                {
                    object = Expression {
                        ty,
                        kind: Kind::Unwrap(Box::new(object), position.line()),
                    };
                }
                let Type::Class(id) = object.ty else {
                    return Err(
                        position.error(format!("invalid access: {} has no fields", object.ty))
                    );
                };
                let class = &self.classes[id as usize];
                let (index, field) = class
                    .fields
                    .iter()
                    .enumerate()
                    .find(|(_, field)| field.name == *field_name)
                    .ok_or_else(|| {
                        position.error(format!(
                            "invalid access: class '{}' has no field '{field_name}'",
                            class.name
                        ))
                    })?;
                if !field.public && self.owner != Some(id) {
                    return Err(
                        position.error(format!("invalid access: field '{field_name}' is private"))
                    );
                }
                Expression {
                    ty: field.ty,
                    kind: Kind::Field(Box::new(object), index),
                }
            }
            Expr::MethodCall(object, method_name, arguments, position) => {
                let mut object = self.expression(object, None)?;
                if (matches!(object.ty, Type::List(_)) && method_name == "length")
                    || (object.ty == Type::List(Type::CHAR_ID)
                        && matches!(method_name.as_str(), "byte_length" | "grapheme_length"))
                {
                    if !arguments.is_empty() {
                        return Err(position.error("string.length() expects no arguments"));
                    }
                    return Ok(Expression {
                        ty: Type::U64,
                        kind: Kind::ListLength(
                            Box::new(object),
                            match method_name.as_str() {
                                "byte_length" => 16,
                                "grapheme_length" => 17,
                                _ => 14,
                            },
                            position.line(),
                        ),
                    });
                }
                if let Type::Optional(inner) = object.ty
                    && let Some(ty @ Type::Class(_)) = Type::from_id(inner)
                {
                    object = Expression {
                        ty,
                        kind: Kind::Unwrap(Box::new(object), position.line()),
                    };
                }
                let actor = matches!(object.ty, Type::Actor(_));
                let id = match object.ty {
                    Type::Class(id) | Type::Actor(id) => id,
                    _ => {
                        return Err(
                            position.error(format!("invalid access: {} has no methods", object.ty))
                        );
                    }
                };
                let class = &self.classes[id as usize];
                let method = class
                    .methods
                    .iter()
                    .find(|method| method.name == *method_name)
                    .ok_or_else(|| {
                        position.error(format!(
                            "invalid access: class '{}' has no method '{method_name}'",
                            class.name
                        ))
                    })?;
                if method.name == "__new__" || (!method.public && self.owner != Some(id)) {
                    return Err(position
                        .error(format!("invalid access: method '{method_name}' is private")));
                }
                if actor && !method.listener {
                    return Err(position.error(
                        "only #[asynclistener] methods can be called through an Actor handle",
                    ));
                }
                if !actor && method.listener {
                    return Err(position
                        .error("actor listeners require async.spawn_class; use the Actor handle"));
                }
                let method_function = method.function.clone();
                let signature = &self.signatures[&method_function];
                let method_parameters = signature.parameters[1..].to_vec();
                let result_ty = signature.result;
                let required = method_parameters
                    .iter()
                    .filter(|ty| !matches!(ty, Type::Optional(_)))
                    .count();
                if arguments.len() < required || arguments.len() > method_parameters.len() {
                    return Err(position.error(format!(
                        "method '{method_name}' expects {required}..={} arguments, found {}",
                        method_parameters.len(),
                        arguments.len()
                    )));
                }
                let arguments = self.arguments(arguments, &method_parameters)?;
                if actor {
                    if result_ty.id() > u32::MAX >> 3 {
                        return Err(
                            position.error("listener result type nesting exceeds supported depth")
                        );
                    }
                    self.ensure_transferable(result_ty)
                        .map_err(|e| position.error(e))?;
                    for argument in &arguments {
                        self.ensure_transferable(argument.ty)
                            .map_err(|e| position.error(e))?;
                    }
                    let mut message = vec![object];
                    message.extend(arguments);
                    Expression {
                        ty: Type::Task(result_ty.id()),
                        kind: Kind::Call(format!("$async.listen.{method_function}"), message),
                    }
                } else {
                    Expression {
                        ty: result_ty,
                        kind: Kind::MethodCall(method_function, Box::new(object), arguments),
                    }
                }
            }
            Expr::Negate(value) => {
                let value = self.expression(value, expected)?;
                if !value.ty.numeric() || value.ty.unsigned() {
                    return Err(format!("cannot negate {}", value.ty));
                }
                Expression {
                    ty: value.ty,
                    kind: Kind::Negate(Box::new(value)),
                }
            }
            Expr::Positive(value) => {
                let value = self.expression(value, expected)?;
                if !value.ty.numeric() {
                    return Err(format!("unary '+' is not supported for {}", value.ty));
                }
                value
            }
            Expr::Not(value) => Expression {
                ty: Type::Bool,
                kind: Kind::Not(Box::new(self.expression(value, Some(Type::Bool))?)),
            },
            Expr::Binary(op, a, b) => {
                if self.hint(a) == Some(Type::List(Type::CHAR_ID))
                    || self.hint(b) == Some(Type::List(Type::CHAR_ID))
                {
                    if !matches!(op, Operator::Add) {
                        return Err("strings support only the '+' arithmetic operator".into());
                    }
                    let a = self.expression(a, Some(Type::List(Type::CHAR_ID)))?;
                    let b = self.expression(b, Some(Type::List(Type::CHAR_ID)))?;
                    Expression {
                        ty: Type::List(Type::CHAR_ID),
                        kind: Kind::Binary((*op).into(), Box::new(a), Box::new(b)),
                    }
                } else if matches!(self.hint(a), Some(Type::Class(_))) {
                    let method = match op {
                        Operator::Add => "__add__",
                        Operator::Subtract => "__sub__",
                        Operator::Multiply => "__mul__",
                        Operator::Divide => "__div__",
                        Operator::Remainder => {
                            return Err("class remainder operator is not supported".into());
                        }
                    };
                    self.operator_call(a, b, method)?
                } else {
                    let hint = match (self.hint(a), self.hint(b)) {
                        (Some(a), Some(b)) => Some(promoted(a, b)?),
                        (a, b) => a.or(b),
                    };
                    let literal_type = expected.filter(|t| t.numeric()).or(hint);
                    let a = self.expression(a, literal_type)?;
                    let b = self.expression(b, literal_type)?;
                    let ty = promoted(a.ty, b.ty)?;
                    if matches!(op, Operator::Remainder) && !ty.integer() {
                        return Err("remainder requires integer operands".into());
                    }
                    Expression {
                        ty,
                        kind: Kind::Binary(
                            (*op).into(),
                            Box::new(self.convert(a, ty)?),
                            Box::new(self.convert(b, ty)?),
                        ),
                    }
                }
            }
            Expr::Compare(comparison, a, b) => {
                if matches!(self.hint(a), Some(Type::Class(_))) {
                    let method = match comparison {
                        Comparison::Equal => "__eq__",
                        Comparison::NotEqual => "__ne__",
                        Comparison::Less => "__lt__",
                        Comparison::LessEqual => "__le__",
                        Comparison::Greater => "__gt__",
                        Comparison::GreaterEqual => "__ge__",
                    };
                    self.operator_call(a, b, method)?
                } else {
                    let (a, b) = if self.hint(a).is_some_and(Type::numeric)
                        || self.hint(b).is_some_and(Type::numeric)
                    {
                        let hint = match (self.hint(a), self.hint(b)) {
                            (Some(a), Some(b)) => Some(promoted(a, b)?),
                            (a, b) => a.or(b),
                        };
                        let a = self.expression(a, hint)?;
                        let b = self.expression(b, hint)?;
                        let ty = promoted(a.ty, b.ty)?;
                        (self.convert(a, ty)?, self.convert(b, ty)?)
                    } else {
                        let a = self.expression(a, None)?;
                        let b = self.expression(b, Some(a.ty))?;
                        if !matches!(comparison, Comparison::Equal | Comparison::NotEqual)
                            && !a.ty.numeric()
                            && a.ty != Type::Char
                            && a.ty != Type::List(Type::CHAR_ID)
                        {
                            return Err(format!(
                                "ordering comparison is not supported for {}",
                                a.ty
                            ));
                        }
                        if matches!(a.ty, Type::Class(_)) {
                            return Err(format!("comparison is not supported for {}", a.ty));
                        }
                        (a, b)
                    };
                    Expression {
                        ty: Type::Bool,
                        kind: Kind::Compare((*comparison).into(), Box::new(a), Box::new(b)),
                    }
                }
            }
            Expr::Logical(operator, a, b) => Expression {
                ty: Type::Bool,
                kind: Kind::Logical(
                    (*operator).into(),
                    Box::new(self.expression(a, Some(Type::Bool))?),
                    Box::new(self.expression(b, Some(Type::Bool))?),
                ),
            },
            Expr::Try(statements) => Expression {
                ty: Type::Optional(Type::List(Type::CHAR_ID).id()),
                kind: Kind::Try(
                    statements
                        .iter()
                        .map(|statement| self.statement(statement))
                        .collect::<Result<_, _>>()?,
                ),
            },
            Expr::Offset(slot) => {
                let pointee =
                    self.types[*slot].ok_or("cannot take the offset of an untyped variable")?;
                if matches!(pointee, Type::Offset(_)) {
                    return Err("offsets of offsets are not supported".into());
                }
                Expression {
                    ty: Type::Offset(pointee.id()),
                    kind: Kind::Address(*slot),
                }
            }
            Expr::Dereference(value, position) => {
                let value = self.expression(value, None)?;
                let Type::Offset(inner) = value.ty else {
                    return Err(
                        position.error(format!("by_offset requires an offset, found {}", value.ty))
                    );
                };
                if let Kind::Variable(offset_slot) = &value.kind
                    && let Some(target) = self.offset_origins.get(offset_slot)
                    && self.removed.contains(target)
                {
                    return Err(position.error("offset target was removed"));
                }
                Expression {
                    ty: Type::from_id(inner).ok_or("invalid offset value type")?,
                    kind: Kind::Dereference(Box::new(value)),
                }
            }
        };
        if let Some(ty) = expected {
            self.convert(result, ty)
        } else {
            Ok(result)
        }
    }
    fn condition(&mut self, source: &Expr) -> Result<Expression, String> {
        let value = self.expression(source, None)?;
        if value.ty == Type::Bool {
            return Ok(value);
        }
        Ok(Expression {
            ty: Type::Bool,
            kind: Kind::Test(adamantium_ir::typed::ValueTest::Truthy, Box::new(value)),
        })
    }

    fn statement(&mut self, statement: &Statement) -> Result<Instruction, String> {
        Ok(match statement {
            Statement::Noop(_) => Instruction::Noop,
            Statement::Assign(slot, expr) => {
                let value = self.expression(expr, self.types[*slot])?;
                self.types[*slot] = Some(value.ty);
                match &value.kind {
                    Kind::Address(source) => {
                        self.offset_origins.insert(*slot, *source);
                    }
                    Kind::Variable(source) if matches!(value.ty, Type::Offset(_)) => {
                        if let Some(origin) = self.offset_origins.get(source).copied() {
                            self.offset_origins.insert(*slot, origin);
                        }
                    }
                    _ => {
                        self.offset_origins.remove(slot);
                    }
                }
                Instruction::Assign(*slot, value)
            }
            Statement::Disconnect(destination, source, _) => {
                let ty = self.types[*source].ok_or("unknown alias type")?;
                if matches!(ty, Type::Enum(_) | Type::Class(_)) {
                    return Err(format!("disconnect is not supported for {ty} aliases"));
                }
                self.types[*destination] = Some(ty);
                Instruction::Disconnect(*destination, *source)
            }
            Statement::Remove(slot) => {
                self.removed.insert(*slot);
                let ty = self.types[*slot].ok_or("unknown removed variable type")?;
                let hook = if let Type::Class(id) = ty {
                    self.classes[id as usize]
                        .methods
                        .iter()
                        .find(|method| method.name == "__remove__")
                        .map(|method| method.function.clone())
                } else {
                    None
                };
                Instruction::Remove(
                    Expression {
                        ty,
                        kind: Kind::Variable(*slot),
                    },
                    hook,
                )
            }
            Statement::Clamp(slot, low, high) => {
                let ty = self.types[*slot].ok_or("unknown variable type")?;
                if !ty.numeric() {
                    return Err(format!("clamp is not supported for {ty}"));
                }
                Instruction::Clamp(
                    *slot,
                    self.expression(low, Some(ty))?,
                    self.expression(high, Some(ty))?,
                )
            }
            Statement::Print(expr, newline) => {
                let value = self.expression(expr, None)?;
                if matches!(value.ty, Type::Offset(_)) {
                    return Err("offset values cannot be printed".into());
                }
                Instruction::Print(value, *newline)
            }
            Statement::Message(expr, panic, position) => Instruction::Message(
                self.expression(expr, Some(Type::List(Type::CHAR_ID)))?,
                *panic,
                position.line(),
            ),
            Statement::Assert(value, message, position) => {
                let condition = self.expression(value, Some(Type::Bool))?;
                let message = match message {
                    Some(message) => self.expression(message, Some(Type::List(Type::CHAR_ID)))?,
                    None => Expression {
                        ty: Type::List(Type::CHAR_ID),
                        kind: Kind::String(
                            b"assertion failed: expected true, found false".to_vec(),
                        ),
                    },
                };
                Instruction::If(
                    Expression {
                        ty: Type::Bool,
                        kind: Kind::Not(Box::new(condition)),
                    },
                    vec![Instruction::Message(message, true, position.line())],
                    Vec::new(),
                )
            }
            Statement::Return => Instruction::Return,
            Statement::Exit(code) => Instruction::Exit(
                code.as_ref()
                    .map(|code| {
                        let code = self.expression(code, None)?;
                        if !code.ty.integer() {
                            return Err(format!("exit code must be an integer, found {}", code.ty));
                        }
                        if matches!(code.kind, Kind::Constant(_)) {
                            self.convert(code, Type::U8)
                        } else if code.ty == Type::U8 {
                            Ok(code)
                        } else {
                            Err(format!(
                                "exit code expression must have type u8, found {}",
                                code.ty
                            ))
                        }
                    })
                    .transpose()?,
            ),
            Statement::Call(call) => Instruction::Call(self.call_expression(call)?),
            Statement::SetField(object, field_name, value) => {
                let line = match object {
                    Expr::Spanned(_, position) | Expr::Field(_, _, position) => position.line(),
                    _ => 0,
                };
                let mut object = self.expression(object, None)?;
                if let Type::Optional(inner) = object.ty
                    && let Some(ty @ Type::Class(_)) = Type::from_id(inner)
                {
                    object = Expression {
                        ty,
                        kind: Kind::Unwrap(Box::new(object), line),
                    };
                }
                if matches!(object.ty, Type::Actor(_)) {
                    return Err("EASYNC001: actor state is private to its worker; use an asynclistener message".into());
                }
                let Type::Class(id) = object.ty else {
                    return Err(format!("invalid access: {} has no fields", object.ty));
                };
                let class = &self.classes[id as usize];
                let (index, field) = class
                    .fields
                    .iter()
                    .enumerate()
                    .find(|(_, field)| field.name == *field_name)
                    .ok_or_else(|| {
                        format!(
                            "invalid access: class '{}' has no field '{field_name}'",
                            class.name
                        )
                    })?;
                if !field.public && self.owner != Some(id) {
                    return Err(format!("invalid access: field '{field_name}' is private"));
                }
                let hook = class
                    .methods
                    .iter()
                    .find(|method| method.name == "__change__")
                    .map(|method| method.function.clone());
                Instruction::SetField(object, index, self.expression(value, Some(field.ty))?, hook)
            }
            Statement::SetIndex(list, index, value, position) => {
                let list = self.expression(list, None)?;
                let Type::List(inner) = list.ty else {
                    return Err(format!("invalid access: {} cannot be indexed", list.ty));
                };
                let element_ty = Type::from_id(inner).ok_or("invalid List element type")?;
                Instruction::SetIndex(
                    list,
                    self.expression(index, Some(Type::U64))?,
                    self.expression(value, Some(element_ty))?,
                    position.line(),
                )
            }
            Statement::MethodCall(expr) => Instruction::Call(self.expression(expr, None)?),
            Statement::If(condition, yes, no) => Instruction::If(
                self.condition(condition)?,
                yes.iter()
                    .map(|s| self.statement(s))
                    .collect::<Result<_, _>>()?,
                no.iter()
                    .map(|s| self.statement(s))
                    .collect::<Result<_, _>>()?,
            ),
            Statement::While(condition, body) => Instruction::While(
                self.condition(condition)?,
                body.iter()
                    .map(|s| self.statement(s))
                    .collect::<Result<_, _>>()?,
            ),
            Statement::Until(condition, body) => Instruction::Until(
                self.condition(condition)?,
                body.iter()
                    .map(|s| self.statement(s))
                    .collect::<Result<_, _>>()?,
            ),
            Statement::Loop(body) => Instruction::Loop(
                body.iter()
                    .map(|s| self.statement(s))
                    .collect::<Result<_, _>>()?,
            ),
            Statement::For(slot, start, end, body, endpoint) => {
                let start = self.expression(start, self.types[*slot])?;
                let end = self.expression(end, Some(start.ty))?;
                if !start.ty.integer() {
                    return Err("for range bounds must be integers".into());
                }
                self.types[*slot] = Some(start.ty);
                Instruction::For(
                    *slot,
                    start,
                    end,
                    body.iter()
                        .map(|s| self.statement(s))
                        .collect::<Result<_, _>>()?,
                    *endpoint,
                )
            }
            Statement::ForEach(slot, collection, body) => {
                let collection = self.expression(collection, None)?;
                let Type::List(inner) = collection.ty else {
                    return Err(format!(
                        "for iteration requires a List, found {}",
                        collection.ty
                    ));
                };
                let element = Type::from_id(inner).ok_or("invalid List element type")?;
                self.types[*slot] = Some(element);
                Instruction::ForEach(
                    *slot,
                    collection,
                    body.iter()
                        .map(|statement| self.statement(statement))
                        .collect::<Result<_, _>>()?,
                )
            }
            Statement::Match(value, arms, fallback) => {
                let value = self.expression(value, None)?;
                if matches!(value.ty, Type::Class(_)) {
                    return Err(format!("match is not supported for {}", value.ty));
                }
                let mut typed_arms = Vec::new();
                let mut guards = Vec::new();
                let mut patterns = Vec::new();
                for (pattern, body) in arms {
                    if value.ty == Type::Bool && patterns.len() == 2 {
                        return Err(
                            "unreachable match branch after both boolean values are covered".into(),
                        );
                    }
                    if let Type::Enum(id) = value.ty
                        && self
                            .enum_variants
                            .get(id as usize)
                            .is_some_and(|variants| patterns.len() == variants.len())
                    {
                        return Err(
                            "unreachable match branch after all enum variants are covered".into(),
                        );
                    }
                    let guard = pattern
                        .guard
                        .as_ref()
                        .map(|guard| self.expression(guard, Some(Type::Bool)))
                        .transpose()?;
                    let pattern = self.expression(&pattern.value, Some(value.ty))?;
                    let Kind::Constant(pattern_value) = pattern.kind else {
                        return Err("match patterns must be literals or enum variants".into());
                    };
                    if patterns.contains(&pattern_value) {
                        return Err("match contains a duplicate pattern".into());
                    }
                    if guard.is_none() {
                        patterns.push(pattern_value);
                    }
                    guards.push(guard);
                    typed_arms.push((
                        Expression {
                            ty: pattern.ty,
                            kind: Kind::Constant(pattern_value),
                        },
                        body.iter()
                            .map(|s| self.statement(s))
                            .collect::<Result<_, String>>()?,
                    ));
                }
                if value.ty == Type::Bool {
                    if fallback.is_some() && patterns.len() == 2 {
                        return Err(
                            "unreachable '_' match branch after both boolean values are covered"
                                .into(),
                        );
                    }
                    if fallback.is_none() && patterns.len() < 2 {
                        let missing = [false, true]
                            .into_iter()
                            .filter(|value| {
                                !patterns
                                    .iter()
                                    .any(|pattern| pattern.lo == u64::from(*value))
                            })
                            .map(|value| value.to_string())
                            .collect::<Vec<_>>();
                        return Err(format!(
                            "non-exhaustive boolean match; missing values: {}",
                            missing.join(", ")
                        ));
                    }
                }
                if fallback.is_some()
                    && let Type::Enum(id) = value.ty
                    && self
                        .enum_variants
                        .get(id as usize)
                        .is_some_and(|variants| patterns.len() == variants.len())
                {
                    return Err(
                        "unreachable '_' match branch after all enum variants are covered".into(),
                    );
                }
                if fallback.is_none()
                    && let Type::Enum(id) = value.ty
                {
                    let variants = self
                        .enum_variants
                        .get(id as usize)
                        .ok_or("invalid enum type in match")?;
                    let missing = variants
                        .iter()
                        .enumerate()
                        .filter(|(value, _)| {
                            !patterns.iter().any(|pattern| pattern.lo == *value as u64)
                        })
                        .map(|(_, name)| name.as_str())
                        .collect::<Vec<_>>();
                    if !missing.is_empty() {
                        return Err(format!(
                            "non-exhaustive enum match; missing variants: {}",
                            missing.join(", ")
                        ));
                    }
                }
                let fallback = fallback
                    .as_ref()
                    .map(|body| {
                        body.iter()
                            .map(|s| self.statement(s))
                            .collect::<Result<_, String>>()
                    })
                    .transpose()?;
                if guards.iter().any(Option::is_some) {
                    let slot = self.types.len();
                    self.types.push(Some(value.ty));
                    let mut rest = fallback.unwrap_or_default();
                    for ((pattern, body), guard) in typed_arms.into_iter().zip(guards).rev() {
                        let mut condition = Expression {
                            ty: Type::Bool,
                            kind: Kind::Compare(
                                adamantium_ir::typed::ComparisonOperator::Equal,
                                Box::new(Expression {
                                    ty: value.ty,
                                    kind: Kind::Variable(slot),
                                }),
                                Box::new(pattern),
                            ),
                        };
                        if let Some(guard) = guard {
                            condition = Expression {
                                ty: Type::Bool,
                                kind: Kind::Logical(
                                    adamantium_ir::typed::LogicalOperator::And,
                                    Box::new(condition),
                                    Box::new(guard),
                                ),
                            };
                        }
                        rest = vec![Instruction::If(condition, body, rest)];
                    }
                    let mut body = vec![Instruction::Assign(slot, value)];
                    body.extend(rest);
                    Instruction::If(
                        Expression {
                            ty: Type::Bool,
                            kind: Kind::Constant(Value { lo: 1, hi: 0 }),
                        },
                        body,
                        Vec::new(),
                    )
                } else {
                    Instruction::Match(value, typed_arms, fallback)
                }
            }
            Statement::Break => Instruction::Break,
            Statement::Continue => Instruction::Continue,
        })
    }
}
