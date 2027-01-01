use super::{
    diagnostics::Position,
    tokens::{PositionedToken, Token},
};

fn closing(
    tokens: &[PositionedToken],
    open: usize,
    left: char,
    right: char,
) -> Result<usize, String> {
    let mut depth = 0usize;
    for (index, (token, _)) in tokens.iter().enumerate().skip(open) {
        match token {
            Token::Symbol(value) if *value == left => depth += 1,
            Token::Symbol(value) if *value == right => {
                depth -= 1;
                if depth == 0 {
                    return Ok(index);
                }
            }
            _ => {}
        }
    }
    Err(tokens[open]
        .1
        .error(format!("expected '{right}' before end of file")))
}

fn put(output: &mut Vec<PositionedToken>, token: Token, position: Position) {
    output.push((token, position));
}

fn word(output: &mut Vec<PositionedToken>, value: &str, position: Position) {
    put(output, Token::Word(value.to_owned()), position);
}

fn symbol(output: &mut Vec<PositionedToken>, value: char, position: Position) {
    put(output, Token::Symbol(value), position);
}

struct Capture {
    name: String,
    borrowed: bool,
    ty: Vec<PositionedToken>,
    position: Position,
}

type TypeScopes = Vec<std::collections::HashMap<String, Vec<PositionedToken>>>;

fn type_word(name: &str, position: Position) -> Vec<PositionedToken> {
    vec![(Token::Word(name.to_owned()), position)]
}

fn enum_type(tokens: &[PositionedToken], name: &str) -> bool {
    tokens
        .windows(2)
        .any(|pair| pair[0].0.is_word("enum") && pair[1].0 == Token::Word(name.to_owned()))
}

fn same_type(left: &[PositionedToken], right: &[PositionedToken]) -> bool {
    left.iter()
        .map(|token| &token.0)
        .eq(right.iter().map(|token| &token.0))
}

fn type_field(
    tokens: &[PositionedToken],
    owner: &str,
    field: &str,
) -> Option<Vec<PositionedToken>> {
    let declaration = tokens.windows(3).position(|part| {
        matches!(&part[0].0, Token::Word(kind) if matches!(kind.as_str(), "record" | "class"))
            && part[1].0 == Token::Word(owner.to_owned())
            && part[2].0 == Token::Symbol('(')
    })?;
    let end = closing(tokens, declaration + 2, '(', ')').ok()?;
    for index in declaration + 3..end.saturating_sub(1) {
        if tokens[index].0 == Token::Word(field.to_owned())
            && tokens[index + 1].0 == Token::Symbol(':')
        {
            let start = index + 2;
            let mut cursor = start;
            let mut depth = 0usize;
            while cursor < end {
                match tokens[cursor].0 {
                    Token::Symbol('[' | '<') => depth += 1,
                    Token::Symbol(']' | '>') => depth = depth.saturating_sub(1),
                    Token::Symbol(',') if depth == 0 => break,
                    _ => {}
                }
                cursor += 1;
            }
            return (start < cursor).then(|| tokens[start..cursor].to_vec());
        }
    }
    None
}

fn enum_field(
    tokens: &[PositionedToken],
    owner: &str,
    variant: &str,
    field: &str,
) -> Option<Vec<PositionedToken>> {
    let declaration = tokens
        .windows(2)
        .position(|part| part[0].0.is_word("enum") && part[1].0 == Token::Word(owner.to_owned()))?;
    let body =
        (declaration + 2..tokens.len()).find(|cursor| tokens[*cursor].0 == Token::Symbol('{'))?;
    let end = closing(tokens, body, '{', '}').ok()?;
    for index in body + 1..end.saturating_sub(1) {
        if tokens[index].0 != Token::Word(variant.to_owned())
            || tokens[index + 1].0 != Token::Symbol('(')
        {
            continue;
        }
        let close = closing(tokens, index + 1, '(', ')').ok()?;
        for field_index in index + 2..close.saturating_sub(1) {
            if tokens[field_index].0 == Token::Word(field.to_owned())
                && tokens[field_index + 1].0 == Token::Symbol(':')
            {
                let start = field_index + 2;
                let mut cursor = start;
                let mut depth = 0usize;
                while cursor < close {
                    match tokens[cursor].0 {
                        Token::Symbol('[' | '<') => depth += 1,
                        Token::Symbol(']' | '>') => depth = depth.saturating_sub(1),
                        Token::Symbol(',') if depth == 0 => break,
                        _ => {}
                    }
                    cursor += 1;
                }
                return (start < cursor).then(|| tokens[start..cursor].to_vec());
            }
        }
    }
    None
}

fn split_statement(tokens: &[PositionedToken], start: usize) -> Option<usize> {
    let mut stack = Vec::new();
    for (index, (token, _)) in tokens.iter().enumerate().skip(start) {
        match token {
            Token::Symbol(value @ ('(' | '[' | '{')) => stack.push(*value),
            Token::Symbol(')' | ']' | '}') => {
                stack.pop();
            }
            Token::Symbol(';') if stack.is_empty() => return Some(index),
            _ => {}
        }
    }
    None
}

fn pattern_bindings(
    all: &[PositionedToken],
    pattern: &[PositionedToken],
    subject: &[PositionedToken],
    bindings: &mut std::collections::HashMap<String, Vec<PositionedToken>>,
) {
    if let [(Token::Word(name), _)] = pattern {
        if !matches!(name.as_str(), "_" | "true" | "false") {
            bindings.insert(name.clone(), subject.to_vec());
        }
        return;
    }
    let Some((Token::Word(owner), _)) = pattern.first() else {
        return;
    };
    let (variant, open) = if pattern.get(1).map(|token| &token.0) == Some(&Token::Symbol('.')) {
        let Some((Token::Word(variant), _)) = pattern.get(2) else {
            return;
        };
        (Some(variant.as_str()), 3)
    } else {
        (None, 1)
    };
    if pattern.get(open).map(|token| &token.0) != Some(&Token::Symbol('(')) {
        return;
    }
    let Ok(close) = closing(pattern, open, '(', ')') else {
        return;
    };
    let mut cursor = open + 1;
    while cursor < close {
        let Some((Token::Word(field), _)) = pattern.get(cursor) else {
            return;
        };
        if pattern.get(cursor + 1).map(|token| &token.0) != Some(&Token::Symbol('=')) {
            return;
        }
        let start = cursor + 2;
        let mut end = start;
        let mut depth = 0usize;
        while end < close {
            match pattern[end].0 {
                Token::Symbol('(' | '[' | '{') => depth += 1,
                Token::Symbol(')' | ']' | '}') => depth = depth.saturating_sub(1),
                Token::Symbol(',') if depth == 0 => break,
                _ => {}
            }
            end += 1;
        }
        let ty = if let Some(variant) = variant {
            enum_field(all, owner, variant, field)
        } else {
            type_field(all, owner, field)
        };
        if let Some(ty) = ty {
            pattern_bindings(all, &pattern[start..end], &ty, bindings);
        }
        cursor = end + 1;
    }
}

fn infer_expression(
    all: &[PositionedToken],
    expression: &[PositionedToken],
    scopes: &TypeScopes,
) -> Option<Vec<PositionedToken>> {
    let first = expression.first()?;
    let position = first.1;
    if first.0.is_word("try")
        && expression.get(1).map(|token| &token.0) == Some(&Token::Symbol('{'))
    {
        return Some(vec![
            (Token::Word("Optional".into()), position),
            (Token::Symbol('['), position),
            (Token::Word("String".into()), position),
            (Token::Symbol(']'), position),
        ]);
    }
    if first.0 == Token::Symbol('!') || first.0.is_word("not") {
        infer_expression(all, &expression[1..], scopes)?;
        return Some(type_word("bool", position));
    }
    if matches!(first.0, Token::Symbol('-' | '+')) {
        return infer_expression(all, &expression[1..], scopes);
    }
    if first.0 == Token::Symbol('(')
        && closing(expression, 0, '(', ')').ok()? == expression.len() - 1
    {
        return infer_expression(all, &expression[1..expression.len() - 1], scopes);
    }
    if first.0 == Token::Symbol('{')
        && closing(expression, 0, '{', '}').ok()? == expression.len() - 1
    {
        let body = &expression[1..expression.len() - 1];
        let mut locals = scopes.clone();
        locals.push(std::collections::HashMap::new());
        let mut cursor = 0;
        while let Some(end) = split_statement(body, cursor) {
            if matches!(body.get(cursor).map(|token| &token.0), Some(Token::Word(kind)) if matches!(kind.as_str(), "let" | "var" | "variable"))
                && let Some((Token::Word(name), _)) = body.get(cursor + 1)
                && body.get(cursor + 2).map(|token| &token.0) == Some(&Token::Symbol('='))
            {
                let ty = infer_expression(all, &body[cursor + 3..end], &locals)?;
                locals.last_mut().unwrap().insert(name.clone(), ty);
            }
            cursor = end + 1;
        }
        return infer_expression(all, &body[cursor..], &locals);
    }
    if first.0.is_word("switch") {
        let open = expression
            .iter()
            .enumerate()
            .find(|(index, token)| {
                token.0 == Token::Symbol('{')
                    && closing(expression, *index, '{', '}').ok() == Some(expression.len() - 1)
            })?
            .0;
        let end = closing(expression, open, '{', '}').ok()?;
        if end != expression.len() - 1 {
            return None;
        }
        let subject = infer_expression(all, &expression[1..open], scopes)?;
        let mut cursor = open + 1;
        let mut branch_type: Option<Vec<PositionedToken>> = None;
        while cursor < end {
            let arrow = (cursor..end).find(|index| {
                expression[*index].0 == Token::Symbol('=')
                    && expression.get(index + 1).map(|token| &token.0) == Some(&Token::Symbol('>'))
            })?;
            let result_start = arrow + 2;
            let mut branch_scopes = scopes.clone();
            let mut bindings = std::collections::HashMap::new();
            pattern_bindings(all, &expression[cursor..arrow], &subject, &mut bindings);
            branch_scopes.push(bindings);
            let mut result_end = result_start;
            let mut stack = Vec::new();
            while result_end < end {
                match expression[result_end].0 {
                    Token::Symbol(value @ ('(' | '[' | '{')) => stack.push(value),
                    Token::Symbol(')' | ']' | '}') => {
                        stack.pop();
                    }
                    Token::Symbol(',') if stack.is_empty() => break,
                    _ => {}
                }
                result_end += 1;
            }
            let Some(current) =
                infer_expression(all, &expression[result_start..result_end], &branch_scopes)
            else {
                cursor = result_end + 1;
                continue;
            };
            if branch_type
                .as_ref()
                .is_some_and(|ty| !same_type(ty, &current))
            {
                return None;
            }
            branch_type = Some(current);
            cursor = result_end + 1;
        }
        return branch_type;
    }
    if first.0.is_word("List")
        && expression.get(1).map(|token| &token.0) == Some(&Token::Symbol('['))
    {
        let close = closing(expression, 1, '[', ']').ok()?;
        if expression.get(close + 1).map(|token| &token.0) == Some(&Token::Symbol(':')) {
            return Some(expression[close + 2..].to_vec());
        }
        if close == expression.len() - 1 && close > 2 {
            let mut cursor = 2;
            let mut element_type = None::<Vec<PositionedToken>>;
            while cursor < close {
                let mut end = cursor;
                let mut nested = 0usize;
                while end < close {
                    match expression[end].0 {
                        Token::Symbol('(' | '[' | '{') => nested += 1,
                        Token::Symbol(')' | ']' | '}') => nested = nested.saturating_sub(1),
                        Token::Symbol(',') if nested == 0 => break,
                        _ => {}
                    }
                    end += 1;
                }
                let current = infer_expression(all, &expression[cursor..end], scopes)?;
                if element_type
                    .as_ref()
                    .is_some_and(|ty| !same_type(ty, &current))
                {
                    return None;
                }
                element_type = Some(current);
                cursor = end + 1;
            }
            let mut list = type_word("List", position);
            list.push((Token::Symbol('['), position));
            list.extend(element_type?);
            list.push((Token::Symbol(']'), position));
            return Some(list);
        }
    }
    if first.0 == Token::Symbol('[')
        && closing(expression, 0, '[', ']').ok()? == expression.len() - 1
    {
        let element = infer_expression(all, &expression[1..expression.len() - 1], scopes)?;
        let mut list = type_word("List", position);
        list.push((Token::Symbol('['), position));
        list.extend(element);
        list.push((Token::Symbol(']'), position));
        return Some(list);
    }
    let mut depth = 0usize;
    for (index, (token, _)) in expression.iter().enumerate() {
        match token {
            Token::Symbol('(' | '[' | '{') => depth += 1,
            Token::Symbol(')' | ']' | '}') => depth = depth.saturating_sub(1),
            Token::Symbol('=' | '!' | '<' | '>') if depth == 0 && index > 0 => {
                return Some(type_word("bool", position));
            }
            Token::Word(word) if depth == 0 && matches!(word.as_str(), "and" | "or") => {
                return Some(type_word("bool", position));
            }
            _ => {}
        }
    }
    let mut depth = 0usize;
    for index in 0..expression.len() {
        match expression[index].0 {
            Token::Symbol('(' | '[' | '{') => depth += 1,
            Token::Symbol(')' | ']' | '}') => depth = depth.saturating_sub(1),
            Token::Symbol('+' | '-' | '*' | '/' | '%' | '^')
                if depth == 0 && index > 0 && index + 1 < expression.len() =>
            {
                let right_start = index
                    + if expression[index].0 == Token::Symbol('*')
                        && expression.get(index + 1).map(|token| &token.0)
                            == Some(&Token::Symbol('*'))
                    {
                        2
                    } else {
                        1
                    };
                let left = infer_expression(all, &expression[..index], scopes)?;
                let right = infer_expression(all, &expression[right_start..], scopes)?;
                if same_type(&left, &right) {
                    return Some(left);
                }
                return None;
            }
            _ => {}
        }
    }
    let mut depth = 0usize;
    for (index, (token, _)) in expression.iter().enumerate() {
        match token {
            Token::Symbol('(' | '[' | '{') => depth += 1,
            Token::Symbol(')' | ']' | '}') => depth = depth.saturating_sub(1),
            Token::Word(word)
                if depth == 0
                    && word == "as"
                    && index > 0
                    && expression[index - 1].0 != Token::Symbol('.')
                    && index + 1 < expression.len() =>
            {
                return Some(expression[index + 1..].to_vec());
            }
            _ => {}
        }
    }
    let mut cursor = 1;
    let mut variant = None::<String>;
    let mut enum_constructor = matches!(&first.0, Token::Word(name) if enum_type(all, name))
        && expression.get(1).map(|token| &token.0) == Some(&Token::Symbol('.'));
    let mut ty = match &first.0 {
        Token::Number(number) => {
            if let Some((_, suffix)) = number.split_once('_') {
                type_word(suffix, position)
            } else {
                type_word(if number.contains('.') { "float" } else { "int" }, position)
            }
        }
        Token::String(_) => type_word("String", position),
        Token::Char(_) => type_word("char", position),
        Token::Word(value) if matches!(value.as_str(), "true" | "false") => {
            type_word("bool", position)
        }
        Token::Word(value)
            if expression.get(1).map(|token| &token.0) == Some(&Token::Symbol('(')) =>
        {
            cursor = closing(expression, 1, '(', ')').ok()? + 1;
            if value.chars().next().is_some_and(char::is_uppercase) {
                type_word(value, position)
            } else {
                function_result_type(
                    all,
                    value
                        .strip_prefix(super::macro_syntax::DEFINITION_FUNCTION_PREFIX)
                        .unwrap_or(value),
                )?
            }
        }
        Token::Word(value)
            if enum_type(all, value)
                && expression.get(1).map(|token| &token.0) == Some(&Token::Symbol('.')) =>
        {
            type_word(value, position)
        }
        Token::Word(value) => scopes
            .iter()
            .rev()
            .find_map(|scope| scope.get(value).cloned())
            .filter(|ty| !ty.is_empty())?,
        _ => return None,
    };
    while cursor < expression.len() {
        match expression[cursor].0 {
            Token::Symbol('.') => {
                let Token::Word(field) = &expression.get(cursor + 1)?.0 else {
                    return None;
                };
                let owner = match &ty.first()?.0 {
                    Token::Word(name) => name.as_str(),
                    _ => return None,
                };
                if field == "as"
                    && expression.get(cursor + 2).map(|token| &token.0) == Some(&Token::Symbol('('))
                {
                    let end = closing(expression, cursor + 2, '(', ')').ok()?;
                    ty = expression[cursor + 3..end].to_vec();
                    cursor = end + 1;
                    continue;
                }
                if matches!(field.as_str(), "offset" | "get_offset") {
                    let mut offset = type_word("offset", position);
                    offset.push((Token::Symbol('['), position));
                    offset.extend(ty);
                    offset.push((Token::Symbol(']'), position));
                    ty = offset;
                    cursor += if field == "get_offset" { 4 } else { 2 };
                    continue;
                }
                if matches!(field.as_str(), "by_offset" | "value_by_offset") {
                    if owner != "offset" || ty.get(1)?.0 != Token::Symbol('[') {
                        return None;
                    }
                    ty = ty[2..ty.len() - 1].to_vec();
                    cursor += 2;
                    continue;
                }
                if enum_type(all, owner)
                    && expression.get(cursor + 2).map(|token| &token.0) != Some(&Token::Symbol('('))
                    && variant.is_none()
                {
                    variant = Some(field.clone());
                    cursor += 2;
                    continue;
                }
                if expression.get(cursor + 2).map(|token| &token.0) == Some(&Token::Symbol('(')) {
                    let method = field.as_str();
                    ty = if enum_type(all, owner) && enum_constructor {
                        enum_constructor = false;
                        ty.clone()
                    } else if owner == "String"
                        && matches!(method, "length" | "byte_length" | "grapheme_length")
                    {
                        type_word("int", position)
                    } else {
                        method_result_type(all, owner, method)?
                    };
                    cursor = closing(expression, cursor + 2, '(', ')').ok()? + 1;
                } else {
                    ty = if let Some(active) = variant.take() {
                        enum_field(all, owner, &active, field)?
                    } else {
                        type_field(all, owner, field)?
                    };
                    cursor += 2;
                }
            }
            Token::Symbol('[') => {
                if !ty.first()?.0.is_word("List") || ty.get(1)?.0 != Token::Symbol('[') {
                    return None;
                }
                ty = ty[2..ty.len() - 1].to_vec();
                cursor = closing(expression, cursor, '[', ']').ok()? + 1;
            }
            Token::Symbol('(') => {
                let owner = match &ty.first()?.0 {
                    Token::Word(name) => name.as_str(),
                    _ => return None,
                };
                ty = method_result_type(all, owner, "call")?;
                cursor = closing(expression, cursor, '(', ')').ok()? + 1;
            }
            _ => return None,
        }
    }
    Some(ty)
}

fn function_result_type(tokens: &[PositionedToken], name: &str) -> Option<Vec<PositionedToken>> {
    let mut depth = 0usize;
    for (index, (token, _)) in tokens.iter().enumerate() {
        if depth == 0
            && token.is_word("fun")
            && tokens.get(index + 1).map(|token| &token.0) == Some(&Token::Word(name.to_owned()))
            && tokens.get(index + 2).map(|token| &token.0) == Some(&Token::Symbol('('))
        {
            let close = closing(tokens, index + 2, '(', ')').ok()?;
            if matches!(
                tokens.get(close + 1).map(|token| &token.0),
                Some(Token::Word(_))
            ) && tokens.get(close + 2).map(|token| &token.0) == Some(&Token::Symbol(':'))
            {
                let start = close + 3;
                let end =
                    (start..tokens.len()).find(|cursor| tokens[*cursor].0 == Token::Symbol('{'))?;
                return (start < end).then(|| tokens[start..end].to_vec());
            }
        }
        match token {
            Token::Symbol('{') => depth += 1,
            Token::Symbol('}') => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    None
}

fn method_result_type(
    tokens: &[PositionedToken],
    owner: &str,
    name: &str,
) -> Option<Vec<PositionedToken>> {
    if name == "call" {
        for (index, pair) in tokens.windows(3).enumerate() {
            if pair[0].0.is_word("closure")
                && pair[1].0 == Token::Word(owner.to_owned())
                && pair[2].0 == Token::Symbol('[')
            {
                let capture_end = closing(tokens, index + 2, '[', ']').ok()?;
                let params = capture_end + 1;
                if tokens.get(params).map(|token| &token.0) != Some(&Token::Symbol('(')) {
                    continue;
                }
                let params_end = closing(tokens, params, '(', ')').ok()?;
                if matches!(
                    tokens.get(params_end + 1).map(|token| &token.0),
                    Some(Token::Word(_))
                ) && tokens.get(params_end + 2).map(|token| &token.0)
                    == Some(&Token::Symbol(':'))
                {
                    let start = params_end + 3;
                    let end = (start..tokens.len())
                        .find(|cursor| tokens[*cursor].0 == Token::Symbol('{'))?;
                    return (start < end).then(|| tokens[start..end].to_vec());
                }
            }
        }
    }
    for (index, pair) in tokens.windows(2).enumerate() {
        if !matches!(&pair[0].0, Token::Word(kind) if matches!(kind.as_str(), "class" | "record" | "extension"))
            || pair[1].0 != Token::Word(owner.to_owned())
        {
            continue;
        }
        let body =
            (index + 2..tokens.len()).find(|cursor| tokens[*cursor].0 == Token::Symbol('{'))?;
        let end = closing(tokens, body, '{', '}').ok()?;
        let mut depth = 1usize;
        for cursor in body + 1..end {
            if depth == 1
                && tokens[cursor].0.is_word("fun")
                && tokens.get(cursor + 1).map(|token| &token.0)
                    == Some(&Token::Word(name.to_owned()))
                && tokens.get(cursor + 2).map(|token| &token.0) == Some(&Token::Symbol('('))
            {
                let close = closing(tokens, cursor + 2, '(', ')').ok()?;
                if matches!(
                    tokens.get(close + 1).map(|token| &token.0),
                    Some(Token::Word(_))
                ) && tokens.get(close + 2).map(|token| &token.0) == Some(&Token::Symbol(':'))
                {
                    let start = close + 3;
                    let end = (start..tokens.len())
                        .find(|cursor| tokens[*cursor].0 == Token::Symbol('{'))?;
                    return (start < end).then(|| tokens[start..end].to_vec());
                }
            }
            match tokens[cursor].0 {
                Token::Symbol('{') => depth += 1,
                Token::Symbol('}') => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
    }
    None
}

fn initializer_type(
    tokens: &[PositionedToken],
    start: usize,
    scopes: &[std::collections::HashMap<String, Vec<PositionedToken>>],
) -> Option<Vec<PositionedToken>> {
    let end = split_statement(tokens, start)?;
    infer_expression(tokens, &tokens[start..end], &scopes.to_vec())
}

fn inferred_type(
    tokens: &[PositionedToken],
    closure: usize,
    name: &str,
) -> Option<Vec<PositionedToken>> {
    let mut scopes = vec![std::collections::HashMap::<String, Vec<PositionedToken>>::new()];
    for (index, declaration) in tokens[..closure].windows(2).enumerate() {
        if matches!(&declaration[0].0, Token::Word(kind) if matches!(kind.as_str(), "class" | "record" | "extension"))
            && let Token::Word(owner) = &declaration[1].0
            && let Some(body) =
                (index + 2..closure).find(|cursor| tokens[*cursor].0 == Token::Symbol('{'))
            && closing(tokens, body, '{', '}')
                .ok()
                .is_some_and(|end| end >= closure)
        {
            scopes[0].insert("self".into(), type_word(owner, declaration[1].1));
        }
    }
    if let Some(function) = tokens[..closure]
        .iter()
        .rposition(|(token, _)| token.is_word("fun"))
        && let Some(open) =
            (function + 1..closure).find(|index| tokens[*index].0 == Token::Symbol('('))
        && let Ok(close) = closing(tokens, open, '(', ')')
        && close < closure
    {
        for index in open + 1..close.saturating_sub(1) {
            if let Token::Word(parameter) = &tokens[index].0
                && tokens[index + 1].0 == Token::Symbol(':')
            {
                let start = index + 2;
                let mut end = start;
                let mut brackets = 0usize;
                while end < close {
                    match tokens[end].0 {
                        Token::Symbol('[' | '<') => brackets += 1,
                        Token::Symbol(']' | '>') => brackets = brackets.saturating_sub(1),
                        Token::Symbol(',') if brackets == 0 => break,
                        _ => {}
                    }
                    end += 1;
                }
                if start < end {
                    scopes[0].insert(parameter.clone(), tokens[start..end].to_vec());
                }
            }
        }
    }
    for enclosing in (0..closure).rev() {
        if !tokens[enclosing].0.is_word("closure")
            || tokens.get(enclosing + 2).map(|token| &token.0) != Some(&Token::Symbol('['))
        {
            continue;
        }
        let Ok(end) = closing(tokens, enclosing + 2, '[', ']') else {
            continue;
        };
        let Some(body) = (end + 1..closure).find(|index| tokens[*index].0 == Token::Symbol('{'))
        else {
            continue;
        };
        if closing(tokens, body, '{', '}')
            .ok()
            .is_some_and(|end| end >= closure)
        {
            if let Ok(outer) = captures(tokens, enclosing, enclosing + 3, end) {
                for capture in outer {
                    scopes[0].insert(capture.name, capture.ty);
                }
            }
            break;
        }
    }
    let mut index = 0;
    while index < closure {
        match &tokens[index].0 {
            Token::Symbol('{') => scopes.push(std::collections::HashMap::new()),
            Token::Symbol('}') if scopes.len() > 1 => {
                scopes.pop();
            }
            Token::Word(keyword) if matches!(keyword.as_str(), "let" | "var" | "variable") => {
                let mut next = index + 1;
                if matches!(tokens.get(next).map(|token| &token.0), Some(Token::Word(modifier)) if matches!(modifier.as_str(), "static" | "stc" | "ch" | "changeable"))
                {
                    next += 1;
                }
                if let Some((Token::Word(local), _)) = tokens.get(next) {
                    let ty = if tokens.get(next + 1).map(|token| &token.0)
                        == Some(&Token::Symbol(':'))
                    {
                        let start = next + 2;
                        let mut end = start;
                        let mut brackets = 0usize;
                        while end < closure {
                            match tokens[end].0 {
                                Token::Symbol('[' | '<') => brackets += 1,
                                Token::Symbol(']' | '>') => brackets = brackets.saturating_sub(1),
                                Token::Symbol('=' | ';') if brackets == 0 => break,
                                _ => {}
                            }
                            end += 1;
                        }
                        (start < end).then(|| tokens[start..end].to_vec())
                    } else if tokens.get(next + 1).map(|token| &token.0)
                        == Some(&Token::Symbol('='))
                    {
                        initializer_type(tokens, next + 2, &scopes)
                    } else {
                        None
                    };
                    scopes
                        .last_mut()
                        .unwrap()
                        .insert(local.clone(), ty.unwrap_or_default());
                }
            }
            _ => {}
        }
        index += 1;
    }
    for scope in scopes.iter().rev() {
        if let Some(ty) = scope.get(name) {
            return (!ty.is_empty()).then(|| ty.clone());
        }
    }
    None
}

fn captures(
    tokens: &[PositionedToken],
    closure: usize,
    start: usize,
    end: usize,
) -> Result<Vec<Capture>, String> {
    let mut index = start;
    let mut captures = Vec::new();
    while index < end {
        let borrowed = tokens[index].0 == Token::Symbol('&');
        if borrowed {
            index += 1;
        }
        let Some((Token::Word(name), position)) = tokens.get(index) else {
            return Err(tokens[start - 1].1.error("expected a closure capture name"));
        };
        let name = name.clone();
        let position = *position;
        index += 1;
        let ty = if tokens.get(index).map(|token| &token.0) == Some(&Token::Symbol(':')) {
            index += 1;
            let type_start = index;
            let mut brackets = 0usize;
            while index < end {
                match tokens[index].0 {
                    Token::Symbol('[' | '<') => brackets += 1,
                    Token::Symbol(']' | '>') => brackets = brackets.saturating_sub(1),
                    Token::Symbol(',') if brackets == 0 => break,
                    _ => {}
                }
                index += 1;
            }
            if type_start == index {
                return Err(position.error("closure capture type is missing"));
            }
            tokens[type_start..index].to_vec()
        } else {
            inferred_type(tokens, closure, &name).ok_or_else(|| {
                position.error(format!(
                    "cannot infer the type of closure capture '{name}'; add ':Type'"
                ))
            })?
        };
        if captures
            .iter()
            .any(|capture: &Capture| capture.name == name)
        {
            return Err(position.error(format!("closure capture '{name}' is listed twice")));
        }
        captures.push(Capture {
            name,
            borrowed,
            ty,
            position,
        });
        if index < end {
            index += 1;
            if index == end {
                return Err(position.error("trailing comma in closure captures"));
            }
        }
    }
    Ok(captures)
}

fn expand_one(tokens: &mut Vec<PositionedToken>, start: usize) -> Result<(), String> {
    let position = tokens[start].1;
    let Some((Token::Word(name), _)) = tokens.get(start + 1) else {
        return Err(position.error("closure requires a type name"));
    };
    let name = name.clone();
    if tokens.get(start + 2).map(|token| &token.0) != Some(&Token::Symbol('[')) {
        return Err(position.error("closure requires a capture list in '[...]'"));
    }
    let capture_end = closing(tokens, start + 2, '[', ']')?;
    let captures = captures(tokens, start, start + 3, capture_end)?;
    let params_start = capture_end + 1;
    if tokens.get(params_start).map(|token| &token.0) != Some(&Token::Symbol('(')) {
        return Err(position.error("closure requires a parameter list"));
    }
    let params_end = closing(tokens, params_start, '(', ')')?;
    for (index, (token, _)) in tokens
        .iter()
        .enumerate()
        .take(params_end)
        .skip(params_start + 1)
    {
        if let Token::Word(parameter) = token
            && captures.iter().any(|capture| capture.name == *parameter)
            && tokens.get(index + 1).map(|token| &token.0) == Some(&Token::Symbol(':'))
        {
            return Err(tokens[index]
                .1
                .error(format!("closure parameter '{parameter}' shadows a capture")));
        }
    }
    let body_start = (params_end + 1..tokens.len())
        .find(|index| tokens[*index].0 == Token::Symbol('{'))
        .ok_or_else(|| position.error("closure requires a body"))?;
    if params_end + 1 == body_start {
        return Err(position.error("closure requires a named result and type"));
    }
    let body_end = closing(tokens, body_start, '{', '}')?;
    for index in body_start + 1..body_end.saturating_sub(1) {
        if matches!(&tokens[index].0, Token::Word(keyword) if matches!(keyword.as_str(), "let" | "var" | "variable"))
            && let Token::Word(name) = &tokens[index + 1].0
            && captures.iter().any(|capture| capture.name == *name)
        {
            return Err(tokens[index + 1]
                .1
                .error(format!("closure local '{name}' shadows a capture")));
        }
    }

    let mut declaration = Vec::new();
    word(&mut declaration, "class", position);
    word(&mut declaration, &name, position);
    symbol(&mut declaration, '(', position);
    for (index, capture) in captures.iter().enumerate() {
        if index != 0 {
            symbol(&mut declaration, ',', position);
        }
        word(&mut declaration, "pub", position);
        if capture.borrowed {
            symbol(&mut declaration, '&', position);
        }
        word(&mut declaration, &capture.name, position);
        symbol(&mut declaration, ':', position);
        declaration.extend(capture.ty.iter().cloned());
    }
    symbol(&mut declaration, ')', position);
    symbol(&mut declaration, '{', position);
    word(&mut declaration, "pub", position);
    word(&mut declaration, "fun", position);
    word(&mut declaration, "call", position);
    declaration.extend(tokens[params_start..=params_end].iter().cloned());
    declaration.extend(tokens[params_end + 1..body_start].iter().cloned());
    symbol(&mut declaration, '{', position);
    for index in body_start + 1..body_end {
        let (token, token_position) = &tokens[index];
        if let Token::Word(value) = token
            && captures.iter().any(|capture| capture.name == *value)
            && tokens[index - 1].0 != Token::Symbol('.')
            && !(tokens.get(index + 1).map(|token| &token.0) == Some(&Token::Symbol('='))
                && matches!(tokens[index - 1].0, Token::Symbol('(' | ',')))
        {
            word(&mut declaration, "self", *token_position);
            symbol(&mut declaration, '.', *token_position);
        }
        declaration.push((token.clone(), *token_position));
    }
    symbol(&mut declaration, '}', position);
    symbol(&mut declaration, '}', position);

    let mut construction = Vec::new();
    word(&mut construction, &name, position);
    symbol(&mut construction, '(', position);
    for (index, capture) in captures.iter().enumerate() {
        if index != 0 {
            symbol(&mut construction, ',', position);
        }
        word(&mut construction, &capture.name, position);
        symbol(&mut construction, '=', position);
        word(&mut construction, &capture.name, capture.position);
    }
    symbol(&mut construction, ')', position);

    tokens.splice(start..=body_end, construction);
    let mut depth = 0usize;
    let mut insertion = 0;
    for (index, (token, _)) in tokens.iter().enumerate() {
        if depth == 0 && token.is_word("fun") {
            insertion = index;
            break;
        }
        match token {
            Token::Symbol('{') => depth += 1,
            Token::Symbol('}') => depth -= 1,
            _ => {}
        }
    }
    loop {
        if insertion > 0
            && matches!(&tokens[insertion - 1].0, Token::Word(word) if word == "pub" || word == "priv")
        {
            insertion -= 1;
            continue;
        }
        if insertion > 2 && tokens[insertion - 1].0 == Token::Symbol(']') {
            let mut cursor = insertion - 1;
            let mut brackets = 1usize;
            while cursor > 0 && brackets != 0 {
                cursor -= 1;
                match tokens[cursor].0 {
                    Token::Symbol(']') => brackets += 1,
                    Token::Symbol('[') => brackets -= 1,
                    _ => {}
                }
            }
            if brackets == 0 && cursor > 0 && tokens[cursor - 1].0 == Token::Symbol('#') {
                insertion = cursor - 1;
                continue;
            }
        }
        break;
    }
    tokens.splice(insertion..insertion, declaration);
    Ok(())
}

pub(super) fn expand(mut tokens: Vec<PositionedToken>) -> Result<Vec<PositionedToken>, String> {
    for _ in 0..256 {
        let Some(index) = tokens
            .iter()
            .rposition(|(token, _)| token.is_word("closure"))
        else {
            return Ok(tokens);
        };
        expand_one(&mut tokens, index)?;
    }
    Err(tokens[0]
        .1
        .error("closure expansion exceeds 256 declarations"))
}
