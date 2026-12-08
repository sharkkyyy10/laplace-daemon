//! WebAssembly bindings used by the site. Everything runs in the visitor's browser.

use laplace_core::container;
use laplace_core::model::Config;
use laplace_core::surprise;
use wasm_bindgen::prelude::{JsError, wasm_bindgen};

/// Largest input the site accepts, in bytes.
const LIMIT: usize = 4 << 20;

fn check(data: &[u8]) -> Result<(), JsError> {
    if data.len() > LIMIT {
        return Err(JsError::new("input is larger than 4 MiB"));
    }
    Ok(())
}

/// Crate version, shown on the site.
#[wasm_bindgen]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

/// Compress `data` into a `.ld` container at `level` (1..=3).
#[wasm_bindgen]
pub fn compress(data: &[u8], level: u8) -> Result<Vec<u8>, JsError> {
    check(data)?;
    Ok(container::compress(data, Config::new(level)))
}

/// Decompress a `.ld` container (CRC-verified).
#[wasm_bindgen]
pub fn decompress(ld: &[u8]) -> Result<Vec<u8>, JsError> {
    container::decompress(ld, LIMIT as u64).map_err(|e| JsError::new(&e.to_string()))
}

/// Per-byte cost of `data` in units of 2^-16 bit, measured before each byte updates the model.
#[wasm_bindgen]
pub fn byte_costs(data: &[u8], level: u8) -> Result<Vec<u32>, JsError> {
    check(data)?;
    Ok(surprise::byte_costs(data, Config::new(level)))
}
