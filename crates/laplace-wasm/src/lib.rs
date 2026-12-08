//! WebAssembly bindings used by the site.

use wasm_bindgen::prelude::wasm_bindgen;

/// Crate version, shown on the site.
#[wasm_bindgen]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}
