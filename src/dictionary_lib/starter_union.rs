use crate::dictionary_lib::DictMaxLen;
use crate::rustc_hash::FxHashMap;

/// Lossy membership filter. Bucket or bit collisions only admit extra probes.
#[derive(Debug)]
pub(crate) struct SecondScalarGate(Box<[u64]>);

impl SecondScalarGate {
    const BUCKETS: usize = 1 << 14;

    pub(crate) fn build(dict: &DictMaxLen) -> Self {
        let mut masks = vec![0; Self::BUCKETS].into_boxed_slice();
        for key in dict.map.keys() {
            if let [first, second, ..] = key.as_ref() {
                masks[Self::bucket(*first)] |= Self::bit(*second);
            }
        }
        Self(masks)
    }

    #[inline]
    fn bucket(first: char) -> usize {
        ((first as u32).wrapping_mul(0x9e37_79b9) >> 18) as usize
    }

    #[inline]
    fn bit(second: char) -> u64 {
        1 << ((second as u32).wrapping_mul(0x9e37_79b9) >> 26)
    }

    #[inline]
    pub(crate) fn allows(&self, first: char, second: char) -> bool {
        self.0[Self::bucket(first)] & Self::bit(second) != 0
    }
}

/// Union view of starter–length metadata across multiple [`DictMaxLen`] tables.
///
/// A `StarterUnion` merges the **per-starter length bitmasks** and
/// **per-starter maximum phrase lengths** from several dictionaries into a
/// single lookup structure. This allows the segmentation engine to query
/// *all dictionaries at once* when determining whether a given starter
/// character can begin a match of length `L`.
///
/// # Structure
///
/// Starters in the Unicode **BMP** (`0x0000..=0xFFFF`) are stored in dense
/// fixed-size vectors:
///
/// - [`Self::bmp_mask`]: a `u64` bitmask encoding which phrase lengths exist
/// - [`Self::bmp_cap`]: the maximum phrase length for that starter
///
/// Starters **outside the BMP** are far less common, so they are stored
/// sparsely:
///
/// - [`Self::astral_mask`]: maps a non-BMP starter to its length bitmask
/// - [`Self::astral_cap`]: maps a non-BMP starter to its maximum phrase length
///
/// # Bit Layout (per starter)
///
/// A starter’s bitmask packs available phrase lengths into a `u64`:
///
/// - bit `0` → length = 1  
/// - bit `1` → length = 2  
/// - …  
/// - bit `63` → length = 64  
///
/// Lengths >64 are grouped into the “≥64” bucket and treated equivalently during
/// matching.
///
/// # Invariants
///
/// - `bmp_mask.len() == 0x10000`  
/// - `bmp_cap.len()  == 0x10000`  
/// - If a bit is set in `bmp_mask[i]`, at least one dictionary contains a key
///   that begins with that starter and has the corresponding length.  
/// - `bmp_cap[i]` is always ≥ the highest set bit (converted to a length).  
///
/// These invariants are ensured by [`StarterUnion::build`].
///
/// # Purpose
///
/// The union allows the conversion engine to:
///
/// - Quickly determine whether any dictionary participates in a candidate match  
/// - Avoid scanning dictionaries whose starters cannot match the current input  
/// - Support multi-round dictionary pipelines (S2T → TwPhrases → TwVariants)
///
/// As a result, longest-match scanning becomes extremely fast, relying on
/// O(1) bit tests instead of dictionary lookups.
///
/// # Typical Usage
///
/// A `StarterUnion` is created once for each logical OpenCC configuration
/// (e.g., S2T, T2S+punc, TW-variants-only) and cached inside
/// [`DictionaryMaxlength`](crate::DictionaryMaxlength).
///
/// It is then reused across:
///
/// - Simplified/Traditional conversions  
/// - TW/HK/JP variant pipelines  
/// - Parallel conversion workers  
///
/// ensuring consistent, high-performance starter gating across the entire engine.
#[derive(Default, Debug)]
pub(crate) struct StarterUnion {
    /// Dense BMP per-starter bitmask.
    ///
    /// Indexed by `starter as usize`, giving a `u64` bitmask with one bit per
    /// possible length (1..=64). The most common case (CJK characters, ASCII,
    /// punctuation) is handled here.
    pub(crate) bmp_mask: Vec<u64>, // size: 0x10000

    /// Dense BMP per-starter maximum phrase length.
    ///
    /// Same indexing as [`Self::bmp_mask`]. This provides the upper bound on the
    /// candidate window size during longest-match probing.
    pub(crate) bmp_cap: Vec<u8>, // size: 0x10000

    /// Sparse per-starter bitmask for astral (non-BMP) codepoints.
    ///
    /// Keys are `char > 0xFFFF`. These starters are rare, so storing them in a
    /// map saves memory and avoids scanning large unused ranges.
    pub(crate) astral_mask: FxHashMap<char, u64>,

    /// Sparse per-starter maximum phrase length for astral starters.
    ///
    /// Mirrors [`Self::astral_mask`], but stores the maximum key length instead of
    /// the full bitmask.
    pub(crate) astral_cap: FxHashMap<char, u8>,
    pub(crate) second_scalar: Option<std::sync::Arc<SecondScalarGate>>,
}

impl StarterUnion {
    /// Builds a combined **starter metadata union** from multiple [`DictMaxLen`]
    /// dictionaries.
    ///
    /// The resulting [`StarterUnion`] provides fast lookup tables for longest-match
    /// segmentation, combining starter information from all dictionaries in
    /// `dicts`. It produces:
    ///
    /// - [`Self::bmp_mask`]: a per-BMP-codepoint bitmask where bit `n` indicates that
    ///   *some* key of length `n + 1` starts with that character.
    /// - [`Self::bmp_cap`]: the maximum key length observed for each BMP starter.
    /// - [`Self::astral_mask`]/[`Self::astral_cap`]: sparse equivalents for Unicode characters
    ///   outside the BMP.
    ///
    /// # How It Works
    ///
    /// For every provided [`DictMaxLen`] instance:
    ///
    /// - It iterates directly over the dictionary’s `starter_len_mask`
    ///   (`char → u64`).
    /// - It merges (`OR`) the per-starter bitmasks across all dictionaries.
    /// - It updates the per-starter “cap” (maximum key length) using the
    ///   element-wise maximum.
    ///
    /// Importantly, **this avoids scanning all 65,536 BMP codepoints**, instead
    /// iterating only over the starters that actually exist in the dictionaries.
    ///
    /// # Complexity
    ///
    /// Let:
    /// - *S* = total number of distinct starter characters across all dictionaries  
    /// - *D* = number of dictionary tables  
    ///
    /// Previous approach:  
    /// `O(D × 65,536)` — fixed-range sweep of all BMP codepoints  
    ///
    /// Current approach:  
    /// `O(S)` — sparse iteration of real starters only  
    ///
    /// This provides **vastly faster startup times**, especially for sparse or
    /// lexicon-heavy OpenCC configurations.
    ///
    /// # Requirements
    ///
    /// Each [`DictMaxLen`] used here **must already have starter indexes populated**,  
    /// which is automatically guaranteed if it was created via:
    ///
    /// - [`DictMaxLen::build_from_pairs`]
    /// - [`DictionaryMaxlength::finish`](crate::DictionaryMaxlength::finish)
    ///
    /// # Returns
    ///
    /// A fully merged [`StarterUnion`] containing the union of all starters,
    /// masks, and maximum lengths across all provided dictionaries.
    pub(crate) fn build(dicts: &[&DictMaxLen]) -> Self {
        const N: usize = 0x10000;
        let mut bmp_mask = vec![0u64; N];
        let mut bmp_cap = vec![0u8; N];
        let mut astral_mask: FxHashMap<char, u64> = FxHashMap::default();
        let mut astral_cap: FxHashMap<char, u8> = FxHashMap::default();

        for d in dicts {
            // Iterate only through existing starters
            for (&c0, &mask) in &d.starter_len_mask {
                if mask == 0 {
                    continue;
                }

                let cp = c0 as u32;

                if cp <= 0xFFFF {
                    let i = cp as usize;
                    bmp_mask[i] |= mask;
                    let cap = d.first_char_max_len.get(i).copied().unwrap_or(0);
                    if cap > bmp_cap[i] {
                        bmp_cap[i] = cap;
                    }
                } else {
                    *astral_mask.entry(c0).or_insert(0) |= mask;

                    // starter_len_mask already contains the exact per-starter lengths
                    // representable by the 64-bit mask. Keys longer than 64 are handled
                    // by the long-key pass below.
                    let cap = DictMaxLen::max_len_from_mask(mask).unwrap_or(0) as u8;

                    astral_cap
                        .entry(c0)
                        .and_modify(|m| {
                            if cap > *m {
                                *m = cap;
                            }
                        })
                        .or_insert(cap);
                }
            }

            // `starter_len_mask` only encodes exact lengths up to 64, so do a
            // second pass for long keys to preserve both the 64+ bucket and the
            // true per-starter cap in the merged union.
            if d.max_len > 64 {
                for key in d.map.keys() {
                    let Some(&c0) = key.first() else {
                        continue;
                    };
                    if key.len() <= 64 {
                        continue;
                    }

                    let cap = u8::try_from(key.len()).unwrap_or(u8::MAX);
                    let cp = c0 as u32;

                    if cp <= 0xFFFF {
                        let i = cp as usize;
                        bmp_mask[i] |= 1u64 << 63;
                        if cap > bmp_cap[i] {
                            bmp_cap[i] = cap;
                        }
                    } else {
                        *astral_mask.entry(c0).or_insert(0) |= 1u64 << 63;
                        astral_cap
                            .entry(c0)
                            .and_modify(|m| {
                                if cap > *m {
                                    *m = cap
                                }
                            })
                            .or_insert(cap);
                    }
                }
            }
        }

        Self {
            bmp_mask,
            bmp_cap,
            astral_mask,
            astral_cap,
            second_scalar: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::StarterUnion;
    use crate::dictionary_lib::DictMaxLen;

    #[test]
    fn build_preserves_long_bmp_caps() {
        let key = "中".repeat(80);
        let dict = DictMaxLen::build_from_pairs(vec![(key, "長".to_string())]);
        let union = StarterUnion::build(&[&dict]);

        assert_eq!(union.bmp_cap['中' as usize] as usize, 80);
        assert_ne!(union.bmp_mask['中' as usize] & (1u64 << 63), 0);
    }

    #[test]
    fn build_preserves_long_astral_caps() {
        let starter = '\u{20000}';
        let key = starter.to_string().repeat(80);
        let dict = DictMaxLen::build_from_pairs(vec![(key, "long".to_string())]);
        // Long-only starters have no exact length bit, so the later pass must
        // create both union entries despite the first pass skipping mask == 0.
        assert_eq!(dict.starter_len_mask[&starter], 0);
        let union = StarterUnion::build(&[&dict]);
        assert_eq!(union.astral_cap[&starter], 80);
        assert_eq!(union.astral_mask[&starter], 1u64 << 63);
    }

    #[test]
    fn astral_mask_caps_match_key_scan_through_length_64() {
        // Cover every representable maximum, with mixed lengths per starter.
        let mut pairs = Vec::new();
        for length in 1..=64 {
            let starter = char::from_u32(0x20000 + length as u32).unwrap();
            pairs.push((starter.to_string().repeat(length), "max".to_string()));
            if length > 1 {
                pairs.push((starter.to_string(), "short".to_string()));
            }
        }
        let dict = DictMaxLen::build_from_pairs(pairs);
        let union = StarterUnion::build(&[&dict]);
        for (&starter, &mask) in &dict.starter_len_mask {
            let scanned_cap = dict
                .map
                .keys()
                .filter(|key| key.first() == Some(&starter))
                .map(|key| key.len())
                .max()
                .unwrap();
            assert_eq!(DictMaxLen::max_len_from_mask(mask), Some(scanned_cap));
            assert_eq!(union.astral_cap[&starter] as usize, scanned_cap);
            assert_eq!(union.astral_mask[&starter], mask);
        }
        let starter_64 = char::from_u32(0x20040).unwrap();
        assert_eq!(union.astral_cap[&starter_64], 64);
        assert_eq!(union.astral_mask[&starter_64], 1 | (1u64 << 63));
    }

    #[test]
    fn build_merges_mixed_lengths_and_long_caps_in_either_order() {
        let astral = '\u{20000}';
        let short_astral = '\u{20001}';
        let short = DictMaxLen::build_from_pairs(
            [
                ('中', 1),
                ('中', 64),
                (astral, 3),
                (astral, 64),
                ('文', 2),
                (short_astral, 2),
            ]
            .into_iter()
            .map(|(ch, len)| (ch.to_string().repeat(len), "short".to_string())),
        );
        let long = DictMaxLen::build_from_pairs(
            [('中', 65), ('中', 80), (astral, 65), (astral, 255)]
                .into_iter()
                .map(|(ch, len)| (ch.to_string().repeat(len), "long".to_string())),
        );
        for dicts in [[&short, &long], [&long, &short]] {
            let union = StarterUnion::build(&dicts);
            assert_eq!(union.bmp_mask['中' as usize], 1 | (1u64 << 63));
            assert_eq!(union.bmp_cap['中' as usize], 80);
            assert_eq!(union.astral_mask[&astral], (1u64 << 2) | (1u64 << 63));
            assert_eq!(union.astral_cap[&astral], 255);
            // Global long-key maxima must not inflate unrelated starter caps.
            assert_eq!(union.bmp_mask['文' as usize], 1u64 << 1);
            assert_eq!(union.bmp_cap['文' as usize], 2);
            assert_eq!(union.astral_mask[&short_astral], 1u64 << 1);
            assert_eq!(union.astral_cap[&short_astral], 2);
        }
    }

    #[test]
    fn long_key_pass_repairs_mixed_starters_without_an_exact_64_key() {
        let astral = '\u{20000}';
        let mut dict = DictMaxLen::build_from_pairs([
            ("中".to_string(), "short".to_string()),
            (astral.to_string(), "short".to_string()),
        ]);
        dict.append_pairs([
            ("中".repeat(65), "long".to_string()),
            (astral.to_string().repeat(80), "long".to_string()),
        ]);
        assert_eq!(dict.starter_len_mask[&'中'], 1);
        assert_eq!(dict.starter_len_mask[&astral], 1);
        let union = StarterUnion::build(&[&dict]);
        assert_eq!(union.bmp_mask['中' as usize], 1 | (1u64 << 63));
        assert_eq!(union.bmp_cap['中' as usize], 65);
        assert_eq!(union.astral_mask[&astral], 1 | (1u64 << 63));
        assert_eq!(union.astral_cap[&astral], 80);
    }
}
