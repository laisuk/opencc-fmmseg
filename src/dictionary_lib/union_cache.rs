//! Internal: cached [`StarterUnion`] variants for known OpenCC configs.
//!
//! This module defines the cache structure used by [`DictionaryMaxlength`](DictionaryMaxlength)
//! to store and reuse precomputed [`StarterUnion`] instances. Each union corresponds to a
//! specific combination of dictionaries (e.g. S2T, T2S with punctuation, TW/HK/JP variants),
//! and is built lazily on first use. Subsequent lookups are cheap `Arc` clones.

use std::sync::{Arc, OnceLock};

use super::{starter_union::SecondScalarGate, DictionaryMaxlength};
use crate::dictionary_lib::StarterUnion;

/// Cache slots for all [`StarterUnion`] variants used by the public conversion APIs.
///
/// Each field is a [`OnceLock`] holding an [`Arc<StarterUnion>`]. The first
/// request for a given union builds the underlying [`StarterUnion`] from the
/// relevant dictionaries; later requests simply clone the cached `Arc`.
///
/// This struct is intended to be embedded inside [`DictionaryMaxlength`] and
/// is not exposed outside the crate.
#[derive(Default, Debug)]
pub(super) struct Unions {
    // S2T / T2S (+ punct)
    /// Simplified → Traditional core union (phrases + characters).
    s2t: OnceLock<Arc<StarterUnion>>,
    st_second_scalar: OnceLock<Arc<SecondScalarGate>>,

    /// Simplified → Traditional union including punctuation mappings.
    s2t_punct: OnceLock<Arc<StarterUnion>>,

    /// Traditional → Simplified core union (phrases + characters).
    t2s: OnceLock<Arc<StarterUnion>>,

    /// Traditional → Simplified union including punctuation mappings.
    t2s_punct: OnceLock<Arc<StarterUnion>>,

    // TW-only helpers
    /// Union built from Taiwanese regional variant phrase and character dictionaries.
    tw_variants_pair: OnceLock<Arc<StarterUnion>>,

    /// Union combining Taiwanese phrases, variant phrases, and variants.
    tw_triple: OnceLock<Arc<StarterUnion>>,

    /// Union combining Hong Kong phrases, variant phrases, and variants.
    /// phrases + variant phrases + variants.
    hk_triple: OnceLock<Arc<StarterUnion>>,

    /// Union combining reverse Taiwanese variant phrases and characters
    /// (rev_phrases + rev).
    tw_rev_pair: OnceLock<Arc<StarterUnion>>,

    /// Union combining reverse Taiwanese phrases, variant phrases, and variants.
    tw_rev_triple: OnceLock<Arc<StarterUnion>>,

    /// Union combining reverse Hong Kong phrases, variant phrases, and variants.
    /// phrases_rev + rev_phrases + rev.
    hk_rev_triple: OnceLock<Arc<StarterUnion>>,

    // HK helpers
    /// Union built from Hong Kong regional variant phrase and character dictionaries.
    hk_variants_pair: OnceLock<Arc<StarterUnion>>,

    /// Union combining reverse Hong Kong variant phrases and characters
    /// (rev_phrases + rev).
    hk_rev_pair: OnceLock<Arc<StarterUnion>>,

    // JP helpers
    /// Union built from Japanese Shinjitai reverse character dictionaries only.
    jps_characters_rev: OnceLock<Arc<StarterUnion>>,

    /// Union combining Japanese Shinjitai phrases and characters.
    jps_pair: OnceLock<Arc<StarterUnion>>,

    // Seal helpers
    /// Union containing only Small Seal Script → regular-script transcription mappings.
    seal_characters: OnceLock<Arc<StarterUnion>>,

    /// Union containing only Regular-script transcription → Small Seal Script reverse character mappings.
    seal_characters_rev: OnceLock<Arc<StarterUnion>>,

    /// Union containing only Standard Traditional form → regular-script transcription variant mappings.
    seal_variants: OnceLock<Arc<StarterUnion>>,

    /// Union containing only Regular-script transcription → standard Traditional form reverse variant mappings.
    seal_variants_rev: OnceLock<Arc<StarterUnion>>,

    /// Simplified → Traditional union punctuation only mappings.
    st_punct_only: OnceLock<Arc<StarterUnion>>,
}

/// Logical keys identifying every cached [`StarterUnion`] variant used by the
/// OpenCC conversion engine.
///
/// Each variant corresponds to a specific combination of dictionaries required
/// by a conversion mode (e.g., S2T, T2S with punctuation, Taiwanese variants,
/// Hong Kong variants, Japanese Shinjitai, etc.).
///
/// These keys are used internally by
/// [`DictionaryMaxlength::union_for`](DictionaryMaxlength::union_for)
/// to select the appropriate cached [`StarterUnion`].
#[derive(Clone, Copy)]
pub(crate) enum UnionKey {
    // ============================
    // Simplified → Traditional
    // ============================
    /// Simplified → Traditional union.
    ///
    /// Includes:
    /// - `st_phrases`
    /// - `st_characters`
    /// - optionally `st_punctuations` if `punct = true`
    ///
    /// Used by `OpenCC::s2t`, `OpenCC::s2tw`, `OpenCC::s2twp`, `OpenCC::s2hk`,
    /// `OpenCC::s2hkp`.
    S2T {
        /// Whether punctuation dictionaries should be included.
        punct: bool,
    },

    // ============================
    // Traditional → Simplified
    // ============================
    /// Traditional → Simplified union.
    ///
    /// Includes:
    /// - `ts_phrases`
    /// - `ts_characters`
    /// - optionally `ts_punctuations` if `punct = true`
    ///
    /// Used by `OpenCC::t2s`, `OpenCC::tw2s`, `OpenCC::tw2sp`, `OpenCC::hk2s`,
    /// `OpenCC::hk2sp`.
    T2S {
        /// Whether punctuation dictionaries should be included.
        punct: bool,
    },

    // ============================
    // Taiwanese Helpers
    // ============================
    /// Union containing Taiwanese regional variant phrase and character dictionaries.
    ///
    /// Includes:
    /// - `tw_variants_phrases`
    /// - `tw_variants`
    ///
    /// Used in:
    /// - `s2tw` (round 2)
    /// - `t2tw`
    TwVariantsPair,

    /// Triple Taiwanese union.
    ///
    /// Includes:
    /// - `tw_phrases`
    /// - `tw_variants_phrases`
    /// - `tw_variants`
    ///
    /// Used in:
    /// - `s2twp` (round 2)
    /// - `t2twp`
    TwTriple,

    /// Triple Hong Kong union.
    ///
    /// Includes:
    /// - `hk_phrases`
    /// - `hk_variants_phrases`
    /// - `hk_variants`
    ///
    /// Used in:
    /// - `s2hkp` (round 2)
    /// - `t2hkp`
    HkTriple,

    /// Combined reverse Taiwanese variant union.
    ///
    /// Includes:
    /// - `tw_variants_rev_phrases`
    /// - `tw_variants_rev`
    ///
    /// Used in:
    /// - `tw2s` (round 1)
    /// - `tw2t` (round 1)
    TwRevPair,

    /// Triple-reverse Taiwanese union.
    ///
    /// Includes:
    /// - `tw_phrases_rev`
    /// - `tw_variants_rev_phrases`
    /// - `tw_variants_rev`
    ///
    /// Used in:
    /// - `tw2sp` (round 1)
    /// - `tw2tp`
    TwRevTriple,

    /// Triple-reverse Hong Kong union.
    ///
    /// Includes:
    /// - `hk_phrases_rev`
    /// - `hk_variants_rev_phrases`
    /// - `hk_variants_rev`
    ///
    /// Used in:
    /// - `hk2sp` (round 1)
    /// - `hk2tp`
    HkRevTriple,

    // ============================
    // Hong Kong Helpers
    // ============================
    /// Union containing Hong Kong regional variant phrase and character dictionaries.
    ///
    /// Includes:
    /// - `hk_variants_phrases`
    /// - `hk_variants`
    ///
    /// Used in:
    /// - `s2hk` (round 2)
    /// - `t2hk`
    HkVariantsPair,

    /// Combined reverse Hong Kong variant union.
    ///
    /// Includes:
    /// - `hk_variants_rev_phrases`
    /// - `hk_variants_rev`
    ///
    /// Used in:
    /// - `hk2s` (round 1)
    /// - `hk2t` (round 1)
    HkRevPair,

    // ============================
    // Japanese Helpers
    // ============================
    /// Union containing only Japanese Shinjitai reverse character dictionaries.
    ///
    /// Includes:
    /// - `jps_characters_rev`
    ///
    /// Used in:
    /// - `t2jp`
    JpsCharactersRev,

    /// Pair-set Japanese Shinjitai union.
    ///
    /// Includes:
    /// - `jps_phrases`
    /// - `jps_characters`
    ///
    /// Used in:
    /// - `jp2t`
    JpsPair,

    // ============================
    // Small Seal Script Helpers
    // ============================
    /// Union containing only Small Seal Script → regular-script transcription mappings.
    ///
    /// Includes:
    /// - `seal_characters`
    ///
    /// Used in:
    /// - `seal2s` (round 1)
    /// - `seal2t` (round 1)
    SealCharactersOnly,

    /// Union containing only Regular-script transcription → Small Seal Script reverse character mappings.
    ///
    /// Includes:
    /// - `seal_characters_rev`
    ///
    /// Used in:
    /// - `s2seal` (round 3)
    /// - `t2seal` (round 2)
    SealCharactersRevOnly,

    /// Union containing only Standard Traditional form → regular-script transcription variant mappings.
    ///
    /// Includes:
    /// - `seal_variants`
    ///
    /// Used in:
    /// - `s2seal` (round 2)
    /// - `t2seal` (round 1)
    SealVariantsOnly,

    /// Union containing only Regular-script transcription → standard Traditional form reverse variant mappings.
    ///
    /// Includes:
    /// - `seal_variants_rev`
    ///
    /// Used in:
    /// - `seal2s` (round 2)
    /// - `seal2t` (round 2)
    SealVariantsRevOnly,

    // ============================
    // Simplified-style → Traditional-style punctuation only
    // ============================
    /// Simplified-style → Traditional-style punctuation union.
    ///
    /// Includes:
    /// - `st_punctuations`
    ///
    /// Used by `OpenCC::t2tw`, `OpenCC::t2twp`, `OpenCC::tw2t`, `OpenCC::tw2tp`,
    /// `OpenCC::t2hk`, `OpenCC::t2hkp`, `OpenCC::hk2t`, `OpenCC::hk2tp`,
    /// `OpenCC::t2jp`, `OpenCC::jp2t`.
    StPunctOnly,
}

impl DictionaryMaxlength {
    /// Returns a cached [`StarterUnion`] for a given logical conversion set.
    ///
    /// Each [`UnionKey`] corresponds to a specific combination of dictionaries
    /// used in the conversion pipeline (e.g. S2T with/without punctuation,
    /// Taiwanese phrases/variants, Hong Kong variants, Japanese variants, etc.).
    ///
    /// For each key, this method:
    ///
    /// - Lazily builds a [`StarterUnion`] from the appropriate [`DictMaxLen`]
    ///   dictionaries on first use via `StarterUnion::build`.
    /// - Stores it in the corresponding cache slot in `self.unions`.
    /// - Returns a cloned [`Arc<StarterUnion>`], allowing cheap reuse across
    ///   threads and conversion calls.
    ///
    /// Subsequent calls with the same [`UnionKey`] are lock-free and avoid
    /// recomputing starter metadata, which significantly reduces overhead for
    /// repeated conversions using the same configuration.
    ///
    /// # Arguments
    ///
    /// * `key` – Logical identifier describing which dictionary set to use
    ///   (e.g. [`UnionKey::S2T`], [`UnionKey::T2S`], [`UnionKey::TwRevPair`]).
    ///
    /// # Returns
    ///
    /// A shared, cached [`StarterUnion`] for the requested dictionary set.
    #[inline]
    pub(crate) fn union_for(&self, key: UnionKey) -> Arc<StarterUnion> {
        match key {
            // S2T / T2S
            UnionKey::S2T { punct } => {
                let slot = if punct {
                    &self.unions.s2t_punct
                } else {
                    &self.unions.s2t
                };
                slot.get_or_init(|| {
                    let mut union = if punct {
                        let dicts = [&self.st_phrases, &self.st_characters, &self.st_punctuations];
                        StarterUnion::build(&dicts)
                    } else {
                        let dicts = [&self.st_phrases, &self.st_characters];
                        StarterUnion::build(&dicts)
                    };
                    union.second_scalar = Some(
                        self.unions
                            .st_second_scalar
                            .get_or_init(|| Arc::new(SecondScalarGate::build(&self.st_phrases)))
                            .clone(),
                    );
                    Arc::new(union)
                })
                .clone()
            }
            UnionKey::T2S { punct } => {
                let slot = if punct {
                    &self.unions.t2s_punct
                } else {
                    &self.unions.t2s
                };
                slot.get_or_init(|| {
                    if punct {
                        let dicts = [&self.ts_phrases, &self.ts_characters, &self.ts_punctuations];
                        Arc::new(StarterUnion::build(&dicts))
                    } else {
                        let dicts = [&self.ts_phrases, &self.ts_characters];
                        Arc::new(StarterUnion::build(&dicts))
                    }
                })
                .clone()
            }
            UnionKey::TwVariantsPair => self
                .unions
                .tw_variants_pair
                .get_or_init(|| {
                    Arc::new(StarterUnion::build(&[
                        &self.tw_variants_phrases,
                        &self.tw_variants,
                    ]))
                })
                .clone(),
            UnionKey::TwTriple => self
                .unions
                .tw_triple
                .get_or_init(|| {
                    Arc::new(StarterUnion::build(&[
                        &self.tw_phrases,
                        &self.tw_variants_phrases,
                        &self.tw_variants,
                    ]))
                })
                .clone(),
            UnionKey::HkTriple => self
                .unions
                .hk_triple
                .get_or_init(|| {
                    Arc::new(StarterUnion::build(&[
                        &self.hk_phrases,
                        &self.hk_variants_phrases,
                        &self.hk_variants,
                    ]))
                })
                .clone(),
            UnionKey::TwRevPair => self
                .unions
                .tw_rev_pair
                .get_or_init(|| {
                    Arc::new(StarterUnion::build(&[
                        &self.tw_variants_rev_phrases,
                        &self.tw_variants_rev,
                    ]))
                })
                .clone(),
            UnionKey::TwRevTriple => self
                .unions
                .tw_rev_triple
                .get_or_init(|| {
                    Arc::new(StarterUnion::build(&[
                        &self.tw_phrases_rev,
                        &self.tw_variants_rev_phrases,
                        &self.tw_variants_rev,
                    ]))
                })
                .clone(),
            UnionKey::HkRevTriple => self
                .unions
                .hk_rev_triple
                .get_or_init(|| {
                    Arc::new(StarterUnion::build(&[
                        &self.hk_phrases_rev,
                        &self.hk_variants_rev_phrases,
                        &self.hk_variants_rev,
                    ]))
                })
                .clone(),
            UnionKey::HkVariantsPair => self
                .unions
                .hk_variants_pair
                .get_or_init(|| {
                    Arc::new(StarterUnion::build(&[
                        &self.hk_variants_phrases,
                        &self.hk_variants,
                    ]))
                })
                .clone(),
            UnionKey::HkRevPair => self
                .unions
                .hk_rev_pair
                .get_or_init(|| {
                    Arc::new(StarterUnion::build(&[
                        &self.hk_variants_rev_phrases,
                        &self.hk_variants_rev,
                    ]))
                })
                .clone(),
            UnionKey::JpsCharactersRev => self
                .unions
                .jps_characters_rev
                .get_or_init(|| Arc::new(StarterUnion::build(&[&self.jps_characters_rev])))
                .clone(),
            UnionKey::JpsPair => self
                .unions
                .jps_pair
                .get_or_init(|| {
                    Arc::new(StarterUnion::build(&[
                        &self.jps_phrases,
                        &self.jps_characters,
                    ]))
                })
                .clone(),
            UnionKey::SealCharactersOnly => self
                .unions
                .seal_characters
                .get_or_init(|| Arc::new(StarterUnion::build(&[&self.seal_characters])))
                .clone(),
            UnionKey::SealCharactersRevOnly => self
                .unions
                .seal_characters_rev
                .get_or_init(|| Arc::new(StarterUnion::build(&[&self.seal_characters_rev])))
                .clone(),
            UnionKey::SealVariantsOnly => self
                .unions
                .seal_variants
                .get_or_init(|| Arc::new(StarterUnion::build(&[&self.seal_variants])))
                .clone(),
            UnionKey::SealVariantsRevOnly => self
                .unions
                .seal_variants_rev
                .get_or_init(|| Arc::new(StarterUnion::build(&[&self.seal_variants_rev])))
                .clone(),
            UnionKey::StPunctOnly => self
                .unions
                .st_punct_only
                .get_or_init(|| Arc::new(StarterUnion::build(&[&self.st_punctuations])))
                .clone(),
        }
    }

    /// Invalidates the starter unions and STPhrases prefix filter after dictionary changes.
    #[inline]
    pub(crate) fn clear_unions(&mut self) {
        self.unions = Unions::default();
    }
}

#[test]
fn union_cached() {
    let d = DictionaryMaxlength::default();
    let a = d.union_for(UnionKey::S2T { punct: false });
    let b = d.union_for(UnionKey::S2T { punct: false });
    assert!(std::ptr::eq(Arc::as_ptr(&a), Arc::as_ptr(&b)));
}

#[test]
fn union_init_once_parallel() {
    use rayon::prelude::*;
    let d = DictionaryMaxlength::default();
    (0..32).into_par_iter().for_each(|_| {
        let _ = d.union_for(UnionKey::S2T { punct: false });
    });
    // same pointer on repeated calls
    let a = d.union_for(UnionKey::S2T { punct: false });
    let b = d.union_for(UnionKey::S2T { punct: false });
    assert!(std::ptr::eq(Arc::as_ptr(&a), Arc::as_ptr(&b)));
}

#[test]
fn union_clear_invalidate() {
    let mut d = DictionaryMaxlength::default();
    let a = d.union_for(UnionKey::S2T { punct: false });
    d.clear_unions(); // resets OnceLocks
    let c = d.union_for(UnionKey::S2T { punct: false });
    assert!(!std::ptr::eq(Arc::as_ptr(&a), Arc::as_ptr(&c)));
}

#[test]
fn union_keys_distinct() {
    let d = DictionaryMaxlength::default();
    let a = d.union_for(UnionKey::S2T { punct: false });
    let b = d.union_for(UnionKey::S2T { punct: true });
    assert!(!std::ptr::eq(Arc::as_ptr(&a), Arc::as_ptr(&b)));
}

#[test]
fn st_phrase_filter_is_shared_and_rebuilt_after_dictionary_changes() {
    use crate::{CustomDictMode, CustomDictSpec, DictMaxLen, DictSlot};

    let mut dict = DictionaryMaxlength::default();
    dict.st_phrases = DictMaxLen::build_from_pairs([("甲乙".into(), "初".into())]);
    dict.populate_all();
    let plain = UnionKey::S2T { punct: false };
    let punct = UnionKey::S2T { punct: true };
    let original = dict.union_for(plain);
    assert!(Arc::ptr_eq(
        original.second_scalar.as_ref().unwrap(),
        dict.union_for(punct).second_scalar.as_ref().unwrap(),
    ));

    let mut dict = dict
        .with_custom_dicts(&[CustomDictSpec {
            slot: DictSlot::STPhrases,
            mode: CustomDictMode::Append,
            pairs: vec![("甲丙".into(), "增".into())],
        }])
        .unwrap();
    let appended = dict.union_for(punct);
    assert!(appended.second_scalar.as_ref().unwrap().allows('甲', '丙'));
    assert!(!Arc::ptr_eq(
        original.second_scalar.as_ref().unwrap(),
        appended.second_scalar.as_ref().unwrap(),
    ));

    dict.st_phrases = DictMaxLen::build_from_pairs([("甲丁".into(), "新".into())]);
    dict.populate_all();
    let replaced = dict.union_for(plain);
    assert!(replaced.second_scalar.as_ref().unwrap().allows('甲', '丁'));
    assert!(!Arc::ptr_eq(
        appended.second_scalar.as_ref().unwrap(),
        replaced.second_scalar.as_ref().unwrap(),
    ));
}

#[test]
fn seal_unions_cached() {
    let d = DictionaryMaxlength::default();

    for key in [
        UnionKey::SealCharactersOnly,
        UnionKey::SealCharactersRevOnly,
        UnionKey::SealVariantsOnly,
        UnionKey::SealVariantsRevOnly,
    ] {
        let a = d.union_for(key);
        let b = d.union_for(key);

        assert!(std::ptr::eq(Arc::as_ptr(&a), Arc::as_ptr(&b)));
    }
}

#[test]
fn seal_union_keys_distinct() {
    let d = DictionaryMaxlength::default();

    let unions = [
        d.union_for(UnionKey::SealCharactersOnly),
        d.union_for(UnionKey::SealCharactersRevOnly),
        d.union_for(UnionKey::SealVariantsOnly),
        d.union_for(UnionKey::SealVariantsRevOnly),
    ];

    for i in 0..unions.len() {
        for j in (i + 1)..unions.len() {
            assert!(
                !std::ptr::eq(Arc::as_ptr(&unions[i]), Arc::as_ptr(&unions[j])),
                "Seal union cache slots {i} and {j} unexpectedly share the same Arc"
            );
        }
    }
}
