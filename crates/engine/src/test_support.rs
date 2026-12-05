//! Deterministic random helpers shared by the in-module test suites.
//!
//! The fuzz loops only need repeatability, not statistical quality: a fixed
//! seed makes every run identical, so any failure is reproducible.

/// Small xorshift generator, seeded explicitly.
pub(crate) struct Rng(u64);

impl Rng {
    /// Creates a generator. A zero seed is mapped to a non-zero state
    /// because xorshift cannot leave zero.
    pub(crate) const fn new(seed: u64) -> Self {
        Self(seed | 1)
    }

    /// Returns the next pseudo-random value.
    pub(crate) fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    /// Returns a value in `0..bound` (`0` when `bound` is `0`).
    pub(crate) fn below(&mut self, bound: usize) -> usize {
        if bound == 0 {
            return 0;
        }
        let bound = u64::try_from(bound).unwrap_or(u64::MAX);
        usize::try_from(self.next() % bound).unwrap_or(0)
    }

    /// Returns up to `max_len` arbitrary bytes.
    pub(crate) fn bytes(&mut self, max_len: usize) -> Vec<u8> {
        let len = self.below(max_len.saturating_add(1));
        (0..len)
            .map(|_| u8::try_from(self.below(256)).unwrap_or(0))
            .collect()
    }

    /// Returns a lossily decoded string of arbitrary bytes: every UTF-8
    /// sequence is possible, including replacement characters.
    pub(crate) fn arbitrary_string(&mut self) -> String {
        String::from_utf8_lossy(&self.bytes(48)).into_owned()
    }

    /// Returns a string built from `alphabet` elements, repeated up to 20
    /// times.
    pub(crate) fn pick_string(&mut self, alphabet: &[&str]) -> String {
        let mut out = String::new();
        if alphabet.is_empty() {
            return out;
        }
        for _ in 0..self.below(20) {
            out.push_str(alphabet[self.below(alphabet.len())]);
        }
        out
    }
}
