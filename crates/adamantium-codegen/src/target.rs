//! Explicit target properties, independent of the machine running the compiler.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Architecture {
    X86_64,
    Aarch64,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OperatingSystem {
    Windows,
    Linux,
    Macos,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Target {
    triple: &'static str,
    pub architecture: Architecture,
    pub os: OperatingSystem,
}
impl Target {
    pub fn parse(triple: &str) -> Result<Self, String> {
        use Architecture::*;
        use OperatingSystem::*;
        let (triple, architecture, os) = match triple {
            "x86_64-pc-windows-msvc" => ("x86_64-pc-windows-msvc", X86_64, Windows),
            "aarch64-pc-windows-msvc" => ("aarch64-pc-windows-msvc", Aarch64, Windows),
            "x86_64-unknown-linux-gnu" => ("x86_64-unknown-linux-gnu", X86_64, Linux),
            "aarch64-unknown-linux-gnu" => ("aarch64-unknown-linux-gnu", Aarch64, Linux),
            "x86_64-unknown-linux-musl" => ("x86_64-unknown-linux-musl", X86_64, Linux),
            "aarch64-unknown-linux-musl" => ("aarch64-unknown-linux-musl", Aarch64, Linux),
            "x86_64-apple-darwin" => ("x86_64-apple-darwin", X86_64, Macos),
            "aarch64-apple-darwin" => ("aarch64-apple-darwin", Aarch64, Macos),
            _ => {
                return Err(format!(
                    "unsupported target '{triple}'; expected an x86_64 or aarch64 Windows MSVC, Linux GNU/musl, or Apple Darwin target"
                ));
            }
        };
        Ok(Self {
            triple,
            architecture,
            os,
        })
    }
    pub fn triple(self) -> &'static str {
        self.triple
    }
    pub fn object_extension(self) -> &'static str {
        if self.os == OperatingSystem::Windows {
            "obj"
        } else {
            "o"
        }
    }
    pub fn executable_extension(self) -> &'static str {
        if self.os == OperatingSystem::Windows {
            ".exe"
        } else {
            ""
        }
    }
}
