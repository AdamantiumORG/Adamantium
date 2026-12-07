//! Native async namespace imports and token-level intrinsic names. This runs
//! before module resolution, retaining the original token source positions.
use super::tokens::{PositionedToken, Token};

pub(super) fn rewrite(tokens: Vec<PositionedToken>) -> Result<Vec<PositionedToken>, String> {
    let enabled = tokens.windows(5).any(|window| {
        window[0].0.is_word("use")
            && window[1].0.is_word("std")
            && window[2].0 == Token::Symbol('/')
            && ((window[3].0.is_word("async") && window[4].0 == Token::Symbol(';'))
                || window[3].0 == Token::Symbol('['))
    });
    let mut output = Vec::new();
    let mut index = 0;
    while index < tokens.len() {
        if tokens[index].0.is_word("use")
            && tokens.get(index + 1).is_some_and(|t| t.0.is_word("std"))
            && tokens
                .get(index + 2)
                .is_some_and(|t| t.0 == Token::Symbol('/'))
        {
            let start = index;
            if tokens
                .get(index + 3)
                .is_some_and(|t| t.0 == Token::Symbol('['))
            {
                index += 4;
                loop {
                    let Some((Token::Word(name), position)) = tokens.get(index) else {
                        return Err(tokens[start].1.error("expected async import name"));
                    };
                    if !matches!(
                        name.as_str(),
                        "async" | "asyncfun" | "asyncclass" | "asynclistener"
                    ) {
                        return Err(position.error(format!("unknown native std import '{name}'")));
                    }
                    index += 1;
                    if tokens.get(index).is_some_and(|t| t.0 == Token::Symbol(']')) {
                        index += 1;
                        break;
                    }
                    if !tokens.get(index).is_some_and(|t| t.0 == Token::Symbol(',')) {
                        return Err(tokens[start]
                            .1
                            .error("expected ',' or ']' in async imports"));
                    }
                    index += 1;
                }
                if !tokens.get(index).is_some_and(|t| t.0 == Token::Symbol(';')) {
                    return Err(tokens[start].1.error("expected ';' after async imports"));
                }
                index += 1;
                continue;
            }
            if tokens.get(index + 3).is_some_and(|t| t.0.is_word("async"))
                && tokens
                    .get(index + 4)
                    .is_some_and(|t| t.0 == Token::Symbol(';'))
            {
                index += 5;
                continue;
            }
        }
        let attribute = (index >= 2
            && tokens[index - 1].0 == Token::Symbol('[')
            && tokens[index - 2].0 == Token::Symbol('#'))
            || (index >= 3
                && tokens[index - 1].0 == Token::Symbol('!')
                && tokens[index - 2].0 == Token::Symbol('[')
                && tokens[index - 3].0 == Token::Symbol('#'));
        if enabled
            && attribute
            && let Token::Word(name) = &tokens[index].0
            && matches!(name.as_str(), "asyncfun" | "asyncclass" | "asynclistener")
        {
            output.push((Token::Word(format!("${name}")), tokens[index].1));
            index += 1;
            continue;
        }
        if enabled
            && tokens[index].0.is_word("async")
            && tokens
                .get(index + 1)
                .is_some_and(|t| t.0 == Token::Symbol('.'))
            && let Some((Token::Word(method), _)) = tokens.get(index + 2)
        {
            let mut position = tokens[index].1;
            position.span.end = tokens[index + 2].1.span.end;
            output.push((Token::Word(format!("$async_{method}")), position));
            index += 3;
            continue;
        }
        if tokens[index].0.is_word("rng")
            && tokens
                .get(index + 1)
                .is_some_and(|t| t.0 == Token::Symbol('.'))
            && let Some((Token::Word(method), _)) = tokens.get(index + 2)
            && matches!(
                method.as_str(),
                "random" | "rng" | "rng_bool" | "choise" | "choice" | "shuffle" | "pick"
            )
        {
            output.push((
                Token::Word(format!("admod__std__random__{method}")),
                tokens[index].1,
            ));
            index += 3;
            continue;
        }
        output.push(tokens[index].clone());
        index += 1;
    }
    Ok(output)
}
