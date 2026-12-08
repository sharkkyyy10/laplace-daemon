//! Seeded synthetic corpora: application logs with labelled anomalies, a sensor CSV, and
//! baseline/canary log pairs with injected behavioural changes.
//!
//! Everything here is integer arithmetic on a SplitMix64 stream, so the same seed produces
//! the same bytes on every platform.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// SplitMix64: tiny, fast, and fully specified, so output is identical everywhere.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    /// A generator seeded with `seed`.
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    /// The next 64 random bits.
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A uniform integer in `0..n` (`n > 0`); the tiny modulo bias is irrelevant here.
    pub fn below(&mut self, n: u64) -> u64 {
        self.next_u64() % n.max(1)
    }

    /// A uniform integer in `lo..=hi`.
    pub fn range(&mut self, lo: u64, hi: u64) -> u64 {
        lo + self.below(hi - lo + 1)
    }

    /// True with probability `num / den`.
    pub fn chance(&mut self, num: u64, den: u64) -> bool {
        self.below(den) < num
    }

    fn hex(&mut self, digits: usize) -> String {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut s = String::with_capacity(digits);
        for _ in 0..digits {
            s.push(char::from(HEX[self.below(16) as usize]));
        }
        s
    }

    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len() as u64) as usize]
    }
}

/// A generated log plus the 1-based line numbers of its injected anomalies.
#[derive(Clone, Debug)]
pub struct LabelledLog {
    /// The log text, one event per `\n`-terminated line.
    pub text: String,
    /// 1-based line numbers of injected anomalous lines, ascending.
    pub anomalies: Vec<usize>,
}

/// Knobs for [`logs`]; [`LogSpec::default`] is the bundled corpus.
#[derive(Clone, Debug)]
pub struct LogSpec {
    /// Seed for the generator.
    pub seed: u64,
    /// Number of lines to write.
    pub lines: usize,
    /// Number of anomalous lines to inject.
    pub anomalies: usize,
    /// No anomaly is placed in the first `warmup_lines` lines (the model starts cold).
    pub warmup_lines: usize,
}

impl Default for LogSpec {
    fn default() -> Self {
        Self {
            seed: 1234,
            lines: 7000,
            anomalies: 40,
            warmup_lines: 700,
        }
    }
}

const SERVICES: &[&str] = &["api-gateway", "auth", "billing", "search", "worker"];
const PATHS: &[&str] = &[
    "/api/v1/users",
    "/api/v1/orders",
    "/api/v1/products",
    "/api/v1/search",
    "/api/v1/cart",
];
const TABLES: &[&str] = &["orders", "users", "products", "sessions", "invoices"];

/// Clock in milliseconds since midnight, rendered as an ISO-8601 timestamp.
struct Clock {
    ms: u64,
}

impl Clock {
    fn tick(&mut self, rng: &mut Rng) -> String {
        self.ms += rng.range(1, 400);
        let total = self.ms;
        let (h, m, s, ms) = (
            (8 + total / 3_600_000) % 24,
            (total / 60_000) % 60,
            (total / 1000) % 60,
            total % 1000,
        );
        format!("2026-03-14T{h:02}:{m:02}:{s:02}.{ms:03}Z")
    }
}

/// Latency in ms drawn from a skewed distribution (mostly small, occasionally large).
fn latency(rng: &mut Rng, shift: u64) -> u64 {
    let base = rng.range(3, 60);
    let tail = if rng.chance(1, 20) {
        rng.range(100, 480)
    } else {
        0
    };
    base + tail + shift
}

/// Routine-traffic options; the canary pairs tweak these.
#[derive(Clone, Copy, Debug, Default)]
struct Traffic {
    /// Weight (out of 1000) of the rare "slow request" warning; default 20.
    slow_weight: u64,
    /// Added to every database query latency (parameter shift).
    db_latency_shift: u64,
}

fn routine_line(rng: &mut Rng, ts: &str, t: Traffic) -> String {
    let users = 500;
    let r = rng.below(1000);
    let slow = t.slow_weight;
    if r < slow {
        let ms = rng.range(510, 1900);
        return format!(
            "{ts} WARN  [api-gateway] slow request path=/api/v1/search took={ms}ms threshold=500ms"
        );
    }
    let r = (r - slow) * 1000 / (1000 - slow).max(1);
    match r {
        0..=219 => {
            let path = rng.pick(PATHS);
            let id = rng.range(1, users);
            let ms = latency(rng, 0);
            let req = rng.hex(8);
            format!("{ts} INFO  [api-gateway] GET {path}/{id} 200 {ms}ms req={req}")
        }
        220..=329 => {
            let ms = latency(rng, 10);
            let req = rng.hex(8);
            let items = rng.range(1, 9);
            format!(
                "{ts} INFO  [api-gateway] POST /api/v1/orders 201 {ms}ms req={req} items={items}"
            )
        }
        330..=429 => {
            let id = rng.range(1, users);
            let (a, b, c) = (rng.below(4), rng.below(256), rng.range(1, 254));
            let method = if rng.chance(1, 5) { "sso" } else { "password" };
            format!("{ts} INFO  [auth] login ok user=u{id:04} method={method} ip=10.{a}.{b}.{c}")
        }
        430..=549 => {
            let pid = rng.range(1000, 1300);
            let ttl = rng.pick(&["60", "300", "900"]);
            format!("{ts} DEBUG [search] cache hit key=product:{pid} ttl={ttl}s")
        }
        550..=599 => {
            let pid = rng.range(1000, 1300);
            format!("{ts} DEBUG [search] cache miss key=product:{pid}")
        }
        600..=699 => {
            let table = rng.pick(TABLES);
            let rows = rng.range(0, 120);
            let ms = rng.range(1, 25) + t.db_latency_shift;
            format!("{ts} DEBUG [worker] db query table={table} rows={rows} took={ms}ms")
        }
        700..=789 => {
            let job = rng.range(100_000, 999_999);
            let ms = rng.range(40, 900);
            format!("{ts} INFO  [worker] job id={job} status=done duration={ms}ms")
        }
        790..=839 => {
            let svc = rng.pick(SERVICES);
            let ms = rng.range(1, 9);
            format!("{ts} INFO  [api-gateway] healthcheck ok upstream={svc} latency={ms}ms")
        }
        840..=899 => {
            let ql = rng.range(2, 40);
            let hits = rng.range(0, 250);
            let ms = latency(rng, 5);
            format!("{ts} INFO  [search] query len={ql} hits={hits} took={ms}ms")
        }
        900..=949 => {
            let inv = rng.range(10_000, 99_999);
            let cents = rng.range(199, 49_999);
            let (eu, ct) = (cents / 100, cents % 100);
            format!(
                "{ts} INFO  [billing] invoice id=INV-{inv} amount={eu}.{ct:02} currency=EUR status=paid"
            )
        }
        _ => {
            let ms = rng.range(1, 30);
            let heap = rng.range(180, 420);
            format!("{ts} DEBUG [worker] gc pause={ms}ms heap={heap}MB")
        }
    }
}

/// One anomalous line of kind `kind` (0..12); each kind has randomised details.
fn anomaly_line(rng: &mut Rng, ts: &str, kind: u64) -> String {
    match kind {
        0 => {
            let n = rng.range(2, 5);
            format!(
                "{ts} ERROR [billing] payment provider timeout after 30000ms provider=psp-eu attempt={n}"
            )
        }
        1 => {
            let addr = rng.hex(12);
            format!(
                "{ts} FATAL [worker] segmentation fault at 0x{addr} in libimage.so.3 (signal 11)"
            )
        }
        2 => {
            let kid = rng.hex(16);
            format!("{ts} ERROR [auth] token signature mismatch kid={kid} alg=RS256 rejected")
        }
        3 => {
            let pid = rng.range(1000, 9999);
            format!(
                "{ts} ERROR [worker] deadlock detected on relation \"orders\"; transaction {pid} rolled back"
            )
        }
        4 => {
            let pos = rng.range(0, 3);
            format!(
                "{ts} WARN  [api-gateway] upstream returned malformed JSON: unexpected token '<' at position {pos}"
            )
        }
        5 => {
            let pid = rng.range(2000, 9000);
            let kb = rng.range(7_000_000, 9_000_000);
            format!(
                "{ts} ERROR [kernel] Out of memory: Killed process {pid} (worker) total-vm:{kb}kB"
            )
        }
        6 => {
            const B64: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
            let mut blob = String::new();
            for _ in 0..rng.range(48, 72) {
                blob.push(char::from(B64[rng.below(64) as usize]));
            }
            format!("{ts} WARN  [api-gateway] unparsed request body payload={blob}")
        }
        7 => {
            let pct = rng.range(97, 99);
            format!("{ts} CRIT  [disk] volume /var/lib/data at {pct}% capacity, writes may fail")
        }
        8 => format!(
            "{ts} ERROR [search] TLS handshake failed: certificate expired for search.internal (notAfter=2026-03-13)"
        ),
        9 => {
            let (a, b) = (rng.range(1, 500), rng.range(1, 500));
            format!(
                "{ts} WARN  [auth] admin role granted to user=u{a:04} by user=u{b:04} outside change window"
            )
        }
        10 => {
            let line = rng.range(80, 400);
            format!(
                "{ts} ERROR [billing] panic: index out of range [7] with length 7 at ledger.rs:{line}"
            )
        }
        _ => {
            let n = rng.range(3, 9);
            format!(
                "{ts} ERROR [api-gateway] circuit breaker OPEN for upstream=billing after {n} consecutive failures"
            )
        }
    }
}

/// The labelled synthetic log described by `spec`.
pub fn logs(spec: &LogSpec) -> LabelledLog {
    let mut rng = Rng::new(spec.seed);
    let mut clock = Clock { ms: 0 };
    // Choose distinct anomaly positions after the warm-up, ascending.
    let span = spec.lines.saturating_sub(spec.warmup_lines).max(1) as u64;
    let mut picks: Vec<usize> = Vec::new();
    while picks.len() < spec.anomalies.min(span as usize) {
        let at = spec.warmup_lines + 1 + rng.below(span) as usize;
        if !picks.contains(&at) {
            picks.push(at);
        }
    }
    picks.sort_unstable();
    let traffic = Traffic {
        slow_weight: 20,
        db_latency_shift: 0,
    };
    let mut text = String::new();
    let mut next = 0;
    for line_no in 1..=spec.lines {
        let ts = clock.tick(&mut rng);
        let line = if next < picks.len() && picks[next] == line_no {
            next += 1;
            let kind = rng.below(12);
            anomaly_line(&mut rng, &ts, kind)
        } else {
            routine_line(&mut rng, &ts, traffic)
        };
        text.push_str(&line);
        text.push('\n');
    }
    LabelledLog {
        text,
        anomalies: picks,
    }
}

/// The behavioural change injected into a canary log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// No change: the canary is another sample of the baseline's traffic.
    None,
    /// A brand-new error type appears.
    NewError,
    /// The rare "slow request" warning becomes ten times more frequent.
    FrequencyShift,
    /// Database query latencies shift up by roughly two orders of magnitude.
    ParameterShift,
}

/// The marker every line touched by a [`Change`] carries, for tests and examples.
pub fn change_marker(change: Change) -> &'static str {
    match change {
        Change::None => "",
        Change::NewError => "replica lag exceeded",
        Change::FrequencyShift => "slow request",
        Change::ParameterShift => "db query",
    }
}

/// A baseline log and a canary log with one injected change, `lines` lines each.
pub fn twin_pair(seed: u64, lines: usize, change: Change) -> (String, String) {
    let base = Traffic {
        slow_weight: 20,
        db_latency_shift: 0,
    };
    let mut canary_traffic = base;
    match change {
        Change::FrequencyShift => canary_traffic.slow_weight = 200,
        Change::ParameterShift => canary_traffic.db_latency_shift = 700,
        Change::None | Change::NewError => {}
    }
    let gen_log = |seed: u64, traffic: Traffic, new_error: bool| {
        let mut rng = Rng::new(seed);
        let mut clock = Clock { ms: 0 };
        let mut text = String::new();
        for _ in 0..lines {
            let ts = clock.tick(&mut rng);
            let line = if new_error && rng.chance(1, 60) {
                let lag = rng.range(31, 240);
                format!(
                    "{ts} ERROR [worker] replica lag exceeded: {lag}s behind primary, reads degraded"
                )
            } else {
                routine_line(&mut rng, &ts, traffic)
            };
            text.push_str(&line);
            text.push('\n');
        }
        text
    };
    let baseline = gen_log(seed, base, false);
    let canary = gen_log(
        seed ^ 0x5EED_CAFE,
        canary_traffic,
        change == Change::NewError,
    );
    (baseline, canary)
}

/// A weather-station CSV with `rows` rows (fixed-point values, random walks).
pub fn csv(seed: u64, rows: usize) -> String {
    let mut rng = Rng::new(seed);
    let stations = ["OSLO-01", "OSLO-02", "BERGEN-07", "TROMSO-03"];
    // Values in tenths: temperature, humidity, pressure; wind in tenths of m/s.
    let mut state = [[-35i64, 812, 10_132, 41]; 4];
    let mut out = String::from("timestamp,station,temp_c,humidity_pct,pressure_hpa,wind_ms\n");
    let mut minute: u64 = 0;
    let tenths = |v: i64| {
        let sign = if v < 0 { "-" } else { "" };
        let a = v.unsigned_abs();
        format!("{sign}{}.{}", a / 10, a % 10)
    };
    for i in 0..rows {
        let s = i % stations.len();
        if s == 0 {
            minute += 10;
        }
        let st = &mut state[s];
        let step = |rng: &mut Rng, v: &mut i64, d: u64, lo: i64, hi: i64| {
            let delta = rng.below(2 * d + 1) as i64 - d as i64;
            *v = (*v + delta).clamp(lo, hi);
        };
        step(&mut rng, &mut st[0], 3, -300, 300);
        step(&mut rng, &mut st[1], 8, 200, 1000);
        step(&mut rng, &mut st[2], 4, 9_600, 10_500);
        step(&mut rng, &mut st[3], 6, 0, 250);
        let (d, h, m) = (1 + minute / 1440, (minute / 60) % 24, minute % 60);
        out.push_str(&format!(
            "2026-01-{d:02}T{h:02}:{m:02}:00Z,{},{},{},{},{}\n",
            stations[s],
            tenths(st[0]),
            tenths(st[1]),
            tenths(st[2]),
            tenths(st[3])
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logs_are_deterministic_and_labelled() {
        let a = logs(&LogSpec::default());
        let b = logs(&LogSpec::default());
        assert_eq!(a.text, b.text);
        assert_eq!(a.anomalies.len(), 40);
        assert_eq!(a.text.lines().count(), 7000);
        assert!(a.anomalies.iter().all(|&n| n > 700 && n <= 7000));
        assert!(a.anomalies.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn twin_pairs_carry_their_change() {
        let (base, canary) = twin_pair(7, 3000, Change::NewError);
        assert!(!base.contains("replica lag"));
        assert!(canary.contains("replica lag"));
        let (base, canary) = twin_pair(7, 3000, Change::FrequencyShift);
        let count = |s: &str| s.matches("slow request").count();
        assert!(count(&canary) > 5 * count(&base));
    }

    #[test]
    fn csv_has_header_and_rows() {
        let c = csv(1, 100);
        assert_eq!(c.lines().count(), 101);
        assert!(c.starts_with("timestamp,station"));
    }
}
