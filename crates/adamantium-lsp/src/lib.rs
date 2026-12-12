//! Protocol boundary for the future Adamantium language server.
//!
//! This crate owns LSP wire types and advertised capabilities. It deliberately
//! does not depend on the CLI or a native backend. Compiler diagnostics,
//! formatting, and symbol information will be connected through crate APIs.

use serde::{Deserialize, Serialize};

pub const SERVER_NAME: &str = "adamantium-lsp";

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Position {
    pub line: u32,
    pub character: u32,
}

impl Position {
    pub fn from_offset(source: &str, offset: usize) -> Option<Self> {
        let prefix = source.get(..offset)?;
        let (mut line, mut character) = (0u32, 0u32);
        for (index, ch) in prefix.char_indices() {
            match ch {
                '\r' if source.as_bytes().get(index + 1) == Some(&b'\n') => {}
                '\r' | '\n' => {
                    line = line.checked_add(1)?;
                    character = 0;
                }
                _ => character = character.checked_add(ch.len_utf16() as u32)?,
            }
        }
        Some(Self { line, character })
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerCapabilities {
    pub text_document_sync: u8,
    pub document_formatting_provider: bool,
}

pub const fn capabilities() -> ServerCapabilities {
    ServerCapabilities {
        // LSP TextDocumentSyncKind.Full. Incremental synchronization can be
        // enabled after the compiler accepts a persistent source database.
        text_document_sync: 1,
        document_formatting_provider: false,
    }
}

pub fn initialize_result() -> serde_json::Value {
    serde_json::json!({
        "capabilities": capabilities(),
        "serverInfo": {
            "name": SERVER_NAME,
            "version": env!("CARGO_PKG_VERSION")
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initialize_result_uses_stable_lsp_field_names() {
        let result = initialize_result();
        assert_eq!(result["serverInfo"]["name"], SERVER_NAME);
        assert_eq!(result["capabilities"]["textDocumentSync"], 1);
        assert_eq!(result["capabilities"]["documentFormattingProvider"], false);
    }

    #[test]
    fn positions_round_trip_through_json() {
        let position = Position {
            line: 12,
            character: 7,
        };
        let json = serde_json::to_string(&position).unwrap();
        assert_eq!(serde_json::from_str::<Position>(&json).unwrap(), position);
    }
}
