//! The command `html-to-markdown`: converts a file, or its standard input,
//! with the default options.
//!
//! PHP reads the standard input without waiting for it, so that the command
//! does not wait at a terminal. Here a terminal is no input, and a pipe is
//! read to its end.
//!
//! It ports `bin/html-to-markdown`, which has no `.php` name and so no row in
//! the class manifest.
//!
//! Upstream: none

use std::ffi::OsString;
use std::io::{self, IsTerminal, Read, Write};
use std::path::Path;
use std::process::ExitCode;
use std::{env, fs, thread};

use php2rs_compatibility_tools::value::PhpArray;
use php2rs_thephpleague_html_to_markdown::HtmlConverter;

/// `getHelpText()`.
const HELP: &str = "HTML To Markdown

Usage: html-to-markdown [OPTIONS] [FILE]

    -h, --help  Shows help and usage information

    If no file is given, input will be read from STDIN

Examples:

    Converting a file named document.html:

        html-to-markdown document.html

    Converting a file and saving its output:

        html-to-markdown document.html > output.md

    Converting from STDIN:

        echo -e '<h1>Hello World!</h1>' | html-to-markdown

    Converting from STDIN and saving the output:

        echo -e '<h1>Hello World!</h1>' | html-to-markdown > output.md
";

/// PHP's exit status after an uncaught exception.
const UNCAUGHT: u8 = 255;

/// Windows gives the main thread 1 MiB, and deeply nested HTML needs more.
const STACK_SIZE: usize = 8 << 20;

/// What the command writes, and its exit status.
struct Outcome {
    stdout: Vec<u8>,
    stderr: String,
    status: u8,
}

impl Outcome {
    const fn output(stdout: Vec<u8>, stderr: String) -> Self {
        Self {
            stdout,
            stderr,
            status: 0,
        }
    }

    /// `fail($message)`.
    fn fail(message: &str) -> Self {
        Self {
            stdout: Vec::new(),
            stderr: format!("{message}\n"),
            status: 1,
        }
    }
}

fn main() -> ExitCode {
    let outcome = thread::Builder::new()
        .stack_size(STACK_SIZE)
        .spawn(|| run(&env::args_os().skip(1).collect::<Vec<_>>()))
        .map(thread::JoinHandle::join);
    let Ok(Ok(outcome)) = outcome else {
        return ExitCode::from(UNCAUGHT);
    };
    // As PHP does, go on when nobody reads the output
    let _ = io::stderr().write_all(outcome.stderr.as_bytes());
    let mut stdout = io::stdout().lock();
    let _ = stdout
        .write_all(&outcome.stdout)
        .and_then(|()| stdout.flush());
    ExitCode::from(outcome.status)
}

fn run(args: &[OsString]) -> Outcome {
    for arg in args {
        if arg == "-h" || arg == "--help" {
            return Outcome::output(HELP.as_bytes().to_vec(), String::new());
        }
        if arg.as_encoded_bytes().starts_with(b"-") {
            return Outcome::fail(&format!("Unknown option: {}", arg.display()));
        }
    }

    let mut warning = String::new();
    let html = if let Some(file) = args.first() {
        if !Path::new(file).exists() {
            return Outcome::fail(&format!("File not found: {}", file.display()));
        }
        fs::read(file).unwrap_or_else(|e| {
            warning = format!(
                "\nWarning: file_get_contents({}): Failed to open stream: {e}\n",
                file.display()
            );
            Vec::new()
        })
    } else {
        let mut html = Vec::new();
        let mut stdin = io::stdin();
        if !stdin.is_terminal()
            && let Err(e) = stdin.read_to_end(&mut html)
        {
            warning = format!("\nNotice: stream_get_contents(): {e}\n");
        }
        // empty($html)
        if html.is_empty() || html == b"0" {
            return Outcome::fail(HELP);
        }
        html
    };

    match HtmlConverter::new(&PhpArray::new()).convert(&html) {
        Ok(markdown) => Outcome::output(markdown, warning),
        Err(e) => Outcome {
            stdout: Vec::new(),
            stderr: format!(
                "{warning}\nFatal error: Uncaught {}: {}\n",
                e.class,
                String::from_utf8_lossy(e.message.as_bytes())
            ),
            status: UNCAUGHT,
        },
    }
}
