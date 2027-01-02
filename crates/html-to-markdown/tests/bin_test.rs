//! tests/BinTest.php of league/html-to-markdown 5.4.0.
//!
//! Upstream: league/html-to-markdown tests/BinTest.php

use std::io::Write;
use std::process::{Command, Output, Stdio};
use std::thread;
use std::time::Duration;

const HEADER_HTML: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/header.html");
const HEADER_MD: &str = include_str!("data/header.md");

fn execute(args: &[&str], stdin: Option<&[u8]>) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_html-to-markdown"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut pipe = child.stdin.take().unwrap();
    // The command does not read it when it has arguments
    let _ = pipe.write_all(stdin.unwrap_or_default());
    drop(pipe);
    child.wait_with_output().unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec())
        .unwrap()
        .replace("\r\n", "\n")
}

#[test]
fn testNoArgsOrStdin() {
    let output = execute(&[], None);
    assert_eq!(Some(1), output.status.code());
    assert_eq!(output.stdout, [] as [u8; 0]);
    assert!(text(&output.stderr).contains("Usage:"));
}

#[test]
fn testHelpShortFlag() {
    let output = execute(&["-h"], None);
    assert_eq!(Some(0), output.status.code());
    assert!(text(&output.stdout).contains("Usage:"));
}

#[test]
fn testHelpOption() {
    let output = execute(&["--help"], None);
    assert_eq!(Some(0), output.status.code());
    assert!(text(&output.stdout).contains("Usage:"));
}

#[test]
fn testUnknownOption() {
    let output = execute(&["--foo"], None);
    assert_eq!(Some(1), output.status.code());
    assert!(text(&output.stderr).contains("Unknown option"));
}

#[test]
fn testFileArgument() {
    let output = execute(&[HEADER_HTML], None);
    assert_eq!(Some(0), output.status.code());
    assert_eq!(
        text(HEADER_MD.as_bytes()).trim(),
        text(&output.stdout).trim()
    );
}

#[test]
fn testStdin() {
    let output = execute(&[], Some(include_bytes!("data/header.html")));
    assert_eq!(Some(0), output.status.code());
    assert_eq!(
        text(HEADER_MD.as_bytes()).trim(),
        text(&output.stdout).trim()
    );
}

#[test]
fn testSlowStdin() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_html-to-markdown"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut pipe = child.stdin.take().unwrap();
    for line in ["<p>Hello</p>\n", "<p>World</p>\n"] {
        thread::sleep(Duration::from_secs(1));
        pipe.write_all(line.as_bytes()).unwrap();
    }
    drop(pipe);
    let output = child.wait_with_output().unwrap();
    assert_eq!(Some(0), output.status.code());
    assert_eq!("Hello\n\nWorld", text(&output.stdout).trim());
}

/// `script` of util-linux runs the command in a pseudo-terminal.
#[cfg(target_os = "linux")]
#[test]
fn testNoInputInTerminal() {
    let output = Command::new("script")
        .args(["-qec", env!("CARGO_BIN_EXE_html-to-markdown"), "/dev/null"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(Some(1), output.status.code());
    assert!(text(&output.stdout).contains("Usage:"));
}

/// What the PHP command writes in the cases without an upstream test.
#[test]
fn other_cases() {
    let output = execute(&["no-such-file.html"], None);
    assert_eq!(Some(1), output.status.code());
    assert_eq!("File not found: no-such-file.html\n", text(&output.stderr));

    let output = execute(&["no-such-file.html", "-h"], None);
    assert_eq!(Some(0), output.status.code());

    let output = execute(&["-"], None);
    assert_eq!("Unknown option: -\n", text(&output.stderr));

    // empty("0")
    let output = execute(&[], Some(b"0"));
    assert_eq!(Some(1), output.status.code());
    assert!(text(&output.stderr).ends_with("> output.md\n\n"));

    let output = execute(&[], Some(b"<!-- -->"));
    assert_eq!(Some(255), output.status.code());
    assert_eq!(output.stdout, [] as [u8; 0]);
    assert_eq!(
        "\nFatal error: Uncaught InvalidArgumentException: Invalid HTML was provided\n",
        text(&output.stderr)
    );

    let output = execute(&[], Some(b"<b></b>"));
    assert_eq!(Some(0), output.status.code());
    assert_eq!(output.stdout, [] as [u8; 0]);
}
