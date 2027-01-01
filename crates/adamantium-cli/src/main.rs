mod build_config;
mod configured_build;
mod diagnostics;
mod formatter;
mod memory_analysis;
mod native_target;
mod packages;
mod standalone_link;
mod test_results;
#[allow(dead_code)]
mod types {
    pub use adamantium_types::*;
}

use adamantium_codegen::{optimizer, x86_64 as codegen};
use adamantium_parser::mature as syntax;
use adamantium_semantics::mature as typed;

use std::{
    collections::VecDeque,
    env,
    ffi::OsString,
    fs,
    io::IsTerminal,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

#[derive(Clone, Copy, Debug, Default)]
struct GlobalOptions {
    no_color: bool,
    json: bool,
    force_color: bool,
    quiet: bool,
    verbose: bool,
}

fn main() -> ExitCode {
    debug_assert!(!adamantium_compiler::pipeline_layers().is_empty());
    let mut arguments = env::args_os().skip(1).collect::<Vec<_>>();
    let options = match global_options(&mut arguments) {
        Ok(options) => options,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::from(64);
        }
    };
    diagnostics::set_json(options.json);
    diagnostics::set_color(
        !options.json
            && !options.no_color
            && (options.force_color || std::io::stderr().is_terminal()),
    );
    let panic_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| cli(arguments)));
    std::panic::set_hook(panic_hook);
    match result.unwrap_or_else(|_| {
        Err("internal compiler error: the frontend rejected input unexpectedly; please report this source file".into())
    }) {
        Ok(code) => code,
        Err(error) => {
            let mut rendered = diagnostics::render_errors(&error);
            let count = rendered.lines().filter(|line| line.starts_with("error[")).count();
            if count > 0 {
                rendered.push_str(&format!("\n\nerror: aborting due to {count} previous error{}", if count == 1 { "" } else { "s" }));
            }
            if !options.quiet {
                if !options.json && !options.no_color && (options.force_color || std::io::stderr().is_terminal()) {
                    eprintln!("{}", diagnostics::colorize(&rendered));
                } else {
                    eprintln!("{rendered}");
                }
            }
            error_exit_code(&error)
        }
    }
}

fn global_options(arguments: &mut Vec<OsString>) -> Result<GlobalOptions, String> {
    let enabled = |name: &str| env::var_os(name).is_some_and(|value| value != "0");
    let mut options = GlobalOptions {
        no_color: env::var_os("NO_COLOR").is_some() || enabled("ADAMANTIUM_NO_COLOR"),
        json: false,
        force_color: false,
        quiet: enabled("ADAMANTIUM_QUIET"),
        verbose: enabled("ADAMANTIUM_VERBOSE"),
    };
    let mut index = 0;
    while index < arguments.len() {
        let Some(argument) = arguments[index].to_str() else {
            index += 1;
            continue;
        };
        // Everything after `run` may be a program argument, including --color.
        if argument == "run" {
            break;
        }
        if let Some(format) = argument.strip_prefix("--message-format=") {
            options.json = match format {
                "json" => true,
                "human" => false,
                _ => return Err("--message-format requires human or json".into()),
            };
            arguments.remove(index);
            continue;
        }
        let color = argument.strip_prefix("--color=").map(str::to_owned);
        if argument == "--color" || color.is_some() {
            let value = if let Some(value) = color {
                value
            } else {
                if index + 1 >= arguments.len() {
                    return Err("--color requires auto, always or never".into());
                }
                arguments.remove(index + 1).to_string_lossy().into_owned()
            };
            match value.as_str() {
                "never" => {
                    options.no_color = true;
                    options.force_color = false;
                }
                "always" => {
                    options.no_color = false;
                    options.force_color = true;
                }
                "auto" => {
                    options.force_color = false;
                    options.no_color =
                        env::var_os("NO_COLOR").is_some() || enabled("ADAMANTIUM_NO_COLOR");
                }
                _ => {
                    return Err(format!(
                        "invalid --color value '{value}'; expected auto, always or never"
                    ));
                }
            }
            arguments.remove(index);
            continue;
        }
        // Preserve the established prefix-only handling of the other global flags.
        if index != 0 {
            index += 1;
            continue;
        }
        match argument {
            "--no-color" => options.no_color = true,
            "--quiet" | "-q" => options.quiet = true,
            "--verbose" | "-v" => options.verbose = true,
            _ => {
                index += 1;
                continue;
            }
        }
        arguments.remove(index);
    }
    if options.quiet && options.verbose {
        return Err("--quiet and --verbose cannot be used together".into());
    }
    if options.verbose {
        eprintln!("Adamantium {}", env!("CARGO_PKG_VERSION"));
    }
    Ok(options)
}

fn error_exit_code(error: &str) -> ExitCode {
    let code = if error.contains("linker") || error.contains("NASM") {
        5
    } else if error.contains("settings.toml")
        || error.contains("project.toml")
        || error.contains("requirement.toml")
        || error.contains("configuration")
    {
        4
    } else if error.contains("error[E300]") || error.contains("type checking") {
        3
    } else if error.contains("error[E1") || error.contains("syntax") || error.contains("lexer") {
        2
    } else if error.contains("unknown option")
        || error.contains("unknown command")
        || error.contains("too many arguments")
        || error.contains("requires ")
    {
        64
    } else {
        1
    };
    ExitCode::from(code)
}

struct CliLanguageCompiler;

impl adamantium_testing::LanguageCompiler for CliLanguageCompiler {
    fn build(&self, project: &Path) -> Result<PathBuf, String> {
        build(project, optimizer::Level::default())
    }

    fn analyze(&self, project: &Path) -> Result<(), String> {
        analyze(project).map(|_| ())
    }

    fn render_diagnostics(&self, errors: &str) -> String {
        diagnostics::render_errors(errors)
    }
}

const HELP: &str = "Adamantium compiler\n\
Usage:\n\
  adamantium check [PROJECT_DIRECTORY]\n\
  adamantium architecture [PROJECT_DIRECTORY]\n\
  adamantium doctor [PROJECT_DIRECTORY]\n\
  adamantium fmt [PROJECT_DIRECTORY]\n\
  adamantium install [PROJECT_DIRECTORY]\n\
  adamantium package prepare [PACKAGE_DIRECTORY]\n\
  adamantium package publish [PACKAGE_DIRECTORY]\n\
  adamantium clean [PROJECT_DIRECTORY]\n\
  adamantium clear [PROJECT_DIRECTORY]\n\
  adamantium build [PROJECT_DIRECTORY] [-O0|-O1|-O2|-O3|-Os|-Oz] [--target TRIPLE] [--emit c|object|executable]\n\
  adamantium run [PROJECT_DIRECTORY] [-O0|-O1|-O2|-O3|-Os|-Oz] [--name value ...]\n\
  adamantium test list [PROJECT_DIRECTORY]\n\
  adamantium test run [PROJECT_DIRECTORY] [TEST_NAME] [--verbose]\n\
  adamantium test language [SUITE_DIRECTORY] [--verbose]\n\
  adamantium new <PROJECT_NAME_OR_PATH>\n\
  adamantium init [PROJECT_DIRECTORY]\n\
  adamantium completions <bash|zsh|fish|powershell>\n\
  adamantium --help\n\
  adamantium --version\n\n\
Options:\n\
  -O0, -O1, -O2, -O3, -Os, -Oz    Select optimization level (default: -O1)\n\
  --release         Build with the release profile\n\
  --profile NAME    Select a built-in or custom settings.toml profile\n\
  --garbage-collector MODE  ownership (default), normal, or none\n\
  --opt-level LEVEL Select 0, 1, 2, 3, s, z (3/z extend C backend optimization)\n\
  --target TRIPLE   Select a supported target; native selects the host\n\
  --target-cpu CPU  generic or native (native requires the C backend)\n\
  --lto MODE        Only off is currently supported\n\
  --linker MODE     auto, gnu, lld, mold (explicit modes: Linux)\n\
  --emit FORMAT    assembly (NASM), c, object, executable\n\
  --print-config    Print resolved configuration without compiling\n\
  --explain-optimizations  Explain actual optimizer capabilities\n\
  --timings         Report build time and object cache hits\n\
  --verbose         Show detailed test output\n\
  --quiet, -q       Suppress compiler error output\n\
  --color auto|always|never  Control diagnostic colors\n\
  --message-format=json  Emit versioned JSON diagnostic records\n\
  --no-color        Disable terminal colors\n\
  --help, -h        Show this help\n\
  --version, -V     Show the compiler version\n\n\
PROJECT_DIRECTORY defaults to the current directory. `clean` and `clear` are aliases and remove only PROJECT_DIRECTORY/target.\n\
For compatibility, `adamantium PROJECT_DIRECTORY` is the same as `adamantium build PROJECT_DIRECTORY`.\n\
x86-64 uses NASM by default; ARM64 uses the portable C backend. Set ADAMANTIUM_BACKEND=c to use it on x86-64.\n\
Override tools with ADAMANTIUM_NASM, ADAMANTIUM_CC and ADAMANTIUM_LINKER. Explicit --target uses Clang and the portable backend.\n\n\
Examples:\n\
  adamantium new HelloWorld\n\
  cd HelloWorld && adamantium run\n\
  adamantium check .\n\
  adamantium test run . addition --verbose\n\
  adamantium completions powershell";

enum Action {
    Help,
    Version,
    Check(PathBuf),
    Architecture(PathBuf),
    Doctor(PathBuf),
    Format(PathBuf),
    Install(PathBuf),
    PackagePrepare(PathBuf),
    PackagePublish(PathBuf),
    Clean(PathBuf),
    TestList(PathBuf),
    TestRun(PathBuf, Option<String>, bool),
    LanguageTests(PathBuf, bool),
    Build(PathBuf, optimizer::Level),
    ConfiguredBuild(PathBuf, build_config::Overrides),
    Run(PathBuf, optimizer::Level, Vec<OsString>),
    New(PathBuf),
    Init(PathBuf),
    Completions(String),
}

type SourceFiles = Vec<(String, String)>;
type ProjectSources = (PathBuf, String, SourceFiles, Vec<packages::Binding>, bool);

#[derive(Debug, PartialEq)]
struct Package {
    name: String,
    source: String,
    version: String,
}

fn cli(args: Vec<OsString>) -> Result<ExitCode, String> {
    match action(args)? {
        Action::Help => println!("{HELP}"),
        Action::Version => println!("adamantium {}", env!("CARGO_PKG_VERSION")),
        Action::Check(root) => {
            check(&root)?;
            println!("Checked {}", root.display());
        }
        Action::Architecture(root) => {
            let (_, _, program) = analyze(&root)?;
            print!("{}", optimizer::architecture::render(&program));
        }
        Action::Doctor(root) => return doctor(&root),
        Action::Format(root) => {
            let changed = format_project(&root)?;
            println!("Formatted {changed} source file(s) in {}", root.display());
        }
        Action::Install(root) => install_packages(&root)?,
        Action::PackagePrepare(root) => {
            let bundle = prepare_package_release(&root)?;
            println!("Prepared {} at {}", bundle.tag, bundle.directory.display());
        }
        Action::PackagePublish(root) => publish_package_release(&root)?,
        Action::Clean(root) => clean_project(&root)?,
        Action::TestList(root) => list_tests(&root)?,
        Action::TestRun(root, filter, verbose) => {
            return run_tests(&root, filter.as_deref(), verbose);
        }
        Action::LanguageTests(root, verbose) => {
            return adamantium_testing::run_language_tests(&root, verbose, &CliLanguageCompiler);
        }
        Action::ConfiguredBuild(root, overrides) => {
            configured_build::run(&root, overrides)?;
        }
        Action::Build(root, level) => {
            let executable = build(&root, level)?;
            println!("Built {}", executable.display());
        }
        Action::Run(root, level, arguments) => {
            let executable = build(&root, level)?;
            eprintln!("Built {}", executable.display());
            let status = Command::new(&executable)
                .current_dir(&root)
                .args(arguments)
                .status()
                .map_err(|e| format!("could not run {}: {e}", executable.display()))?;
            return Ok(status
                .code()
                .and_then(|code| u8::try_from(code).ok())
                .map_or(ExitCode::FAILURE, ExitCode::from));
        }
        Action::New(root) => {
            create_project(&root)?;
            println!("Created Adamantium project at {}", root.display());
        }
        Action::Init(root) => {
            adamantium_project::initialize(&root)?;
            println!("Initialized Adamantium project at {}", root.display());
        }
        Action::Completions(shell) => print!("{}", shell_completions(&shell)?),
    }
    Ok(ExitCode::SUCCESS)
}

fn action(args: Vec<OsString>) -> Result<Action, String> {
    let mut args = args.into_iter();
    let Some(first) = args.next() else {
        return Ok(Action::Help);
    };
    if first == "--help" || first == "-h" {
        no_more_args(args)?;
        return Ok(Action::Help);
    }
    if first == "--version" || first == "-V" {
        no_more_args(args)?;
        return Ok(Action::Version);
    }
    if first == "new" {
        let root = args
            .next()
            .ok_or("adamantium new requires a project name or path; use --help")?;
        no_more_args(args)?;
        return Ok(Action::New(root.into()));
    }
    if first == "init" {
        let root = args.next().map_or_else(current_directory, Ok)?;
        no_more_args(args)?;
        return Ok(Action::Init(root.into()));
    }
    if first == "completions" {
        let shell = args
            .next()
            .ok_or("adamantium completions requires bash, zsh, fish, or powershell; use --help")?
            .to_string_lossy()
            .into_owned();
        no_more_args(args)?;
        return Ok(Action::Completions(shell));
    }
    if first == "build" {
        let (overrides, remaining) = build_config::Overrides::arguments(args.collect())?;
        let root = match remaining.as_slice() {
            [] => current_directory()?.into(),
            [root] => root.into(),
            _ => return Err("too many arguments for 'adamantium build'; use --help".into()),
        };
        return Ok(Action::ConfiguredBuild(root, overrides));
    }

    if first == "architecture" {
        let root = args.next().map_or_else(current_directory, Ok)?;
        no_more_args(args)?;
        return Ok(Action::Architecture(root.into()));
    }
    if first == "check" {
        let root = args.next().map_or_else(current_directory, Ok)?;
        no_more_args(args)?;
        return Ok(Action::Check(root.into()));
    }
    if first == "doctor" {
        let root = args.next().map_or_else(current_directory, Ok)?;
        no_more_args(args)?;
        return Ok(Action::Doctor(root.into()));
    }
    if first == "fmt" {
        let root = args.next().map_or_else(current_directory, Ok)?;
        no_more_args(args)?;
        return Ok(Action::Format(root.into()));
    }
    if first == "install" {
        let root = args.next().map_or_else(current_directory, Ok)?;
        no_more_args(args)?;
        return Ok(Action::Install(root.into()));
    }
    if first == "package" {
        let command = args
            .next()
            .ok_or("adamantium package requires 'prepare' or 'publish'; use --help")?;
        let root = args.next().map_or_else(current_directory, Ok)?;
        no_more_args(args)?;
        return match command.to_string_lossy().as_ref() {
            "prepare" => Ok(Action::PackagePrepare(root.into())),
            "publish" => Ok(Action::PackagePublish(root.into())),
            _ => Err("adamantium package requires 'prepare' or 'publish'; use --help".into()),
        };
    }
    if first == "clean" || first == "clear" {
        let root = args.next().map_or_else(current_directory, Ok)?;
        no_more_args(args)?;
        return Ok(Action::Clean(root.into()));
    }
    if first == "run" {
        let (level, remaining) = optimization_arguments(args.collect())?;
        let (root, arguments) = if remaining
            .first()
            .is_some_and(|argument| !argument.to_string_lossy().starts_with('-'))
        {
            (PathBuf::from(&remaining[0]), remaining[1..].to_vec())
        } else {
            (PathBuf::from(current_directory()?), remaining)
        };
        return Ok(Action::Run(root, level, arguments));
    }
    if first == "test" {
        let command = args
            .next()
            .ok_or("adamantium test requires 'list', 'run', or 'language'; use --help")?;
        let remaining = args.collect::<Vec<_>>();
        if command == "language" {
            let verbose = args_contains_verbose(&remaining);
            let paths = remaining
                .into_iter()
                .filter(|value| value != "--verbose")
                .collect::<Vec<_>>();
            let root = match paths.as_slice() {
                [] => PathBuf::from(current_directory()?).join("tests"),
                [root] => root.into(),
                _ => {
                    return Err(
                        "too many arguments for 'adamantium test language'; use --help".into(),
                    );
                }
            };
            return Ok(Action::LanguageTests(root, verbose));
        }
        if command == "list" {
            let root = remaining
                .first()
                .map_or_else(current_directory, |value| Ok(value.clone()))?;
            if remaining.len() > 1 {
                return Err("too many arguments for 'adamantium test list'; use --help".into());
            }
            return Ok(Action::TestList(root.into()));
        }
        if command == "run" {
            let verbose = args_contains_verbose(&remaining);
            let mut values = remaining.into_iter().filter(|value| value != "--verbose");
            let values = values.by_ref().collect::<Vec<_>>();
            let (root, filter) = match values.as_slice() {
                [] => (PathBuf::from(current_directory()?), None),
                [one]
                    if (Path::new(one).join("settings.toml").is_file()
                        || Path::new(one).join("project.toml").is_file()) =>
                {
                    (one.into(), None)
                }
                [one] => (
                    PathBuf::from(current_directory()?),
                    Some(one.to_string_lossy().into_owned()),
                ),
                [root, test] => (root.into(), Some(test.to_string_lossy().into_owned())),
                _ => return Err("too many arguments for 'adamantium test run'; use --help".into()),
            };
            return Ok(Action::TestRun(root, filter, verbose));
        }
        let command = command.to_string_lossy();
        let help = closest_name(&command, &["language", "list", "run"])
            .map(|name| format!(" Did you mean '{name}'?"))
            .unwrap_or_default();
        return Err(format!(
            "unknown test command '{command}'.{help} use --help."
        ));
    }
    if first.to_string_lossy().starts_with('-') {
        return Err(format!(
            "unknown option '{}'; use --help",
            first.to_string_lossy()
        ));
    }
    let text = first.to_string_lossy();
    if !Path::new(&first).exists()
        && let Some(command) = closest_name(
            &text,
            &[
                "build",
                "check",
                "clean",
                "clear",
                "completions",
                "doctor",
                "fmt",
                "init",
                "install",
                "new",
                "run",
                "test",
            ],
        )
    {
        return Err(format!(
            "unknown command '{text}'. Did you mean '{command}'? use --help."
        ));
    }
    no_more_args(args)?;
    Ok(Action::Build(first.into(), optimizer::Level::default()))
}

fn shell_completions(shell: &str) -> Result<&'static str, String> {
    const COMMANDS: &str =
        "build check clean clear completions doctor fmt init install new package run test";
    match shell {
        "bash" => Ok(
            "_adamantium() { COMPREPLY=( $(compgen -W 'build check clean clear completions doctor fmt init install new package run test' -- \"${COMP_WORDS[COMP_CWORD]}\") ); }\ncomplete -F _adamantium adamantium\n",
        ),
        "zsh" => Ok(
            "#compdef adamantium\n_arguments '1:command:(build check clean clear completions doctor fmt init install new package run test)'\n",
        ),
        "fish" => Ok(
            "complete -c adamantium -f -a 'build check clean clear completions doctor fmt init install new package run test'\n",
        ),
        "powershell" => Ok(
            "Register-ArgumentCompleter -Native -CommandName adamantium -ScriptBlock { param($wordToComplete) 'build','check','clean','clear','completions','doctor','fmt','init','install','new','package','run','test' | Where-Object { $_ -like \"$wordToComplete*\" } }\n",
        ),
        _ => Err(format!(
            "unsupported shell '{shell}'; expected bash, zsh, fish, or powershell ({COMMANDS})"
        )),
    }
}

fn optimization_arguments(
    args: Vec<OsString>,
) -> Result<(optimizer::Level, Vec<OsString>), String> {
    let mut level = None;
    let mut remaining = Vec::new();
    for argument in args {
        let text = argument.to_string_lossy();
        if let Some(parsed) = optimizer::Level::parse(&text) {
            if level.replace(parsed).is_some() {
                return Err("only one optimization level may be specified".into());
            }
        } else if text.starts_with("-O") {
            return Err(format!(
                "unknown optimization level '{text}'; expected -O0, -O1, -O2, -O3, -Os, or -Oz; -Ofast is unsupported"
            ));
        } else {
            remaining.push(argument);
        }
    }
    Ok((level.unwrap_or_default(), remaining))
}

fn closest_name<'a>(input: &str, choices: &'a [&str]) -> Option<&'a str> {
    choices
        .iter()
        .map(|choice| (*choice, edit_distance(input, choice)))
        .filter(|(_, distance)| *distance <= 2)
        .min_by_key(|(_, distance)| *distance)
        .map(|(choice, _)| choice)
}

fn edit_distance(left: &str, right: &str) -> usize {
    let mut row = (0..=right.chars().count()).collect::<Vec<_>>();
    for (left_index, left_char) in left.chars().enumerate() {
        let mut previous = row[0];
        row[0] = left_index + 1;
        for (right_index, right_char) in right.chars().enumerate() {
            let replaced = previous + usize::from(left_char != right_char);
            previous = row[right_index + 1];
            row[right_index + 1] = (row[right_index + 1] + 1)
                .min(row[right_index] + 1)
                .min(replaced);
        }
    }
    row[right.chars().count()]
}

fn args_contains_verbose(args: &[OsString]) -> bool {
    args.iter().any(|value| value == "--verbose")
}

#[derive(Clone)]
struct TestDefinition {
    name: String,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum StopOnFailed {
    #[default]
    Disabled,
    StopStarted,
    DontStopStarted,
}

#[derive(Default)]
struct TestOptions {
    parallel: Option<usize>,
    stop_on_failed: StopOnFailed,
}

fn test_source(root: &Path) -> Result<(String, Vec<TestDefinition>, TestOptions), String> {
    let path = root.join("code/tests.ad");
    let source =
        fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    let mut output = String::new();
    let mut tests = Vec::new();
    let mut options = TestOptions::default();
    let mut awaiting_test = false;
    let mut found_declaration = false;
    let mut source_offset = 0;
    for (index, raw_line) in source.split_inclusive('\n').enumerate() {
        let line_offset = source_offset;
        source_offset += raw_line.len();
        let line = raw_line.trim_end_matches(['\r', '\n']);
        let trimmed = line.trim();
        let mut output_line = line.to_string();
        if let Some(directive) = trimmed.strip_prefix("&TestsFile:") {
            if found_declaration || awaiting_test {
                return Err(format!(
                    "{}:{}: TestsFile directives must appear before test declarations",
                    path.display(),
                    index + 1
                ));
            }
            match directive {
                "Parallel" => {
                    if options.parallel.is_some() {
                        return Err(format!(
                            "{}:{}: duplicate Parallel directive",
                            path.display(),
                            index + 1
                        ));
                    }
                    options.parallel = Some(
                        thread::available_parallelism()
                            .map(usize::from)
                            .unwrap_or(1),
                    );
                }
                "StopOnFailed" => {
                    if options.stop_on_failed != StopOnFailed::Disabled {
                        return Err(format!(
                            "{}:{}: duplicate StopOnFailed directive",
                            path.display(),
                            index + 1
                        ));
                    }
                    options.stop_on_failed = StopOnFailed::StopStarted;
                }
                "StopOnFailed:DontStopStarted" => {
                    if options.stop_on_failed != StopOnFailed::Disabled {
                        return Err(format!(
                            "{}:{}: duplicate StopOnFailed directive",
                            path.display(),
                            index + 1
                        ));
                    }
                    options.stop_on_failed = StopOnFailed::DontStopStarted;
                }
                _ if directive.starts_with("Parallel[") && directive.ends_with(']') => {
                    if options.parallel.is_some() {
                        return Err(format!(
                            "{}:{}: duplicate Parallel directive",
                            path.display(),
                            index + 1
                        ));
                    }
                    let limit = &directive[9..directive.len() - 1];
                    let limit = limit.parse::<usize>().map_err(|_| {
                        format!(
                            "{}:{}: Parallel limit must be a positive integer",
                            path.display(),
                            index + 1
                        )
                    })?;
                    if limit == 0 {
                        return Err(format!(
                            "{}:{}: Parallel limit must be greater than zero",
                            path.display(),
                            index + 1
                        ));
                    }
                    options.parallel = Some(limit);
                }
                _ => {
                    return Err(format!(
                        "{}:{}: invalid TestsFile directive '{directive}'",
                        path.display(),
                        index + 1
                    ));
                }
            }
            continue;
        }
        if trimmed == "#[test]" {
            if awaiting_test {
                return Err(format!(
                    "{}:{}: duplicate #[test] attribute",
                    path.display(),
                    index + 1
                ));
            }
            awaiting_test = true;
            found_declaration = true;
            continue;
        }
        if !trimmed.is_empty() && !trimmed.starts_with("//") {
            found_declaration = true;
        }
        if awaiting_test && !trimmed.is_empty() && !trimmed.starts_with("//") {
            let rest = trimmed.strip_prefix("fun ").ok_or_else(|| {
                format!(
                    "{}:{}: #[test] must annotate a function",
                    path.display(),
                    index + 1
                )
            })?;
            let name = rest.split('(').next().unwrap_or_default().trim();
            if name.is_empty()
                || !name.bytes().enumerate().all(|(position, byte)| {
                    if position == 0 {
                        byte.is_ascii_alphabetic() || byte == b'_'
                    } else {
                        byte.is_ascii_alphanumeric() || byte == b'_'
                    }
                })
            {
                return Err(format!(
                    "{}:{}: invalid test function name",
                    path.display(),
                    index + 1
                ));
            }
            if !rest[name.len()..].trim_start().starts_with("()") {
                return Err(format!(
                    "{}:{}: test functions cannot have parameters",
                    path.display(),
                    index + 1
                ));
            }
            if tests.iter().any(|test: &TestDefinition| test.name == name) {
                return Err(format!(
                    "{}:{}: duplicate test '{name}'",
                    path.display(),
                    index + 1
                ));
            }
            tests.push(TestDefinition { name: name.into() });
            awaiting_test = false;
            let after_parameters = line_offset + line.find("()").unwrap() + 2;
            let next = adamantium_lexer::Lexer::new(&source[after_parameters..]).next();
            if matches!(next, Some(Ok(token)) if token.kind == adamantium_lexer::TokenKind::LeftBrace)
            {
                output_line = line.replacen("()", "() result:None", 1);
            }
        }
        output.push_str(&output_line);
        output.push('\n');
    }
    if awaiting_test {
        return Err(format!(
            "{}: #[test] must annotate a function",
            path.display()
        ));
    }
    if tests.is_empty() {
        return Err(format!("{}: no #[test] functions found", path.display()));
    }
    Ok((output, tests, options))
}

#[cfg(test)]
mod test_directive_tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    fn project(source: &str) -> PathBuf {
        let root = env::temp_dir().join(format!(
            "adamantium-test-directives-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(root.join("code")).unwrap();
        fs::write(root.join("code/tests.ad"), source).unwrap();
        root
    }

    #[test]
    fn test_headers_can_span_lines_and_comments() {
        for declaration in [
            "fun works()\n{}",
            "fun works() // note\n{}",
            "fun works()\nresult:None {}",
            "fun works() /* note */\nr:None {}",
        ] {
            let root = project(&format!("#[test]\n{declaration}\n"));
            let (source, _, _) = test_source(&root).unwrap();
            fs::remove_dir_all(root).unwrap();
            let parsed = syntax::parse(&format!("{source}\nfun main() {{}}"));
            assert!(parsed.is_ok(), "{source}: {:?}", parsed.err());
        }
    }

    #[test]
    fn preserves_explicit_test_result_annotation() {
        let root = project("#[test]\nfun works() result:None {}\n");
        let (source, _, _) = test_source(&root).unwrap();
        fs::remove_dir_all(root).unwrap();
        assert_eq!(source.matches("result:None").count(), 1);
        assert!(syntax::parse(&format!("{source}\nfun main() {{}}")).is_ok());
    }

    #[test]
    fn parses_parallel_and_stop_directives() {
        let root = project(
            "&TestsFile:Parallel[3]\n&TestsFile:StopOnFailed:DontStopStarted\n#[test]\nfun works() {}\n",
        );
        let (_, tests, options) = test_source(&root).unwrap();
        assert_eq!(tests.len(), 1);
        assert_eq!(options.parallel, Some(3));
        assert_eq!(options.stop_on_failed, StopOnFailed::DontStopStarted);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rejects_invalid_test_file_directives() {
        for directive in [
            "&TestsFile:Parallel[0]",
            "&TestsFile:Parallel[no]",
            "&TestsFile:Unknown",
        ] {
            let root = project(&format!("{directive}\n#[test]\nfun works() {{}}\n"));
            assert!(test_source(&root).is_err(), "{directive}");
            fs::remove_dir_all(root).unwrap();
        }
    }
}

fn test_program(
    root: &Path,
    tests_source: &str,
    test: &TestDefinition,
) -> Result<(PathBuf, String, typed::Program, build_config::Config), String> {
    let config = build_config::Config::load(root, &build_config::Overrides::default())?;
    let options = frontend_options(&config);
    let (root, project_name, mut sources, bindings, professional) = project_sources(root, options)?;
    let main = sources
        .iter_mut()
        .find(|(module, _)| module.is_empty())
        .expect("main module is always loaded");
    main.1.push('\n');
    main.1.push_str(tests_source);
    main.1.push_str(&format!(
        "\nfun __adamantium_test_entry() result:None {{ {}(); }}\n",
        test.name
    ));
    let program = analyze_sources(&root, &sources, bindings, professional, options, &config)?;
    Ok((root, project_name, program, config))
}

fn list_tests(root: &Path) -> Result<(), String> {
    let canonical = root
        .canonicalize()
        .map_err(|error| format!("{}: {error}", root.display()))?;
    let (source, tests, _) = test_source(&canonical)?;
    for test in &tests {
        test_program(&canonical, &source, test)?;
        println!("{}", test.name);
    }
    Ok(())
}

fn run_tests(root: &Path, filter: Option<&str>, verbose: bool) -> Result<ExitCode, String> {
    let canonical = root
        .canonicalize()
        .map_err(|error| format!("{}: {error}", root.display()))?;
    let (source, all_tests, options) = test_source(&canonical)?;
    let tests = all_tests
        .into_iter()
        .filter(|test| filter.is_none_or(|filter| test.name == filter))
        .collect::<Vec<_>>();
    if tests.is_empty() {
        return Err(filter.map_or_else(
            || "no tests found".into(),
            |name| format!("test '{name}' was not found"),
        ));
    }
    println!(
        "running {} test{}",
        tests.len(),
        if tests.len() == 1 { "" } else { "s" }
    );
    let mut prepared = VecDeque::new();
    for (index, test) in tests.iter().enumerate() {
        let (root, project_name, program, config) = test_program(&canonical, &source, test)?;
        let output_name = format!("{}_test_{index}", project_name);
        let executable = emit_executable(
            &root,
            &output_name,
            &program,
            "__adamantium_test_entry",
            &output_name,
            optimizer::Level::default(),
            &config,
        )?;
        prepared.push_back((index, test.clone(), root, executable));
    }
    let worker_limit = match options.stop_on_failed {
        StopOnFailed::StopStarted => 1,
        _ => options.parallel.unwrap_or(1),
    }
    .max(1)
    .min(prepared.len());
    let queue = Mutex::new(prepared);
    let results = Mutex::new((0..tests.len()).map(|_| None).collect::<Vec<_>>());
    let stop = AtomicBool::new(false);
    thread::scope(|scope| {
        for _ in 0..worker_limit {
            let queue = &queue;
            let results = &results;
            let stop = &stop;
            scope.spawn(move || {
                loop {
                    if stop.load(Ordering::Acquire)
                        && options.stop_on_failed != StopOnFailed::Disabled
                    {
                        break;
                    }
                    let Some((index, test, root, executable)) = queue.lock().unwrap().pop_front()
                    else {
                        break;
                    };
                    let result = Command::new(executable).current_dir(root).output();
                    if result.as_ref().is_ok_and(|output| !output.status.success())
                        || result.is_err()
                    {
                        stop.store(true, Ordering::Release);
                    }
                    results.lock().unwrap()[index] = Some((test, result));
                }
            });
        }
    });
    let results = results
        .into_inner()
        .unwrap()
        .into_iter()
        .map(|result| result.map(|(test, output)| (test.name, output)))
        .collect();
    test_results::report(
        results,
        verbose,
        &mut std::io::stdout(),
        &mut std::io::stderr(),
    )
    .map_err(|error| error.to_string())
}

fn create_project(root: &Path) -> Result<(), String> {
    adamantium_project::create(root)
}

fn current_directory() -> Result<OsString, String> {
    env::current_dir()
        .map(Into::into)
        .map_err(|e| format!("could not read the current directory: {e}"))
}

fn no_more_args(mut args: impl Iterator<Item = OsString>) -> Result<(), String> {
    if args.next().is_some() {
        Err("too many arguments; use --help".into())
    } else {
        Ok(())
    }
}

fn build(root: &Path, level: optimizer::Level) -> Result<PathBuf, String> {
    let config = build_config::Config::load(root, &build_config::Overrides::default())?;
    let options = frontend_options(&config);
    let (root, name, sources, bindings, professional) = project_sources(root, options)?;
    let statements = analyze_sources(&root, &sources, bindings, professional, options, &config)?;
    emit_executable(&root, &name, &statements, "main", &name, level, &config)
}

fn emit_executable(
    root: &Path,
    project_name: &str,
    statements: &typed::Program,
    entry: &str,
    output_name: &str,
    level: optimizer::Level,
    memory_config: &build_config::Config,
) -> Result<PathBuf, String> {
    let _guard = configured_build::BuildLock::acquire(root.join(".adamantium-build-lock"))?;
    emit_configured(
        root,
        project_name,
        statements,
        entry,
        output_name,
        level,
        None,
        memory_config,
    )
}

#[allow(clippy::too_many_arguments)]
fn emit_configured(
    root: &Path,
    project_name: &str,
    statements: &typed::Program,
    entry: &str,
    output_name: &str,
    level: optimizer::Level,
    config: Option<&build_config::Config>,
    memory_config: &build_config::Config,
) -> Result<PathBuf, String> {
    let target = memory_config.assets_directory(root);
    fs::create_dir_all(&target).map_err(|e| e.to_string())?;
    let portable = config.map_or_else(portable_backend, |config| Ok(config.portable))?;
    let asm = target.join(format!("{output_name}.asm"));
    let obj = target.join(if cfg!(any(target_os = "linux", target_os = "macos")) {
        format!("{output_name}.o")
    } else {
        format!("{output_name}.obj")
    });
    let exe = target.join(if cfg!(any(target_os = "linux", target_os = "macos")) {
        output_name.to_string()
    } else {
        adamantium_linker::executable_name(output_name, true)
    });
    let runtime = target.join(if cfg!(windows) {
        "adamantium_runtime.lib"
    } else {
        "libadamantium_runtime.a"
    });
    let optimized = match config {
        Some(config) => optimizer::optimize_with_inlining(
            statements.clone(),
            entry,
            level,
            config.flag("inlining"),
        ),
        None => optimizer::optimize(statements.clone(), entry, level),
    }?;
    if portable {
        let runtime_bytes = include_bytes!(concat!(env!("OUT_DIR"), "/runtime.lib"));
        if runtime_bytes.is_empty() {
            return Err("this compiler build has no runtime for its host target".into());
        }
        fs::write(&runtime, runtime_bytes).map_err(|e| e.to_string())?;
        let source = target.join(format!("{output_name}.c"));
        fs::write(
            &source,
            configured_build::gc_source(
                native_target::source_text(
                    &optimized,
                    entry,
                    memory_config.text("garbage-collector") == "ownership",
                )?,
                Some(memory_config),
                true,
            ),
        )
        .map_err(|error| error.to_string())?;
        if config.is_some_and(|c| c.text("emit") == "c") {
            return Ok(source);
        }
        let mut compiler = Command::new(c_compiler());
        if cfg!(windows) {
            compiler.args(["-target", env!("ADAMANTIUM_HOST_TARGET")]);
        }
        compiler
            .args(["-std=c11", "-fno-strict-aliasing", "-c"])
            .arg(&source)
            .arg("-o")
            .arg(&obj);
        if let Some(config) = config {
            configured_build::compiler_options(&mut compiler, config);
        } else {
            compiler.arg(native_target::optimization_flag(level));
        }
        configured_build::object(&mut compiler, "portable C compiler", &source, &obj, config)?;
        if config.is_some_and(|c| c.text("emit") == "object") {
            return Ok(obj);
        }
        link_configured(&target, project_name, &obj, &runtime, &exe, config)?;
        return Ok(exe);
    }

    let optimize_assembly =
        config.map_or(level.optimizes_assembly(), |config| config.flag("peephole"));
    let ownership = memory_config.text("garbage-collector") == "ownership";
    let standalone = (optimize_assembly && !ownership)
        .then(|| codegen::standalone_assembly(&optimized, entry))
        .flatten();
    let runtime_free = standalone.is_some();
    let assembly = standalone.unwrap_or_else(|| {
        if ownership {
            codegen::assembly_entry_owned(&optimized, entry, optimize_assembly)
        } else {
            codegen::assembly_entry(&optimized, entry, optimize_assembly)
        }
    });
    fs::write(
        &asm,
        configured_build::gc_source(assembly, Some(memory_config), false),
    )
    .map_err(|e| e.to_string())?;
    if config.is_some_and(|c| c.text("emit") == "assembly") {
        return Ok(asm);
    }
    let mut command = Command::new(nasm_command());
    command.arg("-f").arg(if cfg!(target_os = "linux") {
        "elf64"
    } else if cfg!(target_os = "macos") {
        "macho64"
    } else {
        "win64"
    });
    if config.is_some_and(|c| c.flag("debug")) {
        command.arg("-g");
    }
    command.arg(&asm).arg("-o").arg(&obj);
    configured_build::object(&mut command, "NASM", &asm, &obj, config)?;
    if config.is_some_and(|c| c.text("emit") == "object") {
        return Ok(obj);
    }
    if runtime_free {
        standalone_link::link(&obj, &exe, config)?;
    } else {
        let runtime_bytes = include_bytes!(concat!(env!("OUT_DIR"), "/runtime.lib"));
        if runtime_bytes.is_empty() {
            return Err("this compiler build has no runtime for its host target".into());
        }
        fs::write(&runtime, runtime_bytes).map_err(|e| e.to_string())?;
        link_configured(&target, project_name, &obj, &runtime, &exe, config)?;
    }
    Ok(exe)
}

fn portable_backend() -> Result<bool, String> {
    match env::var("ADAMANTIUM_BACKEND").as_deref() {
        Ok("c") => Ok(true),
        Ok("nasm") if cfg!(target_arch = "x86_64") => Ok(false),
        Ok("nasm") => {
            Err("NASM backend requires an x86-64 target; use ADAMANTIUM_BACKEND=c".into())
        }
        Ok(other) => Err(format!("unknown backend '{other}'; expected c or nasm")),
        Err(env::VarError::NotPresent) => Ok(!cfg!(target_arch = "x86_64")),
        Err(error) => Err(format!("invalid ADAMANTIUM_BACKEND: {error}")),
    }
}

fn c_compiler() -> OsString {
    env::var_os("ADAMANTIUM_CC").unwrap_or_else(|| {
        if cfg!(windows) {
            "clang".into()
        } else {
            "cc".into()
        }
    })
}

fn check(root: &Path) -> Result<(), String> {
    analyze(root).map(|_| ())
}

fn doctor(root: &Path) -> Result<ExitCode, String> {
    println!("Adamantium doctor {}", env!("CARGO_PKG_VERSION"));
    let mut failures = 0usize;
    doctor_result(
        cfg!(all(
            any(
                target_os = "windows",
                target_os = "linux",
                target_os = "macos"
            ),
            any(target_arch = "x86_64", target_arch = "aarch64")
        )),
        format!("platform: {}-{}", env::consts::OS, env::consts::ARCH),
        "use a supported Windows, Linux, or macOS x86-64 or ARM64 build of Adamantium",
        &mut failures,
    );
    doctor_result(
        !include_bytes!(concat!(env!("OUT_DIR"), "/runtime.lib")).is_empty(),
        "embedded runtime: available".into(),
        "reinstall Adamantium because this executable has no embedded runtime",
        &mut failures,
    );
    doctor_result(
        adamantium_compiler::architecture_smoke_test("fun main").is_ok(),
        "compiler frontend: operational".into(),
        "reinstall Adamantium because the compiler self-check failed",
        &mut failures,
    );

    if portable_backend()? {
        let compiler = c_compiler();
        let summary = command_summary(&compiler, &["--version"]);
        doctor_result(
            summary.is_some(),
            format!(
                "C compiler: {}",
                summary.unwrap_or_else(|| format!("not found ({})", compiler.to_string_lossy()))
            ),
            "install Clang/GCC or set ADAMANTIUM_CC",
            &mut failures,
        );
    } else {
        let nasm = nasm_command();
        let nasm_check = command_summary(&nasm, &["--version"]);
        doctor_result(
            nasm_check.is_some(),
            format!(
                "NASM: {}",
                nasm_check.unwrap_or_else(|| format!("not found ({})", nasm.to_string_lossy()))
            ),
            "install NASM, use the portable distribution, or set ADAMANTIUM_NASM",
            &mut failures,
        );
    }

    let (linker, linker_arguments) = linker_probe();
    let linker_check = command_summary(&linker, &linker_arguments);
    doctor_result(
        linker_check.is_some(),
        format!(
            "linker: {}",
            linker_check.unwrap_or_else(|| format!("not found ({})", linker.to_string_lossy()))
        ),
        "use the portable distribution, install platform linker tools, or set ADAMANTIUM_LINKER",
        &mut failures,
    );

    if root.join("settings.toml").is_file() || root.join("project.toml").is_file() {
        match analyze(root) {
            Ok(_) => println!("[ok] project and package configuration: {}", root.display()),
            Err(error) => {
                failures += 1;
                println!("[error] project or package configuration: {error}");
                println!(
                    "        help: fix settings.toml, requirement.toml, and reported source errors"
                );
            }
        }
    } else {
        println!(
            "[skip] project configuration: no settings.toml or project.toml in {}",
            root.display()
        );
    }

    if failures == 0 {
        println!("Doctor found no problems.");
        Ok(ExitCode::SUCCESS)
    } else {
        println!("Doctor found {failures} blocking problem(s).");
        Ok(ExitCode::FAILURE)
    }
}

fn doctor_result(success: bool, message: String, help: &str, failures: &mut usize) {
    if success {
        println!("[ok] {message}");
    } else {
        *failures += 1;
        println!("[error] {message}");
        println!("        help: {help}");
    }
}

fn nasm_command() -> OsString {
    env::var_os("ADAMANTIUM_NASM").unwrap_or_else(|| {
        let bundled = portable_tools_directory()
            .map(|tools| tools.join(if cfg!(windows) { "nasm.exe" } else { "nasm" }));
        if let Some(bundled) = bundled
            && bundled.is_file()
        {
            return bundled.into_os_string();
        }
        let installed = PathBuf::from(
            env::var_os("ProgramFiles").unwrap_or_else(|| "C:\\Program Files".into()),
        )
        .join("NASM/nasm.exe");
        if installed.is_file() {
            installed.into_os_string()
        } else {
            "nasm".into()
        }
    })
}

fn linker_probe() -> (OsString, Vec<&'static str>) {
    if cfg!(windows) {
        let linker = windows_linker().unwrap_or_else(|| "lld-link.exe".into());
        let mut arguments = adamantium_linker::windows_linker_driver_arguments(&linker).to_vec();
        arguments.push("/?");
        (linker.into_os_string(), arguments)
    } else {
        if let Some(linker) = env::var_os("ADAMANTIUM_LINKER") {
            return (linker, vec!["--version"]);
        }
        if let Some(bundled) = portable_tools_directory()
            .map(|tools| tools.join("zig/zig"))
            .filter(|linker| linker.is_file())
        {
            return (bundled.into_os_string(), vec!["--version"]);
        }
        ("cc".into(), vec!["--version"])
    }
}

fn windows_linker() -> Option<PathBuf> {
    adamantium_linker::select_windows_linker_for_architecture(
        env::var_os("ADAMANTIUM_LINKER").map(PathBuf::from),
        portable_tools_directory().as_deref(),
        rust_sysroot().as_deref(),
        env::consts::ARCH,
    )
}

fn rust_sysroot() -> Option<PathBuf> {
    let output = Command::new("rustc")
        .args(["--print", "sysroot"])
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| PathBuf::from(String::from_utf8_lossy(&output.stdout).trim()))
}

fn command_summary(command: &OsString, arguments: &[&str]) -> Option<String> {
    let output = Command::new(command).args(arguments).output().ok()?;
    let text = if output.stdout.is_empty() {
        &output.stderr
    } else {
        &output.stdout
    };
    let first_line = String::from_utf8_lossy(text)
        .lines()
        .next()
        .unwrap_or("available")
        .trim()
        .to_owned();
    Some(if first_line.is_empty() {
        "available".into()
    } else {
        first_line
    })
}

fn clean_project(root: &Path) -> Result<(), String> {
    let requested_root = root;
    let root = requested_root
        .canonicalize()
        .map_err(|error| format!("{}: {error}", requested_root.display()))?;
    adamantium_project::read_manifest(&root).map_err(|errors| errors.join("\n"))?;
    let _guard = configured_build::BuildLock::acquire(root.join(".adamantium-build-lock"))?;
    let target = root.join("target");
    if !target.exists() {
        println!("Project is already clean");
        return Ok(());
    }
    let metadata = fs::symlink_metadata(&target)
        .map_err(|error| format!("could not inspect {}: {error}", target.display()))?;
    if metadata.file_type().is_symlink() {
        return Err(format!(
            "refusing to clean symbolic link {}",
            target.display()
        ));
    }
    if target.parent() != Some(root.as_path())
        || target.file_name().is_none_or(|name| name != "target")
    {
        return Err("refusing to clean a target outside the project root".into());
    }
    fs::remove_dir_all(&target)
        .map_err(|error| format!("could not clean {}: {error}", target.display()))?;
    println!("Cleaned {}", target.display());
    Ok(())
}

fn format_project(root: &Path) -> Result<usize, String> {
    let requested_root = root;
    let root = requested_root
        .canonicalize()
        .map_err(|e| format!("{}: {e}", requested_root.display()))?;
    if let Err(errors) = adamantium_project::read_manifest(&root) {
        return Err(diagnostics::multiple_errors(errors));
    }
    let mut files = Vec::new();
    collect_ad_files(&root.join("code"), &mut files)?;
    let mut pending_writes = Vec::new();
    for path in files {
        let original = fs::read_to_string(&path)
            .map_err(|error| format!("could not read {}: {error}", path.display()))?;
        let formatted = formatter::format_source(&original)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        if formatted != original {
            pending_writes.push((path, formatted));
        }
    }
    let changed = pending_writes.len();
    for (path, formatted) in pending_writes {
        fs::write(&path, formatted)
            .map_err(|error| format!("could not write {}: {error}", path.display()))?;
        println!("Formatted {}", display_path(&path));
    }
    Ok(changed)
}

fn display_path(path: &Path) -> String {
    let display = path.display().to_string();
    display.strip_prefix(r"\\?\").unwrap_or(&display).to_owned()
}

fn collect_ad_files(directory: &Path, files: &mut Vec<PathBuf>) -> Result<(), String> {
    let mut entries = fs::read_dir(directory)
        .map_err(|e| format!("could not read {}: {e}", directory.display()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("could not read {}: {e}", directory.display()))?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        let file_type = entry
            .file_type()
            .map_err(|e| format!("could not inspect {}: {e}", path.display()))?;
        if file_type.is_symlink() {
            continue;
        }
        if file_type.is_dir() {
            collect_ad_files(&path, files)?;
        } else if file_type.is_file() && path.extension().is_some_and(|extension| extension == "ad")
        {
            files.push(path);
        }
    }
    Ok(())
}

fn packages(table: &toml::Table) -> Result<Vec<Package>, String> {
    let Some(values) = table.get("packages").and_then(toml::Value::as_table) else {
        return Err("requirement.toml: expected a [packages] table".into());
    };
    if table.keys().any(|key| key != "packages") {
        return Err("requirement.toml: only the [packages] table is supported".into());
    }
    let mut result = Vec::new();
    for (source, value) in values {
        let value = value.as_str().ok_or_else(|| {
            format!("requirement.toml: package '{source}' version must be a string")
        })?;
        if source.ends_with(".wasm") {
            validate_package_alias(value)
                .map_err(|error| format!("requirement.toml: local package '{source}': {error}"))?;
            let relative_source = source
                .strip_prefix("./")
                .or_else(|| source.strip_prefix(".\\"))
                .unwrap_or(source);
            adamantium_packages::validate_relative_package_path(relative_source)
                .map_err(|error| format!("requirement.toml: local package '{source}': {error}"))?;
            result.push(Package {
                name: value.to_owned(),
                source: source.to_owned(),
                version: "local".into(),
            });
        } else {
            let requirement = adamantium_packages::Requirement::new(source, value)
                .map_err(|error| format!("requirement.toml: package '{source}': {error}"))?;
            result.push(Package {
                name: requirement.name,
                source: requirement.source,
                version: requirement.version.to_string(),
            });
        }
    }
    result.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(result)
}

fn validate_package_alias(name: &str) -> Result<(), String> {
    let mut characters = name.chars();
    if !characters
        .next()
        .is_some_and(|character| character.is_ascii_alphabetic() || character == '_')
        || !characters.all(|character| character.is_ascii_alphanumeric() || character == '_')
    {
        return Err(format!("module alias '{name}' is invalid"));
    }
    Ok(())
}

fn is_official_package_source(source: &str) -> bool {
    source
        .strip_prefix("https://github.com/")
        .and_then(|path| path.split_once('/'))
        .is_some_and(|(owner, _)| {
            owner.eq_ignore_ascii_case("AdmerPRO") || owner.eq_ignore_ascii_case("AdamantiumORG")
        })
}

fn community_package_warning(package: &Package) -> Option<String> {
    (!is_official_package_source(&package.source)).then(|| {
        format!(
            "warning: package '{}' is a community package and is not controlled by Adamantium",
            package.name
        )
    })
}

fn install_packages(root: &Path) -> Result<(), String> {
    let requested_root = root;
    let root = requested_root
        .canonicalize()
        .map_err(|error| format!("{}: {error}", requested_root.display()))?;
    let requirements = read_toml(&root.join("requirement.toml"))?;
    let requested = packages(&requirements)?;
    for package in requested
        .iter()
        .filter(|package| package.version == "local")
    {
        packages::validate_local_package(&root, package)?;
        println!("Validated local package {}", package.name);
    }
    let requested = requested
        .into_iter()
        .filter(|package| package.version != "local")
        .collect::<Vec<_>>();
    if requested.is_empty() {
        println!("No remote packages to install");
        return Ok(());
    }
    let downloader = env::var_os("ADAMANTIUM_CURL").unwrap_or_else(|| {
        if cfg!(windows) {
            "curl.exe".into()
        } else {
            "curl".into()
        }
    });
    let mut manifests = std::collections::BTreeMap::new();
    for package in &requested {
        collect_package_manifests(&root, package, &downloader, &mut manifests)?;
    }
    let roots = requested
        .iter()
        .map(|package| adamantium_packages::Requirement::new(&package.source, &package.version))
        .collect::<Result<Vec<_>, _>>()?;
    let lock = adamantium_packages::resolve(&roots, &manifests)?;
    let mut install_names = std::collections::BTreeMap::new();
    for locked in &lock.packages {
        let name = adamantium_packages::github_repository_name(&locked.source)?;
        if let Some(previous) = install_names.insert(name.clone(), locked.source.clone())
            && previous != locked.source
        {
            return Err(format!(
                "packages '{previous}' and '{}' use the same repository name '{name}'",
                locked.source
            ));
        }
    }
    for locked in &lock.packages {
        let repository_name = adamantium_packages::github_repository_name(&locked.source)?;
        let package = Package {
            name: repository_name,
            source: locked.source.clone(),
            version: locked.version.clone(),
        };
        if let Some(warning) = community_package_warning(&package) {
            eprintln!("{warning}");
        }
        let cache = package_cache_directory(&root, &package)?;
        ensure_safe_package_directory(&root, &cache)?;
        let tag = package_release_tag(&package.version);
        let checksums_path = cache.join(adamantium_packages::PACKAGE_CHECKSUMS);
        let checksums = read_package_text_limited(
            &checksums_path,
            adamantium_packages::MAX_CHECKSUM_BYTES,
            "package checksums",
        )?;
        let manifest_path = cache.join(adamantium_packages::PACKAGE_MANIFEST);
        reject_package_symlink(&manifest_path)?;
        let manifest_bytes = fs::read(&manifest_path)
            .map_err(|error| format!("could not read {}: {error}", manifest_path.display()))?;
        adamantium_packages::verify_checksum(
            &checksums,
            adamantium_packages::PACKAGE_MANIFEST,
            &manifest_bytes,
        )
        .map_err(|error| format!("package '{}': {error}", package.name))?;
        let cached_wasm = cache.join("adamantium_packet.wasm");
        reject_package_symlink(&cached_wasm)?;
        let cached_wasm_valid = fs::read(&cached_wasm).is_ok_and(|bytes| {
            adamantium_wasm::validate_package(&bytes).is_ok()
                && adamantium_packages::verify_checksum(
                    &checksums,
                    adamantium_packages::PACKAGE_WASM,
                    &bytes,
                )
                .is_ok()
        });
        if package.version == "nightly" || !cached_wasm_valid {
            let temporary = cache.join("adamantium_packet.wasm.download");
            let url = format!(
                "{}/releases/download/{tag}/adamantium_packet.wasm",
                package.source
            );
            download_package_file(&downloader, &url, &temporary, &package)?;
            let bytes = fs::read(&temporary)
                .map_err(|error| format!("could not read downloaded package: {error}"))?;
            if adamantium_wasm::validate_package(&bytes).is_err() {
                let _ = fs::remove_file(&temporary);
                return Err(format!(
                    "package '{}' did not contain a valid WebAssembly binary",
                    package.name
                ));
            }
            if let Err(error) = adamantium_packages::verify_checksum(
                &checksums,
                adamantium_packages::PACKAGE_WASM,
                &bytes,
            ) {
                let _ = fs::remove_file(&temporary);
                return Err(format!("package '{}': {error}", package.name));
            }
            replace_file(&temporary, &cached_wasm)?;
        }
        let directory = root
            .join("packages")
            .join(&package.name)
            .join(&package.version);
        ensure_safe_package_directory(&root, &directory)?;
        let destination = directory.join("adamantium_packet.wasm");
        let manifest_destination = directory.join("adamantium_packet.toml");
        copy_package_file(&cached_wasm, &destination)?;
        copy_package_file(&cache.join("adamantium_packet.toml"), &manifest_destination)?;
        println!("Installed {} {}", package.name, package.version);
    }
    fs::write(root.join("adamantium.lock"), lock.render()?)
        .map_err(|error| format!("could not write adamantium.lock: {error}"))?;
    println!(
        "Installed {} package{}",
        lock.packages.len(),
        if lock.packages.len() == 1 { "" } else { "s" }
    );
    Ok(())
}

fn prepare_package_release(root: &Path) -> Result<adamantium_packages::ReleaseBundle, String> {
    adamantium_packages::generate_release(
        &root.join(adamantium_packages::PACKAGE_MANIFEST),
        &root.join(adamantium_packages::PACKAGE_WASM),
        &root.join("target/package-release"),
    )
}

fn publish_package_release(root: &Path) -> Result<(), String> {
    let bundle = prepare_package_release(root)?;
    let exists = Command::new("gh")
        .args(["release", "view", &bundle.tag])
        .current_dir(root)
        .status()
        .map_err(|error| format!("could not run GitHub CLI: {error}"))?
        .success();
    let mut command = Command::new("gh");
    command.current_dir(root);
    if exists {
        command.args(["release", "upload", &bundle.tag]);
        command.args(&bundle.assets).arg("--clobber");
    } else {
        command.args(["release", "create", &bundle.tag]);
        command
            .args(&bundle.assets)
            .args(["--generate-notes", "--target", "HEAD"]);
    }
    execute(&mut command, "GitHub Release publishing")?;
    println!("Published {}", bundle.tag);
    Ok(())
}

fn collect_package_manifests(
    root: &Path,
    package: &Package,
    downloader: &std::ffi::OsStr,
    manifests: &mut std::collections::BTreeMap<String, adamantium_packages::Manifest>,
) -> Result<(), String> {
    if manifests.contains_key(&package.source) {
        return Ok(());
    }
    let cache = package_cache_directory(root, package)?;
    ensure_safe_package_directory(root, &cache)?;
    let manifest_path = cache.join("adamantium_packet.toml");
    let checksums_path = cache.join(adamantium_packages::PACKAGE_CHECKSUMS);
    let manifest = match fs::read(&manifest_path)
        .ok()
        .filter(|bytes| bytes.len() <= adamantium_packages::MAX_MANIFEST_BYTES)
        .and_then(|bytes| {
            let checksums = read_package_text_limited(
                &checksums_path,
                adamantium_packages::MAX_CHECKSUM_BYTES,
                "package checksums",
            )
            .ok()?;
            adamantium_packages::verify_checksum(
                &checksums,
                adamantium_packages::PACKAGE_MANIFEST,
                &bytes,
            )
            .ok()?;
            String::from_utf8(bytes).ok()
        })
        .and_then(|source| adamantium_packages::Manifest::parse(&source).ok())
        .filter(|manifest| {
            package.version != "nightly" && manifest.package.version == package.version
        }) {
        Some(manifest) => {
            packages::validate_manifest(&manifest_path, &package.version)?;
            manifest
        }
        None => {
            let temporary = cache.join("adamantium_packet.toml.download");
            let checksums_temporary = cache.join("SHA256SUMS.download");
            let tag = package_release_tag(&package.version);
            let url = format!(
                "{}/releases/download/{tag}/adamantium_packet.toml",
                package.source
            );
            download_package_file(downloader, &url, &temporary, package)?;
            let checksums_url = format!("{}/releases/download/{tag}/SHA256SUMS", package.source);
            if let Err(error) =
                download_package_file(downloader, &checksums_url, &checksums_temporary, package)
            {
                let _ = fs::remove_file(&temporary);
                return Err(error);
            }
            let bytes = read_package_file_limited(
                &temporary,
                adamantium_packages::MAX_MANIFEST_BYTES,
                "package manifest",
            )?;
            let checksums = read_package_text_limited(
                &checksums_temporary,
                adamantium_packages::MAX_CHECKSUM_BYTES,
                "package checksums",
            )?;
            if let Err(error) = adamantium_packages::verify_checksum(
                &checksums,
                adamantium_packages::PACKAGE_MANIFEST,
                &bytes,
            ) {
                let _ = fs::remove_file(&temporary);
                let _ = fs::remove_file(&checksums_temporary);
                return Err(format!("package '{}': {error}", package.name));
            }
            let source = String::from_utf8(bytes)
                .map_err(|_| "package manifest is not valid UTF-8".to_string())?;
            let manifest = adamantium_packages::Manifest::parse(&source)?;
            if package.version != "nightly" && manifest.package.version != package.version {
                return Err(format!(
                    "package '{}' manifest declares version {}, expected {}",
                    package.name, manifest.package.version, package.version
                ));
            }
            packages::validate_manifest(&temporary, &package.version)?;
            replace_file(&temporary, &manifest_path)?;
            replace_file(&checksums_temporary, &checksums_path)?;
            manifest
        }
    };
    manifests.insert(package.source.clone(), manifest.clone());
    for (source, version) in &manifest.dependencies {
        let dependency = adamantium_packages::Requirement::new(source, version)?;
        collect_package_manifests(
            root,
            &Package {
                name: dependency.name,
                source: dependency.source,
                version: dependency.version.to_string(),
            },
            downloader,
            manifests,
        )?;
    }
    Ok(())
}

fn package_release_tag(version: &str) -> String {
    if version == "nightly" {
        "adamantium_packet_nightly".into()
    } else {
        format!("adamantium_packet_{}", version.replace('.', "_"))
    }
}

fn package_cache_directory(root: &Path, package: &Package) -> Result<PathBuf, String> {
    let (owner, repository) = adamantium_packages::github_repository_parts(&package.source)?;
    Ok(root
        .join("packages")
        .join(".cache")
        .join(owner)
        .join(repository)
        .join(&package.version))
}

fn ensure_safe_package_directory(root: &Path, directory: &Path) -> Result<(), String> {
    let packages = root.join("packages");
    if !directory.starts_with(&packages) {
        return Err("package directory escapes the project package root".into());
    }
    let relative = directory
        .strip_prefix(root)
        .map_err(|_| "package directory escapes the project root".to_string())?;
    let mut current = root.to_path_buf();
    for component in relative.components() {
        current.push(component);
        if current.exists() {
            if fs::symlink_metadata(&current)
                .map_err(|error| format!("could not inspect {}: {error}", current.display()))?
                .file_type()
                .is_symlink()
            {
                return Err(format!(
                    "package path '{}' contains a symbolic link",
                    current.display()
                ));
            }
        } else {
            fs::create_dir(&current)
                .map_err(|error| format!("could not create {}: {error}", current.display()))?;
        }
    }
    Ok(())
}

fn read_package_file_limited(path: &Path, maximum: usize, label: &str) -> Result<Vec<u8>, String> {
    let metadata =
        fs::metadata(path).map_err(|error| format!("could not inspect {label}: {error}"))?;
    if metadata.len() > maximum as u64 {
        let _ = fs::remove_file(path);
        return Err(format!("{label} exceeds {maximum} bytes"));
    }
    fs::read(path).map_err(|error| format!("could not read {label}: {error}"))
}

fn read_package_text_limited(path: &Path, maximum: usize, label: &str) -> Result<String, String> {
    String::from_utf8(read_package_file_limited(path, maximum, label)?)
        .map_err(|_| format!("{label} is not valid UTF-8"))
}

fn replace_file(source: &Path, destination: &Path) -> Result<(), String> {
    if destination.exists() {
        fs::remove_file(destination)
            .map_err(|error| format!("could not replace {}: {error}", destination.display()))?;
    }
    fs::rename(source, destination)
        .map_err(|error| format!("could not install {}: {error}", destination.display()))
}

fn reject_package_symlink(path: &Path) -> Result<(), String> {
    if path.exists()
        && fs::symlink_metadata(path)
            .map_err(|error| format!("could not inspect {}: {error}", path.display()))?
            .file_type()
            .is_symlink()
    {
        return Err(format!(
            "package file '{}' is a symbolic link",
            path.display()
        ));
    }
    Ok(())
}

fn copy_package_file(source: &Path, destination: &Path) -> Result<(), String> {
    reject_package_symlink(source)?;
    if destination.exists() {
        fs::remove_file(destination)
            .map_err(|error| format!("could not replace {}: {error}", destination.display()))?;
    }
    fs::copy(source, destination)
        .map(|_| ())
        .map_err(|error| format!("could not install {}: {error}", destination.display()))
}

fn download_package_file(
    downloader: &std::ffi::OsStr,
    url: &str,
    destination: &Path,
    package: &Package,
) -> Result<(), String> {
    if fs::symlink_metadata(destination).is_ok() {
        fs::remove_file(destination).map_err(|error| {
            format!(
                "could not clear temporary package file {}: {error}",
                destination.display()
            )
        })?;
    }
    let status = Command::new(downloader)
        .args([
            "-fL",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--output",
        ])
        .arg(destination)
        .arg(url)
        .status()
        .map_err(|error| format!("could not download package '{}': {error}", package.name))?;
    if !status.success() {
        let _ = fs::remove_file(destination);
        return Err(format!(
            "failed to download package '{}' version {} from {url}",
            package.name, package.version
        ));
    }
    Ok(())
}

fn analyze(root: &Path) -> Result<(PathBuf, String, typed::Program), String> {
    analyze_configured(root, None)
}

fn analyze_configured(
    root: &Path,
    config: Option<&build_config::Config>,
) -> Result<(PathBuf, String, typed::Program), String> {
    let options = load_frontend_options(root, config)?;
    let (root, name, sources, bindings, professional) = project_sources(root, options)?;
    let statements = analyze_sources_configured(
        &root,
        &sources,
        bindings,
        professional,
        config,
        options,
        config.is_some(),
    )?;
    Ok((root, name, statements))
}

fn project_sources(
    root: &Path,
    options: adamantium_compiler::FrontendOptions,
) -> Result<ProjectSources, String> {
    let requested_root = root;
    let root = requested_root
        .canonicalize()
        .map_err(|e| format!("{}: {e}", requested_root.display()))?;
    let manifest = adamantium_project::read_manifest(&root);
    let mut errors = manifest.as_ref().err().cloned().unwrap_or_default();
    let requirements = read_toml(&root.join("requirement.toml"))?;
    let packages = match packages(&requirements) {
        Ok(packages) => packages,
        Err(error) => {
            errors.push(error);
            Vec::new()
        }
    };
    if !errors.is_empty() {
        return Err(diagnostics::multiple_errors(errors));
    }
    let manifest = manifest.expect("validated project manifest");
    let packages = packages_from_lock(&root, packages)?;
    let local_package_names = packages
        .iter()
        .filter(|package| package.version == "local")
        .map(|package| package.name.as_str())
        .collect::<std::collections::HashSet<_>>();
    let mut sources = load_modules(&root.join("code"), &local_package_names, options)?;
    if manifest.professional {
        for (module, source) in &sources {
            syntax::validate_professional(source).map_err(|error| {
                let file = if module.is_empty() { "main" } else { module };
                format!(
                    "{}:{}",
                    root.join(format!("code/{file}.ad")).display(),
                    error
                )
            })?;
        }
    }
    let bindings = packages::load_bindings(&root, &packages, &mut sources)?;
    Ok((
        root,
        manifest.name,
        sources,
        bindings,
        manifest.professional,
    ))
}

fn packages_from_lock(root: &Path, direct: Vec<Package>) -> Result<Vec<Package>, String> {
    let (local, direct): (Vec<_>, Vec<_>) = direct
        .into_iter()
        .partition(|package| package.version == "local");
    let path = root.join("adamantium.lock");
    if !path.exists() {
        return Ok(local.into_iter().chain(direct).collect());
    }
    let lock = adamantium_packages::Lockfile::read(&path)?;
    for requirement in &direct {
        if !lock.packages.iter().any(|package| {
            package.source == requirement.source && package.version == requirement.version
        }) {
            return Err(format!(
                "adamantium.lock is out of date for package '{}'; run 'adamantium install'",
                requirement.name
            ));
        }
    }
    let remote = lock
        .packages
        .into_iter()
        .map(|package| {
            Ok(Package {
                name: adamantium_packages::github_repository_name(&package.source)?,
                source: package.source,
                version: package.version,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(local.into_iter().chain(remote).collect())
}

fn analyze_sources(
    root: &Path,
    sources: &[(String, String)],
    bindings: Vec<packages::Binding>,
    professional: bool,
    options: adamantium_compiler::FrontendOptions,
    config: &build_config::Config,
) -> Result<typed::Program, String> {
    analyze_sources_configured(
        root,
        sources,
        bindings,
        professional,
        Some(config),
        options,
        false,
    )
}

fn analyze_sources_configured(
    root: &Path,
    sources: &[(String, String)],
    bindings: Vec<packages::Binding>,
    professional: bool,
    config: Option<&build_config::Config>,
    options: adamantium_compiler::FrontendOptions,
    build_policies: bool,
) -> Result<typed::Program, String> {
    let loaded = if config.is_none() {
        Some(build_config::Config::load(
            root,
            &build_config::Overrides::default(),
        )?)
    } else {
        None
    };
    let config = config.or(loaded.as_ref());
    let source_path = root.join("code/main.ad");
    let mut frontend_errors = Vec::new();
    for (module, source) in sources {
        let path = if module.is_empty() {
            source_path.clone()
        } else {
            root.join("code").join(module).with_extension("ad")
        };
        frontend_errors.extend(diagnostics::render_diagnostics(
            &adamantium_compiler::frontend_diagnostics_with_options(source, options),
            &path,
            source,
        ));
    }
    if !frontend_errors.is_empty() {
        return Err(diagnostics::multiple_errors(frontend_errors));
    }
    let report = syntax::DiagnosticReport::default();
    let parsed =
        syntax::parse_modules_with_report(sources, professional, &report).map_err(|error| {
            if let Some(located) = report.into_inner() {
                let path = if located.module.is_empty() {
                    source_path.clone()
                } else {
                    root.join("code").join(&located.module).with_extension("ad")
                };
                let source = sources
                    .iter()
                    .find(|(module, _)| *module == located.module)
                    .map_or("", |(_, source)| source.as_str());
                diagnostics::render_diagnostic(&located.diagnostic, &path, source)
            } else {
                format!("{}:{error}", source_path.display())
            }
        })?;
    let mut parsed = parsed;
    for function in &mut parsed.functions {
        if bindings
            .iter()
            .any(|binding| binding.canonical == function.name)
        {
            function.async_kind = syntax::AsyncKind::HostOnly;
        }
    }
    let mut statements = typed::check_module_diagnostic(&parsed, sources).map_err(|located| {
        let path = if located.module.is_empty() {
            source_path.clone()
        } else {
            root.join("code").join(&located.module).with_extension("ad")
        };
        let source = sources
            .iter()
            .find(|(module, _)| *module == located.module)
            .map_or("", |(_, source)| source.as_str());
        diagnostics::render_diagnostic(&located.diagnostic, &path, source)
    })?;
    if let Some(config) = config.filter(|_| build_policies) {
        let reports = memory_analysis::analyze(&parsed, config);
        let mut errors = Vec::new();
        for (position, diagnostic) in reports {
            let (module, source) = &sources[position.module()];
            let path = if module.is_empty() {
                source_path.clone()
            } else {
                root.join("code").join(module).with_extension("ad")
            };
            let rendered = diagnostics::render_diagnostic(&diagnostic, &path, source);
            if diagnostic.severity == adamantium_diagnostics::Severity::Error {
                errors.push(rendered);
            } else {
                eprintln!("{}", diagnostics::warning_text(&rendered));
            }
        }
        if !errors.is_empty() {
            return Err(diagnostics::multiple_errors(errors));
        }
    }
    statements.package_functions = bindings
        .into_iter()
        .map(|binding| (binding.canonical, binding.function))
        .collect();
    if config.is_some_and(|config| config.text("garbage-collector") == "ownership") {
        typed::aom::scopes::validate(&statements, &parsed)?;
    }
    let warning_paths = sources
        .iter()
        .map(|(module, _)| {
            if module.is_empty() {
                source_path.clone()
            } else {
                root.join("code").join(module).with_extension("ad")
            }
            .display()
            .to_string()
        })
        .collect::<Vec<_>>();
    let mut warning_renderers = std::collections::HashMap::new();
    for warning in diagnostics::warning_reports(&parsed) {
        let module = warning.position.module();
        if let Some((_, source)) = sources.get(module) {
            let renderer = warning_renderers.entry(module).or_insert_with(|| {
                adamantium_diagnostics::Renderer::new(&warning_paths[module], source, false)
            });
            eprintln!(
                "{}",
                diagnostics::warning_text(&diagnostics::render_indexed(
                    &warning.diagnostic,
                    renderer
                ))
            );
        } else {
            eprintln!(
                "{}",
                diagnostics::warning_text(&warning.position.error(format!(
                    "warning[{}]: {}",
                    warning.diagnostic.code, warning.diagnostic.message
                )))
            );
        }
    }
    Ok(statements)
}

fn load_frontend_options(
    root: &Path,
    config: Option<&build_config::Config>,
) -> Result<adamantium_compiler::FrontendOptions, String> {
    match config {
        Some(config) => Ok(frontend_options(config)),
        None => {
            let config = build_config::Config::load(root, &build_config::Overrides::default())?;
            Ok(frontend_options(&config))
        }
    }
}

fn frontend_options(config: &build_config::Config) -> adamantium_compiler::FrontendOptions {
    adamantium_compiler::FrontendOptions {
        foreign_language_suggestions: config
            .values
            .get("foreign_language_suggestions")
            .and_then(toml::Value::as_bool)
            .unwrap_or(true),
    }
}

fn load_modules(
    code: &Path,
    local_packages: &std::collections::HashSet<&str>,
    options: adamantium_compiler::FrontendOptions,
) -> Result<Vec<(String, String)>, String> {
    adamantium_project::load_modules_with_paths(code, |path, source| {
        let diagnostics = adamantium_compiler::frontend_diagnostics_with_options(source, options);
        if !diagnostics.is_empty() {
            return Err(diagnostics::multiple_errors(
                diagnostics::render_diagnostics(&diagnostics, path, source),
            ));
        }
        syntax::module_dependencies(source)
            .map(|modules| {
                modules
                    .into_iter()
                    .filter(|module| {
                        !matches!(
                            module.as_str(),
                            "std/async"
                                | "std/io"
                                | "std/collections"
                                | "std/math"
                                | "std/random"
                                | "std/lists"
                                | "std/stats"
                        ) && !local_packages.contains(module.as_str())
                    })
                    .collect()
            })
            .map_err(|error| format!("{}:{error}", path.display()))
    })
}

fn link_configured(
    target: &Path,
    _name: &str,
    obj: &Path,
    runtime: &Path,
    exe: &Path,
    config: Option<&build_config::Config>,
) -> Result<(), String> {
    if cfg!(target_os = "linux") {
        let libraries = include_str!(concat!(env!("OUT_DIR"), "/runtime-libraries.txt"));
        let auxiliary = extract_runtime_auxiliary_libraries(target)?;
        let configured = env::var_os("ADAMANTIUM_LINKER");
        let bundled = portable_tools_directory()
            .map(|tools| tools.join("zig/zig"))
            .filter(|linker| linker.is_file());
        let use_bundled_zig = configured.is_none()
            && bundled.is_some()
            && config.is_none_or(|config| config.text("mode") == "auto");
        let mut command = Command::new(
            configured
                .or_else(|| {
                    use_bundled_zig
                        .then(|| bundled.clone())
                        .flatten()
                        .map(PathBuf::into_os_string)
                })
                .unwrap_or_else(|| "cc".into()),
        );
        if use_bundled_zig {
            command.arg("cc");
            if cfg!(target_env = "musl") {
                command.args([
                    "-target",
                    if cfg!(target_arch = "aarch64") {
                        "aarch64-linux-musl"
                    } else {
                        "x86_64-linux-musl"
                    },
                ]);
            }
        }
        if cfg!(target_env = "musl") {
            command.arg("-static");
        }
        command.arg("-no-pie").arg(obj).arg(runtime);
        if let Some(config) = config {
            configured_build::linker_options(&mut command, config)?;
        }
        command
            .args(
                runtime_linker_arguments(libraries)
                    .into_iter()
                    .map(|library| {
                        auxiliary
                            .iter()
                            .find(|path| path.file_name().is_some_and(|name| name == library))
                            .map_or_else(|| OsString::from(library), |path| path.as_os_str().into())
                    }),
            )
            .arg("-o")
            .arg(exe);
        return execute(&mut command, "Linux C linker");
    }
    if cfg!(target_os = "macos") {
        let libraries = include_str!(concat!(env!("OUT_DIR"), "/runtime-libraries.txt"));
        let linker = env::var_os("ADAMANTIUM_LINKER").unwrap_or_else(|| "cc".into());
        let mut command = Command::new(linker);
        command
            .arg("-Wl,-no_pie")
            .arg(obj)
            .arg(runtime)
            .args(runtime_linker_arguments(libraries))
            .arg("-o")
            .arg(exe);
        return execute(&mut command, "macOS C linker");
    }
    let mut arguments = vec![
        OsString::from("/nologo"),
        OsString::from(if cfg!(target_arch = "aarch64") {
            "/machine:arm64"
        } else {
            "/machine:x64"
        }),
        OsString::from("/subsystem:console"),
        OsString::from("/dynamicbase"),
        OsString::from("/nxcompat"),
        format!("/out:{}", exe.display()).into(),
        obj.as_os_str().into(),
        runtime.as_os_str().into(),
    ];
    if config.is_some_and(|config| config.flag("debug")) {
        arguments.push("/debug".into());
    }
    let auxiliary = extract_runtime_auxiliary_libraries(target)?;
    arguments.extend(
        include_str!(concat!(env!("OUT_DIR"), "/runtime-libraries.txt"))
            .split_whitespace()
            .map(|library| {
                auxiliary
                    .iter()
                    .find(|path| path.file_name().is_some_and(|name| name == library))
                    .map_or_else(|| OsString::from(library), |path| path.as_os_str().into())
            }),
    );
    arguments.push("kernel32.lib".into());

    if let Some(tools) = portable_tools_directory()
        && tools.join("lib").is_dir()
    {
        arguments.push(format!("/libpath:{}", tools.join("lib").display()).into());
    }
    let linker = windows_linker().ok_or(
        "could not find lld-link; use the Adamantium portable distribution or set ADAMANTIUM_LINKER",
    )?;
    let mut command = Command::new(&linker);
    command
        .args(adamantium_linker::windows_linker_driver_arguments(&linker))
        .args(&arguments);
    execute(&mut command, "LLVM Windows linker")
}

fn runtime_linker_arguments(libraries: &str) -> Vec<&str> {
    libraries.split_whitespace().collect()
}

#[cfg(test)]
mod linker_tests {
    use super::runtime_linker_arguments;

    #[test]
    fn linux_linker_keeps_rust_runtime_libraries() {
        let libraries = "-lgcc_s -lutil -lrt -lpthread -lm -ldl -lc";
        assert_eq!(
            runtime_linker_arguments(libraries),
            [
                "-lgcc_s",
                "-lutil",
                "-lrt",
                "-lpthread",
                "-lm",
                "-ldl",
                "-lc"
            ]
        );
    }

    #[test]
    fn macos_linker_preserves_framework_pairs() {
        assert_eq!(
            runtime_linker_arguments("-framework Security -framework CoreFoundation -liconv"),
            [
                "-framework",
                "Security",
                "-framework",
                "CoreFoundation",
                "-liconv"
            ]
        );
    }
}

fn portable_tools_directory() -> Option<PathBuf> {
    env::current_exe()
        .ok()
        .and_then(|executable| executable.parent().map(|parent| parent.join("tools")))
}

fn extract_runtime_auxiliary_libraries(target: &Path) -> Result<Vec<PathBuf>, String> {
    let bundle = include_bytes!(concat!(env!("OUT_DIR"), "/runtime-auxiliary-libraries.bin"));
    let mut cursor = 0;
    let mut paths = Vec::new();
    while cursor < bundle.len() {
        if bundle.len() - cursor < 12 {
            return Err("embedded runtime library bundle is invalid".into());
        }
        let name_length =
            u32::from_le_bytes(bundle[cursor..cursor + 4].try_into().unwrap()) as usize;
        cursor += 4;
        let data_length =
            u64::from_le_bytes(bundle[cursor..cursor + 8].try_into().unwrap()) as usize;
        cursor += 8;
        if bundle.len() - cursor < name_length + data_length {
            return Err("embedded runtime library bundle is invalid".into());
        }
        let name = std::str::from_utf8(&bundle[cursor..cursor + name_length])
            .map_err(|_| "embedded runtime library name is invalid")?;
        cursor += name_length;
        let path = target.join(name);
        fs::write(&path, &bundle[cursor..cursor + data_length])
            .map_err(|error| format!("{}: {error}", path.display()))?;
        cursor += data_length;
        paths.push(path);
    }
    Ok(paths)
}

fn read_toml(path: &Path) -> Result<toml::Table, String> {
    adamantium_project::read_toml(path)
}

fn execute(command: &mut Command, label: &str) -> Result<(), String> {
    let status = command
        .status()
        .map_err(|e| format!("could not run {label}: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{label} failed ({status})"))
    }
}

#[cfg(test)]
mod package_tests {
    use super::*;

    #[test]
    fn parses_github_wasm_packages_and_versions() {
        let table = r#"[packages]
"https://github.com/AdmerPRO/Math" = "1.2.3"
"https://github.com/community/text-tools" = "0.4.0"
"https://github.com/AdamantiumORG/Json" = "nightly"
"#
        .parse::<toml::Table>()
        .unwrap();
        assert_eq!(
            packages(&table).unwrap(),
            [
                Package {
                    name: "Json".into(),
                    source: "https://github.com/AdamantiumORG/Json".into(),
                    version: "nightly".into(),
                },
                Package {
                    name: "Math".into(),
                    source: "https://github.com/AdmerPRO/Math".into(),
                    version: "1.2.3".into(),
                },
                Package {
                    name: "text-tools".into(),
                    source: "https://github.com/community/text-tools".into(),
                    version: "0.4.0".into(),
                },
            ]
        );
    }

    #[test]
    fn parses_local_wasm_packages_with_module_aliases() {
        let table = r#"[packages]
"./packages/tools.wasm" = "ProjectTools"
"#
        .parse::<toml::Table>()
        .unwrap();
        assert_eq!(
            packages(&table).unwrap(),
            [Package {
                name: "ProjectTools".into(),
                source: "./packages/tools.wasm".into(),
                version: "local".into(),
            }]
        );
        for invalid in [
            "[packages]\n\"../tools.wasm\"=\"Tools\"",
            "[packages]\n\"./tools.wasm\"=\"bad-name\"",
        ] {
            assert!(packages(&invalid.parse().unwrap()).is_err(), "{invalid}");
        }
    }

    #[test]
    fn identifies_official_package_owners() {
        assert!(is_official_package_source(
            "https://github.com/AdmerPRO/Math"
        ));
        assert!(is_official_package_source(
            "https://github.com/AdamantiumORG/Math"
        ));
        assert!(!is_official_package_source(
            "https://github.com/community/Math"
        ));
    }

    #[test]
    fn warns_about_community_packages() {
        let community = Package {
            name: "some.package".into(),
            source: "https://github.com/community/some.package".into(),
            version: "1.0.0".into(),
        };
        assert_eq!(
            community_package_warning(&community).as_deref(),
            Some(
                "warning: package 'some.package' is a community package and is not controlled by Adamantium"
            )
        );

        let official = Package {
            name: "Math".into(),
            source: "https://github.com/AdamantiumORG/Math".into(),
            version: "1.0.0".into(),
        };
        assert_eq!(community_package_warning(&official), None);
    }

    #[test]
    fn rejects_invalid_package_sources_and_versions() {
        for manifest in [
            "[packages]\n\"https://gitlab.com/Other/Name\"=\"1.0.0\"",
            "[packages]\n\"https://github.com/Owner/Name/extra\"=\"1.0.0\"",
            "[packages]\n\"https://github.com/AdmerPRO/../Name\"=\"1.0.0\"",
            "[packages]\n\"https://github.com/AdmerPRO/Name\"=\"latest\"",
        ] {
            assert!(packages(&manifest.parse().unwrap()).is_err(), "{manifest}");
        }
    }

    #[test]
    fn selects_the_nightly_release_tag() {
        assert_eq!(package_release_tag("nightly"), "adamantium_packet_nightly");
        assert_eq!(package_release_tag("1.2.3"), "adamantium_packet_1_2_3");
    }
}

#[cfg(test)]
mod diagnostic_option_tests {
    use super::*;

    #[test]
    fn preserves_color_arguments_forwarded_to_run_programs() {
        let mut arguments = ["run", "/project", "--color", "blue"]
            .map(OsString::from)
            .to_vec();
        let original = arguments.clone();
        global_options(&mut arguments).unwrap();
        assert_eq!(arguments, original);
    }
}
