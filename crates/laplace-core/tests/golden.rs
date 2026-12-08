//! Golden hashes: the compressed bytes of every bundled corpus file are pinned in
//! `tests/golden.txt`, so any change to the model or format is a deliberate one.
//! Regenerate with `LAPLACE_BLESS=1 cargo test -p laplace-core --test golden`.
#![allow(clippy::unwrap_used)]

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use laplace_core::container::{compress, decompress};
use laplace_core::model::Config;
use sha2::{Digest, Sha256};

#[test]
fn compressed_corpus_matches_pinned_hashes() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut names: Vec<String> = fs::read_dir(root.join("bench/corpus"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    let mut actual = String::new();
    for name in &names {
        let data = fs::read(root.join("bench/corpus").join(name)).unwrap();
        let ld = compress(&data, Config::default());
        assert_eq!(
            decompress(&ld, u64::MAX).unwrap(),
            data,
            "{name} round trip"
        );
        let hex: String = Sha256::digest(&ld).iter().fold(String::new(), |mut s, b| {
            write!(s, "{b:02x}").unwrap();
            s
        });
        writeln!(actual, "{hex}  {name}  level=3  bytes={}", ld.len()).unwrap();
    }
    let golden = root.join("tests/golden.txt");
    if std::env::var_os("LAPLACE_BLESS").is_some() {
        fs::write(&golden, &actual).unwrap();
    }
    let expected = fs::read_to_string(&golden).unwrap_or_default();
    assert_eq!(
        expected, actual,
        "compressed output changed; bless deliberately"
    );
}

#[test]
fn site_golden_hashes_match_the_native_build() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let data = root.join("site/public/data");
    let golden = fs::read_to_string(data.join("golden-hashes.json")).unwrap();
    for file in ["logs.txt", "book.txt", "csv.txt"] {
        let text = fs::read(data.join("samples").join(file)).unwrap();
        let ld = compress(&text, Config::default());
        let hex: String = Sha256::digest(&ld).iter().fold(String::new(), |mut s, b| {
            write!(s, "{b:02x}").unwrap();
            s
        });
        let entry = format!("\"file\": \"{file}\",\n      \"sha256\": \"{hex}\"");
        assert!(
            golden.contains(&entry),
            "{file}: golden-hashes.json does not pin {hex}"
        );
    }
}
