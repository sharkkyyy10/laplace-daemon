//! WebAssembly bindings used by the site.

use laplace_core::codec;
use laplace_core::model::Config;
use wasm_bindgen::prelude::wasm_bindgen;

/// Crate version, shown on the site.
#[wasm_bindgen]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

/// Compressed payload size in bytes of `data` at `level`.
#[wasm_bindgen]
pub fn compressed_size(data: &[u8], level: u8) -> usize {
    codec::encode(data, Config::new(level)).len()
}
