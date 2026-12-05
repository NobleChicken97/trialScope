//! Safety wording gate (`docs/safety.md` section 2).
//!
//! The crate source must never contain a definitive eligibility claim, and the
//! one affirmative sentence must be exactly the approved wording. Forbidden
//! phrases are assembled at run time so that this test file itself never
//! contains them.

use browspriv_eligibility::MAY_BE_ELIGIBLE_WORDING;

const SOURCES: &[(&str, &str)] = &[
    ("criterion.rs", include_str!("../src/criterion.rs")),
    ("explanation.rs", include_str!("../src/explanation.rs")),
    ("lib.rs", include_str!("../src/lib.rs")),
    ("matcher.rs", include_str!("../src/matcher.rs")),
    ("profile.rs", include_str!("../src/profile.rs")),
];

#[test]
fn crate_source_never_uses_definitive_eligibility_wording() {
    let forbidden = [
        concat!("you ", "are eligible"),
        concat!("you", "'re eligible"),
        concat!("you ", "qualify"),
        concat!("definitely ", "eligible"),
        concat!("certainly ", "eligible"),
        concat!("guaranteed ", "eligible"),
        concat!("proven ", "eligible"),
    ];
    for &(name, source) in SOURCES {
        let lowered = source.to_lowercase();
        for phrase in forbidden {
            assert!(
                !lowered.contains(phrase),
                "{name} contains the forbidden phrase {phrase:?}"
            );
        }
    }
}

#[test]
fn the_only_affirmative_sentence_is_exact() {
    assert_eq!(
        MAY_BE_ELIGIBLE_WORDING,
        "may be eligible based on the information provided"
    );
}
