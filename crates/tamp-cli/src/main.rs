//! `tamp` command-line driver. Commands and exit codes are documented in
//! docs/cli.md.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use tamp_codegen::OptLevel;
use tamp_diagnostics::{Diagnostic, LineIndex, Phase, codes, render_human, render_json, render_json_summary};
use tamp_ir::interp::{self, InterpError, Limits, Outcome};
use tamp_ir::ir::TRAP_EXIT_STATUS;

const USAGE: &str = "\
usage: tamp <command> [options] <file.tamp>

commands:
  check     parse and type-check
  fmt       print the canonical form (--pretty for the indented layout)
  emit-ir   print the verified IR
  build     compile to a native executable (-o <path>)
  run       build to a temporary executable and run it (not sandboxed)
  interp    run with the reference interpreter
            (--fuel <n>, --max-call-depth <n>, --max-memory <bytes>)

options:
  --diagnostics=human|json   diagnostic format on stderr (default: human)
  -O0                        disable inlining, loop rotation and backend
                             optimizations
  --version                  print the compiler version
";

const EXIT_ERRORS: u8 = 1;
const EXIT_USAGE: u8 = 2;
const EXIT_TOOLCHAIN: u8 = 3;
const EXIT_LIMIT: u8 = 4;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Format {
    Human,
    Json,
}

struct Args {
    command: String,
    file: PathBuf,
    format: Format,
    output: Option<PathBuf>,
    opt: OptLevel,
    pretty: bool,
    drop_comments: bool,
    limits: Limits,
}

fn usage_error(msg: &str) -> ExitCode {
    eprintln!("tamp: {msg}\n\n{USAGE}");
    ExitCode::from(EXIT_USAGE)
}

fn parse_args(raw: Vec<String>) -> Result<Args, String> {
    let mut it = raw.into_iter();
    let command = it.next().ok_or("missing command")?;
    let mut file = None;
    let mut format = Format::Human;
    let mut output = None;
    let mut opt = OptLevel::Speed;
    let mut pretty = false;
    let mut drop_comments = false;
    let mut limits = Limits::default();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--diagnostics=human" => format = Format::Human,
            "--diagnostics=json" => format = Format::Json,
            "-O0" => opt = OptLevel::None,
            "--pretty" => pretty = true,
            "--drop-comments" => drop_comments = true,
            "-o" => output = Some(PathBuf::from(it.next().ok_or("-o needs a path")?)),
            "--fuel" => {
                let v = it.next().ok_or("--fuel needs a number")?;
                limits.fuel = v.parse().map_err(|_| format!("invalid --fuel value `{v}`"))?;
            }
            "--max-memory" => {
                let v = it.next().ok_or("--max-memory needs a number of bytes")?;
                limits.max_memory = v
                    .parse()
                    .map_err(|_| format!("invalid --max-memory value `{v}`"))?;
            }
            "--max-call-depth" => {
                let v = it.next().ok_or("--max-call-depth needs a number")?;
                limits.max_call_depth = v
                    .parse()
                    .map_err(|_| format!("invalid --max-call-depth value `{v}`"))?;
            }
            s if s.starts_with('-') => return Err(format!("unknown option `{s}`")),
            _ if file.is_none() => file = Some(PathBuf::from(a)),
            _ => return Err(format!("unexpected argument `{a}`")),
        }
    }
    Ok(Args {
        command,
        file: file.ok_or("missing input file")?,
        format,
        output,
        opt,
        pretty,
        drop_comments,
        limits,
    })
}

fn main() -> ExitCode {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    match raw.first().map(String::as_str) {
        Some("--version" | "-V") => {
            println!("tamp {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        Some("--help" | "-h" | "help") | None => {
            print!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        _ => {}
    }
    let args = match parse_args(raw) {
        Ok(a) => a,
        Err(e) => return usage_error(&e),
    };
    if !matches!(
        args.command.as_str(),
        "check" | "fmt" | "emit-ir" | "build" | "run" | "interp"
    ) {
        return usage_error(&format!("unknown command `{}`", args.command));
    }
    run_command(&args)
}

/// Writes diagnostics to stderr in the selected format.
struct Reporter<'a> {
    format: Format,
    file: &'a str,
    source: Option<&'a str>,
    index: Option<LineIndex>,
    all: Vec<Diagnostic>,
}

impl<'a> Reporter<'a> {
    fn report(&mut self, diags: &[Diagnostic]) {
        let mut err = std::io::stderr().lock();
        for d in diags {
            let text = match self.format {
                Format::Human => render_human(d, self.file, self.source),
                Format::Json => render_json(d, self.file, self.index.as_ref()) + "\n",
            };
            let _ = err.write_all(text.as_bytes());
        }
        self.all.extend_from_slice(diags);
    }

    fn finish(&self, command: &str) {
        if self.format == Format::Json {
            eprintln!("{}", render_json_summary(command, &self.all));
        }
    }
}

fn run_command(args: &Args) -> ExitCode {
    let file_name = args.file.display().to_string();
    let bytes = match std::fs::read(&args.file) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("tamp: cannot read {file_name}: {e}");
            return ExitCode::from(EXIT_USAGE);
        }
    };
    let source = match String::from_utf8(bytes) {
        Ok(s) => s,
        Err(_) => {
            let mut r = Reporter {
                format: args.format,
                file: &file_name,
                source: None,
                index: None,
                all: Vec::new(),
            };
            r.report(&[Diagnostic::error(
                codes::SOURCE_NOT_UTF8,
                Phase::Input,
                "source file is not valid UTF-8",
            )]);
            r.finish(&args.command);
            return ExitCode::from(EXIT_ERRORS);
        }
    };
    let mut r = Reporter {
        format: args.format,
        file: &file_name,
        source: Some(&source),
        index: Some(LineIndex::new(&source)),
        all: Vec::new(),
    };
    let code = execute(args, &source, &mut r);
    r.finish(&args.command);
    code
}

fn has_errors(d: &[Diagnostic]) -> bool {
    d.iter().any(Diagnostic::is_error)
}

fn execute(args: &Args, source: &str, r: &mut Reporter) -> ExitCode {
    let (ast, diags) = tamp_syntax::parse_source(source);
    r.report(&diags);
    if has_errors(&diags) {
        return ExitCode::from(EXIT_ERRORS);
    }

    if args.command == "fmt" {
        // Tamp source cannot contain `//` outside comments.
        if source.contains("//") && !args.drop_comments {
            eprintln!("tamp: fmt does not preserve comments yet; pass --drop-comments to format anyway");
            return ExitCode::from(EXIT_USAGE);
        }
        let style = if args.pretty {
            tamp_syntax::printer::Style::Pretty
        } else {
            tamp_syntax::printer::Style::Compact
        };
        print!("{}", tamp_syntax::printer::print_program(&ast, style));
        return ExitCode::SUCCESS;
    }

    let require_main = matches!(args.command.as_str(), "build" | "run" | "interp");
    let (hir, diags) = tamp_sema::check_program(&ast, tamp_sema::Options { require_main });
    r.report(&diags);
    if has_errors(&diags) {
        return ExitCode::from(EXIT_ERRORS);
    }
    if args.command == "check" {
        return ExitCode::SUCCESS;
    }

    let mut module = tamp_ir::lower_program(&hir);
    // Inline small functions, turn self tail calls into loops and rotate
    // loops (not at -O0), remove checks that cannot fail, then verify the
    // result.
    if args.opt == OptLevel::Speed {
        tamp_ir::inline::inline_calls(&mut module);
        tamp_ir::tailcalls::loop_tail_calls(&mut module);
        tamp_ir::loops::rotate_loops(&mut module);
    }
    tamp_ir::ranges::prove_checks(&mut module);
    if let Err(errs) = tamp_ir::verify::verify_module(&module) {
        let mut d = Diagnostic::error(
            codes::IR_VERIFICATION_FAILED,
            Phase::Verify,
            "internal compiler error: lowering produced invalid IR",
        );
        for e in errs {
            d = d.with_note(e);
        }
        r.report(&[d]);
        return ExitCode::from(EXIT_ERRORS);
    }

    match args.command.as_str() {
        "emit-ir" => {
            print!("{}", tamp_ir::print::print_module(&module));
            ExitCode::SUCCESS
        }
        "interp" => interpret(&module, args.limits, r),
        "build" => {
            let exe = args
                .output
                .clone()
                .unwrap_or_else(|| default_exe_path(&args.file));
            match build(&module, args.opt, &exe, r) {
                Ok(()) => ExitCode::SUCCESS,
                Err(code) => code,
            }
        }
        "run" => {
            let dir = scratch_dir();
            let exe = dir.join(exe_name("program"));
            let result = build(&module, args.opt, &exe, r).map(|()| execute_native(&exe));
            let _ = std::fs::remove_dir_all(&dir);
            match result {
                Ok(code) => code,
                Err(code) => code,
            }
        }
        _ => unreachable!("commands validated in main"),
    }
}

fn interpret(module: &tamp_ir::Module, limits: Limits, r: &mut Reporter) -> ExitCode {
    let stdout = std::io::stdout();
    let mut out = std::io::BufWriter::new(stdout.lock());
    let result = interp::run(module, limits, &mut out);
    let _ = out.flush();
    drop(out);
    match result {
        Ok(Outcome::Exit(code)) => exit_status(code),
        Ok(Outcome::Trap(k)) => {
            eprint!("{}", k.message());
            exit_status(TRAP_EXIT_STATUS)
        }
        Err(e) => {
            let (code, msg) = match e {
                InterpError::FuelExhausted => (
                    codes::FUEL_EXHAUSTED,
                    format!("instruction budget of {} exhausted", limits.fuel),
                ),
                InterpError::CallDepthExceeded => (
                    codes::CALL_DEPTH_EXCEEDED,
                    format!("call depth limit of {} exceeded", limits.max_call_depth),
                ),
                InterpError::MemoryLimitExceeded => (
                    codes::MEMORY_LIMIT_EXCEEDED,
                    format!(
                        "memory budget of {} bytes for active frames exceeded",
                        limits.max_memory
                    ),
                ),
                InterpError::NoMain => unreachable!("main is required for interp"),
                InterpError::ProofViolated { func, op } => {
                    let d = Diagnostic::error(
                        codes::RANGE_PROOF_VIOLATED,
                        Phase::Interpret,
                        format!(
                            "internal compiler error: the check of `{op}` in function `{func}` \
                             failed, but range analysis proved it could not"
                        ),
                    );
                    r.report(&[d]);
                    return ExitCode::from(EXIT_ERRORS);
                }
                InterpError::Output(e) => {
                    eprintln!("tamp: cannot write program output: {e}");
                    return ExitCode::from(EXIT_TOOLCHAIN);
                }
            };
            r.report(&[Diagnostic::error(code, Phase::Interpret, msg)]);
            ExitCode::from(EXIT_LIMIT)
        }
    }
}

/// Maps a program exit status to the process exit code. Statuses outside
/// 0..=255 are truncated to their low byte, as POSIX `exit` would.
fn exit_status(code: i32) -> ExitCode {
    ExitCode::from((code & 0xff) as u8)
}

fn exe_name(stem: &str) -> String {
    if cfg!(windows) {
        format!("{stem}.exe")
    } else {
        stem.to_string()
    }
}

fn default_exe_path(input: &Path) -> PathBuf {
    let stem = input.file_stem().and_then(|s| s.to_str()).unwrap_or("program");
    input.with_file_name(exe_name(stem))
}

fn scratch_dir() -> PathBuf {
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "tamp-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn build(module: &tamp_ir::Module, opt: OptLevel, exe: &Path, r: &mut Reporter) -> Result<(), ExitCode> {
    let object = match tamp_codegen::compile_object(module, opt) {
        Ok(o) => o,
        Err(e) => {
            let code = match e {
                tamp_codegen::CodegenError::UnsupportedTarget(_) => codes::UNSUPPORTED_TARGET,
                tamp_codegen::CodegenError::Backend(_) => codes::CODEGEN_FAILED,
            };
            r.report(&[Diagnostic::error(code, Phase::Codegen, e.to_string())]);
            return Err(ExitCode::from(EXIT_TOOLCHAIN));
        }
    };
    let dir = scratch_dir();
    let obj_path = dir.join(if cfg!(windows) { "program.obj" } else { "program.o" });
    if let Err(e) = std::fs::write(&obj_path, &object) {
        let _ = std::fs::remove_dir_all(&dir);
        r.report(&[Diagnostic::error(
            codes::OUTPUT_IO,
            Phase::Link,
            format!("cannot write {}: {e}", obj_path.display()),
        )]);
        return Err(ExitCode::from(EXIT_TOOLCHAIN));
    }
    let linked = tamp_codegen::link::link_executable(&obj_path, exe);
    let _ = std::fs::remove_dir_all(&dir);
    match linked {
        Ok(()) => Ok(()),
        Err(e) => {
            let code = match e {
                tamp_codegen::link::LinkError::NotFound(_) | tamp_codegen::link::LinkError::Spawn(_) => {
                    codes::LINKER_NOT_FOUND
                }
                tamp_codegen::link::LinkError::Failed { .. } => codes::LINKER_FAILED,
            };
            r.report(&[Diagnostic::error(code, Phase::Link, e.to_string())]);
            Err(ExitCode::from(EXIT_TOOLCHAIN))
        }
    }
}

fn execute_native(exe: &Path) -> ExitCode {
    match std::process::Command::new(exe).status() {
        Ok(s) => match s.code() {
            Some(c) => exit_status(c),
            // Terminated by a signal (Unix).
            None => ExitCode::from(EXIT_TOOLCHAIN),
        },
        Err(e) => {
            eprintln!("tamp: cannot run {}: {e}", exe.display());
            ExitCode::from(EXIT_TOOLCHAIN)
        }
    }
}
