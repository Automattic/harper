use std::process::Command;

fn harper_cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_harper-cli"))
}

const REGION: &str = "(?ms)^<!-- gen -->$.*?^<!-- /gen -->$";

const NOTE: &str = "\
This is an test before.

<!-- gen -->

- We has a eror in the generated text.

<!-- /gen -->

This is an test after.
";

fn matched_texts(args: &[&str]) -> Vec<String> {
    let output = harper_cli()
        .args(["--no-color", "lint", "--format", "json", "--quiet"])
        .args(args)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let files: serde_json::Value = serde_json::from_str(&stdout)
        .unwrap_or_else(|e| panic!("invalid JSON output: {e}\nstdout: {stdout}"));
    files
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|file| file["lints"].as_array().unwrap())
        .map(|lint| lint["matched_text"].as_str().unwrap().to_owned())
        .collect()
}

fn note_file() -> tempfile::TempPath {
    let file = tempfile::Builder::new().suffix(".md").tempfile().unwrap();
    std::fs::write(file.path(), NOTE).unwrap();
    file.into_temp_path()
}

#[test]
fn masks_matches_in_a_markdown_file() {
    let note = note_file();
    let path = note.to_str().unwrap();

    let unmasked = matched_texts(&[path]);
    assert!(unmasked.iter().any(|t| t == "eror"), "{unmasked:?}");

    let masked = matched_texts(&["--regex-mask", REGION, path]);
    assert_eq!(masked, ["an", "an"], "only the prose is linted");
}

#[test]
fn masks_matches_in_text_input() {
    let masked = matched_texts(&["--regex-mask", "(?s)<!-- gen -->.*?<!-- /gen -->", NOTE]);
    assert!(!masked.iter().any(|t| t == "eror"), "{masked:?}");
    assert!(masked.iter().any(|t| t == "an"), "{masked:?}");
}

#[test]
fn empty_regex_masks_nothing() {
    let note = note_file();
    let path = note.to_str().unwrap();
    assert_eq!(
        matched_texts(&["--regex-mask", "", path]),
        matched_texts(&[path])
    );
}

#[test]
fn rejects_an_invalid_regex() {
    let output = harper_cli()
        .args(["--no-color", "lint", "--regex-mask", "(unclosed", "text"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("--regex-mask is not a valid regular expression"),
        "{stderr}"
    );
}
