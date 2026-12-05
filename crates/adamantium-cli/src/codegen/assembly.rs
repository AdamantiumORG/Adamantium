use super::*;

pub(super) fn optimize(text: String) -> String {
    let mut result = String::with_capacity(text.len());
    let lines = text.lines().collect::<Vec<_>>();
    let mut index = 0;
    while index < lines.len() {
        let line = lines[index];
        let instruction = line.trim();
        if matches!(
            instruction,
            "mov rax, rax" | "mov rdx, rdx" | "add rsp, 0" | "sub rsp, 0"
        ) || instruction.strip_prefix("jmp ").is_some_and(|target| {
            lines
                .get(index + 1)
                .is_some_and(|next| next.trim().strip_suffix(':') == Some(target))
        }) {
            index += 1;
            continue;
        }
        if let Some(window) = lines.get(index..index + 4)
            && let Some(low) = stack_store(window[0], "rax")
            && let Some(high) = stack_store(window[1], "rdx")
            && low != high
            && window[2].trim() == format!("mov rax, {low}")
            && window[3].trim() == format!("mov rdx, {high}")
        {
            // Keep both GC root stores. Only their immediate reloads disappear;
            // calls, labels and writes can never be crossed by this rule.
            result.push_str(window[0]);
            result.push('\n');
            result.push_str(window[1]);
            result.push('\n');
            index += 4;
            continue;
        }
        result.push_str(line);
        result.push('\n');
        index += 1;
    }
    result
}

fn stack_store<'a>(line: &'a str, register: &str) -> Option<&'a str> {
    let (destination, source) = line.trim().strip_prefix("mov ")?.split_once(", ")?;
    (source == register && destination.starts_with("[rbp - ") && destination.ends_with(']'))
        .then_some(destination)
}

impl Generator {
    pub(super) fn error_target(&self) -> &str {
        self.error_targets
            .last()
            .expect("code generation requires an error target")
    }
    pub(super) fn label(&mut self, prefix: &str) -> String {
        let label = format!("ad_{prefix}_{}", self.next_label);
        self.next_label += 1;
        label
    }
    pub(super) fn emit(&mut self, text: impl AsRef<str>) {
        self.text.push_str(text.as_ref());
        self.text.push('\n');
    }
    pub(super) fn reserve(&mut self, count: usize) -> usize {
        self.next_slot += count;
        self.max_slot = self.max_slot.max(self.next_slot);
        self.next_slot - 1
    }
    pub(super) fn store(&mut self, slot: usize) {
        self.emit(format!(
            "    mov {}, rax\n    mov {}, rdx",
            memory(slot, 0),
            memory(slot, 8)
        ));
    }
    pub(super) fn load(&mut self, slot: usize) {
        self.emit(format!(
            "    mov rax, {}\n    mov rdx, {}",
            memory(slot, 0),
            memory(slot, 8)
        ));
    }
    pub(super) fn save(&mut self) -> usize {
        let slot = self.reserve(1);
        self.store(slot);
        slot
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn keeps_reloads_when_root_stores_overlap() {
        let source = "    mov [rbp - 16], rax\n    mov [rbp - 16], rdx\n    mov rax, [rbp - 16]\n    mov rdx, [rbp - 16]\n";
        assert_eq!(super::optimize(source.into()), source);
    }

    #[test]
    fn removes_immediate_stack_reload_without_removing_root_store() {
        let source = "    mov [rbp - 16], rax\n    mov [rbp - 8], rdx\n    mov rax, [rbp - 16]\n    mov rdx, [rbp - 8]\n    call ad_gc_collect\n    mov rax, [rbp - 16]\n";
        assert_eq!(
            super::optimize(source.into()),
            "    mov [rbp - 16], rax\n    mov [rbp - 8], rdx\n    call ad_gc_collect\n    mov rax, [rbp - 16]\n"
        );
    }

    #[test]
    fn removes_only_jump_to_immediately_following_label() {
        assert_eq!(
            super::optimize("    jmp done\ndone:\n    jmp other\nnext:\n".into()),
            "done:\n    jmp other\nnext:\n"
        );
    }

    #[test]
    fn removes_redundant_register_and_stack_instructions() {
        let assembly = "start:\n    mov rax, rax\n    sub rsp, 0\n    mov rax, 1\n".to_string();
        assert_eq!(super::optimize(assembly), "start:\n    mov rax, 1\n");
    }
}
