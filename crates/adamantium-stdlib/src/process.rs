//! Process execution without invoking a command shell.

use crate::{Error, Result};
use std::{io::Read, path::PathBuf, process::Stdio};

pub const MAX_CAPTURE_BYTES: usize = 1024 * 1024;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Output {
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Command {
    program: String,
    arguments: Vec<String>,
    directory: Option<PathBuf>,
    environment: Vec<(String, String)>,
    output_limit: Option<usize>,
}

impl Command {
    pub fn new(program: impl Into<String>) -> Self {
        Self {
            program: program.into(),
            ..Self::default()
        }
    }

    pub fn argument(mut self, value: impl Into<String>) -> Self {
        self.arguments.push(value.into());
        self
    }

    pub fn directory(mut self, value: impl Into<PathBuf>) -> Self {
        self.directory = Some(value.into());
        self
    }

    pub fn environment(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.environment.push((name.into(), value.into()));
        self
    }

    pub fn output_limit(mut self, bytes: usize) -> Self {
        self.output_limit = Some(bytes);
        self
    }

    pub fn run(&self) -> Result<Output> {
        if self.program.is_empty() {
            return Err(Error::new("process.run", "program cannot be empty"));
        }
        let mut command = std::process::Command::new(&self.program);
        command
            .args(&self.arguments)
            .envs(self.environment.iter().map(|(name, value)| (name, value)));
        if let Some(directory) = &self.directory {
            command.current_dir(directory);
        }
        let mut child = command
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| Error::new("process.run", error))?;
        let stdout = child.stdout.take().unwrap();
        let stderr = child.stderr.take().unwrap();
        let limit = self.output_limit.unwrap_or(MAX_CAPTURE_BYTES);
        let captured = std::thread::scope(|scope| {
            let (send, receive) = std::sync::mpsc::channel();
            for (index, pipe) in [
                (0, Box::new(stdout) as Box<dyn Read + Send>),
                (1, Box::new(stderr) as Box<dyn Read + Send>),
            ] {
                let send = send.clone();
                scope.spawn(move || {
                    let mut bytes = Vec::new();
                    let result = pipe
                        .take((limit as u64).saturating_add(1))
                        .read_to_end(&mut bytes)
                        .map_err(|error| Error::new("process.read", error))
                        .and_then(|_| {
                            if bytes.len() > limit {
                                Err(Error::new(
                                    "process.read",
                                    "captured output exceeds the size limit",
                                ))
                            } else {
                                Ok(bytes)
                            }
                        });
                    let _ = send.send((index, result));
                });
            }
            drop(send);
            let mut output = [Vec::new(), Vec::new()];
            let mut failure = None;
            for (index, result) in receive {
                match result {
                    Ok(bytes) => output[index] = bytes,
                    Err(error) => {
                        if failure.is_none() {
                            failure = Some(error);
                        }
                        let _ = child.kill();
                    }
                }
            }
            failure.map_or(Ok(output), Err)
        });
        let status = child
            .wait()
            .map_err(|error| Error::new("process.run", error))?;
        let [stdout, stderr] = captured?;
        Ok(Output {
            exit_code: status.code(),
            stdout: String::from_utf8(stdout)
                .map_err(|error| Error::new("process.stdout", error))?,
            stderr: String::from_utf8(stderr)
                .map_err(|error| Error::new("process.stderr", error))?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_an_empty_program() {
        assert_eq!(Command::new("").run().unwrap_err().operation, "process.run");
    }
}
