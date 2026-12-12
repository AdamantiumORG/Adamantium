#[test]
fn initialize_contract_is_valid_json_without_unimplemented_formatting() {
    let result = adamantium_lsp::initialize_result();
    assert_eq!(result["serverInfo"]["name"], "adamantium-lsp");
    assert_eq!(result["capabilities"]["documentFormattingProvider"], false);
}

#[test]
fn source_positions_count_utf16_code_units() {
    use adamantium_lsp::Position;
    let source = "a🙂界\r\nx";
    assert_eq!(
        Position::from_offset(source, 5),
        Some(Position {
            line: 0,
            character: 3
        })
    );
    assert_eq!(
        Position::from_offset(source, 8),
        Some(Position {
            line: 0,
            character: 4
        })
    );
    assert_eq!(
        Position::from_offset(source, 10),
        Some(Position {
            line: 1,
            character: 0
        })
    );
    assert_eq!(Position::from_offset(source, 2), None);
    assert_eq!(Position::from_offset(source, 12), None);
}

#[test]
fn positions_recognize_all_lsp_line_endings() {
    use adamantium_lsp::Position;
    assert_eq!(
        Position::from_offset("a\rb", 2),
        Some(Position {
            line: 1,
            character: 0
        })
    );
    assert_eq!(
        Position::from_offset("a\r\nb", 2),
        Some(Position {
            line: 0,
            character: 1
        })
    );
    assert_eq!(
        Position::from_offset("a\r\nb", 3),
        Some(Position {
            line: 1,
            character: 0
        })
    );
}
