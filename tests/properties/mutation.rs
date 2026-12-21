//! Damaged copies of real documents never panic, and counting pages agrees with parsing.

use std::fs;

use proptest::prelude::*;
use stophy_parser::{Format, ParseOptions, page_count, parse};

fn seeds() -> Vec<Vec<u8>> {
    let mut seeds = Vec::new();
    for folder in ["tests/fixtures", "tests/fixtures/html"] {
        let mut paths: Vec<_> = fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.is_file())
            .collect();
        paths.sort();
        seeds.extend(paths.into_iter().map(|path| fs::read(path).unwrap()));
    }
    seeds
}

#[derive(Clone, Debug)]
enum Damage {
    Truncate(usize),
    Flip(Vec<(usize, u8)>),
    Splice(usize, usize, usize),
}

fn damage() -> impl Strategy<Value = Damage> {
    prop_oneof![
        any::<usize>().prop_map(Damage::Truncate),
        prop::collection::vec((any::<usize>(), any::<u8>()), 1..16).prop_map(Damage::Flip),
        (any::<usize>(), any::<usize>(), 1..4096usize)
            .prop_map(|(from, to, length)| Damage::Splice(from, to, length)),
    ]
}

fn damaged(seed: &[u8], damage: &Damage) -> Vec<u8> {
    let mut bytes = seed.to_vec();
    if bytes.is_empty() {
        return bytes;
    }
    match damage {
        Damage::Truncate(at) => bytes.truncate(at % bytes.len()),
        Damage::Flip(flips) => {
            for &(at, value) in flips {
                let at = at % bytes.len();
                bytes[at] = value;
            }
        }
        Damage::Splice(from, to, length) => {
            let from = from % bytes.len();
            let piece = bytes[from..bytes.len().min(from + length)].to_vec();
            let to = to % bytes.len();
            bytes.splice(to..to, piece);
        }
    }
    bytes
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn damaged_documents_never_panic_and_count_their_pages_alike(
        index in any::<prop::sample::Index>(),
        damage in damage(),
    ) {
        let seeds = seeds();
        let bytes = damaged(&seeds[index.index(seeds.len())], &damage);
        let format = Format::detect(&bytes);
        let counted = page_count(&bytes, None);
        let options = ParseOptions {
            max_output_bytes: Some(64 << 20),
            ..ParseOptions::default()
        };
        if let (Ok(counted), Ok(document)) = (counted, parse(&bytes, options)) {
            prop_assert_eq!(counted, document.total_pages, "{:?}", format);
        }
    }
}
