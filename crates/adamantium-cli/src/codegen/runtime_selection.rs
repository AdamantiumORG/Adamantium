use std::collections::HashSet;

// Platform runtime assembly consists of a header followed by labeled adapters.
pub(super) fn select(runtime: &str, generated: &str) -> String {
    let mut header = Vec::new();
    let mut blocks: Vec<(&str, Vec<&str>)> = Vec::new();
    for line in runtime.lines() {
        if let Some(label) = line.strip_suffix(':') {
            blocks.push((label, vec![line]));
        } else if let Some((_, lines)) = blocks.last_mut() {
            lines.push(line);
        } else {
            header.push(line);
        }
    }
    let mut required: HashSet<&str> = generated.split_whitespace().collect();
    required.extend(
        header
            .iter()
            .filter_map(|line| line.strip_prefix("global ")),
    );
    loop {
        let previous = required.len();
        for (label, lines) in &blocks {
            if required.contains(label) {
                required.extend(lines.iter().flat_map(|line| line.split_whitespace()));
            }
        }
        if required.len() == previous {
            break;
        }
    }
    let mut output = String::new();
    for line in header {
        if let Some(symbol) = line.strip_prefix("extern ")
            && !required.contains(symbol)
        {
            continue;
        }
        output.push_str(line);
        output.push('\n');
    }
    for (label, lines) in blocks {
        if required.contains(label) {
            for line in lines {
                output.push_str(line);
                output.push('\n');
            }
        }
    }
    output
}

#[cfg(test)]
mod tests {
    #[test]
    fn exported_platform_entry_keeps_transitive_adapters() {
        let runtime = "global _main\nextern _ad_exit\nextern unused\nsection .text\n_main:\n    call adapter\nadapter:\n    jmp _ad_exit\nunused_adapter:\n    call unused\n";
        let output = super::select(runtime, "");
        assert!(output.contains("_main:"));
        assert!(output.contains("adapter:"));
        assert!(output.contains("extern _ad_exit"));
        assert!(!output.contains("unused"));
    }
}
