//! Property tests: every input decodes to itself.
#![allow(clippy::unwrap_used)]

use laplace_core::codec::{decode, encode};
use laplace_core::model::Config;
use proptest::prelude::*;

fn check(data: &[u8], level: u8) {
    let cfg = Config::new(level);
    let packed = encode(data, cfg);
    assert_eq!(decode(&packed, data.len(), cfg).unwrap(), data);
}

/// Inputs with structure: repeated phrases, runs and line-oriented records.
fn structured() -> impl Strategy<Value = Vec<u8>> {
    (
        proptest::collection::vec(proptest::collection::vec(any::<u8>(), 1..24), 1..12),
        proptest::collection::vec(any::<u16>(), 0..4000),
    )
        .prop_map(|(phrases, picks)| {
            let mut out = Vec::new();
            for p in picks {
                let phrase = &phrases[usize::from(p) % phrases.len()];
                out.extend_from_slice(phrase);
                if p % 7 == 0 {
                    out.push(b'\n');
                }
            }
            out
        })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 24, ..ProptestConfig::default() })]

    #[test]
    fn random_bytes_round_trip(data in proptest::collection::vec(any::<u8>(), 0..4096), level in 1u8..=3) {
        check(&data, level);
    }

    #[test]
    fn structured_round_trip(data in structured(), level in 1u8..=3) {
        check(&data, level);
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 3, ..ProptestConfig::default() })]

    #[test]
    fn large_inputs_round_trip(seed in any::<u64>(), len in 0usize..=(1 << 20)) {
        // Mixed content: a random block, a text-like block and a run, up to 1 MB.
        let mut rng = laplace_core::synth::Rng::new(seed);
        let data: Vec<u8> = (0..len)
            .map(|i| match (i / 4096) % 3 {
                0 => rng.next_u64() as u8,
                1 => b"the daemon predicts every next bit "[i % 35],
                _ => b'=',
            })
            .collect();
        check(&data, 2);
    }
}
