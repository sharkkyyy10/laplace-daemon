//! WebAssembly bindings used by the site. Everything runs in the visitor's browser.

use laplace_core::container;
use laplace_core::model::Config;
use laplace_core::surprise;
use laplace_core::{retain, templates, twin};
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

/// What surprise-gated retention keeps, for the site's demo.
#[wasm_bindgen]
pub struct RetainDemo {
    kept: Vec<u32>,
    templated: String,
    /// Bytes of the retained file with exact parameters.
    pub exact_bytes: usize,
    /// Bytes of the retained file with parameter summaries.
    pub summary_bytes: usize,
    /// Bytes of a plain `.ld` of the whole log.
    pub plain_bytes: usize,
    /// Distinct templates among routine lines.
    pub templates: usize,
}

#[wasm_bindgen]
impl RetainDemo {
    /// 0-based indices of lines kept verbatim.
    #[wasm_bindgen(getter)]
    pub fn kept(&self) -> Vec<u32> {
        self.kept.clone()
    }

    /// Every line rendered as its template (`<*>` in parameter slots), one per line.
    #[wasm_bindgen(getter)]
    pub fn templated(&self) -> String {
        self.templated.clone()
    }
}

/// Run retention on `data` with a budget in basis points (500 = 5%).
#[wasm_bindgen]
pub fn retain_demo(data: &[u8], budget_bp: u32, level: u8) -> Result<RetainDemo, JsError> {
    check(data)?;
    let config = Config::new(level);
    let opts = |params| retain::Options {
        budget_bp,
        floor_q16: None,
        params,
        config,
    };
    let (exact, stats) = retain::retain(data, opts(retain::ParamMode::Exact));
    let (summary, _) = retain::retain(data, opts(retain::ParamMode::Summary));
    let templated = data
        .split(|&b| b == b'\n')
        .take(stats.lines)
        .map(|line| String::from_utf8_lossy(&templates::parse(line).0.render(&[])).into_owned())
        .collect::<Vec<_>>()
        .join("\n");
    Ok(RetainDemo {
        kept: stats.kept.iter().map(|&i| i as u32).collect(),
        templated,
        exact_bytes: exact.len(),
        summary_bytes: summary.len(),
        plain_bytes: container::compress(data, config).len(),
        templates: stats.templates,
    })
}

/// Twin divergence for the site's demo: per canary line, the excess cost over the baseline's
/// self-score, in units of 2^-16 bit, followed by the overall divergence (same units).
#[wasm_bindgen]
pub fn twin_demo(baseline: &[u8], canary: &[u8], level: u8) -> Result<Vec<i32>, JsError> {
    check(baseline)?;
    check(canary)?;
    let r = twin::twin(baseline, canary, Config::new(level));
    let mut out: Vec<i32> = r
        .lines
        .iter()
        .map(|l| {
            let excess = l.cost as i64 - (r.baseline_q16 * l.len as u64) as i64;
            excess.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
        })
        .collect();
    out.push(
        r.divergence_q16
            .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
    );
    Ok(out)
}
