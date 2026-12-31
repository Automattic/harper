use std::io::Write;
use std::process::Command;

fn harper_cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_harper-cli"))
}

/// Width of the widest rendered line: character count, ignoring ANSI colour escapes.
fn longest_line_width(output: &str) -> usize {
    output
        .lines()
        .map(|line| {
            let mut width = 0;
            let mut chars = line.chars();
            while let Some(c) = chars.next() {
                if c == '\u{1b}' {
                    for escape in chars.by_ref() {
                        if escape == 'm' {
                            break;
                        }
                    }
                } else {
                    width += 1;
                }
            }
            width
        })
        .max()
        .unwrap_or(0)
}

/// Regression test for #5246: a long line must not suppress `Advice:` snippets for the rest
/// of the file, and the long line itself must be windowed instead of printed in full.
#[test]
fn long_lines_keep_advice_and_are_windowed() {
    let dir = tempfile::tempdir().unwrap();
    let long_line = format!(
        "{} an test {}\n",
        "The quick brown fox jumps over the lazy dog. ".repeat(5),
        "Pack my box with five dozen liquor jugs. ".repeat(5)
    );
    let path = dir.path().join("mixed.md");
    write!(
        std::fs::File::create(&path).unwrap(),
        "This is an test.\n{long_line}"
    )
    .unwrap();

    let path = path.to_str().unwrap();
    let dir_path = dir.path().to_str().unwrap();
    for args in [
        vec!["--no-color", "lint", path],
        vec!["--no-color", "lint", dir_path],
        vec!["--no-color", "lint", "--quiet", dir_path],
    ] {
        let output = harper_cli().args(&args).output().unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);

        assert!(
            stdout.contains("Advice:"),
            "missing Advice snippet for {args:?}:\n{stdout}"
        );
        assert!(
            stdout.contains("This is an test."),
            "short-line lint missing for {args:?}:\n{stdout}"
        );
        assert!(
            stdout.contains('…'),
            "long line should be windowed for {args:?}:\n{stdout}"
        );
        assert!(
            !stdout.contains(long_line.trim()),
            "long line printed in full for {args:?}:\n{stdout}"
        );
        let longest = longest_line_width(&stdout);
        assert!(
            longest < 250,
            "output line too long ({longest} chars) for {args:?}:\n{stdout}"
        );
    }
}

/// Regression test: many multi-line lints must not widen Ariadne's label margin, even when
/// every source line is short enough to print in full.
#[test]
fn many_multiline_lints_keep_output_narrow() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("prose.md");
    let mut file = std::fs::File::create(&path).unwrap();

    for i in 0..120 {
        write!(
            file,
            "This is a deliberately long sentence number {i} that keeps going with many\n\
             words so that Harper flags it as a long sentence and Ariadne has to render a\n\
             multiline label for it in the advice report because it is quite long indeed\n\
             and continues even further with more clauses and words until it finally ends\n\
             here.\n\n"
        )
        .unwrap();
    }

    let output = harper_cli()
        .args(["--no-color", "lint", path.to_str().unwrap()])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);

    assert!(
        stdout.contains("Advice:"),
        "missing Advice snippet:\n{stdout}"
    );
    assert!(
        stdout.contains("LongSentences"),
        "long sentences should be reported:\n{stdout}"
    );

    let longest = longest_line_width(&stdout);
    assert!(
        longest < 250,
        "output line too long ({longest} chars):\n{stdout}"
    );
}

/// Regression test: a snippet header must print its location exactly once, in the form
/// `file:line:col`, with any dedup suffix on the file name (`file.md#2:12:1`).
///
/// Ariadne appends `line:col` to the id it is given. A windowed source used to be registered
/// under an id that already carried `line:col`, so headers read `file.md:2:9:2:9`.
#[test]
fn windowed_snippet_headers_print_location_once() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("header.md");
    write!(
        std::fs::File::create(&path).unwrap(),
        "Short line.\nThis is an test. {}\n",
        "x".repeat(200)
    )
    .unwrap();

    let output = harper_cli()
        .args(["--no-color", "lint", path.to_str().unwrap()])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);

    let headers: Vec<&str> = stdout
        .lines()
        .filter(|line| line.contains("[ header.md"))
        .collect();
    assert!(
        headers.len() >= 2,
        "expected a full-source and a windowed snippet:\n{stdout}"
    );

    for header in &headers {
        let location = header
            .split("[ ")
            .nth(1)
            .and_then(|rest| rest.split(" ]").next())
            .unwrap_or_else(|| panic!("malformed header: {header}"));
        let parts: Vec<&str> = location.split(':').collect();
        assert!(
            parts.len() == 3,
            "header location should be file:line:col, got {location:?} in:\n{stdout}"
        );
        assert!(
            (parts[0] == "header.md" || parts[0].starts_with("header.md#"))
                && parts[1].parse::<usize>().is_ok()
                && parts[2].parse::<usize>().is_ok(),
            "header location should be file[#n]:line:col, got {location:?} in:\n{stdout}"
        );
    }
    assert!(
        headers.iter().any(|line| line.contains("header.md#")),
        "expected a deduplicated windowed snippet header:\n{stdout}"
    );
}
