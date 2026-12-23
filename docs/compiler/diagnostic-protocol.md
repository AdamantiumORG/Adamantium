# Diagnostic protocol v1

Use `adamantium --message-format=json check PROJECT`. Each diagnostic is one
JSON line on stderr with `type: "diagnostic"` and `version: 1`. Human output is
the default; `--message-format=human` restores it. The option is accepted before
the command or among compiler options, but not after `run`, where remaining
arguments belong to the program.

Records contain `file`, `severity`, `code`, `message`, `stage`, `primary`,
`secondary`, `notes`, `help`, and `suggestions`. Labels have a byte `span`
(`start`, exclusive `end`), a zero-based UTF-16 `range` (`start`/`end` positions
with `line`/`character`), and an optional `message`. Suggestion edits contain
`span`, `range`, and `replacement`. Applicability is `MachineApplicable`,
`MaybeIncorrect`, `HasPlaceholders`, or `Unspecified`.

Consumers must check the record type/version and validate ranges. Do not treat
status messages or native tool output as diagnostics. Source-level compiler
records preserve exact multiline ranges, Unicode and tab positions. Fallback
errors originating as strings may carry empty ranges. Diagnostic JSON escapes
embedded newlines and control characters.

The VS Code server requests this format for build/check, preserves related
labels and notes, and offers `MachineApplicable` suggestions as versioned Quick
Fix edits. It invalidates fixes after edits. Terminal commands and Test Explorer
retain their existing output formats. Compiler and extension must be updated
together; older compilers do not support the flag.
