//! The core crate must not contain floating point: predictions have to be bit-identical
//! across CPUs, compilers and WebAssembly, and float rounding is not.

#![allow(clippy::unwrap_used)]
use std::fs;
use std::path::Path;

fn rust_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn core_sources_contain_no_float_types() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    assert!(!files.is_empty());
    let banned = [concat!("f", "32"), concat!("f", "64")];
    for file in files {
        let text = fs::read_to_string(&file).unwrap();
        for (n, line) in text.lines().enumerate() {
            for word in line.split(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
                assert!(
                    !banned.contains(&word),
                    "{}:{} uses a float type: {line}",
                    file.display(),
                    n + 1
                );
            }
        }
    }
}
