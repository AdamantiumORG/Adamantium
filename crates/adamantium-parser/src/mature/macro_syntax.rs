use super::tokens::{PositionedToken, Token};
use std::collections::{HashMap, HashSet};

struct Definition {
    parameters: Vec<String>,
    body: Vec<PositionedToken>,
}

pub(super) const DEFINITION_FUNCTION_PREFIX: &str = "@adamantium_macro_definition_function_";

pub(super) fn definition_types(tokens: &[PositionedToken]) -> HashSet<String> {
    let mut names = HashSet::new();
    let mut depth = 0usize;
    for (index, (token, _)) in tokens.iter().enumerate() {
        if depth == 0
            && matches!(token, Token::Word(keyword) if matches!(keyword.as_str(), "class" | "record" | "enum" | "define"))
            && let Some((Token::Word(name), _)) = tokens.get(index + 1)
        {
            names.insert(name.clone());
        }
        match token {
            Token::Symbol('{') => depth += 1,
            Token::Symbol('}') => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    names
}

fn definition_function_call(
    body: &[PositionedToken],
    index: usize,
    name: &str,
    types: &HashSet<String>,
) -> bool {
    body.get(index + 1).map(|token| &token.0) == Some(&Token::Symbol('('))
        && (index == 0 || body[index - 1].0 != Token::Symbol('.'))
        && (index == 0 || !body[index - 1].0.is_word("fun"))
        && name.chars().next().is_some_and(char::is_lowercase)
        && !types.contains(name)
        && !matches!(
            name,
            "if" | "while"
                | "until"
                | "for"
                | "switch"
                | "match"
                | "assert"
                | "panic"
                | "warn"
                | "exit"
                | "return"
                | "print"
                | "closure"
        )
}

fn close(tokens: &[PositionedToken], open: usize) -> Result<usize, String> {
    let opening = match tokens.get(open).map(|token| &token.0) {
        Some(Token::Symbol(value @ ('(' | '[' | '{'))) => *value,
        _ => return Err(tokens[open].1.error("expected an opening delimiter")),
    };
    let expected = match opening {
        '(' => ')',
        '[' => ']',
        _ => '}',
    };
    let mut stack = Vec::new();
    for (index, (token, position)) in tokens.iter().enumerate().skip(open) {
        match token {
            Token::Symbol(value @ ('(' | '[' | '{')) => stack.push(*value),
            Token::Symbol(value @ (')' | ']' | '}')) => {
                let Some(left) = stack.pop() else {
                    return Err(position.error("unmatched macro delimiter"));
                };
                if !matches!((left, value), ('(', ')') | ('[', ']') | ('{', '}')) {
                    return Err(position.error("mismatched macro delimiter"));
                }
                if stack.is_empty() {
                    if *value != expected {
                        return Err(position.error("mismatched macro delimiter"));
                    }
                    return Ok(index);
                }
            }
            _ => {}
        }
    }
    Err(tokens[open]
        .1
        .error(format!("expected '{expected}' before end of file")))
}

fn parameters(tokens: &[PositionedToken]) -> Result<Vec<String>, String> {
    let mut names = Vec::new();
    let mut index = 0;
    while index < tokens.len() {
        if tokens[index].0 != Token::Symbol('$') {
            return Err(tokens[index]
                .1
                .error("macro parameters must start with '$'"));
        }
        let Some((Token::Word(name), position)) = tokens.get(index + 1) else {
            return Err(tokens[index].1.error("expected macro parameter name"));
        };
        if names.contains(name) {
            return Err(position.error(format!("macro parameter '{name}' is listed twice")));
        }
        names.push(name.clone());
        index += 2;
        if index < tokens.len() {
            if tokens[index].0 != Token::Symbol(',') {
                return Err(tokens[index]
                    .1
                    .error("expected ',' between macro parameters"));
            }
            index += 1;
            if index == tokens.len() {
                return Err(tokens[index - 1]
                    .1
                    .error("trailing comma in macro parameters"));
            }
        }
    }
    Ok(names)
}

fn collect(
    tokens: Vec<PositionedToken>,
) -> Result<(Vec<PositionedToken>, HashMap<String, Definition>), String> {
    let mut output = Vec::new();
    let mut definitions = HashMap::new();
    let mut depth = 0usize;
    let mut index = 0;
    while index < tokens.len() {
        if depth == 0 && tokens[index].0.is_word("macro") {
            let position = tokens[index].1;
            let Some((Token::Word(name), _)) = tokens.get(index + 1) else {
                return Err(position.error("macro requires a name"));
            };
            let name = name.clone();
            if tokens.get(index + 2).map(|token| &token.0) != Some(&Token::Symbol('(')) {
                return Err(position.error("macro requires a parameter list"));
            }
            let params_end = close(&tokens, index + 2)?;
            let parameters = parameters(&tokens[index + 3..params_end])?;
            let body_start = params_end + 1;
            if tokens.get(body_start).map(|token| &token.0) != Some(&Token::Symbol('{')) {
                return Err(position.error("macro requires a body"));
            }
            let body_end = close(&tokens, body_start)?;
            if definitions
                .insert(
                    name.clone(),
                    Definition {
                        parameters,
                        body: tokens[body_start + 1..body_end].to_vec(),
                    },
                )
                .is_some()
            {
                return Err(position.error(format!("macro '{name}' is defined twice")));
            }
            index = body_end + 1;
            continue;
        }
        match tokens[index].0 {
            Token::Symbol('{') => depth += 1,
            Token::Symbol('}') => depth = depth.saturating_sub(1),
            _ => {}
        }
        output.push(tokens[index].clone());
        index += 1;
    }
    Ok((output, definitions))
}

fn arguments(tokens: &[PositionedToken]) -> Result<Vec<Vec<PositionedToken>>, String> {
    if tokens.is_empty() {
        return Ok(Vec::new());
    }
    let mut args = vec![Vec::new()];
    let mut stack = Vec::new();
    for (token, position) in tokens {
        match token {
            Token::Symbol(value @ ('(' | '[' | '{')) => stack.push(*value),
            Token::Symbol(value @ (')' | ']' | '}')) => {
                let Some(left) = stack.pop() else {
                    return Err(position.error("unmatched macro argument delimiter"));
                };
                if !matches!((left, value), ('(', ')') | ('[', ']') | ('{', '}')) {
                    return Err(position.error("mismatched macro argument delimiter"));
                }
            }
            Token::Symbol(',') if stack.is_empty() => {
                if args.last().is_some_and(Vec::is_empty) {
                    return Err(position.error("macro argument is empty"));
                }
                args.push(Vec::new());
                continue;
            }
            _ => {}
        }
        args.last_mut().unwrap().push((token.clone(), *position));
    }
    if args.last().is_some_and(Vec::is_empty) {
        return Err(tokens.last().unwrap().1.error("macro argument is empty"));
    }
    Ok(args)
}

fn in_type_annotation(body: &[PositionedToken], index: usize) -> bool {
    for (token, _) in body[..index].iter().rev() {
        match token {
            Token::Symbol(':') => return true,
            Token::Word(word) if word == "as" => return true,
            Token::Symbol('=' | ';' | '{' | '}' | '+' | '-' | '*' | '/' | '%' | '^') => {
                return false;
            }
            _ => {}
        }
    }
    false
}

fn local_renames(
    body: &[PositionedToken],
    expansion: usize,
    types: &HashSet<String>,
) -> Vec<Option<String>> {
    let mut closure_bindings = HashMap::<usize, HashMap<String, String>>::new();
    let mut generated_types = HashSet::new();
    let mut openings = vec![usize::MAX];
    for (index, (token, _)) in body.iter().enumerate() {
        if token.is_word("closure")
            && let Some((Token::Word(name), _)) = body.get(index + 1)
            && body.get(index + 2).map(|token| &token.0) == Some(&Token::Symbol('['))
        {
            generated_types.insert(name.clone());
            closure_bindings
                .entry(*openings.last().unwrap())
                .or_default()
                .insert(
                    name.clone(),
                    format!("@macro_{expansion}_{}_{name}", index + 1),
                );
        }
        match token {
            Token::Symbol('{') => openings.push(index),
            Token::Symbol('}') if openings.len() > 1 => {
                openings.pop();
            }
            _ => {}
        }
    }
    let mut scopes = vec![closure_bindings.remove(&usize::MAX).unwrap_or_default()];
    let mut pending = HashMap::<usize, HashMap<String, String>>::new();
    let mut names = vec![None; body.len()];
    for (index, (token, _)) in body.iter().enumerate() {
        let parameters_open = if token.is_word("fun")
            && body.get(index + 2).map(|token| &token.0) == Some(&Token::Symbol('('))
        {
            Some(index + 2)
        } else if token.is_word("closure")
            && body.get(index + 2).map(|token| &token.0) == Some(&Token::Symbol('['))
            && let Ok(captures_end) = close(body, index + 2)
            && body.get(captures_end + 1).map(|token| &token.0) == Some(&Token::Symbol('('))
        {
            Some(captures_end + 1)
        } else {
            None
        };
        if let Some(parameters_open) = parameters_open
            && let Ok(close) = close(body, parameters_open)
            && let Some(open_body) =
                (close + 1..body.len()).find(|cursor| body[*cursor].0 == Token::Symbol('{'))
        {
            let mut bindings = HashMap::new();
            for parameter in parameters_open + 1..close.saturating_sub(1) {
                if let Token::Word(name) = &body[parameter].0
                    && body[parameter + 1].0 == Token::Symbol(':')
                {
                    let generated = format!("@macro_{expansion}_{parameter}_{name}");
                    names[parameter] = Some(generated.clone());
                    bindings.insert(name.clone(), generated);
                }
            }
            if let Some((Token::Word(name), _)) = body.get(close + 1)
                && body.get(close + 2).map(|token| &token.0) == Some(&Token::Symbol(':'))
            {
                let generated = format!("@macro_{expansion}_{}_{name}", close + 1);
                names[close + 1] = Some(generated.clone());
                bindings.insert(name.clone(), generated);
            }
            pending.insert(open_body, bindings);
        }
        if matches!(token, Token::Word(keyword) if matches!(keyword.as_str(), "let" | "var" | "variable"))
        {
            let mut next = index + 1;
            if matches!(body.get(next).map(|token| &token.0), Some(Token::Word(modifier)) if matches!(modifier.as_str(), "static" | "stc" | "ch" | "changeable"))
            {
                next += 1;
            }
            if let Some((Token::Word(name), _)) = body.get(next) {
                scopes
                    .last_mut()
                    .unwrap()
                    .insert(name.clone(), format!("@macro_{expansion}_{next}_{name}"));
            }
        }
        if let Token::Word(name) = token
            && (index == 0 || body[index - 1].0 != Token::Symbol('.'))
            && !(types.contains(name)
                && !generated_types.contains(name)
                && (body.get(index + 1).map(|token| &token.0) == Some(&Token::Symbol('('))
                    || in_type_annotation(body, index)))
            && !(body.get(index + 1).map(|token| &token.0) == Some(&Token::Symbol('='))
                && index > 0
                && matches!(body[index - 1].0, Token::Symbol('(' | ',')))
            && names[index].is_none()
        {
            names[index] = scopes
                .iter()
                .rev()
                .find_map(|scope| scope.get(name).cloned());
        }
        match token {
            Token::Symbol('{') => {
                let mut bindings = closure_bindings.remove(&index).unwrap_or_default();
                bindings.extend(pending.remove(&index).unwrap_or_default());
                scopes.push(bindings);
            }
            Token::Symbol('}') if scopes.len() > 1 => {
                scopes.pop();
            }
            _ => {}
        }
    }
    names
}

pub(super) fn definition_local_references(
    tokens: &[PositionedToken],
    types: &HashSet<String>,
) -> Vec<bool> {
    let mut local = vec![false; tokens.len()];
    let mut depth = 0usize;
    let mut index = 0;
    while index < tokens.len() {
        if depth == 0
            && tokens[index].0.is_word("macro")
            && tokens.get(index + 2).map(|token| &token.0) == Some(&Token::Symbol('('))
            && let Ok(parameters_end) = close(tokens, index + 2)
            && tokens.get(parameters_end + 1).map(|token| &token.0) == Some(&Token::Symbol('{'))
            && let Ok(body_end) = close(tokens, parameters_end + 1)
        {
            let body_start = parameters_end + 2;
            for (offset, rename) in local_renames(&tokens[body_start..body_end], 0, types)
                .iter()
                .enumerate()
            {
                local[body_start + offset] = rename.is_some();
            }
            index = body_end + 1;
            continue;
        }
        match tokens[index].0 {
            Token::Symbol('{') => depth += 1,
            Token::Symbol('}') => depth = depth.saturating_sub(1),
            _ => {}
        }
        index += 1;
    }
    local
}

pub(super) fn expand(tokens: Vec<PositionedToken>) -> Result<Vec<PositionedToken>, String> {
    let (mut tokens, definitions) = collect(tokens)?;
    let types = definition_types(&tokens);
    for expansion in 0..256 {
        let Some(index) = tokens.windows(3).position(|window| {
            matches!(&window[0].0, Token::Word(_))
                && window[1].0 == Token::Symbol('!')
                && window[2].0 == Token::Symbol('(')
        }) else {
            return Ok(tokens);
        };
        let position = tokens[index].1;
        let Token::Word(name) = &tokens[index].0 else {
            unreachable!()
        };
        let definition = definitions
            .get(name)
            .ok_or_else(|| position.error(format!("macro '{name}' is not defined")))?;
        let end = close(&tokens, index + 2)?;
        let arguments = arguments(&tokens[index + 3..end])?;
        if arguments.len() != definition.parameters.len() {
            return Err(position.error(format!(
                "macro '{name}' expects {} arguments, found {}",
                definition.parameters.len(),
                arguments.len()
            )));
        }
        let values = definition
            .parameters
            .iter()
            .zip(arguments)
            .collect::<HashMap<_, _>>();
        let body_types = definition_types(&definition.body);
        let locals = local_renames(
            &definition.body,
            expansion,
            &types.union(&body_types).cloned().collect(),
        );
        let mut replacement = Vec::new();
        let mut cursor = 0;
        while cursor < definition.body.len() {
            if definition.body[cursor].0 == Token::Symbol('$') {
                let Some((Token::Word(parameter), _)) = definition.body.get(cursor + 1) else {
                    return Err(definition.body[cursor]
                        .1
                        .error("expected macro parameter after '$'"));
                };
                let value = values.get(parameter).ok_or_else(|| {
                    definition.body[cursor]
                        .1
                        .error(format!("macro has no parameter '{parameter}'"))
                })?;
                replacement.extend(value.iter().cloned());
                cursor += 2;
                continue;
            }
            let mut token = definition.body[cursor].0.clone();
            if let Some(local) = &locals[cursor] {
                token = Token::Word(local.clone());
            } else if let Token::Word(name) = &token
                && !body_types.contains(name)
                && definition_function_call(&definition.body, cursor, name, &types)
            {
                token = Token::Word(format!("{DEFINITION_FUNCTION_PREFIX}{name}"));
            }
            let mut generated_position = position;
            generated_position.syntax_context =
                ((position.module as u64) << 32) | (expansion as u64 + 1);
            replacement.push((token, generated_position));
            cursor += 1;
        }
        tokens.splice(index..=end, replacement);
        if tokens.len() > 200_000 {
            return Err(position.error("macro expansion exceeds the token limit"));
        }
    }
    Err(tokens[0].1.error("macro expansion exceeds 256 invocations"))
}
