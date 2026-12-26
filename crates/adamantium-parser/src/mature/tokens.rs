use super::diagnostics::Position;
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Token {
    Word(String),
    Number(String),
    String(String),
    Char(char),
    Symbol(char),
    End,
}

pub(super) type PositionedToken = (Token, Position);
pub(super) type GenericArguments = Vec<Vec<PositionedToken>>;
pub(super) type GenericInstances = HashMap<String, Vec<(String, GenericArguments)>>;

impl Token {
    pub(super) fn is_word(&self, expected: &str) -> bool {
        matches!(self, Self::Word(word) if word == expected)
    }
}
