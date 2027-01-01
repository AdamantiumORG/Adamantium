//! A closed subset of typed IR that needs no language runtime.
mod linux;
mod macos;
mod windows;

use super::*;
use crate::target::OperatingSystem;

struct Plan {
    messages: Vec<Vec<u8>>,
    exit_code: u64,
}

impl Plan {
    fn data(&self, text: &mut String) {
        for (index, bytes) in self.messages.iter().enumerate() {
            if bytes.is_empty() {
                continue;
            }
            text.push_str(&format!("ad_message_{index}:\n"));
            for chunk in bytes.chunks(32) {
                text.push_str(&format!(
                    "    db {}\n",
                    chunk
                        .iter()
                        .map(u8::to_string)
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
        }
    }
}

pub fn assembly(program: &Program, entry: &str) -> Option<String> {
    if !cfg!(target_arch = "x86_64") {
        return None;
    }
    let os = if cfg!(target_os = "linux") {
        OperatingSystem::Linux
    } else if cfg!(target_os = "macos") {
        OperatingSystem::Macos
    } else if cfg!(target_os = "windows") {
        OperatingSystem::Windows
    } else {
        return None;
    };
    assembly_for(program, entry, os)
}

fn assembly_for(program: &Program, entry: &str, os: OperatingSystem) -> Option<String> {
    let function = program.functions.iter().find(|f| f.name == entry)?;
    if function.parameters != 0 || function.result.is_some() {
        return None;
    }
    let mut messages = Vec::new();
    let mut exit_code = 0;
    for instruction in &function.instructions {
        match instruction {
            Instruction::Noop => {}
            Instruction::Print(expression, newline)
                if expression.ty == Type::List(Type::CHAR_ID) =>
            {
                let Kind::String(bytes) = &expression.kind else {
                    return None;
                };
                let mut bytes = bytes.clone();
                if *newline {
                    bytes.extend_from_slice(b"\r\n");
                }
                messages.push(bytes);
            }
            Instruction::Exit(Some(expression)) => {
                let Kind::Constant(value) = &expression.kind else {
                    return None;
                };
                if expression.ty != Type::U8 {
                    return None;
                }
                exit_code = value.lo;
                break;
            }
            Instruction::Exit(None) | Instruction::Return => break,
            _ => return None,
        }
    }
    let plan = Plan {
        messages,
        exit_code,
    };
    Some(match os {
        OperatingSystem::Linux => linux::assembly(&plan),
        OperatingSystem::Macos => macos::assembly(&plan),
        OperatingSystem::Windows => {
            if plan
                .messages
                .iter()
                .any(|message| message.len() > u32::MAX as usize)
            {
                return None;
            }
            windows::assembly(&plan)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::target::OperatingSystem;

    #[test]
    fn standalone_assembly_uses_each_platform_abi() {
        let source = r#"fun main() { print.newline("界🦀"); exit(code=23); }"#;
        let program = crate::typed::check(&crate::syntax::parse(source).unwrap()).unwrap();
        let nasm_available = std::process::Command::new("nasm")
            .arg("-v")
            .output()
            .is_ok_and(|output| output.status.success());
        for (os, entry, output, exit, section) in [
            (
                OperatingSystem::Linux,
                "global _start",
                "syscall",
                "mov edi, 23",
                "section .rodata",
            ),
            (
                OperatingSystem::Windows,
                "global main",
                "call WriteFile",
                "call ExitProcess",
                "section .rdata",
            ),
            (
                OperatingSystem::Macos,
                "global _main",
                "call _write",
                "call __exit",
                "section .data",
            ),
        ] {
            let assembly = assembly_for(&program, "main", os).unwrap();
            for required in [entry, output, exit, section] {
                assert!(
                    assembly.contains(required),
                    "{os:?}: missing {required}: {assembly}"
                );
            }
            assert!(!assembly.contains("ad_gc_"));
            assert!(!assembly.contains("ad_print"));
            if !nasm_available {
                continue;
            }
            let directory =
                std::env::temp_dir().join(format!("ad-platform-{}-{os:?}", std::process::id()));
            std::fs::create_dir_all(&directory).unwrap();
            let source = directory.join("main.asm");
            let object = directory.join("main.o");
            std::fs::write(&source, assembly).unwrap();
            let format = match os {
                OperatingSystem::Linux => "elf64",
                OperatingSystem::Windows => "win64",
                OperatingSystem::Macos => "macho64",
            };
            let result = std::process::Command::new("nasm")
                .args(["-f", format])
                .arg(&source)
                .arg("-o")
                .arg(object)
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "{}",
                String::from_utf8_lossy(&result.stderr)
            );
            std::fs::remove_dir_all(directory).unwrap();
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod wine_tests {
    use super::*;
    use std::{fs, process::Command};

    #[test]
    #[ignore = "requires NASM, llvm-dlltool, lld-link and Wine"]
    fn windows_executable_prints_utf8_and_preserves_exit_codes() {
        let root =
            std::env::temp_dir().join(format!("adamantium-standalone-wine-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let definitions = root.join("kernel32.def");
        let library = root.join("kernel32.lib");
        fs::write(&definitions, "LIBRARY kernel32.dll\nEXPORTS\nExitProcess\nGetStdHandle\nSetConsoleOutputCP\nWriteFile\n").unwrap();
        let imports = Command::new("llvm-dlltool")
            .args(["-m", "i386:x86-64", "-d"])
            .arg(&definitions)
            .arg("-l")
            .arg(&library)
            .output()
            .unwrap();
        assert!(
            imports.status.success(),
            "{}",
            String::from_utf8_lossy(&imports.stderr)
        );
        for (body, expected, status) in [
            (
                r#"print.sameline("界🦀"); print.newline(""); exit(code=23);"#,
                "界🦀\r\n",
                23,
            ),
            (r#"print.sameline(""); exit(code=7);"#, "", 7),
            (r#"print.newline("a\nb\0");"#, "a\nb\0\r\n", 0),
        ] {
            let program = crate::typed::check(
                &crate::syntax::parse(&format!("fun main() {{ {body} }}")).unwrap(),
            )
            .unwrap();
            let source = root.join("main.asm");
            let object = root.join("main.obj");
            let executable = root.join("main.exe");
            fs::write(
                &source,
                assembly_for(&program, "main", OperatingSystem::Windows).unwrap(),
            )
            .unwrap();
            assert!(
                Command::new("nasm")
                    .args(["-f", "win64"])
                    .arg(&source)
                    .arg("-o")
                    .arg(&object)
                    .status()
                    .unwrap()
                    .success()
            );
            assert!(
                Command::new("lld-link")
                    .args([
                        "/nologo",
                        "/entry:main",
                        "/subsystem:console",
                        "/nodefaultlib"
                    ])
                    .arg(&object)
                    .arg(&library)
                    .arg(format!("/out:{}", executable.display()))
                    .status()
                    .unwrap()
                    .success()
            );
            let output = Command::new("wine")
                .arg(&executable)
                .env("WINEPREFIX", root.join("prefix"))
                .env("WINEDEBUG", "-all")
                .env("WINEDLLOVERRIDES", "mscoree,mshtml=")
                .output()
                .unwrap();
            assert_eq!(
                output.status.code(),
                Some(status),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(output.stdout, expected.as_bytes());
        }
        fs::remove_dir_all(root).unwrap();
    }
}
