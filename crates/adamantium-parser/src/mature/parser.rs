use adamantium_types::Type;
use std::collections::{HashMap, HashSet};

use super::{ast::*, diagnostics::Position, lexer::lex, tokens::*};

fn arithmetic_operator(character: char) -> Option<Operator> {
    match character {
        '+' => Some(Operator::Add),
        '-' => Some(Operator::Subtract),
        '*' => Some(Operator::Multiply),
        '/' => Some(Operator::Divide),
        '%' => Some(Operator::Remainder),
        '^' => Some(Operator::Power),
        _ => None,
    }
}

#[derive(Clone)]
struct Binding {
    declaration: Position,
    slot: usize,
    initialized: bool,
    changeable: bool,
    alias: bool,
    parent: Option<usize>,
    detached_parent: Option<usize>,
    root: Option<usize>,
}
struct SavedName {
    binding: Option<Binding>,
    alias: Option<SymbolAlias>,
    removed: bool,
}
#[derive(Default)]
struct Scope {
    names: HashMap<String, SavedName>,
}
#[derive(Clone)]
enum SymbolAlias {
    Function(String),
    Enum(String),
    Class(String),
}
struct EnumDefinition {
    ty: Type,
    variants: HashMap<String, u32>,
    payloads: Vec<Vec<ClassField>>,
    traits: Vec<String>,
}
#[derive(Clone)]
struct TraitMethod {
    default_start: Option<usize>,
    name: String,
    parameters: Vec<Type>,
    result: Type,
}
struct TraitDefinition {
    methods: Vec<TraitMethod>,
}
#[derive(Clone)]
struct ConstantDefinition {
    ty: Type,
    value: Vec<PositionedToken>,
}
#[derive(Clone, Debug)]
struct Decorator {
    name: String,
    arguments: Vec<String>,
    excluded: bool,
    position: Position,
}
struct Parser<'src> {
    files: &'src [(String, String)],
    report: &'src super::diagnostics::DiagnosticReport,
    professional: bool,
    tokens: Vec<(Token, Position)>,
    cursor: usize,
    bindings: HashMap<String, Binding>,
    removed_variables: HashSet<String>,
    out_of_scope_variables: HashSet<String>,
    result_name: Option<String>,
    types: Vec<Option<Type>>,
    declarations: Vec<(String, Position)>,
    enums: HashMap<String, EnumDefinition>,
    classes: HashMap<String, ClassDefinition>,
    defined_classes: HashSet<String>,
    callable_result_classes: HashSet<String>,
    extensions: Vec<(Type, ClassMethod)>,
    records: HashSet<String>,
    traits: HashMap<String, TraitDefinition>,
    type_aliases: HashMap<String, Type>,
    constants: HashMap<String, ConstantDefinition>,
    constant_stack: Vec<String>,
    loop_depth: usize,
    try_depth: usize,
    lifecycle_hook: Option<String>,
    symbol_aliases: HashMap<String, SymbolAlias>,
    scopes: Vec<Scope>,
}

#[derive(Clone)]
struct GenericTemplate {
    name: String,
    class: bool,
    parameters: Vec<(String, Vec<String>)>,
    tokens: Vec<PositionedToken>,
    start: usize,
    end: usize,
}

fn generic_arguments(
    tokens: &[PositionedToken],
    start: usize,
) -> Result<(GenericArguments, usize), String> {
    let position = tokens[start].1;
    let mut arguments = vec![Vec::new()];
    let (mut angles, mut brackets) = (0usize, 0usize);
    let mut index = start + 1;
    while index < tokens.len() {
        match tokens[index].0 {
            Token::Symbol('<') => {
                angles += 1;
                arguments.last_mut().unwrap().push(tokens[index].clone());
            }
            Token::Symbol('>') if angles == 0 && brackets == 0 => {
                if arguments.last().is_some_and(Vec::is_empty) {
                    return Err(position.error("generic argument list cannot be empty"));
                }
                return Ok((arguments, index + 1));
            }
            Token::Symbol('>') => {
                angles = angles.saturating_sub(1);
                arguments.last_mut().unwrap().push(tokens[index].clone());
            }
            Token::Symbol('[') => {
                brackets += 1;
                arguments.last_mut().unwrap().push(tokens[index].clone());
            }
            Token::Symbol(']') => {
                brackets = brackets.saturating_sub(1);
                arguments.last_mut().unwrap().push(tokens[index].clone());
            }
            Token::Symbol(',') if angles == 0 && brackets == 0 => arguments.push(Vec::new()),
            _ => arguments.last_mut().unwrap().push(tokens[index].clone()),
        }
        index += 1;
    }
    Err(position.error("unterminated generic argument list; expected '>'"))
}

fn generic_type_name(tokens: &[(Token, Position)]) -> String {
    tokens
        .iter()
        .map(|(token, _)| match token {
            Token::Word(value) | Token::Number(value) => value.clone(),
            Token::Symbol(value) => value.to_string(),
            _ => "type".into(),
        })
        .collect::<String>()
}

fn validate_generic_constraint(
    argument: &[(Token, Position)],
    constraint: &str,
    position: Position,
    traits: &HashSet<String>,
    implementations: &HashSet<(String, String)>,
) -> Result<(), String> {
    let name = generic_type_name(argument);
    let accepted = match constraint {
        "any" => true,
        "numeric" => matches!(
            name.as_str(),
            "i8" | "i16"
                | "i32"
                | "i64"
                | "int"
                | "u8"
                | "u16"
                | "u32"
                | "u64"
                | "u"
                | "f32"
                | "f64"
                | "f128"
                | "float"
        ),
        "integer" => matches!(
            name.as_str(),
            "i8" | "i16" | "i32" | "i64" | "int" | "u8" | "u16" | "u32" | "u64" | "u"
        ),
        "float" => matches!(name.as_str(), "f32" | "f64" | "f128" | "float"),
        "comparable" => !matches!(name.as_str(), "None") && !name.starts_with("List["),
        other if traits.contains(other) => {
            implementations.contains(&(name.clone(), other.to_string()))
        }
        other => return Err(position.error(format!("unknown generic constraint '{other}'"))),
    };
    if accepted {
        Ok(())
    } else {
        Err(position.error(format!(
            "type '{name}' does not satisfy generic constraint '{}'",
            constraint
        )))
    }
}

fn expand_generics(tokens: Vec<(Token, Position)>) -> Result<Vec<(Token, Position)>, String> {
    let traits = tokens
        .windows(2)
        .filter_map(|tokens| match (&tokens[0].0, &tokens[1].0) {
            (Token::Word(keyword), Token::Word(name)) if keyword == "trait" => Some(name.clone()),
            _ => None,
        })
        .collect::<HashSet<_>>();
    let mut parents: HashMap<&str, Vec<&str>> = HashMap::new();
    for (index, token) in tokens.iter().enumerate() {
        if token.0.is_word("trait")
            && let Some([(Token::Word(name), _), (Token::Symbol(':'), _)]) =
                tokens.get(index + 1..index + 3)
        {
            for (bound, _) in &tokens[index + 3..] {
                match bound {
                    Token::Word(parent) => parents.entry(name).or_default().push(parent),
                    Token::Symbol('+') => (),
                    _ => break,
                }
            }
        }
    }
    let mut implementations = HashSet::new();
    for index in 0..tokens.len().saturating_sub(2) {
        if !tokens[index].0.is_word("class")
            && !tokens[index].0.is_word("record")
            && !tokens[index].0.is_word("enum")
        {
            continue;
        }
        let Token::Word(class) = &tokens[index + 1].0 else {
            continue;
        };
        let Some(implements) = (index + 2..tokens.len())
            .take_while(|cursor| tokens[*cursor].0 != Token::Symbol('{'))
            .find(|cursor| tokens[*cursor].0.is_word("implements"))
        else {
            continue;
        };
        for (token, _) in &tokens[implements + 1..] {
            match token {
                Token::Word(trait_name) => {
                    let mut pending = vec![trait_name.as_str()];
                    while let Some(bound) = pending.pop() {
                        if implementations.insert((class.clone(), bound.to_owned()))
                            && let Some(inherited) = parents.get(bound)
                        {
                            pending.extend(inherited.iter().copied());
                        }
                    }
                }
                Token::Symbol(',') => (),
                Token::Symbol('{') => break,
                _ => break,
            }
        }
    }
    let mut templates = Vec::new();
    let mut depth = 0usize;
    let mut index = 0usize;
    while index + 3 < tokens.len() {
        match tokens[index].0 {
            Token::Symbol('{') => depth += 1,
            Token::Symbol('}') => depth = depth.saturating_sub(1),
            _ => (),
        }
        if depth == 0
            && matches!(&tokens[index].0, Token::Word(word) if matches!(word.as_str(), "fun" | "class" | "record" | "enum"))
            && matches!(tokens[index + 1].0, Token::Word(_))
            && tokens[index + 2].0 == Token::Symbol('<')
        {
            let Token::Word(name) = &tokens[index + 1].0 else {
                unreachable!()
            };
            let (parameter_tokens, header_end) = generic_arguments(&tokens, index + 2)?;
            let mut parameters = Vec::new();
            for parameter in parameter_tokens {
                let Some((Token::Word(parameter_name), _)) = parameter.first() else {
                    return Err(tokens[index + 2]
                        .1
                        .error("expected a generic parameter name"));
                };
                let mut constraints = Vec::new();
                for (index, pair) in parameter[1..].chunks(2).enumerate() {
                    let separator = if index == 0 { ':' } else { '+' };
                    let [(Token::Symbol(actual), _), (Token::Word(bound), position)] = pair else {
                        return Err(pair[0].1.error("expected a trait or constraint name"));
                    };
                    if *actual != separator {
                        return Err(pair[0]
                            .1
                            .error(format!("expected '{separator}' before constraint")));
                    }
                    if constraints.contains(bound) {
                        return Err(
                            position.error(format!("duplicate generic constraint '{bound}'"))
                        );
                    }
                    constraints.push(bound.clone());
                }
                if parameters
                    .iter()
                    .any(|(existing, _)| existing == parameter_name)
                {
                    return Err(parameter[0].1.error(format!(
                        "generic parameter '{parameter_name}' is declared twice"
                    )));
                }
                parameters.push((parameter_name.clone(), constraints));
            }
            let body = (header_end..tokens.len())
                .find(|cursor| tokens[*cursor].0 == Token::Symbol('{'))
                .ok_or_else(|| tokens[index].1.error("generic declaration requires a body"))?;
            let mut body_depth = 1usize;
            let mut end = body + 1;
            while end < tokens.len() && body_depth != 0 {
                match tokens[end].0 {
                    Token::Symbol('{') => body_depth += 1,
                    Token::Symbol('}') => body_depth -= 1,
                    _ => (),
                }
                end += 1;
            }
            if body_depth != 0 {
                return Err(tokens[body].1.error("unterminated generic declaration"));
            }
            let mut template_tokens = tokens[index..end].to_vec();
            template_tokens.drain(2..header_end - index);
            templates.push(GenericTemplate {
                name: name.clone(),
                class: tokens[index].0.is_word("class")
                    || tokens[index].0.is_word("record")
                    || tokens[index].0.is_word("enum"),
                parameters,
                tokens: template_tokens,
                start: index,
                end,
            });
            index = end;
            continue;
        }
        index += 1;
    }
    if templates.is_empty() {
        return Ok(tokens);
    }

    let mut instances = GenericInstances::new();
    let mut rewritten = Vec::new();
    index = 0;
    while index < tokens.len() {
        if let Some(template) = templates.iter().find(|template| template.start == index) {
            index = template.end;
            continue;
        }
        if let Token::Word(name) = &tokens[index].0
            && (index == 0 || tokens[index - 1].0 != Token::Symbol('.'))
            && let Some(template) = templates.iter().find(|template| &template.name == name)
        {
            if tokens
                .get(index + 1)
                .is_some_and(|token| token.0 == Token::Symbol('<'))
            {
                let (arguments, end) = generic_arguments(&tokens, index + 1)?;
                if arguments.len() != template.parameters.len() {
                    return Err(tokens[index].1.error(format!(
                        "generic '{}' expects {} type arguments, found {}",
                        name,
                        template.parameters.len(),
                        arguments.len()
                    )));
                }
                for (argument, (_, bounds)) in arguments.iter().zip(&template.parameters) {
                    for bound in bounds {
                        validate_generic_constraint(
                            argument,
                            bound,
                            tokens[index].1,
                            &traits,
                            &implementations,
                        )?;
                    }
                }
                let suffix = arguments
                    .iter()
                    .map(|argument| {
                        generic_type_name(argument)
                            .replace(|c: char| !c.is_ascii_alphanumeric(), "_")
                    })
                    .collect::<Vec<_>>()
                    .join("__");
                let specialized = format!("{name}__generic__{suffix}");
                let values = instances.entry(name.clone()).or_default();
                if !values.iter().any(|(existing, _)| existing == &specialized) {
                    values.push((specialized.clone(), arguments));
                }
                rewritten.push((Token::Word(specialized), tokens[index].1));
                index = end;
                continue;
            }
            return Err(tokens[index].1.error(format!(
                "generic '{name}' requires explicit type arguments, for example {name}<int>"
            )));
        }
        rewritten.push(tokens[index].clone());
        index += 1;
    }

    let end_token = rewritten.pop().filter(|token| token.0 == Token::End);
    let mut generated_classes = Vec::new();
    let mut generated_functions = Vec::new();
    for template in &templates {
        for (specialized, arguments) in instances.remove(&template.name).unwrap_or_default() {
            let generated = if template.class {
                &mut generated_classes
            } else {
                &mut generated_functions
            };
            let substitutions = template
                .parameters
                .iter()
                .map(|(name, _)| name)
                .zip(arguments.iter())
                .collect::<HashMap<_, _>>();
            for (token_index, token) in template.tokens.iter().enumerate() {
                if token_index == 1 {
                    generated.push((Token::Word(specialized.clone()), token.1));
                } else if let Token::Word(word) = &token.0
                    && let Some(replacement) = substitutions.get(word)
                {
                    generated.extend((*replacement).clone());
                } else {
                    generated.push(token.clone());
                }
            }
        }
    }
    // Specializations may refer to ordinary traits, records and enums. Keep their
    // source order so an enum payload can name a preceding record.
    if !generated_classes.is_empty() {
        let mut enums = Vec::new();
        let mut remaining = Vec::new();
        let mut depth = 0usize;
        let mut index = 0;
        while index < rewritten.len() {
            if depth == 0
                && (rewritten[index].0.is_word("trait")
                    || rewritten[index].0.is_word("enum")
                    || rewritten[index].0.is_word("record"))
            {
                if remaining
                    .last()
                    .is_some_and(|(token, _): &PositionedToken| {
                        token.is_word("pub") || token.is_word("priv")
                    })
                {
                    enums.push(remaining.pop().unwrap());
                }
                if remaining
                    .last()
                    .is_some_and(|(token, _)| *token == Token::Symbol(']'))
                {
                    if rewritten[index].0.is_word("enum") {
                        return Err(rewritten[index].1.error("enums cannot be decorated"));
                    }
                    remaining.push(rewritten[index].clone());
                    index += 1;
                    continue;
                }
                let mut end = index;
                let mut enum_depth = 0usize;
                while end < rewritten.len() {
                    match rewritten[end].0 {
                        Token::Symbol('{') => enum_depth += 1,
                        Token::Symbol('}') if enum_depth > 0 => {
                            enum_depth -= 1;
                            if enum_depth == 0 {
                                end += 1;
                                break;
                            }
                        }
                        _ => (),
                    }
                    end += 1;
                }
                enums.extend_from_slice(&rewritten[index..end]);
                index = end;
                continue;
            }
            match rewritten[index].0 {
                Token::Symbol('{') => depth += 1,
                Token::Symbol('}') => depth = depth.saturating_sub(1),
                _ => (),
            }
            remaining.push(rewritten[index].clone());
            index += 1;
        }
        enums.append(&mut generated_classes);
        generated_classes = enums;
        rewritten = remaining;
    }
    generated_classes.extend(rewritten);
    generated_classes.extend(generated_functions);
    let mut rewritten = generated_classes;
    rewritten.push(end_token.unwrap_or((
        Token::End,
        Position {
            span: Default::default(),
            module: 0,
            line: 1,
            column: 1,
            syntax_context: 0,
        },
    )));
    Ok(rewritten)
}

impl Parser<'_> {
    fn record_diagnostic(
        &self,
        position: Position,
        diagnostic: adamantium_diagnostics::Diagnostic,
    ) {
        if let Some((module, _)) = self.files.get(position.module) {
            *self.report.borrow_mut() = Some(super::diagnostics::LocatedDiagnostic {
                module: module.clone(),
                diagnostic,
            });
        }
    }

    fn peek(&self) -> &Token {
        &self.tokens[self.cursor].0
    }
    fn position(&self) -> Position {
        self.tokens[self.cursor].1
    }
    fn next(&mut self) -> Token {
        let token = self.peek().clone();
        if token != Token::End {
            self.cursor += 1;
        }
        token
    }
    fn take(&mut self, token: Token) -> bool {
        if self.peek() == &token {
            if token != Token::End {
                self.cursor += 1;
            }
            true
        } else {
            false
        }
    }
    fn take_word(&mut self, word: &str) -> bool {
        if self.peek().is_word(word) {
            self.cursor += 1;
            true
        } else {
            false
        }
    }
    fn expect(&mut self, expected: Token) -> Result<(), String> {
        if self.take(expected.clone()) {
            Ok(())
        } else {
            if expected == Token::Symbol(';') && self.cursor > 0 {
                use adamantium_diagnostics::{
                    Applicability, Diagnostic, Edit, Severity, Stage, Suggestion,
                };
                let previous = self.tokens[self.cursor - 1].1;
                let span = adamantium_ir::Span::empty_at(previous.span.end);
                self.record_diagnostic(
                    previous,
                    Diagnostic::at_stage(
                        Stage::Parsing,
                        Severity::Error,
                        "E111",
                        "expected `;` after statement",
                        span,
                    )
                    .with_suggestion(Suggestion {
                        message: "add a semicolon".into(),
                        applicability: Applicability::MachineApplicable,
                        edits: vec![Edit {
                            span,
                            replacement: ";".into(),
                        }],
                    }),
                );
            }
            Err(self
                .position()
                .error(format!("expected {expected:?}, found {:?}", self.peek())))
        }
    }
    fn symbol(&mut self, c: char) -> Result<(), String> {
        self.expect(Token::Symbol(c))
    }
    fn word(&mut self, word: &str) -> Result<(), String> {
        if self.take_word(word) {
            Ok(())
        } else {
            Err(self.position().error(format!(
                "expected {:?}, found {:?}",
                Token::Word(word.into()),
                self.peek()
            )))
        }
    }
    fn name(&mut self) -> Result<String, String> {
        let position = self.position();
        match self.next() {
            Token::Word(name)
                if ![
                    "fun",
                    "var",
                    "variable",
                    "print",
                    "return",
                    "static",
                    "stc",
                    "ch",
                    "changeable",
                    "true",
                    "false",
                    "offset",
                    "oofset",
                    "List",
                    "enum",
                    "class",
                    "record",
                    "extension",
                    "use",
                    "pack",
                    "pub",
                    "priv",
                    "if",
                    "else",
                    "for",
                    "in",
                    "while",
                    "until",
                    "loop",
                    "break",
                    "continue",
                    "match",
                    "switch",
                    "closure",
                    "macro",
                    "not",
                    "or",
                    "and",
                    "panic",
                    "warn",
                    "assert",
                    "exit",
                    "define",
                    "trait",
                    "implements",
                ]
                .contains(&name.as_str())
                    && Type::parse(&name).is_none() =>
            {
                Ok(name)
            }
            _ => Err(position.error("expected a name (reserved words cannot be used as names)")),
        }
    }
    fn enter_scope(&mut self) {
        self.scopes.push(Scope::default());
    }
    fn save_name_for_scope(&mut self, name: &str, position: Position) -> Result<(), String> {
        let scope = self
            .scopes
            .last_mut()
            .expect("variable declarations require an active lexical scope");
        if scope.names.contains_key(name)
            && !(self.removed_variables.contains(name)
                && !self.bindings.contains_key(name)
                && !self.symbol_aliases.contains_key(name))
        {
            let mut diagnostic = adamantium_diagnostics::Diagnostic::at_stage(
                adamantium_diagnostics::Stage::NameResolution,
                adamantium_diagnostics::Severity::Error,
                "E202",
                format!("variable '{name}' is already declared in this scope"),
                position.span,
            );
            if let Some(binding) = self.bindings.get(name)
                && binding.declaration.module == position.module
            {
                diagnostic =
                    diagnostic.with_secondary(binding.declaration.span, "first declared here");
            }
            self.record_diagnostic(position, diagnostic);
            return Err(position.error(format!(
                "variable '{name}' is already declared in this scope"
            )));
        }
        if scope.names.contains_key(name) {
            return Ok(());
        }
        scope.names.insert(
            name.to_owned(),
            SavedName {
                binding: self.bindings.get(name).cloned(),
                alias: self.symbol_aliases.get(name).cloned(),
                removed: self.removed_variables.contains(name),
            },
        );
        Ok(())
    }
    fn leave_scope(&mut self) {
        let scope = self
            .scopes
            .pop()
            .expect("cannot leave a lexical scope that was not entered");
        for (name, saved) in scope.names {
            if saved.binding.is_none()
                && (self.bindings.contains_key(&name) || self.removed_variables.contains(&name))
            {
                self.out_of_scope_variables.insert(name.clone());
            }
            match saved.binding {
                Some(binding) => {
                    self.bindings.insert(name.clone(), binding);
                }
                None => {
                    self.bindings.remove(&name);
                }
            }
            match saved.alias {
                Some(alias) => {
                    self.symbol_aliases.insert(name.clone(), alias);
                }
                None => {
                    self.symbol_aliases.remove(&name);
                }
            }
            if saved.removed {
                self.removed_variables.insert(name);
            } else {
                self.removed_variables.remove(&name);
            }
        }
    }
    fn bind_symbol_alias(
        &mut self,
        name: String,
        target: SymbolAlias,
        position: Position,
    ) -> Result<(), String> {
        if self.bindings.contains_key(&name) {
            return Err(position.error(format!("symbol alias '{name}' conflicts with a variable")));
        }
        self.save_name_for_scope(&name, position)?;
        self.removed_variables.remove(&name);
        self.out_of_scope_variables.remove(&name);
        self.symbol_aliases.insert(name, target);
        Ok(())
    }
    fn bind(
        &mut self,
        name: String,
        initialized: bool,
        changeable: bool,
        ty: Option<Type>,
        position: Position,
    ) -> Result<usize, String> {
        if self.enums.contains_key(&name) || self.classes.contains_key(&name) {
            return Err(position.error(format!(
                "variable '{name}' conflicts with an enum or class of the same name"
            )));
        }
        if self.type_aliases.contains_key(&name) || self.traits.contains_key(&name) {
            return Err(position.error(format!(
                "variable '{name}' conflicts with a type alias or trait of the same name"
            )));
        }
        if self.symbol_aliases.contains_key(&name) {
            return Err(position.error(format!(
                "variable '{name}' conflicts with a function, enum, class, or imported symbol alias"
            )));
        }
        self.save_name_for_scope(&name, position)?;
        self.removed_variables.remove(&name);
        self.out_of_scope_variables.remove(&name);
        let slot = self.types.len();
        self.declarations.push((name.clone(), position));
        self.types.push(ty);
        self.bindings.insert(
            name,
            Binding {
                declaration: position,
                slot,
                initialized,
                changeable,
                alias: false,
                parent: None,
                detached_parent: None,
                root: None,
            },
        );
        Ok(slot)
    }
    fn alias_target(&mut self) -> Result<SymbolAlias, String> {
        let position = self.position();
        let Token::Word(target) = self.next() else {
            return Err(position.error("expected a variable, function, enum or class name"));
        };
        let target = self
            .symbol_aliases
            .get(&target)
            .cloned()
            .unwrap_or_else(|| {
                if self.enums.contains_key(&target) {
                    SymbolAlias::Enum(target.clone())
                } else if self.classes.contains_key(&target) {
                    SymbolAlias::Class(target.clone())
                } else {
                    SymbolAlias::Function(target.clone())
                }
            });
        if matches!(target, SymbolAlias::Function(_)) {
            self.symbol('(')?;
            self.symbol(')')?;
        }
        self.symbol('.')?;
        self.word("as_variable")?;
        Ok(target)
    }
    fn is_alias_target(&self) -> bool {
        let Some((Token::Word(name), _)) = self.tokens.get(self.cursor) else {
            return false;
        };
        let offset = if self.enums.contains_key(name) || self.classes.contains_key(name) {
            1
        } else {
            3
        };
        self.tokens
            .get(self.cursor + offset)
            .is_some_and(|(token, _)| token == &Token::Symbol('.'))
            && self
                .tokens
                .get(self.cursor + offset + 1)
                .is_some_and(|(token, _)| token.is_word("as_variable"))
    }

    fn alias_query(&mut self, name: &str, position: Position) -> Result<Option<Expr>, String> {
        let Some(binding) = self.bindings.get(name).cloned() else {
            return Ok(None);
        };
        let Some((Token::Symbol('.'), _)) = self.tokens.get(self.cursor) else {
            return Ok(None);
        };
        let Some((Token::Word(method), _)) = self.tokens.get(self.cursor + 1) else {
            return Ok(None);
        };
        if !matches!(
            method.as_str(),
            "get_parent" | "get_root" | "is_alias" | "is_synced" | "alias_of" | "alias_count"
        ) {
            return Ok(None);
        }
        let method = method.clone();
        self.next();
        self.next();
        self.symbol('(')?;
        self.symbol(')')?;
        let expression = match method.as_str() {
            "is_alias" => Expr::Bool(binding.alias),
            "is_synced" => Expr::Bool(binding.alias && binding.detached_parent.is_none()),
            "alias_count" => Expr::Integer(
                self.bindings
                    .values()
                    .filter(|candidate| candidate.slot == binding.slot)
                    .count()
                    .saturating_sub(1) as i128,
            ),
            "get_root" => Expr::Variable(binding.root.unwrap_or(binding.slot)),
            "get_parent" | "alias_of" => {
                let parent = binding
                    .parent
                    .or(binding.detached_parent)
                    .ok_or_else(|| position.error(format!("variable '{name}' is not an alias")))?;
                Expr::Variable(parent)
            }
            _ => unreachable!(),
        };
        Ok(Some(expression))
    }
    fn bare_function_target(&self, alias_name: &str) -> Option<String> {
        let Some((Token::Word(name), _)) = self.tokens.get(self.cursor) else {
            return None;
        };
        if self.classes.contains_key(name)
            || self.enums.contains_key(name)
            || self.callable_result_classes.contains(name)
        {
            return None;
        }
        let empty_call = self.tokens.get(self.cursor + 1).map(|token| &token.0)
            == Some(&Token::Symbol('('))
            && self.tokens.get(self.cursor + 2).map(|token| &token.0) == Some(&Token::Symbol(')'))
            && self.tokens.get(self.cursor + 3).map(|token| &token.0) == Some(&Token::Symbol(';'));
        let mut depth = 0;
        let mut called_later = false;
        let mut index = self.cursor + 4;
        while index + 1 < self.tokens.len() {
            match self.tokens[index].0 {
                Token::Symbol('{') => depth += 1,
                Token::Symbol('}') if depth == 0 => break,
                Token::Symbol('}') => depth -= 1,
                _ => (),
            }
            if self.tokens[index].0 == Token::Word(alias_name.into())
                && self.tokens[index + 1].0 == Token::Symbol('(')
            {
                called_later = true;
                break;
            }
            index += 1;
        }
        (empty_call && called_later).then(|| name.clone())
    }
    fn variable(&self, name: &str, read: bool, position: Position) -> Result<usize, String> {
        let binding = self.bindings.get(name).ok_or_else(|| {
            if self.removed_variables.contains(name) {
                position.error(format!("variable '{name}' was removed"))
            } else if self.out_of_scope_variables.contains(name) {
                position.error(format!("variable '{name}' is out of scope"))
            } else {
                use adamantium_diagnostics::{
                    Applicability, Diagnostic, Edit, Severity, Stage, Suggestion,
                };
                let span = position.span;
                let mut diagnostic = Diagnostic::at_stage(
                    Stage::NameResolution,
                    Severity::Error,
                    "E201",
                    format!("cannot find value `{name}` in this scope"),
                    span,
                );
                if let Some(candidate) =
                    super::diagnostics::similar_name(name, self.bindings.keys().map(String::as_str))
                {
                    diagnostic = diagnostic.with_suggestion(Suggestion {
                        message: format!("a variable with a similar name exists: `{candidate}`"),
                        applicability: Applicability::MaybeIncorrect,
                        edits: vec![Edit {
                            span,
                            replacement: candidate.to_owned(),
                        }],
                    });
                }
                self.record_diagnostic(position, diagnostic);
                position.error(format!("variable '{name}' is not declared"))
            }
        })?;
        if position.syntax_context != 0
            && binding.declaration.syntax_context != position.syntax_context
        {
            return Err(position.error(format!(
                "macro identifier '{name}' does not resolve at its definition site; pass it as a macro argument"
            )));
        }
        if read && !binding.initialized {
            return Err(position.error(format!("variable '{name}' is not initialized")));
        }
        Ok(binding.slot)
    }
    fn type_name(&mut self) -> Result<Type, String> {
        let position = self.position();
        let Token::Word(name) = self.next() else {
            return Err(position.error("expected a type name"));
        };
        if matches!(name.as_str(), "List" | "Optional")
            || (matches!(name.as_str(), "Task" | "Channel" | "Actor" | "offset")
                && self.peek() == &Token::Symbol('['))
        {
            self.symbol('[')?;
            let element = self.type_name()?;
            self.symbol(']')?;
            if element.id() > u32::MAX >> 3 {
                return Err(position.error("type nesting exceeds the supported depth"));
            }
            return Ok(if name == "List" {
                Type::List(element.id())
            } else if name == "offset" {
                if matches!(element, Type::Offset(_)) {
                    return Err(position.error("offsets of offsets are not supported"));
                }
                Type::Offset(element.id())
            } else if name == "Actor" {
                let Type::Class(id) = element else {
                    return Err(position.error("Actor requires an asyncclass type"));
                };
                if !self
                    .classes
                    .values()
                    .any(|class| class.id == id && class.async_class)
                {
                    return Err(position.error("Actor requires #[asyncclass]"));
                }
                Type::Actor(id)
            } else if name == "Task" {
                Type::Task(element.id())
            } else if name == "Channel" {
                if element.id() > u32::MAX >> 7 {
                    return Err(position.error("channel type nesting exceeds supported depth"));
                }
                Type::Channel(element.id())
            } else {
                Type::Optional(element.id())
            });
        }
        self.type_word(&name, position)
    }
    fn type_word(&self, name: &str, position: Position) -> Result<Type, String> {
        Type::parse(name)
            .or_else(|| self.type_aliases.get(name).copied())
            .or_else(|| self.enums.get(name).map(|definition| definition.ty))
            .or_else(|| {
                self.classes
                    .get(name)
                    .map(|definition| Type::Class(definition.id))
            })
            .ok_or_else(|| position.error(format!("unsupported type '{name}'")))
    }
    fn number_expression(
        &self,
        value: String,
        negative: bool,
        position: Position,
    ) -> Result<Expr, String> {
        let (digits, suffix) = value
            .split_once('_')
            .map_or((value.as_str(), None), |(digits, suffix)| {
                (digits, Some(suffix))
            });
        let text = if negative {
            format!("-{digits}")
        } else {
            digits.to_owned()
        };
        let literal = if digits.contains(['.', 'e', 'E']) {
            Expr::Decimal(text)
        } else {
            Expr::Integer(
                text.parse()
                    .map_err(|_| position.error("integer literal is too large"))?,
            )
        };
        if let Some(suffix) = suffix {
            Ok(Expr::Annotated(
                Box::new(literal),
                self.type_word(suffix, position)?,
            ))
        } else {
            Ok(literal)
        }
    }
    fn type_alias_declaration(&mut self) -> Result<String, String> {
        self.word("define")?;
        let position = self.position();
        let name = self.name()?;
        if self.type_aliases.contains_key(&name)
            || self.enums.contains_key(&name)
            || self.classes.contains_key(&name)
            || self.traits.contains_key(&name)
        {
            return Err(position.error(format!("type name '{name}' is already declared")));
        }
        self.symbol('=')?;
        let ty = self.type_name()?;
        self.symbol(';')?;
        self.type_aliases.insert(name.clone(), ty);
        Ok(name)
    }
    fn constant_declaration(&mut self) -> Result<(), String> {
        self.word("const")?;
        let position = self.position();
        let name = self.name()?;
        if self.constants.contains_key(&name) {
            return Err(position.error(format!("constant '{name}' is already declared")));
        }
        self.symbol(':')?;
        let ty = self.type_name()?;
        if !ty.numeric() && !matches!(ty, Type::Bool | Type::Char | Type::Enum(_)) {
            return Err(position.error(format!("const does not support values of type {ty}")));
        }
        self.symbol('=')?;
        let start = self.cursor;
        let mut depth = 0usize;
        while self.peek() != &Token::End {
            match self.peek() {
                Token::Symbol('(' | '[' | '{') => depth += 1,
                Token::Symbol(')' | ']' | '}') => depth = depth.saturating_sub(1),
                Token::Symbol(';') if depth == 0 => break,
                _ => {}
            }
            self.next();
        }
        if start == self.cursor {
            return Err(position.error("const requires a value"));
        }
        let value = self.tokens[start..self.cursor].to_vec();
        self.symbol(';')?;
        self.constants
            .insert(name, ConstantDefinition { ty, value });
        Ok(())
    }
    fn constant_expression(&mut self, name: &str, position: Position) -> Result<Expr, String> {
        if self.constant_stack.iter().any(|entry| entry == name) {
            return Err(position.error(format!("constant '{name}' depends on itself")));
        }
        let definition = self.constants[name].clone();
        let mut source = definition.value;
        source.push((Token::End, position));
        let tokens = std::mem::replace(&mut self.tokens, source);
        let cursor = std::mem::replace(&mut self.cursor, 0);
        self.constant_stack.push(name.to_owned());
        let result = (|| {
            let value = self.expression(0)?;
            if self.peek() != &Token::End {
                return Err(self.position().error("expected end of const expression"));
            }
            Ok(Expr::Annotated(
                Box::new(Expr::Comptime(Box::new(value))),
                definition.ty,
            ))
        })();
        self.constant_stack.pop();
        self.tokens = tokens;
        self.cursor = cursor;
        result
    }
    fn writable_variable(&self, name: &str, position: Position) -> Result<usize, String> {
        let slot = self.variable(name, false, position)?;
        if !self.bindings[name].changeable {
            return Err(position.error(format!("cannot modify static variable '{name}'")));
        }
        Ok(slot)
    }
    fn argument(&mut self) -> Result<Expr, String> {
        if let Some(
            [
                (Token::Word(name), _),
                (Token::Symbol('='), _),
                (following, _),
            ],
        ) = self.tokens.get(self.cursor..self.cursor + 3)
            && *following != Token::Symbol('=')
        {
            let name = name.clone();
            self.cursor += 2;
            return Ok(Expr::NamedArgument(name, Box::new(self.expression(0)?)));
        }
        self.expression(0)
    }
    fn arguments(&mut self, name: String, position: Position) -> Result<Call, String> {
        self.arguments_with_binding(name, position, false)
    }
    fn arguments_with_binding(
        &mut self,
        name: String,
        position: Position,
        definition_site: bool,
    ) -> Result<Call, String> {
        if !definition_site && self.bindings.contains_key(&name) {
            return Err(
                position.error(format!("invalid access: variable '{name}' is not callable"))
            );
        }
        self.symbol('(')?;
        let mut arguments = Vec::new();
        if !self.take(Token::Symbol(')')) {
            loop {
                if name == "$async_spawn"
                    && let Some((Token::Word(function), position)) =
                        self.tokens.get(self.cursor).cloned()
                    && self
                        .tokens
                        .get(self.cursor + 1)
                        .is_some_and(|t| t.0 == Token::Symbol(')'))
                    && !self.bindings.contains_key(&function)
                {
                    self.next();
                    arguments.push(Expr::Call(Call {
                        name: function,
                        arguments: Vec::new(),
                        position,
                    }));
                } else {
                    arguments.push(self.argument()?);
                }
                if self.take(Token::Symbol(')')) {
                    break;
                }
                self.symbol(',')?;
            }
        }
        Ok(Call {
            name,
            arguments,
            position,
        })
    }
    fn expression(&mut self, min_precedence: u8) -> Result<Expr, String> {
        let position = self.position();
        let left = match self.next() {
            Token::Number(value) => self.number_expression(value, false, position)?,
            Token::String(value) => Expr::String(value.into_bytes()),
            Token::Char(value) => Expr::Char(value),
            Token::Word(value) if value == "true" || value == "false" => {
                Expr::Bool(value == "true")
            }
            Token::Word(value) if value == "comptime" && self.take(Token::Symbol('(')) => {
                let value = self.expression(0)?;
                self.symbol(')')?;
                Expr::Comptime(Box::new(value))
            }
            Token::Word(value) if value == "None" => Expr::None,
            Token::Symbol('{') => {
                self.enter_scope();
                let first_local = self.types.len();
                let result = self.block_expression_contents(first_local);
                self.leave_scope();
                result?
            }
            Token::Word(value) if value == "switch" => {
                let subject = self.expression(0)?;
                self.symbol('{')?;
                let mut arms = Vec::new();
                let mut fallback = None;
                while !self.take(Token::Symbol('}')) {
                    if self.peek().is_word("_") {
                        self.next();
                        if fallback.is_some() {
                            return Err(self.position().error("switch has two '_' branches"));
                        }
                        self.symbol('=')?;
                        self.symbol('>')?;
                        fallback = Some(Box::new(self.expression(0)?));
                    } else {
                        self.enter_scope();
                        let parsed = (|| {
                            let mut nested_bindings = Vec::new();
                            let value = self.nested_pattern(&mut nested_bindings)?;
                            let guard = if self.take_word("if") {
                                Some(self.expression(0)?)
                            } else {
                                None
                            };
                            self.symbol('=')?;
                            self.symbol('>')?;
                            let result = self.expression(0)?;
                            Ok::<_, String>((
                                MatchPattern {
                                    value,
                                    guard,
                                    bindings: Vec::new(),
                                    payload_tests: Vec::new(),
                                    nested_patterns: Vec::new(),
                                    nested_bindings,
                                },
                                result,
                            ))
                        })();
                        self.leave_scope();
                        arms.push(parsed?);
                    }
                    self.take(Token::Symbol(','));
                    if fallback.is_some() && self.peek() != &Token::Symbol('}') {
                        return Err(self.position().error("unreachable switch branch after '_'"));
                    }
                }
                if arms.is_empty() && fallback.is_none() {
                    return Err(position.error("switch requires at least one branch"));
                }
                Expr::Switch(Box::new(subject), arms, fallback)
            }
            Token::Word(value) if value == "try" => {
                self.try_depth += 1;
                let body = self.block();
                self.try_depth -= 1;
                Expr::Try(body?)
            }
            Token::Word(value) if value == "List" => {
                self.symbol('[')?;
                let mut values = Vec::new();
                if !self.take(Token::Symbol(']')) {
                    loop {
                        values.push(self.expression(0)?);
                        if self.take(Token::Symbol(']')) {
                            break;
                        }
                        self.symbol(',')?;
                    }
                }
                Expr::List(values)
            }
            Token::Symbol('-') => {
                // Read the negative magnitude directly to allow i64::MIN.
                if let Token::Number(value) = self.peek() {
                    let value = value.clone();
                    self.next();
                    if self.peek() == &Token::Symbol('^')
                        || (self.peek() == &Token::Symbol('*')
                            && self.tokens.get(self.cursor + 1).map(|token| &token.0)
                                == Some(&Token::Symbol('*')))
                    {
                        let number = self.number_expression(value, false, position)?;
                        Expr::Negate(Box::new(self.expression_tail(number, 5)?))
                    } else {
                        self.number_expression(value, true, position)?
                    }
                } else {
                    Expr::Negate(Box::new(self.expression(5)?))
                }
            }
            Token::Symbol('+') => Expr::Positive(Box::new(self.expression(5)?)),
            Token::Symbol('!') => Expr::Not(Box::new(self.expression(5)?)),
            Token::Word(value) if value == "not" => Expr::Not(Box::new(self.expression(5)?)),
            Token::Symbol('(') => {
                let inner = self.expression(0)?;
                self.symbol(')')?;
                inner
            }
            Token::Word(name) => {
                if self.constants.contains_key(&name) && !self.bindings.contains_key(&name) {
                    let value = self.constant_expression(&name, position)?;
                    return self.finish_expression(value, min_precedence, position);
                }
                if let Some(function) =
                    name.strip_prefix(super::macro_syntax::DEFINITION_FUNCTION_PREFIX)
                    && self.peek() == &Token::Symbol('(')
                {
                    let call = Expr::Call(self.arguments_with_binding(
                        function.to_owned(),
                        position,
                        true,
                    )?);
                    return self.finish_expression(call, min_precedence, position);
                }
                if let Some(query) = self.alias_query(&name, position)? {
                    return self.finish_expression(query, min_precedence, position);
                }
                let name = match self.symbol_aliases.get(&name) {
                    Some(
                        SymbolAlias::Function(target)
                        | SymbolAlias::Enum(target)
                        | SymbolAlias::Class(target),
                    ) => target.clone(),
                    None => name,
                };
                if self.enums.contains_key(&name) && self.peek() == &Token::Symbol('.') {
                    self.next();
                    let variant_position = self.position();
                    let Token::Word(variant) = self.next() else {
                        return Err(variant_position.error("expected an enum variant name"));
                    };
                    let definition = &self.enums[&name];
                    let value = definition.variants.get(&variant).copied().ok_or_else(|| {
                        variant_position.error(format!("enum '{name}' has no variant '{variant}'"))
                    })?;
                    let ty = definition.ty;
                    let fields = definition.payloads[value as usize].clone();
                    if self.take(Token::Symbol('(')) {
                        if fields.is_empty() {
                            return Err(variant_position
                                .error(format!("enum variant '{variant}' has no payload")));
                        }
                        let mut arguments = Vec::new();
                        if !self.take(Token::Symbol(')')) {
                            loop {
                                let argument = self.argument()?;
                                let (name, value) = match argument {
                                    Expr::NamedArgument(name, value) => (name, *value),
                                    value => (
                                        fields
                                            .get(arguments.len())
                                            .ok_or_else(|| {
                                                variant_position.error(format!(
                                                    "too many payload arguments for '{variant}'"
                                                ))
                                            })?
                                            .name
                                            .clone(),
                                        value,
                                    ),
                                };
                                arguments.push((name, value));
                                if self.take(Token::Symbol(')')) {
                                    break;
                                }
                                self.symbol(',')?;
                            }
                        }
                        Expr::EnumPayload(ty, value, arguments)
                    } else if fields.is_empty() {
                        Expr::EnumVariant(ty, value)
                    } else {
                        return Err(variant_position
                            .error(format!("enum variant '{variant}' requires a payload")));
                    }
                } else if self.classes.contains_key(&name) && self.peek() == &Token::Symbol('(') {
                    self.next();
                    let mut fields = Vec::new();
                    if !self.take(Token::Symbol(')')) {
                        loop {
                            let field = self.name()?;
                            self.symbol('=')?;
                            fields.push((field, self.expression(0)?));
                            if self.take(Token::Symbol(')')) {
                                break;
                            }
                            self.symbol(',')?;
                        }
                    }
                    Expr::Construct(self.classes[&name].id, fields)
                } else if self.bindings.contains_key(&name) && self.peek() == &Token::Symbol('(') {
                    let slot = self.variable(&name, true, position)?;
                    self.symbol('(')?;
                    let mut arguments = Vec::new();
                    if !self.take(Token::Symbol(')')) {
                        loop {
                            arguments.push(self.argument()?);
                            if self.take(Token::Symbol(')')) {
                                break;
                            }
                            self.symbol(',')?;
                        }
                    }
                    Expr::MethodCall(
                        Box::new(Expr::Variable(slot)),
                        "call".into(),
                        arguments,
                        position,
                    )
                } else if self.peek() == &Token::Symbol('(') {
                    Expr::Call(self.arguments(name, position)?)
                } else {
                    if self.peek() == &Token::Symbol(':') {
                        self.reject_access()?;
                    }
                    Expr::Variable(self.variable(&name, true, position)?)
                }
            }
            _ => return Err(position.error("expected an expression")),
        };
        self.finish_expression(left, min_precedence, position)
    }

    fn finish_expression(
        &mut self,
        left: Expr,
        min_precedence: u8,
        mut position: Position,
    ) -> Result<Expr, String> {
        let expression = self.expression_tail(left, min_precedence)?;
        if self.cursor > 0 {
            position.span.end = self.tokens[self.cursor - 1].1.span.end;
        }
        Ok(Expr::Spanned(Box::new(expression), position))
    }

    fn expression_tail(&mut self, mut left: Expr, min_precedence: u8) -> Result<Expr, String> {
        loop {
            if min_precedence <= 5 && self.take_word("as") {
                let position = self.position();
                let ty = self.type_name()?;
                left = Expr::Cast(Box::new(left), ty, position);
                continue;
            }
            if self.take(Token::Symbol('(')) {
                let position = self.position();
                let mut arguments = Vec::new();
                if !self.take(Token::Symbol(')')) {
                    loop {
                        arguments.push(self.argument()?);
                        if self.take(Token::Symbol(')')) {
                            break;
                        }
                        self.symbol(',')?;
                    }
                }
                left = Expr::MethodCall(Box::new(left), "call".into(), arguments, position);
                continue;
            }
            if self.take(Token::Symbol('[')) {
                let position = self.position();
                let index = self.expression(0)?;
                self.symbol(']')?;
                left = Expr::Index(Box::new(left), Box::new(index), position);
                continue;
            }
            if !(self.peek() == &Token::Symbol('.')
                && self
                    .tokens
                    .get(self.cursor + 1)
                    .is_some_and(|(token, _)| token != &Token::Symbol('.')))
            {
                break;
            }
            self.next();
            let position = self.position();
            let Token::Word(member) = self.next() else {
                return Err(position.error("expected a name after '.'"));
            };
            if member == "offset" || member == "get_offset" {
                let Expr::Variable(slot) = left.into_unspanned() else {
                    return Err(position.error("offset can only reference a local variable"));
                };
                if member == "get_offset" {
                    self.symbol('(')?;
                    self.symbol(')')?;
                }
                left = Expr::Offset(slot);
                continue;
            }
            if member == "by_offset" || member == "value_by_offset" {
                left = Expr::Dereference(Box::new(left), position);
                continue;
            }
            if member == "as" {
                self.symbol('(')?;
                let ty = self.type_name()?;
                self.symbol(')')?;
                left = Expr::Cast(Box::new(left), ty, position);
            } else if self.take(Token::Symbol('(')) {
                if let Expr::Variable(slot) = left.unspanned()
                    && self
                        .bindings
                        .values()
                        .any(|binding| binding.slot == *slot && !binding.changeable)
                {
                    return Err(position.error("cannot call a method on a static variable"));
                }
                let mut arguments = Vec::new();
                if !self.take(Token::Symbol(')')) {
                    loop {
                        arguments.push(self.argument()?);
                        if self.take(Token::Symbol(')')) {
                            break;
                        }
                        self.symbol(',')?;
                    }
                }
                left = Expr::MethodCall(Box::new(left), member, arguments, position);
            } else {
                left = Expr::Field(Box::new(left), member, position);
            }
        }
        loop {
            let next = self.tokens.get(self.cursor + 1).map(|x| &x.0);
            let comparison = match (self.peek(), next) {
                (Token::Symbol('='), Some(Token::Symbol('='))) => Some((Comparison::Equal, true)),
                (Token::Symbol('!'), Some(Token::Symbol('='))) => {
                    Some((Comparison::NotEqual, true))
                }
                (Token::Symbol('<'), Some(Token::Symbol('='))) => {
                    Some((Comparison::LessEqual, true))
                }
                (Token::Symbol('>'), Some(Token::Symbol('='))) => {
                    Some((Comparison::GreaterEqual, true))
                }
                // A presence suffix is complete only immediately before the
                // branch block. Keep existing `a < -b` comparisons unchanged.
                (Token::Symbol('<'), Some(Token::Symbol('-')))
                    if self
                        .tokens
                        .get(self.cursor + 2)
                        .is_some_and(|(token, _)| *token == Token::Symbol('{')) =>
                {
                    None
                }
                (Token::Symbol('<'), _) => Some((Comparison::Less, false)),
                (Token::Symbol('>'), _) => Some((Comparison::Greater, false)),
                _ => None,
            };
            let arithmetic = match self.peek() {
                Token::Symbol('*') if next == Some(&Token::Symbol('*')) => Some(Operator::Power),
                Token::Symbol(c) => arithmetic_operator(*c),
                _ => None,
            };
            let logical = match (self.peek(), next) {
                (Token::Word(word), _) if word == "and" => Some((LogicalOperator::And, false)),
                (Token::Word(word), _) if word == "or" => Some((LogicalOperator::Or, false)),
                (Token::Symbol('&'), Some(Token::Symbol('&'))) => {
                    Some((LogicalOperator::And, true))
                }
                (Token::Symbol('|'), Some(Token::Symbol('|'))) => Some((LogicalOperator::Or, true)),
                _ => None,
            };
            let (precedence, consume, kind) = if let Some((op, two)) = logical {
                (
                    if matches!(op, LogicalOperator::And) {
                        1
                    } else {
                        0
                    },
                    if two { 2 } else { 1 },
                    2,
                )
            } else if let Some((_, two)) = comparison {
                (2, if two { 2 } else { 1 }, 1)
            } else if let Some(op) = arithmetic {
                (
                    if matches!(op, Operator::Power) {
                        5
                    } else if matches!(
                        op,
                        Operator::Multiply | Operator::Divide | Operator::Remainder
                    ) {
                        4
                    } else {
                        3
                    },
                    if matches!(op, Operator::Power) && self.peek() == &Token::Symbol('*') {
                        2
                    } else {
                        1
                    },
                    0,
                )
            } else {
                break;
            };
            if precedence < min_precedence {
                break;
            }
            for _ in 0..consume {
                self.next();
            }
            let right = self.expression(if matches!(arithmetic, Some(Operator::Power)) {
                precedence
            } else {
                precedence + 1
            })?;
            left = match kind {
                0 => Expr::Binary(arithmetic.unwrap(), Box::new(left), Box::new(right)),
                1 => Expr::Compare(comparison.unwrap().0, Box::new(left), Box::new(right)),
                _ => Expr::Logical(logical.unwrap().0, Box::new(left), Box::new(right)),
            };
        }
        if min_precedence == 0 && self.take(Token::Symbol(':')) {
            left = Expr::Annotated(Box::new(left), self.type_name()?);
        }
        Ok(left)
    }
    fn reject_access(&self) -> Result<(), String> {
        let qualified = self.peek() == &Token::Symbol(':')
            && self
                .tokens
                .get(self.cursor + 1)
                .is_some_and(|(token, _)| *token == Token::Symbol(':'));
        if qualified || matches!(self.peek(), Token::Symbol('.' | '[')) {
            return Err(self.position().error("invalid access: fields, indexing and qualified names are not supported; clamp is a standalone statement"));
        }
        Ok(())
    }
    fn statement(&mut self) -> Result<Statement, String> {
        self.reject_import()?;
        let position = self.position();
        if let Token::Word(keyword) = self.peek()
            && matches!(
                keyword.as_str(),
                "if" | "while" | "until" | "loop" | "for" | "match"
            )
        {
            return self.control_statement();
        }
        let statement = match self.next() {
            Token::Word(word) if word == "break" || word == "continue" => {
                if self.try_depth != 0 {
                    return Err(position.error(format!(
                        "'{word}' cannot leave a try block; move it outside try"
                    )));
                }
                if self.loop_depth == 0 {
                    return Err(position.error(format!("'{word}' can only be used inside a loop")));
                }
                if word == "break" {
                    Statement::Break
                } else {
                    Statement::Continue
                }
            }
            Token::Word(word) if word == "var" || word == "variable" || word == "let" => {
                let changeable = if self.take_word("static") || self.take_word("stc") {
                    false
                } else if self.take_word("ch") || self.take_word("changeable") {
                    true
                } else {
                    !self.professional
                };
                if self.peek() == &Token::Symbol('=') {
                    use adamantium_diagnostics::{
                        Applicability, Diagnostic, Edit, Severity, Stage, Suggestion,
                    };
                    let missing = self.position();
                    self.record_diagnostic(
                        missing,
                        Diagnostic::at_stage(
                            Stage::Parsing,
                            Severity::Error,
                            "E113",
                            "expected a variable name before `=`",
                            missing.span,
                        )
                        .with_help("replace the placeholder with a meaningful variable name")
                        .with_suggestion(Suggestion {
                            message: "give the variable a name".into(),
                            applicability: Applicability::HasPlaceholders,
                            edits: vec![Edit {
                                span: adamantium_ir::Span::empty_at(missing.span.start),
                                replacement: "name ".into(),
                            }],
                        }),
                    );
                    return Err(missing.error("expected a variable name before '='"));
                }
                if let Token::Word(record_name) = self.peek()
                    && self.records.contains(record_name)
                    && self
                        .tokens
                        .get(self.cursor + 1)
                        .is_some_and(|(token, _)| *token == Token::Symbol('('))
                {
                    let record_name = record_name.clone();
                    let definition = &self.classes[&record_name];
                    let record_type = Type::Class(definition.id);
                    let fields = definition.fields.clone();
                    self.next();
                    self.symbol('(')?;
                    let mut bindings = Vec::new();
                    while !self.take(Token::Symbol(')')) {
                        let field_position = self.position();
                        let field_name = self.name()?;
                        let field = fields
                            .iter()
                            .find(|field| field.name == field_name)
                            .ok_or_else(|| {
                                field_position.error(format!(
                                    "record '{record_name}' has no field '{field_name}'"
                                ))
                            })?;
                        if bindings
                            .iter()
                            .any(|(_, existing, _, _)| existing == &field_name)
                        {
                            return Err(field_position
                                .error(format!("record field '{field_name}' is bound twice")));
                        }
                        self.symbol('=')?;
                        let binding_name = self.name()?;
                        bindings.push((binding_name, field_name, field.ty, field_position));
                        if !self.take(Token::Symbol(',')) && self.peek() != &Token::Symbol(')') {
                            return Err(self.position().error("expected ',' in record pattern"));
                        }
                    }
                    self.symbol('=')?;
                    let value = self.expression(0)?;
                    let temporary = self.bind(
                        format!("$record{}", self.types.len()),
                        true,
                        false,
                        Some(record_type),
                        position,
                    )?;
                    let mut statements = vec![Statement::Assign(
                        temporary,
                        Expr::Annotated(Box::new(value), record_type),
                    )];
                    for (binding_name, field_name, ty, field_position) in bindings {
                        let slot =
                            self.bind(binding_name, true, changeable, Some(ty), field_position)?;
                        statements.push(Statement::Assign(
                            slot,
                            Expr::Field(
                                Box::new(Expr::Variable(temporary)),
                                field_name,
                                field_position,
                            ),
                        ));
                    }
                    self.symbol(';')?;
                    return Ok(Statement::If(Expr::Bool(true), statements, Vec::new()));
                }
                let name = self.name()?;
                let declared = if self.take(Token::Symbol(':')) {
                    Some(self.type_name()?)
                } else {
                    None
                };
                self.symbol('=')?;
                if let Some(target) = self.bare_function_target(&name) {
                    if !changeable {
                        return Err(position.error("function values cannot be static"));
                    }
                    self.next();
                    self.next();
                    self.next();
                    self.bind_symbol_alias(name, SymbolAlias::Function(target.clone()), position)?;
                    self.symbol(';')?;
                    return Ok(Statement::Noop(Some(target)));
                }
                if self.is_alias_target() {
                    if !changeable {
                        return Err(position.error("symbol aliases cannot be static"));
                    }
                    let target = self.alias_target()?;
                    let function = if let SymbolAlias::Function(target) = &target {
                        Some(target.clone())
                    } else {
                        None
                    };
                    self.bind_symbol_alias(name, target, position)?;
                    self.symbol(';')?;
                    return Ok(Statement::Noop(function));
                }
                if let (
                    Token::Word(source),
                    Some((Token::Symbol('.'), _)),
                    Some((Token::Word(method), _)),
                ) = (
                    self.peek(),
                    self.tokens.get(self.cursor + 1),
                    self.tokens.get(self.cursor + 2),
                ) && method == "as_variable"
                {
                    let source = source.clone();
                    let source_slot = self.variable(&source, true, self.position())?;
                    self.next();
                    self.next();
                    self.next();
                    if self.symbol_aliases.contains_key(&name) {
                        return Err(position
                            .error(format!("variable '{name}' conflicts with a symbol alias")));
                    }
                    let source_binding = self.bindings[&source].clone();
                    self.save_name_for_scope(&name, position)?;
                    self.removed_variables.remove(&name);
                    self.out_of_scope_variables.remove(&name);
                    self.bindings.insert(
                        name,
                        Binding {
                            declaration: position,
                            slot: source_slot,
                            initialized: true,
                            changeable: changeable && source_binding.changeable,
                            alias: true,
                            parent: Some(source_slot),
                            detached_parent: None,
                            root: Some(source_binding.root.unwrap_or(source_slot)),
                        },
                    );
                    self.symbol(';')?;
                    return Ok(Statement::Noop(None));
                }
                let value = self.expression(0)?;
                let value = if let Some(ty) = declared {
                    Expr::Annotated(Box::new(value), ty)
                } else {
                    value
                };
                let slot = self.bind(name, true, changeable, declared, position)?;
                Statement::Assign(slot, value)
            }
            Token::Word(word) if word == "print" || word == "println" => {
                let newline = if word == "println" {
                    true
                } else if self.peek() == &Token::Symbol('(') {
                    false
                } else {
                    self.symbol('.')?;
                    match self.next() {
                        Token::Word(method) if method == "newline" => true,
                        Token::Word(method) if method == "sameline" => false,
                        _ => return Err(position.error("expected newline or sameline")),
                    }
                };
                self.symbol('(')?;
                let value = if self.peek() == &Token::Symbol(')') {
                    Expr::String(Vec::new())
                } else {
                    self.expression(0)?
                };
                let output = Statement::Print(value, newline);
                self.symbol(')')?;
                output
            }
            Token::Word(word) if word == "panic" || word == "warn" => {
                self.symbol('(')?;
                let message = self.expression(0)?;
                self.symbol(')')?;
                Statement::Message(message, word == "panic", position)
            }
            Token::Word(word) if word == "assert" => {
                self.symbol('(')?;
                let value = self.expression(0)?;
                let message = if self.take(Token::Symbol(',')) {
                    Some(self.expression(0)?)
                } else {
                    None
                };
                self.symbol(')')?;
                Statement::Assert(value, message, position)
            }
            Token::Word(word) if word == "exit" => {
                self.symbol('(')?;
                let code = if self.take(Token::Symbol(')')) {
                    None
                } else {
                    self.word("code")?;
                    self.symbol('=')?;
                    let code = self.expression(0)?;
                    self.symbol(')')?;
                    Some(code)
                };
                Statement::Exit(code)
            }
            Token::Word(word) if word == "return" => {
                if self.try_depth != 0 {
                    return Err(
                        position.error("return cannot leave a try block; move it outside try")
                    );
                }
                let Some(result_name) = self.result_name.clone() else {
                    return Err(position.error("main has no named result to return"));
                };
                self.word(&result_name)?;
                self.variable(&result_name, true, position)?;
                Statement::Return
            }
            Token::Word(name) => {
                if self.removed_variables.contains(&name) {
                    return Err(position.error(format!("variable '{name}' was removed")));
                }
                if let Some(function) =
                    name.strip_prefix(super::macro_syntax::DEFINITION_FUNCTION_PREFIX)
                    && self.peek() == &Token::Symbol('(')
                {
                    Statement::Call(self.arguments_with_binding(
                        function.to_owned(),
                        position,
                        true,
                    )?)
                } else if self.symbol_aliases.contains_key(&name) {
                    if self.peek() == &Token::Symbol('.')
                        && self
                            .tokens
                            .get(self.cursor + 1)
                            .is_some_and(|(token, _)| token.is_word("remove"))
                    {
                        self.next();
                        self.next();
                        self.symbol_aliases.remove(&name);
                        self.removed_variables.insert(name);
                        Statement::Noop(None)
                    } else if self.peek() == &Token::Symbol('(') {
                        let SymbolAlias::Function(target) = self.symbol_aliases[&name].clone()
                        else {
                            return Err(
                                position.error(format!("symbol alias '{name}' is not callable"))
                            );
                        };
                        Statement::Call(self.arguments(target, position)?)
                    } else {
                        if self.peek() == &Token::Symbol('.')
                            && self.tokens.get(self.cursor + 1).is_some_and(|(token, _)| {
                                matches!(token, Token::Word(method) if method == "disconect" || method == "disconnect")
                            })
                        {
                            return Err(position.error("function, enum and class aliases cannot be disconnected"));
                        }
                        self.symbol('=')?;
                        let target = self.alias_target()?;
                        let function = if let SymbolAlias::Function(target) = &target {
                            Some(target.clone())
                        } else {
                            None
                        };
                        self.symbol_aliases.insert(name, target);
                        Statement::Noop(function)
                    }
                } else if self.peek() == &Token::Symbol('[') {
                    let slot = self.writable_variable(&name, position)?;
                    let mut target = Expr::Variable(slot);
                    let mut indexes = Vec::new();
                    while self.peek() == &Token::Symbol('[') {
                        let index_position = self.position();
                        self.next();
                        indexes.push((self.expression(0)?, index_position));
                        self.symbol(']')?;
                    }
                    self.symbol('=')?;
                    let (index, _) = indexes.pop().expect("at least one List index");
                    for (parent_index, index_position) in indexes {
                        target =
                            Expr::Index(Box::new(target), Box::new(parent_index), index_position);
                    }
                    Statement::SetIndex(target, index, self.expression(0)?, position)
                } else if self.peek() == &Token::Symbol('(') {
                    Statement::Call(self.arguments(name, position)?)
                } else if self.take(Token::Symbol('.')) {
                    let slot = self.variable(&name, true, position)?;
                    let member_position = self.position();
                    let member = self.name()?;
                    if member == "remove" && self.peek() != &Token::Symbol('(') {
                        if self.lifecycle_hook.as_deref() == Some("__remove__")
                            && matches!(self.types[slot], Some(Type::Class(_)))
                        {
                            return Err(
                                position.error("__remove__ cannot remove an object recursively")
                            );
                        }
                        let remaining_references = self
                            .bindings
                            .iter()
                            .filter(|(other_name, binding)| {
                                *other_name != &name
                                    && (binding.slot == slot
                                        || binding.parent == Some(slot)
                                        || binding.detached_parent == Some(slot)
                                        || binding.root == Some(slot))
                            })
                            .count();
                        self.bindings.remove(&name);
                        self.removed_variables.insert(name);
                        if remaining_references == 0 {
                            Statement::Remove(slot)
                        } else {
                            Statement::Noop(None)
                        }
                    } else if member == "disconect" || member == "disconnect" {
                        if self.take(Token::Symbol('(')) {
                            self.symbol(')')?;
                        }
                        let binding = self.bindings.get(&name).unwrap();
                        if !binding.alias {
                            return Err(
                                position.error(format!("variable '{name}' is not an alias"))
                            );
                        }
                        let old_slot = binding.slot;
                        let new_slot = self.types.len();
                        self.types.push(None);
                        self.declarations.push((name.clone(), position));
                        self.bindings.insert(
                            name,
                            Binding {
                                declaration: binding.declaration,
                                slot: new_slot,
                                initialized: true,
                                changeable: true,
                                alias: false,
                                parent: None,
                                detached_parent: None,
                                root: None,
                            },
                        );
                        Statement::Disconnect(
                            new_slot,
                            old_slot,
                            (member == "disconect").then_some(member_position),
                        )
                    } else if member == "detach" || member == "desync" {
                        self.symbol('(')?;
                        self.symbol(')')?;
                        let binding = self.bindings.get(&name).unwrap().clone();
                        if !binding.alias || binding.detached_parent.is_some() {
                            return Err(position
                                .error(format!("variable '{name}' is not a synchronized alias")));
                        }
                        let new_slot = self.types.len();
                        self.types.push(None);
                        self.declarations.push((name.clone(), position));
                        self.bindings.insert(
                            name,
                            Binding {
                                declaration: binding.declaration,
                                slot: new_slot,
                                initialized: true,
                                changeable: binding.changeable,
                                alias: true,
                                parent: None,
                                detached_parent: Some(binding.slot),
                                root: binding.root,
                            },
                        );
                        Statement::Disconnect(new_slot, binding.slot, None)
                    } else if member == "sync" || member == "reattach" {
                        self.symbol('(')?;
                        let binding = self.bindings.get(&name).unwrap().clone();
                        if !binding.alias {
                            return Err(
                                position.error(format!("variable '{name}' is not an alias"))
                            );
                        }
                        let target = if self.take(Token::Symbol(')')) {
                            binding.detached_parent.ok_or_else(|| {
                                position.error(format!("alias '{name}' is already synchronized"))
                            })?
                        } else {
                            if member == "sync" {
                                return Err(position.error("sync does not accept a target"));
                            }
                            let target_position = self.position();
                            let target_name = self.name()?;
                            if target_name == name {
                                return Err(position.error("an alias cannot reattach to itself"));
                            }
                            let target = self.variable(&target_name, true, target_position)?;
                            self.symbol(')')?;
                            target
                        };
                        let root = self
                            .bindings
                            .values()
                            .find(|candidate| candidate.slot == target)
                            .and_then(|candidate| candidate.root)
                            .unwrap_or(target);
                        let current = self.bindings.get_mut(&name).unwrap();
                        current.slot = target;
                        current.parent = Some(target);
                        current.detached_parent = None;
                        current.root = Some(root);
                        Statement::Noop(None)
                    } else if member == "change_only" {
                        self.symbol('(')?;
                        let binding = self.bindings.get(&name).unwrap().clone();
                        if !binding.alias {
                            return Err(
                                position.error(format!("variable '{name}' is not an alias"))
                            );
                        }
                        if !binding.changeable {
                            return Err(
                                position.error(format!("cannot change static alias '{name}'"))
                            );
                        }
                        let value = self.expression(0)?;
                        self.symbol(')')?;
                        if binding.detached_parent.is_some() {
                            Statement::Assign(binding.slot, value)
                        } else {
                            let new_slot = self.types.len();
                            self.types.push(None);
                            self.declarations.push((name.clone(), position));
                            self.bindings.insert(
                                name,
                                Binding {
                                    declaration: binding.declaration,
                                    slot: new_slot,
                                    initialized: true,
                                    changeable: binding.changeable,
                                    alias: true,
                                    parent: None,
                                    detached_parent: Some(binding.slot),
                                    root: binding.root,
                                },
                            );
                            Statement::Assign(new_slot, value)
                        }
                    } else if member == "changename" {
                        self.symbol('(')?;
                        let new_name = self.name()?;
                        self.symbol(')')?;
                        if self.bindings.contains_key(&new_name)
                            || self.symbol_aliases.contains_key(&new_name)
                            || self.enums.contains_key(&new_name)
                            || self.classes.contains_key(&new_name)
                            || self.type_aliases.contains_key(&new_name)
                        {
                            return Err(position.error(format!(
                                "cannot rename '{name}' to already declared name '{new_name}'"
                            )));
                        }
                        self.save_name_for_scope(&new_name, position)?;
                        let binding = self.bindings.remove(&name).unwrap();
                        self.removed_variables.insert(name);
                        self.removed_variables.remove(&new_name);
                        self.bindings.insert(new_name, binding);
                        Statement::Noop(None)
                    } else if member == "clamp" {
                        self.writable_variable(&name, position)?;
                        self.symbol('(')?;
                        let low = self.expression(0)?;
                        self.symbol(',')?;
                        let high = self.expression(0)?;
                        self.symbol(')')?;
                        Statement::Clamp(slot, low, high)
                    } else if self.take(Token::Symbol('(')) {
                        self.writable_variable(&name, position)?;
                        let mut arguments = Vec::new();
                        if !self.take(Token::Symbol(')')) {
                            loop {
                                arguments.push(self.argument()?);
                                if self.take(Token::Symbol(')')) {
                                    break;
                                }
                                self.symbol(',')?;
                            }
                        }
                        Statement::MethodCall(Expr::MethodCall(
                            Box::new(Expr::Variable(slot)),
                            member,
                            arguments,
                            member_position,
                        ))
                    } else {
                        if name == "self" && self.lifecycle_hook.as_deref() == Some("__change__") {
                            return Err(position.error("__change__ cannot modify self recursively"));
                        }
                        self.writable_variable(&name, position)?;
                        let mut object = Expr::Variable(slot);
                        let mut field = member;
                        let mut field_position = member_position;
                        while self.take(Token::Symbol('.')) {
                            object = Expr::Field(Box::new(object), field, field_position);
                            field_position = self.position();
                            field = self.name()?;
                        }
                        if self.peek() == &Token::Symbol('[') {
                            let mut target = Expr::Field(Box::new(object), field, field_position);
                            let mut indexes = Vec::new();
                            while self.take(Token::Symbol('[')) {
                                let index_position = self.position();
                                indexes.push((self.expression(0)?, index_position));
                                self.symbol(']')?;
                            }
                            self.symbol('=')?;
                            let (index, _) = indexes.pop().expect("at least one field List index");
                            for (parent_index, index_position) in indexes {
                                target = Expr::Index(
                                    Box::new(target),
                                    Box::new(parent_index),
                                    index_position,
                                );
                            }
                            Statement::SetIndex(target, index, self.expression(0)?, position)
                        } else {
                            self.symbol('=')?;
                            Statement::SetField(
                                Expr::Spanned(Box::new(object), position),
                                field,
                                self.expression(0)?,
                            )
                        }
                    }
                } else {
                    self.reject_access()?;
                    let slot = self.writable_variable(&name, position)?;
                    let leading_operator = match self.peek() {
                        Token::Symbol(c) => arithmetic_operator(*c),
                        _ => None,
                    };
                    if leading_operator.is_some() {
                        self.next();
                    }
                    let equals = self.position();
                    self.symbol('=')?;
                    // Compound operators must be adjacent: =- differs from = -value.
                    let adjacent = self.position().line == equals.line
                        && self.position().column == equals.column + 1;
                    let operator = leading_operator.or_else(|| match self.peek() {
                        Token::Symbol(c) if adjacent => arithmetic_operator(*c),
                        _ => None,
                    });
                    let value = if let Some(operator) = operator {
                        self.variable(&name, true, position)?;
                        if leading_operator.is_none() {
                            self.next();
                        }
                        Expr::Binary(
                            operator,
                            Box::new(Expr::Variable(slot)),
                            Box::new(self.expression(0)?),
                        )
                    } else {
                        self.expression(0)?
                    };
                    self.bindings.get_mut(&name).unwrap().initialized = true;
                    Statement::Assign(slot, value)
                }
            }
            Token::Symbol(';') => {
                use adamantium_diagnostics::{
                    Applicability, Diagnostic, Edit, Severity, Stage, Suggestion,
                };
                let span = position.span;
                self.record_diagnostic(
                    position,
                    Diagnostic::at_stage(
                        Stage::Parsing,
                        Severity::Error,
                        "E112",
                        "unexpected semicolon",
                        span,
                    )
                    .with_primary_message("unexpected token")
                    .with_suggestion(Suggestion {
                        message: "remove the extra semicolon".into(),
                        applicability: Applicability::MachineApplicable,
                        edits: vec![Edit {
                            span,
                            replacement: String::new(),
                        }],
                    }),
                );
                return Err(position.error("unexpected semicolon"));
            }
            _ => return Err(position.error("expected a statement")),
        };
        self.symbol(';')?;
        Ok(statement)
    }
    fn block(&mut self) -> Result<Vec<Statement>, String> {
        self.enter_scope();
        let result = self.block_contents();
        self.leave_scope();
        result
    }
    fn block_contents(&mut self) -> Result<Vec<Statement>, String> {
        self.symbol('{')?;
        let mut statements = Vec::new();
        while !self.take(Token::Symbol('}')) {
            if self.peek() == &Token::End {
                return Err(self.position().error("expected '}' before end of file"));
            }
            statements.push(self.statement()?);
        }
        Ok(statements)
    }
    fn block_expression_contents(&mut self, first_local: usize) -> Result<Expr, String> {
        let mut statements = Vec::new();
        loop {
            if self.peek() == &Token::Symbol('}') {
                return Err(self
                    .position()
                    .error("value-producing block needs a final expression"));
            }
            let start = self.cursor;
            let statement_keyword = matches!(self.peek(), Token::Word(word) if matches!(word.as_str(), "var" | "variable" | "let" | "if" | "while" | "until" | "loop" | "for" | "match" | "break" | "continue" | "print" | "panic" | "warn" | "assert" | "exit" | "return"));
            if !statement_keyword
                && let Ok(value) = self.expression(0)
                && self.take(Token::Symbol('}'))
            {
                return Ok(Expr::Block(
                    statements,
                    Box::new(value),
                    (first_local..self.types.len()).collect(),
                ));
            }
            self.cursor = start;
            statements.push(self.statement()?);
        }
    }
    fn nested_pattern(&mut self, bound: &mut Vec<usize>) -> Result<Expr, String> {
        if self.peek().is_word("_") {
            self.next();
            return Ok(Expr::PatternWildcard);
        }
        if let Token::Word(name) = self.peek().clone() {
            if self.classes.contains_key(&name)
                && self
                    .tokens
                    .get(self.cursor + 1)
                    .is_some_and(|(token, _)| *token == Token::Symbol('('))
            {
                self.next();
                self.symbol('(')?;
                let mut fields = Vec::new();
                if !self.take(Token::Symbol(')')) {
                    loop {
                        let field = self.name()?;
                        self.symbol('=')?;
                        fields.push((field, self.nested_pattern(bound)?));
                        if self.take(Token::Symbol(')')) {
                            break;
                        }
                        self.symbol(',')?;
                    }
                }
                return Ok(Expr::Construct(self.classes[&name].id, fields));
            }
            if self.enums.contains_key(&name)
                && self
                    .tokens
                    .get(self.cursor + 1)
                    .is_some_and(|(token, _)| *token == Token::Symbol('.'))
            {
                let position = self.position();
                self.next();
                self.symbol('.')?;
                let variant_name = self.name()?;
                let definition = &self.enums[&name];
                let variant = *definition.variants.get(&variant_name).ok_or_else(|| {
                    position.error(format!("enum '{name}' has no variant '{variant_name}'"))
                })?;
                let ty = definition.ty;
                let fields = definition.payloads[variant as usize].clone();
                if !self.take(Token::Symbol('(')) {
                    return Ok(Expr::EnumVariant(ty, variant));
                }
                let mut values = Vec::new();
                if !self.take(Token::Symbol(')')) {
                    loop {
                        let field = if let (
                            Some((Token::Word(field), _)),
                            Some((Token::Symbol('='), _)),
                        ) = (
                            self.tokens.get(self.cursor),
                            self.tokens.get(self.cursor + 1),
                        ) {
                            let field = field.clone();
                            self.next();
                            self.next();
                            field
                        } else {
                            fields
                                .get(values.len())
                                .ok_or_else(|| {
                                    self.position().error("too many enum pattern fields")
                                })?
                                .name
                                .clone()
                        };
                        values.push((field, self.nested_pattern(bound)?));
                        if self.take(Token::Symbol(')')) {
                            break;
                        }
                        self.symbol(',')?;
                    }
                }
                return Ok(Expr::EnumPayload(ty, variant, values));
            }
            if !matches!(name.as_str(), "true" | "false" | "None")
                && !self.bindings.get(&name).is_some_and(|binding| {
                    self.position().syntax_context == 0
                        || binding.declaration.syntax_context == self.position().syntax_context
                })
                && !self
                    .tokens
                    .get(self.cursor + 1)
                    .is_some_and(|(token, _)| *token == Token::Symbol('('))
            {
                let position = self.position();
                self.next();
                let slot = self.bind(name, true, false, None, position)?;
                bound.push(slot);
                return Ok(Expr::Variable(slot));
            }
        }
        self.expression(0)
    }
    fn loop_block(&mut self) -> Result<Vec<Statement>, String> {
        self.loop_depth += 1;
        let result = self.block();
        self.loop_depth -= 1;
        result
    }
    fn iterator_block(
        &mut self,
        name: String,
        position: Position,
    ) -> Result<(usize, Vec<Statement>), String> {
        self.enter_scope();
        let result = (|| {
            let slot = self.bind(name, true, false, None, position)?;
            self.loop_depth += 1;
            let body = self.block_contents();
            self.loop_depth -= 1;
            Ok((slot, body?))
        })();
        self.leave_scope();
        result
    }
    fn control_statement(&mut self) -> Result<Statement, String> {
        let position = self.position();
        let Token::Word(keyword) = self.next() else {
            unreachable!()
        };
        Ok(match keyword.as_str() {
            "if" => {
                let mut condition = self.expression(0)?;
                if self.take(Token::Symbol('<')) {
                    self.symbol('-')?;
                    condition = Expr::Present(Box::new(condition));
                }
                let yes = self.block()?;
                let no = if self.take_word("else") {
                    self.block()?
                } else {
                    Vec::new()
                };
                Statement::If(condition, yes, no)
            }
            "while" => Statement::While(self.expression(0)?, self.loop_block()?),
            "until" => Statement::Until(self.expression(0)?, self.loop_block()?),
            "loop" => Statement::Loop(self.loop_block()?),
            "for" => {
                let name_position = self.position();
                let name = self.name()?;
                self.word("in")?;
                let start = self.expression(0)?;
                if self.take(Token::Symbol('.')) {
                    self.symbol('.')?;
                    let endpoint = if self.take(Token::Symbol('=')) {
                        adamantium_ir::typed::RangeEnd::Inclusive
                    } else {
                        adamantium_ir::typed::RangeEnd::Exclusive
                    };
                    let end = self.expression(0)?;
                    let (slot, body) = self.iterator_block(name, name_position)?;
                    Statement::For(slot, start, end, body, endpoint)
                } else {
                    let (slot, body) = self.iterator_block(name, name_position)?;
                    Statement::ForEach(slot, start, body)
                }
            }
            "match" => {
                let value = self.expression(0)?;
                self.symbol('{')?;
                let mut arms = Vec::new();
                let mut fallback = None;
                while !self.take(Token::Symbol('}')) {
                    if self.peek().is_word("_") {
                        let fallback_position = self.position();
                        self.next();
                        if fallback.is_some() {
                            return Err(
                                fallback_position.error("match can contain only one '_' branch")
                            );
                        }
                        self.symbol('=')?;
                        self.symbol('>')?;
                        fallback = Some(self.block()?);
                    } else {
                        let mut bindings = Vec::new();
                        let mut payload_tests = Vec::new();
                        let mut nested_patterns = Vec::new();
                        let mut nested_bindings = Vec::new();
                        let enum_pattern = match (
                            self.tokens.get(self.cursor),
                            self.tokens.get(self.cursor + 1),
                        ) {
                            (Some((Token::Word(name), _)), Some((Token::Symbol('.'), _))) => self
                                .enums
                                .get(name)
                                .map(|definition| (name.clone(), definition.ty)),
                            _ => None,
                        };
                        let record_pattern = match (
                            self.tokens.get(self.cursor),
                            self.tokens.get(self.cursor + 1),
                        ) {
                            (Some((Token::Word(name), _)), Some((Token::Symbol('('), _))) => {
                                self.classes.get(name).is_some_and(|class| class.record)
                            }
                            _ => false,
                        };
                        let value = if let Some((name, ty)) = enum_pattern.clone() {
                            self.enter_scope();
                            self.next();
                            self.symbol('.')?;
                            let variant_position = self.position();
                            let variant_name = self.name()?;
                            let definition = &self.enums[&name];
                            let variant =
                                *definition.variants.get(&variant_name).ok_or_else(|| {
                                    variant_position.error(format!(
                                        "enum '{name}' has no variant '{variant_name}'"
                                    ))
                                })?;
                            let fields = definition.payloads[variant as usize].clone();
                            if self.take(Token::Symbol('(')) {
                                if fields.is_empty() {
                                    return Err(variant_position.error("variant has no payload"));
                                }
                                let mut used = HashSet::new();
                                let mut positional = 0;
                                if !self.take(Token::Symbol(')')) {
                                    loop {
                                        let (field, binding_position) = if let (
                                            Some((Token::Word(field), position)),
                                            Some((Token::Symbol('='), _)),
                                        ) = (
                                            self.tokens.get(self.cursor),
                                            self.tokens.get(self.cursor + 1),
                                        ) {
                                            let field = field.clone();
                                            let position = *position;
                                            self.next();
                                            self.next();
                                            (field, position)
                                        } else {
                                            let position = self.position();
                                            let field = fields
                                                .get(positional)
                                                .ok_or_else(|| {
                                                    position.error("too many enum pattern fields")
                                                })?
                                                .name
                                                .clone();
                                            positional += 1;
                                            (field, position)
                                        };
                                        let index = fields.iter().position(|candidate| candidate.name == field).ok_or_else(|| binding_position.error(format!("variant '{variant_name}' has no field '{field}'")))?;
                                        if !used.insert(index) {
                                            return Err(binding_position.error(format!(
                                                "duplicate enum pattern field '{field}'"
                                            )));
                                        }
                                        if self.peek().is_word("_") {
                                            self.next();
                                        } else if matches!(self.peek(), Token::Word(name) if self.classes.contains_key(name) || self.enums.contains_key(name))
                                        {
                                            nested_patterns.push((
                                                index,
                                                self.nested_pattern(&mut nested_bindings)?,
                                            ));
                                        } else if matches!(self.peek(), Token::Word(name) if !matches!(name.as_str(), "true" | "false" | "None"))
                                        {
                                            let binding = self.name()?;
                                            let slot = self.bind(
                                                binding,
                                                true,
                                                false,
                                                Some(fields[index].ty),
                                                binding_position,
                                            )?;
                                            bindings.push((slot, index));
                                        } else {
                                            payload_tests.push((index, self.expression(0)?));
                                        }
                                        if self.take(Token::Symbol(')')) {
                                            break;
                                        }
                                        self.symbol(',')?;
                                    }
                                }
                                if used.len() != fields.len() {
                                    return Err(variant_position
                                        .error("enum pattern must bind every payload field"));
                                }
                            } else if !fields.is_empty() {
                                return Err(
                                    variant_position.error("payload variant requires a pattern")
                                );
                            }
                            Expr::EnumVariant(ty, variant)
                        } else if record_pattern {
                            self.enter_scope();
                            self.nested_pattern(&mut nested_bindings)?
                        } else {
                            self.expression(0)?
                        };
                        let guard = if self.take_word("if") {
                            Some(self.expression(0)?)
                        } else {
                            None
                        };
                        let pattern = adamantium_ast::mature::MatchPattern {
                            value,
                            guard,
                            bindings,
                            payload_tests,
                            nested_patterns,
                            nested_bindings,
                        };
                        self.symbol('=')?;
                        self.symbol('>')?;
                        let body = if enum_pattern.is_some() || record_pattern {
                            let result = self.block_contents();
                            self.leave_scope();
                            result?
                        } else {
                            self.block()?
                        };
                        arms.push((pattern, body));
                    }
                    self.take(Token::Symbol(','));
                    if fallback.is_some() && self.peek() != &Token::Symbol('}') {
                        return Err(self
                            .position()
                            .error("unreachable match branch after exhaustive '_' branch"));
                    }
                }
                if arms.is_empty() && fallback.is_none() {
                    return Err(position.error("match must contain at least one branch"));
                }
                Statement::Match(value, arms, fallback)
            }
            _ => return Err(position.error("expected a control-flow statement")),
        })
    }
    fn decorators(&mut self) -> Result<Vec<Decorator>, String> {
        let mut decorators = Vec::new();
        while self.peek() == &Token::Symbol('#') {
            let position = self.position();
            self.symbol('#')?;
            self.symbol('[')?;
            let excluded = self.take(Token::Symbol('!'));
            let name = self.name()?;
            let mut arguments = Vec::new();
            if self.take(Token::Symbol('(')) && !self.take(Token::Symbol(')')) {
                loop {
                    arguments.push(self.name()?);
                    if self.take(Token::Symbol(')')) {
                        break;
                    }
                    self.symbol(',')?;
                }
            }
            self.symbol(']')?;
            if excluded && !arguments.is_empty() {
                return Err(position.error("decorator exclusion cannot have arguments"));
            }
            if decorators
                .iter()
                .any(|decorator: &Decorator| decorator.name == name)
            {
                return Err(position.error(format!(
                    "decorator '{}' is specified twice",
                    name.strip_prefix('$').unwrap_or(&name)
                )));
            }
            decorators.push(Decorator {
                name,
                arguments,
                excluded,
                position,
            });
        }
        Ok(decorators)
    }
    fn function(&mut self, decorators: &[Decorator]) -> Result<Function, String> {
        self.function_owned(None, decorators)
    }
    fn function_owned(
        &mut self,
        owner: Option<(String, u32)>,
        decorators: &[Decorator],
    ) -> Result<Function, String> {
        self.bindings.clear();
        self.removed_variables.clear();
        self.out_of_scope_variables.clear();
        self.types.clear();
        self.declarations.clear();
        self.result_name = None;
        self.loop_depth = 0;
        self.lifecycle_hook = None;
        self.symbol_aliases.clear();
        self.scopes.clear();
        self.enter_scope();
        let mut optional_parameters = Vec::new();
        let mut parameter_defaults = Vec::new();
        let function_position = self.position();
        if let Some((name, id)) = &owner {
            let self_ty = if self.enums.contains_key(name) {
                Type::Enum(*id)
            } else {
                Type::Class(*id)
            };
            self.bind("self".into(), true, true, Some(self_ty), function_position)?;
            optional_parameters.push(false);
            parameter_defaults.push(None);
        }
        self.word("fun")?;
        let source_name = self.name()?;
        for decorator in decorators {
            if decorator.name == "$asyncclass" {
                return Err(decorator
                    .position
                    .error("asyncclass requires a class declaration"));
            }
            if decorator.name == "$asyncfun" && source_name == "main" {
                return Err(decorator
                    .position
                    .error("main must remain synchronous; schedule async tasks from main"));
            }
        }
        if owner.is_some()
            && matches!(
                source_name.as_str(),
                "__new__" | "__change__" | "__remove__"
            )
        {
            self.lifecycle_hook = Some(source_name.clone());
        }
        self.symbol('(')?;
        if !self.take(Token::Symbol(')')) {
            let mut found_optional = false;
            loop {
                let position = self.position();
                let optional = self.take(Token::Symbol('$'));
                let parameter = self.name()?;
                self.symbol(':')?;
                let mut ty = self.type_name()?;
                if optional {
                    if ty.id() > u32::MAX >> 3 {
                        return Err(position.error("type nesting exceeds the supported depth"));
                    }
                    ty = Type::Optional(ty.id());
                }
                self.bind(parameter, true, true, Some(ty), position)?;
                let default = if self.take(Token::Symbol('=')) {
                    if owner.is_none() && source_name == "main" {
                        return Err(position.error("main parameter defaults are not supported"));
                    }
                    let value = self.expression(0)?;
                    if !matches!(
                        value.unspanned(),
                        Expr::Bool(_)
                            | Expr::Char(_)
                            | Expr::Decimal(_)
                            | Expr::Integer(_)
                            | Expr::String(_)
                            | Expr::None
                            | Expr::EnumVariant(..)
                    ) {
                        return Err(position.error("expected a literal parameter default"));
                    }
                    Some(value)
                } else {
                    None
                };
                let omittable = optional || default.is_some();
                if found_optional && !omittable {
                    return Err(
                        position.error("required parameters cannot follow optional parameters")
                    );
                }
                found_optional |= omittable;
                optional_parameters.push(omittable);
                parameter_defaults.push(default);
                if self.take(Token::Symbol(')')) {
                    break;
                }
                self.symbol(',')?;
            }
        }
        let parameters = self.bindings.len();
        let result = if source_name == "main" && owner.is_none() {
            for ty in &self.types[..parameters] {
                let ty = ty.unwrap();
                let inner = if let Type::Optional(inner) = ty {
                    Type::from_id(inner).unwrap()
                } else {
                    ty
                };
                if inner != Type::List(Type::CHAR_ID)
                    && matches!(
                        inner,
                        Type::Class(_)
                            | Type::List(_)
                            | Type::Enum(_)
                            | Type::Task(_)
                            | Type::Actor(_)
                            | Type::Channel(_)
                            | Type::None
                    )
                {
                    return Err(self.position().error(format!(
                        "main parameter type {inner} cannot be read from the command line"
                    )));
                }
            }
            None
        } else if owner.is_some()
            && matches!(
                source_name.as_str(),
                "__new__" | "__change__" | "__remove__"
            )
        {
            if parameters != 1 {
                return Err(self
                    .position()
                    .error(format!("{source_name} must have no parameters")));
            }
            None
        } else if self.peek() == &Token::Symbol('{')
            && decorators
                .iter()
                .any(|d| matches!(d.name.as_str(), "$asyncfun" | "$asynclistener"))
        {
            None
        } else {
            let position = self.position();
            let result_name = self.name()?;
            self.symbol(':')?;
            let ty = self.type_name()?;
            let slot = self.bind(
                result_name.clone(),
                ty == Type::None,
                true,
                Some(ty),
                position,
            )?;
            self.result_name = Some(result_name);
            Some(slot)
        };
        let mut statements = Vec::new();
        let mut positions = Vec::new();
        let mut postconditions = Vec::new();
        while self.peek().is_word("requires") || self.peek().is_word("ensures") {
            let position = self.position();
            let post = self.take_word("ensures");
            if !post {
                self.word("requires")?;
            }
            self.symbol('(')?;
            let result_binding = self
                .result_name
                .as_ref()
                .and_then(|name| self.bindings.get_mut(name));
            let initialized = result_binding.as_ref().map(|binding| binding.initialized);
            if let Some(binding) = result_binding {
                binding.initialized = post;
            }
            let condition = self.expression(0)?;
            if let (Some(name), Some(initialized)) = (&self.result_name, initialized) {
                self.bindings.get_mut(name).unwrap().initialized = initialized;
            }
            self.symbol(')')?;
            let kind = if post {
                "postcondition"
            } else {
                "precondition"
            };
            let message = Expr::String(format!("{kind} failed in {source_name}").into_bytes());
            let check = Statement::Assert(condition, Some(message), position);
            if post {
                postconditions.push((check, position));
            } else {
                statements.push(check);
                positions.push(position);
            }
        }
        self.symbol('{')?;
        let mut async_kind = AsyncKind::Ordinary;
        for decorator in decorators {
            if matches!(decorator.name.as_str(), "$asyncfun" | "$asynclistener") {
                if !decorator.arguments.is_empty()
                    || decorator.excluded
                    || async_kind != AsyncKind::Ordinary
                {
                    return Err(decorator
                        .position
                        .error("invalid or conflicting async attribute"));
                }
                async_kind = if decorator.name == "$asyncfun" {
                    AsyncKind::Function
                } else {
                    AsyncKind::Listener
                };
                if async_kind == AsyncKind::Listener
                    && !owner
                        .as_ref()
                        .is_some_and(|(name, _)| self.classes[name].async_class)
                {
                    return Err(decorator
                        .position
                        .error("asynclistener requires an asyncclass method"));
                }
                if owner.is_some()
                    && matches!(
                        source_name.as_str(),
                        "__new__" | "__change__" | "__remove__"
                    )
                {
                    return Err(decorator
                        .position
                        .error("async attributes cannot be applied to class lifecycle hooks"));
                }
                if async_kind == AsyncKind::Function && owner.is_some() {
                    return Err(decorator
                        .position
                        .error("use asynclistener for actor methods"));
                }
                continue;
            }
            let arguments = decorator
                .arguments
                .iter()
                .map(|name| {
                    Expr::Call(Call {
                        name: name.clone(),
                        arguments: Vec::new(),
                        position: decorator.position,
                    })
                })
                .collect();
            statements.push(Statement::Call(Call {
                name: decorator.name.clone(),
                arguments,
                position: decorator.position,
            }));
            positions.push(decorator.position);
        }
        if let Some(slot) = result
            && self.types[slot] == Some(Type::None)
        {
            statements.push(Statement::Assign(slot, Expr::None));
            positions.push(function_position);
        }
        let mut returned = false;
        while self.peek() != &Token::Symbol('}') {
            positions.push(self.position());
            let statement = self.statement()?;
            returned |= matches!(statement, Statement::Return | Statement::Exit(_));
            statements.push(statement);
        }
        if !returned && let Some(name) = &self.result_name {
            self.variable(name, true, self.position())?;
        }
        self.symbol('}')?;
        let name = owner.as_ref().map_or_else(
            || source_name.clone(),
            |(class, _)| format!("{class}__{source_name}"),
        );
        Ok(Function {
            async_kind,
            name,
            parameters,
            optional_parameters,
            parameter_defaults,
            result,
            postconditions,
            statements,
            positions,
            types: self.types.clone(),
            bindings: self.declarations.clone(),
            position: function_position,
            owner: owner.map(|(name, id)| {
                if self.enums.contains_key(&name) {
                    Type::Enum(id)
                } else {
                    Type::Class(id)
                }
            }),
        })
    }
    fn enum_declaration(&mut self) -> Result<String, String> {
        self.word("enum")?;
        let position = self.position();
        let name = self.name()?;
        if self.enums.contains_key(&name) {
            return Err(position.error(format!("enum '{name}' is already declared")));
        }
        if self.type_aliases.contains_key(&name) {
            return Err(position.error(format!("'{name}' is already declared as a type alias")));
        }
        if self.traits.contains_key(&name) {
            return Err(position.error(format!("'{name}' is already declared as a trait")));
        }
        let mut traits = Vec::new();
        if self.take_word("implements") {
            loop {
                let trait_position = self.position();
                let trait_name = self.name()?;
                if !self.traits.contains_key(&trait_name) {
                    return Err(trait_position.error(format!("unknown trait '{trait_name}'")));
                }
                if traits.contains(&trait_name) {
                    return Err(
                        trait_position.error(format!("trait '{trait_name}' is listed twice"))
                    );
                }
                traits.push(trait_name);
                if !self.take(Token::Symbol(',')) {
                    break;
                }
            }
        }
        self.symbol('{')?;
        let mut variants = HashMap::new();
        let mut payloads = Vec::new();
        if self.peek() == &Token::Symbol('}') {
            return Err(self
                .position()
                .error("enum must declare at least one variant"));
        }
        loop {
            let variant_position = self.position();
            let variant = self.name()?;
            let value = variants.len() as u32;
            if variants.insert(variant.clone(), value).is_some() {
                return Err(
                    variant_position.error(format!("enum variant '{variant}' is already declared"))
                );
            }
            let mut fields = Vec::new();
            if self.take(Token::Symbol('(')) && !self.take(Token::Symbol(')')) {
                loop {
                    let field_position = self.position();
                    let named = self
                        .tokens
                        .get(self.cursor + 1)
                        .is_some_and(|(token, _)| *token == Token::Symbol(':'));
                    let (field, ty) = if named {
                        let name = self.name()?;
                        self.symbol(':')?;
                        (name, self.type_name()?)
                    } else {
                        (format!("_{}", fields.len()), self.type_name()?)
                    };
                    if fields
                        .iter()
                        .any(|existing: &ClassField| existing.name == field)
                    {
                        return Err(
                            field_position.error(format!("duplicate payload field '{field}'"))
                        );
                    }
                    fields.push(ClassField {
                        name: field,
                        ty,
                        public: true,
                    });
                    if self.take(Token::Symbol(')')) {
                        break;
                    }
                    self.symbol(',')?;
                }
            }
            payloads.push(fields);
            if self.take(Token::Symbol('}')) {
                break;
            }
            self.symbol(',')?;
            if self.take(Token::Symbol('}')) {
                break;
            }
        }
        let id = self.enums.len() as u32;
        self.enums.insert(
            name.clone(),
            EnumDefinition {
                ty: Type::Enum(id),
                variants,
                payloads,
                traits,
            },
        );
        Ok(name)
    }
    fn trait_declaration(&mut self) -> Result<String, String> {
        self.word("trait")?;
        let position = self.position();
        let name = self.name()?;
        if self.traits.contains_key(&name)
            || self.classes.contains_key(&name)
            || self.enums.contains_key(&name)
            || self.type_aliases.contains_key(&name)
        {
            return Err(position.error(format!("type name '{name}' is already declared")));
        }
        let mut methods: Vec<TraitMethod> = Vec::new();
        if self.take(Token::Symbol(':')) {
            loop {
                let position = self.position();
                let parent = self.name()?;
                let inherited = self.traits.get(&parent).ok_or_else(|| {
                    position.error(format!(
                        "supertrait '{parent}' must be declared before '{name}'"
                    ))
                })?;
                for required in &inherited.methods {
                    if let Some(existing) = methods.iter_mut().find(|m| m.name == required.name) {
                        if existing.parameters != required.parameters
                            || existing.result != required.result
                            || matches!((existing.default_start, required.default_start), (Some(a), Some(b)) if a != b)
                        {
                            return Err(position.error(format!(
                                "conflicting inherited method '{}'",
                                required.name
                            )));
                        }
                        existing.default_start = existing.default_start.or(required.default_start);
                    } else {
                        methods.push(required.clone());
                    }
                }
                if !self.take(Token::Symbol('+')) {
                    break;
                }
            }
        }
        self.symbol('{')?;
        while !self.take(Token::Symbol('}')) {
            let method_start = self.cursor;
            let method_position = self.position();
            self.word("fun")?;
            let method_name = self.name()?;
            if matches!(
                method_name.as_str(),
                "__new__" | "__change__" | "__remove__"
            ) {
                return Err(method_position.error("lifecycle hooks cannot be trait requirements"));
            }
            self.symbol('(')?;
            let mut parameters = Vec::new();
            if !self.take(Token::Symbol(')')) {
                loop {
                    let optional = self.take(Token::Symbol('$'));
                    self.name()?;
                    self.symbol(':')?;
                    let mut ty = self.type_name()?;
                    if optional {
                        ty = Type::Optional(ty.id());
                    }
                    parameters.push(ty);
                    if self.take(Token::Symbol(')')) {
                        break;
                    }
                    self.symbol(',')?;
                }
            }
            self.name()?;
            self.symbol(':')?;
            let result = self.type_name()?;
            let default_start = if self.take(Token::Symbol(';')) {
                None
            } else {
                self.symbol('{')?;
                let mut depth = 1;
                while depth > 0 {
                    match self.next() {
                        Token::End => {
                            return Err(method_position.error("unterminated default trait method"));
                        }
                        Token::Symbol('{') => depth += 1,
                        Token::Symbol('}') => depth -= 1,
                        _ => (),
                    }
                }
                Some(method_start)
            };
            if methods
                .iter()
                .any(|method: &TraitMethod| method.name == method_name)
            {
                return Err(method_position
                    .error(format!("trait method '{method_name}' is declared twice")));
            }
            methods.push(TraitMethod {
                default_start,
                name: method_name,
                parameters,
                result,
            });
        }
        if methods.is_empty() {
            return Err(position.error("trait must require at least one method"));
        }
        self.traits
            .insert(name.clone(), TraitDefinition { methods });
        Ok(name)
    }
    fn extension_declaration(&mut self) -> Result<Vec<Function>, String> {
        self.word("extension")?;
        let position = self.position();
        let name = self.name()?;
        let target = self
            .classes
            .get(&name)
            .map(|class| Type::Class(class.id))
            .or_else(|| self.enums.get(&name).map(|definition| definition.ty))
            .ok_or_else(|| {
                position.error(format!(
                    "extension target '{name}' must be a declared class or enum"
                ))
            })?;
        let id = match target {
            Type::Class(id) | Type::Enum(id) => id,
            _ => unreachable!(),
        };
        self.symbol('{')?;
        let mut functions = Vec::new();
        while !self.take(Token::Symbol('}')) {
            let public = self.take_word("pub");
            if !public {
                self.take_word("priv");
            }
            let method_position = self.position();
            let method_name = match self.tokens.get(self.cursor + 1) {
                Some((Token::Word(name), _)) if self.peek().is_word("fun") => name.clone(),
                _ => return Err(method_position.error("expected an extension method")),
            };
            if matches!(
                method_name.as_str(),
                "__new__" | "__change__" | "__remove__"
            ) {
                return Err(method_position.error("extension cannot define lifecycle methods"));
            }
            if self.classes.get(&name).is_some_and(|class| {
                class
                    .methods
                    .iter()
                    .any(|method| method.name == method_name)
            }) || self
                .extensions
                .iter()
                .any(|(receiver, method)| *receiver == target && method.name == method_name)
            {
                return Err(
                    method_position.error(format!("ambiguous extension method '{method_name}'"))
                );
            }
            let function = self.function_owned(Some((name.clone(), id)), &[])?;
            self.extensions.push((
                target,
                ClassMethod {
                    listener: false,
                    name: method_name,
                    function: function.name.clone(),
                    public,
                },
            ));
            functions.push(function);
        }
        Ok(functions)
    }
    fn class_declaration(
        &mut self,
        decorators: &[Decorator],
        record: bool,
    ) -> Result<Vec<Function>, String> {
        let async_class = decorators.iter().any(|d| d.name == "$asyncclass");
        for attribute in decorators {
            if attribute.name == "$asyncclass"
                && (!attribute.arguments.is_empty() || attribute.excluded)
            {
                return Err(attribute
                    .position
                    .error("asyncclass does not accept arguments or exclusion"));
            }
            if matches!(attribute.name.as_str(), "$asyncfun" | "$asynclistener") {
                return Err(attribute.position.error("use asyncclass on a class"));
            }
        }
        self.word(if record { "record" } else { "class" })?;
        let position = self.position();
        let name = self.name()?;
        if !self.defined_classes.insert(name.clone()) {
            return Err(position.error(format!("class '{name}' is already declared")));
        }
        if self.enums.contains_key(&name) {
            return Err(position.error(format!("'{name}' is already declared as an enum")));
        }
        if self.type_aliases.contains_key(&name) {
            return Err(position.error(format!("'{name}' is already declared as a type alias")));
        }
        if self.traits.contains_key(&name) {
            return Err(position.error(format!("'{name}' is already declared as a trait")));
        }
        let id = self
            .classes
            .get(&name)
            .map_or(self.classes.len() as u32, |class| class.id);
        if record {
            self.records.insert(name.clone());
        }
        self.classes.insert(
            name.clone(),
            ClassDefinition {
                async_class,
                record,
                id,
                name: name.clone(),
                fields: Vec::new(),
                methods: Vec::new(),
                traits: Vec::new(),
            },
        );
        self.symbol('(')?;
        let mut fields = Vec::new();
        if !self.take(Token::Symbol(')')) {
            loop {
                let public = self.take_word("pub") || record;
                if !public {
                    self.take_word("priv");
                }
                let field_position = self.position();
                let optional = self.take(Token::Symbol('&'));
                let field = self.name()?;
                self.symbol(':')?;
                let mut ty = self.type_name()?;
                if let Type::Class(target) = ty
                    && !optional
                    && !record
                    && !self
                        .classes
                        .values()
                        .any(|definition| definition.id == target && definition.record)
                {
                    return Err(field_position.error(
                        "class-typed fields are not supported yet because class copies must be independent",
                    ));
                }
                if record
                    && let Type::Class(target) = ty
                    && !self
                        .classes
                        .values()
                        .any(|definition| definition.id == target && definition.record)
                {
                    return Err(field_position
                        .error("record fields can contain records, but not mutable classes"));
                }
                if optional {
                    if ty.id() > u32::MAX >> 3 {
                        return Err(
                            field_position.error("type nesting exceeds the supported depth")
                        );
                    }
                    ty = Type::Optional(ty.id());
                }
                if fields.iter().any(|value: &ClassField| value.name == field) {
                    return Err(
                        field_position.error(format!("field '{field}' is already declared"))
                    );
                }
                fields.push(ClassField {
                    name: field,
                    ty,
                    public,
                });
                if self.take(Token::Symbol(')')) {
                    break;
                }
                self.symbol(',')?;
                if self.take(Token::Symbol(')')) {
                    break;
                }
            }
        }
        self.classes.get_mut(&name).unwrap().fields = fields;
        let mut implemented_traits = Vec::new();
        if self.take_word("implements") {
            loop {
                let trait_position = self.position();
                let trait_name = self.name()?;
                if !self.traits.contains_key(&trait_name) {
                    return Err(
                        trait_position.error(format!("trait '{trait_name}' is not declared"))
                    );
                }
                if implemented_traits.contains(&trait_name) {
                    return Err(
                        trait_position.error(format!("trait '{trait_name}' is implemented twice"))
                    );
                }
                implemented_traits.push(trait_name);
                if !self.take(Token::Symbol(',')) {
                    break;
                }
            }
        }
        self.classes.get_mut(&name).unwrap().traits = implemented_traits.clone();
        self.symbol('{')?;
        let mut functions = Vec::new();
        let mut methods = Vec::new();
        while self.peek() != &Token::Symbol('}') {
            let method_decorators = self.decorators()?;
            let excluded = method_decorators
                .iter()
                .filter(|decorator| decorator.excluded)
                .map(|decorator| decorator.name.as_str())
                .collect::<HashSet<_>>();
            let mut effective_decorators = decorators
                .iter()
                .filter(|decorator| {
                    decorator.name != "$asyncclass" && !excluded.contains(decorator.name.as_str())
                })
                .cloned()
                .collect::<Vec<_>>();
            for decorator in method_decorators
                .into_iter()
                .filter(|decorator| !decorator.excluded)
            {
                if effective_decorators
                    .iter()
                    .any(|current| current.name == decorator.name)
                {
                    return Err(decorator.position.error(format!(
                        "decorator '{}' is already inherited from the class",
                        decorator.name
                    )));
                }
                effective_decorators.push(decorator);
            }
            let public = self.take_word("pub");
            if !public {
                self.take_word("priv");
            }
            if !self.peek().is_word("fun") {
                return Err(self.position().error("expected a class method"));
            }
            let method_name = match self.tokens.get(self.cursor + 1) {
                Some((Token::Word(value), _)) => value.clone(),
                _ => return Err(self.position().error("expected a method name")),
            };
            if methods
                .iter()
                .any(|value: &ClassMethod| value.name == method_name)
            {
                return Err(self
                    .position()
                    .error(format!("method '{method_name}' is already declared")));
            }
            if matches!(
                method_name.as_str(),
                "__new__" | "__change__" | "__remove__"
            ) && public
            {
                return Err(self
                    .position()
                    .error(format!("{method_name} cannot be public")));
            }
            let function = self.function_owned(Some((name.clone(), id)), &effective_decorators)?;
            methods.push(ClassMethod {
                listener: function.async_kind == AsyncKind::Listener,
                name: method_name,
                function: function.name.clone(),
                public: public || function.async_kind == AsyncKind::Listener,
            });
            functions.push(function);
        }
        self.symbol('}')?;
        let mut defaults = std::collections::BTreeMap::new();
        for trait_name in &implemented_traits {
            for requirement in &self.traits[trait_name].methods {
                if let Some(start) = requirement.default_start
                    && !methods.iter().any(|method| method.name == requirement.name)
                    && defaults
                        .insert(requirement.name.clone(), start)
                        .is_some_and(|previous| previous != start)
                {
                    return Err(position.error(format!(
                        "ambiguous default for '{}'; declare a method on class '{name}'",
                        requirement.name
                    )));
                }
            }
        }
        let resume = self.cursor;
        for (method_name, start) in defaults {
            self.cursor = start;
            let function = self.function_owned(Some((name.clone(), id)), &[])?;
            methods.push(ClassMethod {
                listener: false,
                name: method_name,
                function: function.name.clone(),
                public: true,
            });
            functions.push(function);
        }
        self.cursor = resume;
        for trait_name in &implemented_traits {
            for requirement in &self.traits[trait_name].methods {
                let method = methods
                    .iter()
                    .find(|method| method.name == requirement.name)
                    .ok_or_else(|| {
                        position.error(format!(
                            "class '{name}' implements '{trait_name}' but is missing method '{}'",
                            requirement.name
                        ))
                    })?;
                if !method.public {
                    return Err(position.error(format!(
                        "trait method '{}.{}' must be public",
                        trait_name, requirement.name
                    )));
                }
                let function = functions
                    .iter()
                    .find(|function| function.name == method.function)
                    .unwrap();
                let parameters = function.types[1..function.parameters]
                    .iter()
                    .map(|ty| ty.unwrap())
                    .collect::<Vec<_>>();
                let result = function
                    .result
                    .map(|slot| function.types[slot].unwrap())
                    .unwrap_or(Type::None);
                if parameters != requirement.parameters || result != requirement.result {
                    return Err(position.error(format!(
                        "method '{}.{}' does not match the required signature",
                        trait_name, requirement.name
                    )));
                }
            }
        }
        if record && !methods.iter().any(|method| method.name == "__eq__") {
            let mut comparisons = self.classes[&name].fields.iter().map(|field| {
                let left = Expr::Field(Box::new(Expr::Variable(0)), field.name.clone(), position);
                let right = Expr::Field(Box::new(Expr::Variable(1)), field.name.clone(), position);
                if matches!(field.ty, Type::Class(_)) {
                    Expr::MethodCall(Box::new(left), "__eq__".into(), vec![right], position)
                } else {
                    Expr::Compare(Comparison::Equal, Box::new(left), Box::new(right))
                }
            });
            let condition = comparisons
                .next()
                .map(|first| {
                    comparisons.fold(first, |left, right| {
                        Expr::Logical(LogicalOperator::And, Box::new(left), Box::new(right))
                    })
                })
                .unwrap_or(Expr::Bool(true));
            let function_name = format!("{name}____eq__");
            functions.push(Function {
                async_kind: AsyncKind::Ordinary,
                name: function_name.clone(),
                parameters: 2,
                parameter_defaults: vec![None, None],
                optional_parameters: vec![false, false],
                result: Some(2),
                postconditions: Vec::new(),
                statements: vec![Statement::Assign(2, condition)],
                positions: vec![position],
                types: vec![
                    Some(Type::Class(id)),
                    Some(Type::Class(id)),
                    Some(Type::Bool),
                ],
                bindings: vec![
                    ("self".into(), position),
                    ("other".into(), position),
                    ("result".into(), position),
                ],
                position,
                owner: Some(Type::Class(id)),
            });
            methods.push(ClassMethod {
                listener: false,
                name: "__eq__".into(),
                function: function_name,
                public: true,
            });
        }
        self.classes.get_mut(&name).unwrap().methods = methods;
        Ok(functions)
    }
    fn reject_import(&self) -> Result<(), String> {
        if let Token::Word(keyword) = self.peek()
            && (keyword == "use" || keyword == "pack")
        {
            return Err(self.position().error(format!("invalid import: '{keyword}' cannot be resolved because modules and imports are not supported yet")));
        }
        Ok(())
    }
}

pub fn module_dependencies(source: &str) -> Result<Vec<String>, String> {
    let tokens = lex(source)?;
    let mut dependencies = Vec::new();
    let mut index = 0;
    let mut depth = 0;
    while index < tokens.len() {
        match &tokens[index].0 {
            Token::Symbol('{') => depth += 1,
            Token::Symbol('}') => depth -= 1,
            Token::Word(word) if word == "pack" && depth == 0 => {
                let position = tokens[index].1;
                index += 1;
                let mut parts = Vec::new();
                loop {
                    let Some((Token::Word(part), _)) = tokens.get(index) else {
                        return Err(position.error("expected module path after 'pack'"));
                    };
                    parts.push(part.clone());
                    index += 1;
                    if !matches!(tokens.get(index), Some((Token::Symbol('/'), _))) {
                        break;
                    }
                    index += 1;
                }
                if !matches!(tokens.get(index), Some((Token::Symbol(';'), _))) {
                    return Err(position.error("expected ';' after module path"));
                }
                dependencies.push(parts.join("/"));
            }
            _ => (),
        }
        index += 1;
    }
    Ok(dependencies)
}

pub fn package_dependencies(source: &str) -> Result<Vec<String>, String> {
    let tokens = lex(source)?;
    let mut packages = Vec::new();
    let mut index = 0;
    let mut depth = 0;
    while index < tokens.len() {
        match &tokens[index].0 {
            Token::Symbol('{') => depth += 1,
            Token::Symbol('}') => depth -= 1,
            Token::Word(word) if word == "mod" && depth == 0 => {
                let position = tokens[index].1;
                let Some((Token::Word(name), _)) = tokens.get(index + 1) else {
                    return Err(position.error("expected package name after 'mod'"));
                };
                if !matches!(tokens.get(index + 2), Some((Token::Symbol(';'), _))) {
                    return Err(position.error("expected ';' after package name"));
                }
                packages.push(name.clone());
                index += 2;
            }
            _ => {}
        }
        index += 1;
    }
    Ok(packages)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ExportKind {
    Function,
    Constant,
    Enum,
    Class,
    TypeAlias,
    Trait,
}
impl ExportKind {
    fn name(self) -> &'static str {
        match self {
            Self::Function => "function",
            Self::Constant => "constant",
            Self::Enum => "enum",
            Self::Class => "class",
            Self::TypeAlias => "type alias",
            Self::Trait => "trait",
        }
    }
}

fn module_prefix(module: &str) -> String {
    format!("admod__{}__", module.replace('/', "__"))
}

pub fn parse_modules(files: &[(String, String)]) -> Result<Program, String> {
    parse_modules_with_mode(files, false)
}

#[allow(dead_code)]
pub fn parse_modules_with_mode(
    files: &[(String, String)],
    professional: bool,
) -> Result<Program, String> {
    parse_modules_with_report(files, professional, &Default::default())
}

pub fn parse_modules_with_report(
    files: &[(String, String)],
    professional: bool,
    report: &super::diagnostics::DiagnosticReport,
) -> Result<Program, String> {
    for (module, source) in [
        ("std/async", include_str!("../stdlib/async.ad")),
        ("std/io", include_str!("../stdlib/io.ad")),
        ("std/math", include_str!("../stdlib/math.ad")),
        ("std/random", include_str!("../stdlib/random.ad")),
        ("std/lists", include_str!("../stdlib/lists.ad")),
        ("std/stats", include_str!("../stdlib/stats.ad")),
        ("std/collections", include_str!("../stdlib/collections.ad")),
    ] {
        if !files.iter().any(|(name, _)| name == module)
            && files.iter().any(|(_, source)| {
                module_dependencies(source).is_ok_and(|deps| deps.iter().any(|name| name == module))
            })
        {
            let mut files = files.to_vec();
            files.push((module.into(), source.into()));
            return parse_modules_with_report(&files, professional, report);
        }
    }
    let mut token_files = Vec::new();
    let mut exports = HashMap::new();
    for (module_index, (module, source)) in files.iter().enumerate() {
        let mut tokens = super::async_syntax::rewrite(lex(source)?)?;
        for (_, position) in &mut tokens {
            position.module = module_index;
        }
        let mut depth = 0;
        for index in 0..tokens.len().saturating_sub(1) {
            match &tokens[index].0 {
                Token::Symbol('{') => depth += 1,
                Token::Symbol('}') => depth -= 1,
                Token::Word(keyword)
                    if depth == 0
                        && matches!(
                            keyword.as_str(),
                            "fun" | "const" | "enum" | "class" | "record" | "define" | "trait"
                        ) =>
                {
                    if let Token::Word(name) = &tokens[index + 1].0 {
                        let kind = match keyword.as_str() {
                            "fun" => ExportKind::Function,
                            "const" => ExportKind::Constant,
                            "enum" => ExportKind::Enum,
                            "class" | "record" => ExportKind::Class,
                            "define" => ExportKind::TypeAlias,
                            _ => ExportKind::Trait,
                        };
                        let canonical = if module.is_empty() {
                            name.clone()
                        } else {
                            format!("{}{name}", module_prefix(module))
                        };
                        let public = matches!(kind, ExportKind::TypeAlias | ExportKind::Trait)
                            || (index > 0 && tokens[index - 1].0.is_word("pub"));
                        if exports
                            .insert((module.clone(), name.clone()), (canonical, kind, public))
                            .is_some()
                        {
                            return Err(tokens[index + 1].1.error(format!(
                                "'{name}' is declared twice in module '{module}'"
                            )));
                        }
                    }
                }
                _ => (),
            }
        }
        token_files.push((module, tokens));
    }

    let mut combined = Vec::new();
    for (module, tokens) in token_files {
        let local = exports
            .iter()
            .filter(|((owner, _), _)| owner == module)
            .map(|((_, name), value)| (name.clone(), value.clone()))
            .collect::<HashMap<_, _>>();
        let mut imports = HashMap::new();
        let mut removed = HashSet::new();
        let mut index = 0;
        let mut depth = 0;
        while index < tokens.len() {
            match &tokens[index].0 {
                Token::Symbol('{') => depth += 1,
                Token::Symbol('}') => depth -= 1,
                Token::Word(keyword) if depth == 0 && (keyword == "pack" || keyword == "mod") => {
                    while index < tokens.len() && tokens[index].0 != Token::Symbol(';') {
                        removed.insert(index);
                        index += 1;
                    }
                    removed.insert(index);
                }
                Token::Word(keyword) if depth == 0 && keyword == "use" => {
                    let start = index;
                    index += 1;
                    let mut parts = Vec::new();
                    loop {
                        let Some((Token::Word(part), position)) = tokens.get(index) else {
                            return Err(tokens[start].1.error("expected module path after 'use'"));
                        };
                        let _ = position;
                        parts.push(part.clone());
                        index += 1;
                        if !matches!(tokens.get(index), Some((Token::Symbol('/'), _))) {
                            break;
                        }
                        index += 1;
                    }
                    if !matches!(tokens.get(index), Some((Token::Symbol(':'), _))) {
                        return Err(tokens[start].1.error("expected ':' after module path"));
                    }
                    index += 1;
                    let list = matches!(tokens.get(index), Some((Token::Symbol('['), _)));
                    if list {
                        index += 1;
                    }
                    loop {
                        let Some((Token::Word(name), position)) = tokens.get(index) else {
                            return Err(tokens[start].1.error("expected imported symbol name"));
                        };
                        let path = parts.join("/");
                        let exported = exports
                            .get(&(path.clone(), name.clone()))
                            .cloned()
                            .ok_or_else(|| {
                                position.error(format!("module '{path}' does not export '{name}'"))
                            })?;
                        if !exported.2 {
                            return Err(position.error(format!(
                                "{} '{name}' is private in module '{path}'",
                                exported.1.name()
                            )));
                        }
                        if local.contains_key(name)
                            || imports.insert(name.clone(), exported).is_some()
                        {
                            return Err(position.error(format!(
                                "imported name '{name}' conflicts with another name"
                            )));
                        }
                        index += 1;
                        if !list {
                            break;
                        }
                        if matches!(tokens.get(index), Some((Token::Symbol(']'), _))) {
                            index += 1;
                            break;
                        }
                        if !matches!(tokens.get(index), Some((Token::Symbol(','), _))) {
                            return Err(tokens[index].1.error("expected ',' or ']' in use list"));
                        }
                        index += 1;
                    }
                    if !matches!(tokens.get(index), Some((Token::Symbol(';'), _))) {
                        return Err(tokens[start].1.error("expected ';' after use declaration"));
                    }
                    for removed_index in start..=index {
                        removed.insert(removed_index);
                    }
                }
                _ => (),
            }
            index += 1;
        }

        let mut known_types = super::macro_syntax::definition_types(&tokens);
        known_types.extend(
            imports
                .iter()
                .filter(|(_, (_, kind, _))| {
                    matches!(
                        kind,
                        ExportKind::Class | ExportKind::Enum | ExportKind::TypeAlias
                    )
                })
                .map(|(name, _)| name.clone()),
        );
        let macro_locals = super::macro_syntax::definition_local_references(&tokens, &known_types);
        let mut index = 0;
        let mut depth = 0;
        let mut pending_macro_body = false;
        let mut macro_body_depth = None;
        while index < tokens.len() {
            if removed.contains(&index) {
                index += 1;
                continue;
            }
            if tokens[index].0 == Token::End {
                break;
            }
            if depth == 0 && tokens[index].0.is_word("macro") {
                pending_macro_body = true;
            }
            if pending_macro_body && tokens[index].0 == Token::Symbol('{') {
                macro_body_depth = Some(depth + 1);
                pending_macro_body = false;
            }
            if depth == 0
                && matches!(&tokens[index].0, Token::Word(word) if word == "pub" || word == "priv")
                && tokens
                    .get(index + 1)
                    .is_some_and(|token| matches!(&token.0, Token::Word(word) if matches!(word.as_str(), "fun" | "const" | "class" | "record" | "enum")))
            {
                index += 1;
                continue;
            }
            let position = tokens[index].1;
            if let Token::Word(first) = &tokens[index].0 {
                let mut path_parts = vec![first.clone()];
                let mut cursor = index + 1;
                while matches!(tokens.get(cursor), Some((Token::Symbol('/'), _)))
                    && matches!(tokens.get(cursor + 1), Some((Token::Word(_), _)))
                {
                    if let Token::Word(part) = &tokens[cursor + 1].0 {
                        path_parts.push(part.clone());
                    }
                    cursor += 2;
                }
                if matches!(tokens.get(cursor), Some((Token::Symbol(':'), _)))
                    && let Some((Token::Word(name), _)) = tokens.get(cursor + 1)
                    && let Some((canonical, _, public)) =
                        exports.get(&(path_parts.join("/"), name.clone()))
                {
                    if !public && path_parts.join("/") != module.as_str() {
                        let kind = exports
                            .get(&(path_parts.join("/"), name.clone()))
                            .map(|export| export.1.name())
                            .unwrap_or("symbol");
                        return Err(position.error(format!(
                            "{kind} '{name}' is private in module '{}'",
                            path_parts.join("/")
                        )));
                    }
                    combined.push((Token::Word(canonical.clone()), position));
                    index = cursor + 2;
                    continue;
                }
            }
            let mut token = tokens[index].0.clone();
            if let Token::Word(name) = &token
                && imports.contains_key(name)
            {
                let previous = index.checked_sub(1).and_then(|i| tokens.get(i));
                let before_previous = index.checked_sub(2).and_then(|i| tokens.get(i));
                let variable_declaration = previous.is_some_and(|(token, _)| {
                    matches!(token, Token::Word(word) if word == "var" || word == "variable" || word == "let")
                }) || (previous.is_some_and(|(token, _)| {
                    matches!(token, Token::Word(word) if matches!(word.as_str(), "ch" | "changeable" | "static" | "stc"))
                }) && before_previous.is_some_and(|(token, _)| {
                    matches!(token, Token::Word(word) if word == "var" || word == "variable" || word == "let")
                }));
                if variable_declaration && macro_body_depth.is_none() {
                    return Err(position.error(format!(
                        "variable '{name}' conflicts with an imported symbol"
                    )));
                }
            }
            if let Token::Word(name) = &token
                && !macro_locals[index]
                && (index == 0 || tokens[index - 1].0 != Token::Symbol('$'))
                && let Some((canonical, kind, _)) = local.get(name).or_else(|| imports.get(name))
            {
                let declaration = depth == 0
                    && index > 0
                    && matches!(&tokens[index - 1].0, Token::Word(word) if matches!(word.as_str(), "fun" | "const" | "enum" | "class" | "record" | "define" | "trait"));
                let next = tokens.get(index + 1).map(|value| &value.0);
                let previous = index
                    .checked_sub(1)
                    .and_then(|i| tokens.get(i))
                    .map(|value| &value.0);
                let reference = match kind {
                    ExportKind::Constant => {
                        !matches!(previous, Some(Token::Symbol('.')))
                            && !matches!(previous, Some(Token::Word(word)) if matches!(word.as_str(), "let" | "var" | "variable"))
                            && !matches!(next, Some(Token::Symbol(':')))
                    }
                    ExportKind::Function => {
                        !matches!(previous, Some(Token::Symbol('.')))
                            && (matches!(next, Some(Token::Symbol('(') | Token::Symbol('<')))
                                || (matches!(next, Some(Token::Symbol(')')))
                                    && index >= 2
                                    && tokens[index - 2].0.is_word("$async_spawn")))
                    }
                    ExportKind::Enum => {
                        matches!(next, Some(Token::Symbol('.')))
                            || matches!(previous, Some(Token::Symbol(':') | Token::Symbol('[')))
                            || matches!(previous, Some(Token::Word(word)) if word == "as")
                    }
                    ExportKind::Class => {
                        matches!(next, Some(Token::Symbol('(') | Token::Symbol('<')))
                            || matches!(previous, Some(Token::Symbol(':') | Token::Symbol('[')))
                            || matches!(previous, Some(Token::Word(word)) if word == "as")
                    }
                    ExportKind::TypeAlias => {
                        matches!(
                            previous,
                            Some(Token::Symbol(':') | Token::Symbol('[') | Token::Symbol('='))
                        ) || (matches!(previous, Some(Token::Symbol('(')))
                            && index >= 2
                            && tokens[index - 2].0.is_word("as"))
                            || matches!(previous, Some(Token::Word(word)) if word == "as")
                    }
                    ExportKind::Trait => {
                        matches!(previous, Some(Token::Word(word)) if word == "implements")
                            || matches!(
                                previous,
                                Some(Token::Symbol(':') | Token::Symbol('[') | Token::Symbol('+'))
                            )
                            || (matches!(previous, Some(Token::Symbol(',')))
                                && tokens[..index]
                                    .iter()
                                    .rev()
                                    .take_while(|(token, _)| {
                                        !matches!(token, Token::Symbol('{') | Token::Symbol(';'))
                                    })
                                    .any(|(token, _)| token.is_word("implements")))
                    }
                };
                if declaration || reference {
                    token = Token::Word(canonical.clone());
                }
            }
            match token {
                Token::Symbol('{') => depth += 1,
                Token::Symbol('}') => {
                    if macro_body_depth == Some(depth) {
                        macro_body_depth = None;
                    }
                    depth -= 1;
                }
                _ => (),
            }
            combined.push((token, position));
            index += 1;
        }
    }
    combined.push((
        Token::End,
        Position {
            span: Default::default(),
            module: 0,
            line: 1,
            column: 1,
            syntax_context: 0,
        },
    ));
    parse_tokens(combined, professional, files, report)
}

pub fn parse(source: &str) -> Result<Program, String> {
    parse_tokens(
        super::async_syntax::rewrite(lex(source)?)?,
        false,
        &[(String::new(), source.to_owned())],
        &Default::default(),
    )
}

fn predeclare_class_fields(parser: &mut Parser<'_>) {
    let mut declarations = Vec::new();
    let mut depth = 0usize;
    for index in 0..parser.tokens.len().saturating_sub(2) {
        if depth == 0
            && matches!(&parser.tokens[index].0, Token::Word(kind) if matches!(kind.as_str(), "class" | "record"))
            && let Token::Word(name) = &parser.tokens[index + 1].0
            && parser.tokens[index + 2].0 == Token::Symbol('(')
        {
            let record = parser.tokens[index].0.is_word("record");
            let name = name.clone();
            if !parser.classes.contains_key(&name) {
                let id = parser.classes.len() as u32;
                if record {
                    parser.records.insert(name.clone());
                }
                parser.classes.insert(
                    name.clone(),
                    ClassDefinition {
                        async_class: false,
                        record,
                        id,
                        name: name.clone(),
                        fields: Vec::new(),
                        methods: Vec::new(),
                        traits: Vec::new(),
                    },
                );
            }
            declarations.push((name, record, index + 2));
        }
        match parser.tokens[index].0 {
            Token::Symbol('{') => depth += 1,
            Token::Symbol('}') => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    for (name, record, open) in declarations {
        let mut fields = Vec::new();
        let mut cursor = open + 1;
        let mut valid = true;
        while cursor < parser.tokens.len() && parser.tokens[cursor].0 != Token::Symbol(')') {
            let public = parser.tokens[cursor].0.is_word("pub") || record;
            if parser.tokens[cursor].0.is_word("pub") || parser.tokens[cursor].0.is_word("priv") {
                cursor += 1;
            }
            let optional =
                parser.tokens.get(cursor).map(|token| &token.0) == Some(&Token::Symbol('&'));
            if optional {
                cursor += 1;
            }
            let Some((Token::Word(field), _)) = parser.tokens.get(cursor) else {
                valid = false;
                break;
            };
            let field = field.clone();
            cursor += 1;
            if parser.tokens.get(cursor).map(|token| &token.0) != Some(&Token::Symbol(':')) {
                valid = false;
                break;
            }
            parser.cursor = cursor + 1;
            let Ok(mut ty) = parser.type_name() else {
                valid = false;
                break;
            };
            if optional {
                ty = Type::Optional(ty.id());
            }
            fields.push(ClassField {
                name: field,
                ty,
                public,
            });
            cursor = parser.cursor;
            if parser.tokens.get(cursor).map(|token| &token.0) == Some(&Token::Symbol(',')) {
                cursor += 1;
            } else if parser.tokens.get(cursor).map(|token| &token.0) != Some(&Token::Symbol(')')) {
                valid = false;
                break;
            }
        }
        if valid && let Some(class) = parser.classes.get_mut(&name) {
            class.fields = fields;
        }
    }
    parser.cursor = 0;
}

fn parse_tokens(
    tokens: Vec<(Token, Position)>,
    professional: bool,
    files: &[(String, String)],
    report: &super::diagnostics::DiagnosticReport,
) -> Result<Program, String> {
    let tokens =
        super::closure_syntax::expand(expand_generics(super::macro_syntax::expand(tokens)?)?)?;
    let mut parser = Parser {
        files,
        report,
        professional,
        tokens,
        cursor: 0,
        bindings: HashMap::new(),
        removed_variables: HashSet::new(),
        out_of_scope_variables: HashSet::new(),
        result_name: None,
        types: Vec::new(),
        declarations: Vec::new(),
        enums: HashMap::new(),
        classes: HashMap::new(),
        defined_classes: HashSet::new(),
        callable_result_classes: HashSet::new(),
        extensions: Vec::new(),
        records: HashSet::new(),
        traits: HashMap::new(),
        type_aliases: adamantium_types::prelude_aliases()
            .into_iter()
            .map(|(name, ty)| (name.to_owned(), ty))
            .collect(),
        constants: HashMap::new(),
        constant_stack: Vec::new(),
        loop_depth: 0,
        try_depth: 0,
        lifecycle_hook: None,
        symbol_aliases: HashMap::new(),
        scopes: Vec::new(),
    };
    predeclare_class_fields(&mut parser);
    let mut functions = Vec::new();
    let mut signatures = HashMap::new();
    while parser.peek() != &Token::End {
        parser.reject_import()?;
        let position = parser.position();
        let decorators = parser.decorators()?;
        if decorators.iter().any(|decorator| decorator.excluded) {
            return Err(
                position.error("decorator exclusion is valid only on methods of a decorated class")
            );
        }
        if matches!(parser.peek(), Token::Word(kind) if matches!(kind.as_str(), "trait" | "define" | "enum" | "class" | "record"))
            && let Some((Token::Word(name), _)) = parser.tokens.get(parser.cursor + 1)
            && parser.constants.contains_key(name)
        {
            return Err(position.error(format!("declaration '{name}' conflicts with a constant")));
        }
        if parser.peek().is_word("trait") {
            if !decorators.is_empty() {
                return Err(position.error("traits cannot be decorated"));
            }
            let name = parser.trait_declaration()?;
            if signatures.contains_key(&name) {
                return Err(position.error(format!("'{name}' is already declared as a function")));
            }
            continue;
        }
        if matches!(parser.peek(), Token::Word(word) if word == "pub" || word == "priv") {
            parser.next();
            if !matches!(parser.peek(), Token::Word(word) if matches!(word.as_str(), "fun" | "const" | "class" | "record" | "enum"))
            {
                return Err(position.error(
                    "pub and priv can annotate only functions, constants, classes and enums",
                ));
            }
        }
        if parser.peek().is_word("define") {
            if !decorators.is_empty() {
                return Err(position.error("type aliases cannot be decorated"));
            }
            let name = parser.type_alias_declaration()?;
            if signatures.contains_key(&name) {
                return Err(position.error(format!("'{name}' is already declared as a function")));
            }
            continue;
        }
        if parser.peek().is_word("const") {
            if !decorators.is_empty() {
                return Err(position.error("constants cannot be decorated"));
            }
            if let Some((Token::Word(name), _)) = parser.tokens.get(parser.cursor + 1)
                && (signatures.contains_key(name)
                    || parser.classes.contains_key(name)
                    || parser.enums.contains_key(name)
                    || parser.traits.contains_key(name)
                    || parser.type_aliases.contains_key(name))
            {
                return Err(
                    position.error(format!("constant '{name}' conflicts with a declaration"))
                );
            }
            parser.constant_declaration()?;
            continue;
        }
        if parser.peek().is_word("enum") {
            if !decorators.is_empty() {
                return Err(position.error("enums cannot be decorated"));
            }
            let name = parser.enum_declaration()?;
            if signatures.contains_key(&name) {
                return Err(position.error(format!("'{name}' is already declared as a function")));
            }
            if parser.classes.contains_key(&name) {
                return Err(position.error(format!("'{name}' is already declared as a class")));
            }
            continue;
        }
        if parser.peek().is_word("extension") {
            if !decorators.is_empty() {
                return Err(position.error("extensions cannot be decorated"));
            }
            for method in parser.extension_declaration()? {
                if signatures
                    .insert(
                        method.name.clone(),
                        (
                            method.parameters
                                - method.optional_parameters.iter().filter(|x| **x).count(),
                            method.parameters,
                        ),
                    )
                    .is_some()
                {
                    return Err(position.error(format!(
                        "extension method '{}' conflicts with a function",
                        method.name
                    )));
                }
                functions.push(method);
            }
            continue;
        }
        if parser.peek().is_word("class") || parser.peek().is_word("record") {
            let record = parser.peek().is_word("record");
            if let Some((Token::Word(class_name), _)) = parser.tokens.get(parser.cursor + 1)
                && signatures.contains_key(class_name)
            {
                return Err(
                    position.error(format!("'{class_name}' is already declared as a function"))
                );
            }
            let methods = parser.class_declaration(&decorators, record)?;
            for method in methods {
                if signatures
                    .insert(
                        method.name.clone(),
                        (
                            method.parameters
                                - method.optional_parameters.iter().filter(|x| **x).count(),
                            method.parameters,
                        ),
                    )
                    .is_some()
                {
                    return Err(position.error(format!(
                        "generated method name '{}' conflicts with a function",
                        method.name
                    )));
                }
                functions.push(method);
            }
            continue;
        }
        let function = parser.function(&decorators)?;
        if parser.constants.contains_key(&function.name) {
            return Err(position.error(format!(
                "function '{}' conflicts with a constant",
                function.name
            )));
        }
        if parser.traits.contains_key(&function.name) {
            return Err(position.error(format!(
                "'{}' is already declared as a trait",
                function.name
            )));
        }
        if parser.type_aliases.contains_key(&function.name) {
            return Err(position.error(format!(
                "'{}' is already declared as a type alias",
                function.name
            )));
        }
        if parser.enums.contains_key(&function.name) {
            return Err(position.error(format!(
                "'{}' is already declared as an enum",
                function.name
            )));
        }
        if parser.classes.contains_key(&function.name) {
            return Err(position.error(format!(
                "'{}' is already declared as a class",
                function.name
            )));
        }
        if signatures
            .insert(
                function.name.clone(),
                (
                    function.parameters
                        - function.optional_parameters.iter().filter(|x| **x).count(),
                    function.parameters,
                ),
            )
            .is_some()
        {
            return Err(position.error(format!("function '{}' is already declared", function.name)));
        }
        if function
            .result
            .and_then(|slot| function.types[slot])
            .and_then(|ty| match ty {
                Type::Class(id) => parser.classes.values().find(|class| class.id == id),
                _ => None,
            })
            .is_some_and(|class| class.methods.iter().any(|method| method.name == "call"))
        {
            parser.callable_result_classes.insert(function.name.clone());
        }
        functions.push(function);
    }
    if !signatures.contains_key("main") {
        return Err("1:1: program must declare fun main()".into());
    }
    let enum_traits = parser
        .enums
        .iter()
        .map(|(name, definition)| {
            let Type::Enum(id) = definition.ty else {
                unreachable!()
            };
            (name.clone(), id, definition.traits.clone())
        })
        .collect::<Vec<_>>();
    for (name, id, traits) in enum_traits {
        let mut defaults = std::collections::BTreeMap::new();
        for trait_name in &traits {
            for requirement in &parser.traits[trait_name].methods {
                if let Some(start) = requirement.default_start
                    && !parser.extensions.iter().any(|(target, method)| {
                        *target == Type::Enum(id) && method.name == requirement.name
                    })
                    && defaults
                        .insert(requirement.name.clone(), start)
                        .is_some_and(|previous| previous != start)
                {
                    return Err(format!(
                        "ambiguous default for '{}'; define an enum extension method",
                        requirement.name
                    ));
                }
            }
        }
        let resume = parser.cursor;
        for (method_name, start) in defaults {
            parser.cursor = start;
            let function = parser.function_owned(Some((name.clone(), id)), &[])?;
            if signatures
                .insert(
                    function.name.clone(),
                    (function.parameters, function.parameters),
                )
                .is_some()
            {
                return Err(format!(
                    "generated enum method '{}' conflicts with a function",
                    function.name
                ));
            }
            parser.extensions.push((
                Type::Enum(id),
                ClassMethod {
                    listener: false,
                    name: method_name,
                    function: function.name.clone(),
                    public: true,
                },
            ));
            functions.push(function);
        }
        parser.cursor = resume;
        for trait_name in &traits {
            for requirement in &parser.traits[trait_name].methods {
                let method = parser
                    .extensions
                    .iter()
                    .find(|(target, method)| {
                        *target == Type::Enum(id) && method.name == requirement.name
                    })
                    .map(|(_, method)| method)
                    .ok_or_else(|| {
                        format!(
                            "enum '{name}' implements '{trait_name}' but is missing method '{}'",
                            requirement.name
                        )
                    })?;
                if !method.public {
                    return Err(format!(
                        "trait method '{}.{}' must be public",
                        trait_name, requirement.name
                    ));
                }
                let function = functions
                    .iter()
                    .find(|function| function.name == method.function)
                    .expect("registered enum extension function");
                let parameters = function.types[1..function.parameters]
                    .iter()
                    .map(|ty| ty.expect("checked method parameter type"))
                    .collect::<Vec<_>>();
                let result = function
                    .result
                    .map(|slot| function.types[slot].expect("checked result type"))
                    .unwrap_or(Type::None);
                if parameters != requirement.parameters || result != requirement.result {
                    return Err(format!(
                        "method '{}.{}' does not match the required signature",
                        trait_name, requirement.name
                    ));
                }
            }
        }
    }
    fn validate_statement(
        statement: &Statement,
        signatures: &HashMap<String, (usize, usize)>,
    ) -> Result<(), String> {
        match statement {
            Statement::Assign(_, expr) | Statement::Print(expr, _) => {
                validate_expr(expr, signatures)?
            }
            Statement::Noop(Some(function)) => {
                if !signatures.contains_key(function) {
                    return Err(format!("function '{function}' is not declared"));
                }
            }
            Statement::Disconnect(_, _, _) | Statement::Noop(None) => (),
            Statement::Clamp(_, low, high) => {
                validate_expr(low, signatures)?;
                validate_expr(high, signatures)?;
            }
            Statement::Call(call) => validate_call(call, signatures)?,
            Statement::SetField(object, _, value) => {
                validate_expr(object, signatures)?;
                validate_expr(value, signatures)?;
            }
            Statement::MethodCall(expr) => validate_expr(expr, signatures)?,
            Statement::Message(expr, _, _) => validate_expr(expr, signatures)?,
            Statement::Assert(value, message, _) => {
                validate_expr(value, signatures)?;
                if let Some(message) = message {
                    validate_expr(message, signatures)?;
                }
            }
            Statement::If(condition, yes, no) => {
                validate_expr(condition, signatures)?;
                for statement in yes.iter().chain(no) {
                    validate_statement(statement, signatures)?;
                }
            }
            Statement::While(condition, body) | Statement::Until(condition, body) => {
                validate_expr(condition, signatures)?;
                for statement in body {
                    validate_statement(statement, signatures)?;
                }
            }
            Statement::Loop(body) => {
                for statement in body {
                    validate_statement(statement, signatures)?;
                }
            }
            Statement::For(_, start, end, body, _) => {
                validate_expr(start, signatures)?;
                validate_expr(end, signatures)?;
                for statement in body {
                    validate_statement(statement, signatures)?;
                }
            }
            Statement::ForEach(_, collection, body) => {
                validate_expr(collection, signatures)?;
                for statement in body {
                    validate_statement(statement, signatures)?;
                }
            }
            Statement::Match(value, arms, fallback) => {
                validate_expr(value, signatures)?;
                for (pattern, body) in arms {
                    validate_expr(&pattern.value, signatures)?;
                    for (_, test) in &pattern.payload_tests {
                        validate_expr(test, signatures)?;
                    }
                    for (_, nested) in &pattern.nested_patterns {
                        validate_expr(nested, signatures)?;
                    }
                    if let Some(guard) = &pattern.guard {
                        validate_expr(guard, signatures)?;
                    }
                    for statement in body {
                        validate_statement(statement, signatures)?;
                    }
                }
                if let Some(body) = fallback {
                    for statement in body {
                        validate_statement(statement, signatures)?;
                    }
                }
            }
            _ => (),
        }
        Ok(())
    }
    for function in &functions {
        for statement in function
            .statements
            .iter()
            .chain(function.postconditions.iter().map(|(check, _)| check))
        {
            validate_statement(statement, &signatures)?;
        }
    }
    parser.bindings.clear();
    let mut constant_names = parser.constants.keys().cloned().collect::<Vec<_>>();
    constant_names.sort();
    let constants = constant_names
        .iter()
        .map(|name| {
            let definition = &parser.constants[name];
            let ty = definition.ty;
            let position = definition.value[0].1;
            parser
                .constant_expression(name, position)
                .map(|value| (ty, value))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut classes = parser.classes.into_values().collect::<Vec<_>>();
    classes.sort_by_key(|class| class.id);
    let mut enums = parser.enums.into_values().collect::<Vec<_>>();
    enums.sort_by_key(|definition| match definition.ty {
        Type::Enum(id) => id,
        _ => unreachable!(),
    });
    let enum_payloads = enums
        .iter()
        .map(|definition| definition.payloads.clone())
        .collect();
    let enum_variants = enums
        .into_iter()
        .map(|definition| {
            let mut variants = definition.variants.into_iter().collect::<Vec<_>>();
            variants.sort_by_key(|(_, value)| *value);
            variants.into_iter().map(|(name, _)| name).collect()
        })
        .collect();
    Ok(Program {
        constants,
        extensions: parser.extensions,
        functions,
        classes,
        enum_variants,
        enum_payloads,
    })
}
fn validate_expr(expr: &Expr, signatures: &HashMap<String, (usize, usize)>) -> Result<(), String> {
    match expr {
        Expr::Spanned(value, _) | Expr::Comptime(value) | Expr::NamedArgument(_, value) => {
            validate_expr(value, signatures)
        }
        Expr::Call(call) => validate_call(call, signatures),
        Expr::Block(_, value, _) => validate_expr(value, signatures),
        Expr::Switch(subject, arms, fallback) => {
            validate_expr(subject, signatures)?;
            for (pattern, result) in arms {
                validate_expr(&pattern.value, signatures)?;
                if let Some(guard) = &pattern.guard {
                    validate_expr(guard, signatures)?;
                }
                validate_expr(result, signatures)?;
            }
            if let Some(fallback) = fallback {
                validate_expr(fallback, signatures)?;
            }
            Ok(())
        }
        Expr::Binary(_, left, right)
        | Expr::Compare(_, left, right)
        | Expr::Logical(_, left, right) => {
            validate_expr(left, signatures)?;
            validate_expr(right, signatures)
        }
        Expr::Negate(expr)
        | Expr::Positive(expr)
        | Expr::Not(expr)
        | Expr::Present(expr)
        | Expr::Annotated(expr, _)
        | Expr::Cast(expr, _, _) => validate_expr(expr, signatures),
        Expr::Construct(_, fields) | Expr::EnumPayload(_, _, fields) => {
            for (_, value) in fields {
                validate_expr(value, signatures)?;
            }
            Ok(())
        }
        Expr::Field(object, _, _) => validate_expr(object, signatures),
        Expr::MethodCall(object, _, arguments, _) => {
            validate_expr(object, signatures)?;
            for argument in arguments {
                validate_expr(argument, signatures)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}
fn validate_call(call: &Call, signatures: &HashMap<String, (usize, usize)>) -> Result<(), String> {
    if call.name.starts_with("$async_") {
        for argument in &call.arguments {
            validate_expr(argument, signatures)?;
        }
        return Ok(());
    }
    let random = adamantium_types::random::builtin(&call.name)
        .map(|(op, n)| if op == 1100 { (0, 2) } else { (n, n) });
    let builtin = random
        .or_else(|| (call.name == "input").then_some((0, 1)))
        .or_else(|| {
            adamantium_types::collections::CollectionOperation::builtin(&call.name)
                .map(|op| (op.arguments(), op.arguments()))
        });
    let (required, total) = builtin
        .as_ref()
        .or_else(|| signatures.get(&call.name))
        .ok_or_else(|| {
            call.position
                .error(format!("function '{}' is not declared", call.name))
        })?;
    if call.name == "main" {
        return Err(call.position.error("main cannot be called as a function"));
    }
    if call.arguments.len() < *required || call.arguments.len() > *total {
        let expected = if required == total {
            required.to_string()
        } else {
            format!("{required}..={total}")
        };
        return Err(call.position.error(format!(
            "function '{}' expects {expected} arguments, found {}",
            call.name,
            call.arguments.len()
        )));
    }
    for argument in &call.arguments {
        validate_expr(argument, signatures)?;
    }
    Ok(())
}
