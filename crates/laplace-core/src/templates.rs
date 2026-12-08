//! A simple drain-style template miner for log lines.
//!
//! A line is split on single spaces (so joining the tokens with single spaces gives the line
//! back exactly). A token containing an ASCII digit is a parameter: if it has an `=`, the part
//! up to and including the first `=` stays in the template (`took=` in `took=12ms`), otherwise
//! the whole token is the parameter. Lines with the same constant skeleton share a template.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

/// One token of a template: constant bytes, optionally followed by a parameter slot.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Token {
    /// Constant bytes (the whole token, or the prefix before a parameter).
    pub prefix: Vec<u8>,
    /// Whether a parameter follows the prefix.
    pub param: bool,
}

/// A template: tokens joined by single spaces.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Template {
    /// The tokens.
    pub tokens: Vec<Token>,
}

impl Template {
    /// Number of parameter slots.
    pub fn arity(&self) -> usize {
        self.tokens.iter().filter(|t| t.param).count()
    }

    /// Render with `params` in the slots (missing values render as `<*>`).
    pub fn render(&self, params: &[&[u8]]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut j = 0;
        for (i, t) in self.tokens.iter().enumerate() {
            if i > 0 {
                out.push(b' ');
            }
            out.extend_from_slice(&t.prefix);
            if t.param {
                out.extend_from_slice(params.get(j).copied().unwrap_or(b"<*>"));
                j += 1;
            }
        }
        out
    }
}

/// Split one line (without its `\n`) into a template and its parameter values.
pub fn parse(line: &[u8]) -> (Template, Vec<&[u8]>) {
    let mut tokens = Vec::new();
    let mut params = Vec::new();
    for tok in line.split(|&b| b == b' ') {
        if tok.iter().any(u8::is_ascii_digit) {
            let cut = tok.iter().position(|&b| b == b'=').map_or(0, |i| i + 1);
            // A token like `a=` followed by digits keeps its key; `=5` keeps just `=`.
            tokens.push(Token {
                prefix: tok[..cut].to_vec(),
                param: true,
            });
            params.push(&tok[cut..]);
        } else {
            tokens.push(Token {
                prefix: tok.to_vec(),
                param: false,
            });
        }
    }
    (Template { tokens }, params)
}

/// Template dictionary: ids in order of first appearance.
#[derive(Clone, Debug, Default)]
pub struct Miner {
    ids: BTreeMap<Template, u32>,
    /// Templates by id.
    pub templates: Vec<Template>,
}

impl Miner {
    /// An empty miner.
    pub fn new() -> Self {
        Self::default()
    }

    /// The id for `t`, adding it if new.
    pub fn intern(&mut self, t: Template) -> u32 {
        if let Some(&id) = self.ids.get(&t) {
            return id;
        }
        let id = self.templates.len() as u32;
        self.ids.insert(t.clone(), id);
        self.templates.push(t);
        id
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::String;

    #[test]
    fn parse_and_render_are_exact() {
        for line in [
            &b"2026-03-14T08:00:00.229Z INFO  [auth] login ok user=u0473 ip=10.3.170.182"[..],
            b"",
            b"  leading and  double  spaces ",
            b"no digits here",
            b"x=1 =2 3",
        ] {
            let (t, p) = parse(line);
            assert_eq!(t.render(&p), line, "{}", String::from_utf8_lossy(line));
            assert_eq!(t.arity(), p.len());
        }
    }

    #[test]
    fn same_shape_lines_share_a_template() {
        let mut m = Miner::new();
        let a = m.intern(parse(b"GET /users/12 200 took=4ms").0);
        let b = m.intern(parse(b"GET /users/99 200 took=17ms").0);
        let c = m.intern(parse(b"cache miss key=product:1").0);
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_eq!(m.templates[0].render(&[]), b"GET <*> <*> took=<*>");
    }
}
