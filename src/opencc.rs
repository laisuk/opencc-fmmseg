//! High-performance Chinese text converter using OpenCC lexicons and FMM segmentation.
//!
//! This crate provides efficient segment-based conversion between Simplified and Traditional Chinese.
//! It uses dictionary-based matching with maximum word length control and supports multistage translation
//! via multiple dictionaries. Parallel processing is enabled for large input texts.
//!
//! # Example
//! ```rust
//! use opencc_fmmseg::OpenCC;
//!
//! let input = "汉字转换测试";
//! let opencc = OpenCC::new();
//! let output = opencc.convert(input, "s2t", false);
//! assert_eq!(output, "漢字轉換測試");
//! ```
//!
//! See [README](https://github.com/laisuk/opencc-fmmseg) for more usage examples.

use crate::delimiter_set::is_delimiter;
use crate::dict_refs::DictRefs;
use crate::dictionary_lib::UnionKey;
use crate::dictionary_lib::{DictMaxLen, DictionaryMaxlength, StarterUnion};
use crate::rustc_hash::FxHashMap;
use crate::utils::{find_max_utf8_length, for_each_len_dec};
use crate::{compat_ideographs, detofu, ids, DetofuLevel, DetofuMap, OpenccConfig};
use rayon::iter::ParallelIterator;
use rayon::prelude::ParallelSlice;
use regex::Regex;
use std::borrow::Cow;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

/// Thread-safe holder for the last error message (if any).
static LAST_ERROR: OnceLock<Mutex<Option<String>>> = OnceLock::new();
// const DELIMITERS: &'static str = " \t\n\r!\"#$%&'()*+,-./:;<=>?@[\\]^_{}|~＝、。﹁﹂—－（）《》〈〉？！…／＼︒︑︔︓︿﹀︹︺︙︐［﹇］﹈︕︖︰︳︴︽︾︵︶｛︷｝︸﹃﹄【︻】︼　～．，；：";
/// Regular expression used to normalize or strip punctuation from input.
static STRIP_REGEX: OnceLock<Regex> = OnceLock::new();

/// Returns a thread-safe reference to OpenCC's global last-error storage.
///
/// This helper lazily initializes the internal [`Mutex`] holding an optional
/// error message. The C API maintains a separate thread-local error slot.
///
/// # Returns
///
/// A reference to a [`Mutex<Option<String>>`] storing the last error message.
#[inline]
fn last_error_slot() -> &'static Mutex<Option<String>> {
    LAST_ERROR.get_or_init(|| Mutex::new(None))
}

/// Returns a lazily initialized regular expression for stripping characters.
///
/// This regex is used to normalize or filter input text by removing
/// ASCII punctuation, digits, Latin letters, whitespace, and selected
/// symbols. It is primarily used in preprocessing steps such as
/// segmentation or heuristic checks.
///
/// # Returns
///
/// A reference to a compiled [`Regex`] instance.
#[inline]
fn strip_regex() -> &'static Regex {
    STRIP_REGEX.get_or_init(|| Regex::new(r"[!-/:-@\[-`{-~\t\n\v\f\r 0-9A-Za-z_著]").unwrap())
}

/// Converts text using OpenCC dictionaries and forward maximum matching.
///
/// Create a converter with [`Self::new`] and reuse it for multiple inputs.
/// Choose a mode with [`Self::convert_with_config`] or call a direct method
/// such as [`Self::s2t`].
///
/// By default, Unicode Ideographic Description Sequences (IDS) are converted
/// normally. IDS preservation can be enabled with
/// [`set_preserve_ids`](Self::set_preserve_ids).
pub struct OpenCC {
    /// Dictionary storage with length metadata for maximum matching.
    dictionary: DictionaryMaxlength,

    /// Flag indicating whether parallel conversion is enabled.
    is_parallel: bool,

    /// Flag indicating whether complete Unicode IDS expressions should be
    /// preserved during conversion.
    ///
    /// When enabled, complete IDS sequences such as `⿰氵漢` and
    /// `⿱⿰口口馬` are emitted unchanged instead of converting their
    /// component characters.
    ///
    /// Default: `false`.
    is_preserve_ids: bool,
}

impl OpenCC {
    /// Creates a new `OpenCC` instance using the embedded dictionary artifact.
    ///
    /// Loads the bundled Zstandard-compressed dictionary without file I/O.
    /// On load failure, this returns a converter with empty dictionaries and
    /// records a diagnostic in [`Self::get_last_error`]. To handle the load
    /// error directly, use [`DictionaryMaxlength::new`] followed by
    /// [`Self::from_dictionary`].
    ///
    /// # Example
    /// ```rust
    /// use opencc_fmmseg::OpenCC;
    /// let cc = OpenCC::new();
    /// assert_eq!(cc.s2t("汉字", false), "漢字");
    /// ```
    pub fn new() -> Self {
        let dictionary = DictionaryMaxlength::new().unwrap_or_else(|err| {
            Self::set_last_error(&format!("Failed to create dictionary: {err}"));
            DictionaryMaxlength::default()
        });

        Self::from_dictionary(dictionary)
    }

    /// Creates an `OpenCC` instance from the bundled plaintext dictionaries.
    ///
    /// Parses the plaintext dictionary data embedded in the crate, without runtime
    /// file I/O. Prefer [`Self::new`] for the compressed embedded artifact, or
    /// [`Self::from_dictionary`] for custom data.
    ///
    /// On load failure, this returns a converter with empty dictionaries and
    /// records a diagnostic in [`Self::get_last_error`]. To handle the load
    /// error directly, use [`DictionaryMaxlength::from_dicts`] followed by
    /// [`Self::from_dictionary`].
    ///
    /// # Example
    /// ```rust
    /// use opencc_fmmseg::OpenCC;
    /// let cc = OpenCC::from_dicts();
    /// ```
    pub fn from_dicts() -> Self {
        let dictionary = DictionaryMaxlength::from_dicts().unwrap_or_else(|err| {
            Self::set_last_error(&format!("Failed to create dictionary: {}", err));
            DictionaryMaxlength::default()
        });

        Self::from_dictionary(dictionary)
    }

    /// Loads a converter from an external, uncompressed CBOR dictionary.
    ///
    /// On load failure, this returns a converter with empty dictionaries and
    /// records a diagnostic in [`Self::get_last_error`]. Use
    /// [`DictionaryMaxlength::deserialize_from_cbor`] to handle load errors
    /// directly, or [`DictionaryMaxlength::load_cbor_compressed`] for a
    /// Zstandard-compressed file, then call [`Self::from_dictionary`].
    pub fn from_cbor<P: AsRef<Path>>(filename: P) -> Self {
        let dictionary =
            DictionaryMaxlength::deserialize_from_cbor(filename).unwrap_or_else(|err| {
                Self::set_last_error(&format!("Failed to load CBOR dictionary: {err}"));
                DictionaryMaxlength::default()
            });

        Self::from_dictionary(dictionary)
    }

    /// Creates an `OpenCC` instance from an existing [`DictionaryMaxlength`].
    ///
    /// This method takes ownership of a prepared dictionary. The
    /// [`DictionaryMaxlength`] loaders and custom overlay methods prepare the
    /// dictionary for conversion. If you deserialize it directly with Serde,
    /// call [`DictionaryMaxlength::finish`] before passing it here.
    ///
    /// Parallel conversion starts enabled, and IDS preservation starts disabled.
    ///
    /// # Example
    ///
    /// ```rust
    /// use opencc_fmmseg::{OpenCC, DictionaryMaxlength};
    ///
    /// let dictionary = DictionaryMaxlength::new().unwrap();
    /// let cc = OpenCC::from_dictionary(dictionary);
    ///
    /// let converted = cc.convert("汉字", "s2t", false);
    /// assert_eq!(converted, "漢字");
    /// ```
    pub fn from_dictionary(dictionary: DictionaryMaxlength) -> Self {
        Self {
            dictionary,
            is_parallel: true,
            is_preserve_ids: false,
        }
    }

    /// Splits a slice of characters into a list of index ranges based on
    /// delimiter boundaries and optional IDS preservation.
    ///
    /// This function identifies ranges within the character slice where the content
    /// is segmented by delimiters (e.g. punctuation, spaces). Each range is defined
    /// as `start..end` where `end` is exclusive.
    ///
    /// When `preserve_ids` is enabled, complete Unicode Ideographic Description
    /// Sequences (IDS) are emitted as standalone ranges and are not merged with
    /// surrounding text. This allows callers to preserve IDS expressions during
    /// conversion.
    ///
    /// # Parameters
    ///
    /// - `chars`: Input slice of characters to segment.
    /// - `inclusive`:
    ///   - `true`: a delimiter is included at the end of the preceding range.
    ///   - `false`: delimiters are emitted as separate ranges.
    /// - `preserve_ids`:
    ///   - `true`: complete IDS sequences are emitted as standalone ranges.
    ///   - `false`: IDS characters are treated as ordinary text.
    ///
    /// # Behavior
    ///
    /// Delimiter handling:
    ///
    /// - If `inclusive == true`, a delimiter at position `i` produces a range
    ///   `start..i + 1`.
    /// - If `inclusive == false`, two ranges are emitted:
    ///   - `start..i` (content)
    ///   - `i..i + 1` (delimiter)
    ///
    /// IDS handling:
    ///
    /// - When `preserve_ids == true`, a complete IDS sequence such as
    ///   `⿰氵漢` or `⿱⿰口口馬` is emitted as its own range.
    /// - Incomplete or malformed IDS sequences are treated as normal text.
    /// - IDS preservation takes precedence over delimiter scanning inside the IDS
    ///   range.
    ///
    /// Trailing content after the last delimiter or IDS range is emitted as the
    /// final range.
    ///
    /// # Returns
    ///
    /// A vector of `std::ops::Range<usize>` representing all segment boundaries.
    fn get_chars_range(
        &self,
        chars: &[char],
        inclusive: bool,
        preserve_ids: bool,
    ) -> Vec<std::ops::Range<usize>> {
        let mut ranges = Vec::new();
        let mut start = 0;
        let mut i = 0;

        while i < chars.len() {
            if preserve_ids {
                if let Some(ids_range) = ids::ids_range_at(chars, i) {
                    if i > start {
                        ranges.push(start..i);
                    }

                    i = ids_range.end;
                    ranges.push(ids_range);
                    start = i;
                    continue;
                }
            }

            if is_delimiter(chars[i]) {
                if inclusive {
                    ranges.push(start..i + 1);
                } else {
                    if i > start {
                        ranges.push(start..i);
                    }
                    ranges.push(i..i + 1);
                }

                start = i + 1;
            }

            i += 1;
        }

        if start < chars.len() {
            ranges.push(start..chars.len());
        }

        ranges
    }

    /// Internal bridge that drives FMM conversion using a precomputed **starter union**.
    ///
    /// Splits `text` into delimiter‑aware segments, then converts each segment independently via
    /// [`convert_by_union`]. A single prebuilt [`StarterUnion`] (for the given `dictionaries`)
    /// is reused across all segments **once per call**.
    ///
    /// # Pipeline
    /// 1. Collect input into `Vec<char>` (parallel or sequential).
    /// 2. Compute non‑delimited ranges with [`get_chars_range`].
    /// 3. Build a [`StarterUnion`] **once** from `dictionaries`.
    /// 4. For each range, call [`convert_by_union`] with the prebuilt union.
    /// 5. Concatenate results in the original order (delimiters preserved).
    ///
    /// # Arguments
    /// - `text`: Source string.
    /// - `dictionaries`: Dictionaries to consult (probe order = precedence). Each must have
    ///   populated starter indexes (see [`DictMaxLen::build_from_pairs`] or
    ///   [`DictMaxLen::populate_starter_indexes`]).
    /// - `max_word_length`: Global cap for match length in chars (e.g., 16).
    /// - `union`: The precomputed [`StarterUnion`] corresponding to `dictionaries`.
    ///
    /// # Parallelism
    /// If `self.is_parallel` is `true`:
    /// - Input chars are collected using a parallel iterator.
    /// - Each segment is converted in parallel (`into_par_iter()`).
    ///   This can significantly improve throughput on large inputs with many segments.
    ///
    /// # Behavior
    /// - Delimiters are **not transformed**; they are preserved exactly.
    /// - Each contiguous non‑delimiter segment is processed with greedy FMM, probing only lengths
    ///   admitted by the union’s bitmasks/caps (longest‑first, first‑hit‑wins).
    ///
    /// # Complexity
    /// Let *N* be total chars, *S* segments, *D* dictionaries:
    /// - Union build: `O(D · 65_536)` for BMP + sparse astral merge (once per call).
    /// - Conversion: Σ over segments of `O(len(segment) · K · D)`, where `K ≤ 64` viable
    ///   lengths after union pruning (often much less due to early exits).
    ///
    /// # Example (illustrative)
    /// ```ignore
    /// // `opencc.segment_replace("...")`
    /// //   builds one StarterUnion from the dictionaries,
    /// //   then calls `convert_by_union` per non‑delimited segment.
    /// ```
    ///
    /// # Notes
    /// - If the set or contents of `dictionaries` changes, rebuild the union
    ///   (this routine is typically called by a higher‑level helper that does so).
    /// - Internal bridge used by higher‑level routines (e.g., [`DictRefs::apply_segment_replace`]).
    ///
    #[inline]
    fn segment_replace_with_union(
        &self,
        text: &str,
        dictionaries: &[&DictMaxLen],
        max_word_length: usize,
        union: &StarterUnion,
    ) -> String {
        let chars: Vec<char> = text.chars().collect();

        if self.is_parallel {
            let threads = rayon::current_num_threads().max(1);

            if threads <= 1 {
                return self.segment_replace_with_union_serial_streaming(
                    text.len(),
                    &chars,
                    dictionaries,
                    max_word_length,
                    union,
                );
            }

            // Only prepare ranges/chunks when parallel execution is actually possible.
            // Build delimiter-safe ranges (no cross-phrase splits)
            let ranges = self.get_chars_range(&chars, true, self.is_preserve_ids);
            let desired_chunks = threads * 6;
            let chunk_ranges = (ranges.len() / desired_chunks).clamp(128, 2048);

            // Small-input guard: fall back to serial if we'd get ≤ 1 chunk anyway
            if ranges.len() <= chunk_ranges {
                let mut out = String::with_capacity(text.len() + (text.len() >> 6));
                for r in ranges {
                    self.convert_by_union_into(
                        &chars[r.start..r.end],
                        dictionaries,
                        max_word_length,
                        union,
                        &mut out,
                    );
                }
                return out;
            }

            let parts: Vec<String> = ranges
                .par_chunks(chunk_ranges) // zero-copy chunks of &\[Range\]
                .map(|chunk| {
                    // sequential inside each chunk
                    let first = chunk.first().unwrap();
                    let last = chunk.last().unwrap();
                    let char_count = last.end - first.start;

                    let cap = char_count.saturating_mul(text.len()).div_ceil(chars.len());

                    let mut s = String::with_capacity(cap + (cap >> 6));
                    for r in chunk {
                        self.convert_by_union_into(
                            &chars[r.start..r.end],
                            dictionaries,
                            max_word_length,
                            union,
                            &mut s,
                        );
                    }
                    s
                })
                .collect();

            parts.concat() // exact single allocation
        } else {
            self.segment_replace_with_union_serial_streaming(
                text.len(),
                &chars,
                dictionaries,
                max_word_length,
                union,
            )
        }
    }

    /// Serial segment conversion using the shared range splitter.
    ///
    /// This helper is used only when parallel mode is disabled. It delegates
    /// delimiter and IDS boundary detection to [`get_chars_range`](Self::get_chars_range),
    /// keeping serial and parallel conversion on the same segmentation path.
    #[inline]
    fn segment_replace_with_union_serial_streaming(
        &self,
        text_len: usize,
        chars: &[char],
        dictionaries: &[&DictMaxLen],
        max_word_length: usize,
        union: &StarterUnion,
    ) -> String {
        let mut out = String::with_capacity(text_len + (text_len >> 6));
        let ranges = self.get_chars_range(chars, true, self.is_preserve_ids);

        for range in ranges {
            self.convert_by_union_into(
                &chars[range],
                dictionaries,
                max_word_length,
                union,
                &mut out,
            );
        }

        out
    }

    /// Core dictionary-matching routine (FMM) optimized by a precomputed **starter union**,
    /// appending the converted output into an existing [`String`] buffer.
    ///
    /// This is the tightest loop of the segment-replacement engine. It scans a delimiter-free
    /// `&[char]` left-to-right using **Forward Maximum Matching (FMM)**, while a prebuilt
    /// [`StarterUnion`] (bitmasks + per-starter caps) prunes impossible lengths before any
    /// per-dictionary lookup.
    ///
    /// Compared to [`convert_by_into`]:
    /// - Uses `union.bmp_mask/cap` (BMP) and `union.astral_mask/cap` (astral) to **prune lengths**
    ///   before probing dictionaries.
    /// - Tries viable lengths in **descending order** via [`for_each_len_dec`]; the first hit wins.
    ///
    /// # Matching strategy
    /// For each `start_pos`:
    /// 1. Compute `cap_here = min(max_word_length, remaining, union_cap_for_starter)`.
    /// 2. Enumerate **only viable lengths** (longest to shortest) using the union’s bitmask/cap.
    /// 3. For each viable `length`, probe each dictionary only if that dictionary can host such a key
    ///    (checked against the dictionary’s keyed-length table and optional per-starter cap).
    /// 4. On the first match, append the replacement and advance by `length`.
    /// 5. If no match is found, append the current character and advance by 1.
    ///
    /// # Arguments
    /// - `text_chars`: Non-delimited slice of `char` (a single segment).
    /// - `dictionaries`: Dictionaries to consult (probe order = precedence).
    /// - `max_word_length`: Global cap for match length in chars (for example, 16).
    /// - `union`: Precomputed [`StarterUnion`] built from exactly these `dictionaries`.
    /// - `result`: Destination buffer to append converted output into.
    ///
    /// # Notes
    /// - This function **appends** into `result`; it does not clear it first.
    /// - Callers that need a fresh string should create and preallocate `result` before calling.
    ///
    /// # Requirements
    /// - `union` must be built from the same set/content of `dictionaries` and rebuilt if they change.
    /// - Each [`DictMaxLen`] must have populated starter indexes
    ///   (for example, via [`DictMaxLen::build_from_pairs`] or `populate_starter_indexes`).
    ///
    /// # Performance notes
    /// - Union pruning avoids per-dictionary checks for impossible starters/lengths.
    /// - Longest-first, first-hit-wins often exits early on common phrases.
    /// - BMP starters use O(1) array lookups; astral starters use sparse maps.
    ///
    /// # Complexity
    /// Let *N* be the segment length and *D* the number of dictionaries.
    /// Typical complexity is `O(N · K · D)`, where `K ≤ 64` viable lengths per position after pruning
    /// and is often much smaller due to early exits.
    ///
    /// # Example (internal)
    /// ```ignore
    /// use crate::dictionary_lib::{DictMaxLen, StarterUnion};
    ///
    /// let d1 = DictMaxLen::build_from_pairs(vec![("你好".into(), "您好".into())]);
    /// let d2 = DictMaxLen::build_from_pairs(vec![("世界".into(), "世間".into())]);
    /// let dicts: [&DictMaxLen; 2] = [&d1, &d2];
    /// let union = StarterUnion::build(&dicts);
    ///
    /// let text_chars: Vec<char> = "你好世界".chars().collect();
    /// let mut out = String::with_capacity(text_chars.len() * 4);
    /// // opencc.convert_by_union_into(&text_chars, &dicts, 16, &union, &mut out);
    /// ```
    ///
    /// # Safety & invariants
    /// - Slices are only formed within `start_pos..start_pos + length` after bounds are verified.
    /// - `text_chars` is immutable and lives for the duration of the call; aliasing immutable slices is safe.
    /// - CAP (>= 64) semantics are enforced by [`for_each_len_dec`].
    #[inline(always)]
    fn convert_by_union_into(
        &self,
        text_chars: &[char],
        dictionaries: &[&DictMaxLen],
        max_word_length: usize,
        union: &StarterUnion,
        result: &mut String,
    ) {
        // The filter describes this converter's STPhrases slot. If a round
        // ever supplies a different first dictionary, keep the ungated path.
        if union.second_scalar.is_some()
            && dictionaries
                .first()
                .is_some_and(|dict| std::ptr::eq(*dict, &self.dictionary.st_phrases))
        {
            self.convert_by_union_filtered::<true>(
                text_chars,
                dictionaries,
                max_word_length,
                union,
                result,
            );
        } else {
            self.convert_by_union_filtered::<false>(
                text_chars,
                dictionaries,
                max_word_length,
                union,
                result,
            );
        }
    }

    fn convert_by_union_filtered<const FILTER: bool>(
        &self,
        text_chars: &[char],
        dictionaries: &[&DictMaxLen],
        max_word_length: usize,
        union: &StarterUnion,
        result: &mut String,
    ) {
        if text_chars.is_empty() {
            return;
        }

        let text_length = text_chars.len();
        if text_length == 1 && is_delimiter(text_chars[0]) {
            result.push(text_chars[0]);
            return;
        }

        // New: IDS
        if self.is_preserve_ids && ids::is_complete_ids(text_chars) {
            result.extend(text_chars.iter());
            return;
        }

        let is_multi_dicts = dictionaries.len() > 1;
        let mut start_pos = 0;
        let text_ptr = text_chars.as_ptr();

        while start_pos < text_length {
            let c0 = text_chars[start_pos];
            let u0 = c0 as u32;
            let rem = text_length - start_pos;
            let global_cap = max_word_length.min(rem);

            // Pull precomputed mask + cap.
            let (mask, cap_u8) = if u0 <= 0xFFFF {
                let idx = u0 as usize;
                // SAFETY: `StarterUnion` owns full BMP-sized dense tables, and
                // `idx` is bounded by the BMP check above.
                unsafe {
                    (
                        *union.bmp_mask.get_unchecked(idx),
                        *union.bmp_cap.get_unchecked(idx),
                    )
                }
            } else {
                (
                    *union.astral_mask.get(&c0).unwrap_or(&0),
                    *union.astral_cap.get(&c0).unwrap_or(&0),
                )
            };

            if mask == 0 || cap_u8 == 0 {
                result.push(c0);
                start_pos += 1;
                continue;
            }

            let cap_here = global_cap.min(cap_u8 as usize);
            let mut matched = false;
            let mut prefix_allowed = None;

            for_each_len_dec(mask, cap_here, |length| {
                let cap_bit = if length >= 64 { 63 } else { length - 1 };

                // Sentinel: no slice built yet for this length.
                let mut data_ptr: *const char = std::ptr::null();
                let mut data_len: usize = 0;

                for (_index, &dict) in dictionaries.iter().enumerate() {
                    if !dict.has_key_len(length) {
                        continue;
                    }

                    // Per-dictionary starter gate.
                    if is_multi_dicts && !dict.starter_allows_dict(c0, length, cap_bit) {
                        continue;
                    }

                    // Dispatch verified STPhrases is first. A pair verdict
                    // applies to every eligible length at this position.
                    if FILTER && _index == 0 && length > 1 {
                        let allowed = *prefix_allowed.get_or_insert_with(|| {
                            union
                                .second_scalar
                                .as_ref()
                                .unwrap()
                                .allows(c0, text_chars[start_pos + 1])
                        });
                        if !allowed {
                            continue;
                        }
                    }

                    // Build the slice once per length.
                    if data_ptr.is_null() {
                        debug_assert!(start_pos < text_length);
                        debug_assert!(length <= text_length - start_pos);
                        data_ptr = unsafe { text_ptr.add(start_pos) };
                        data_len = length;
                    }

                    let slice: &[char] = unsafe { std::slice::from_raw_parts(data_ptr, data_len) };

                    if let Some(val) = dict.map.get(slice) {
                        result.push_str(val);
                        start_pos += length;
                        matched = true;
                        return true;
                    }
                }

                false
            });

            if !matched {
                result.push(c0);
                start_pos += 1;
            }
        }
    }

    /// Converts text using the given dictionaries with **greedy maximum-match**,
    /// without relying on a precomputed [`StarterUnion`], and appends the result
    /// into an existing [`String`] buffer.
    ///
    /// # Algorithm
    ///
    /// - At each position, tries the longest possible slice (up to `max_word_length`).
    /// - Scans dictionaries in order; if a match is found, appends the mapped value
    ///   and advances by that length.
    /// - If no dictionary matches, appends the current character as-is and advances by 1.
    ///
    /// # Performance
    ///
    /// - Simpler but slower than [`convert_by_union_into`], since every length from
    ///   `max_word_length..=1` must be checked at runtime.
    /// - Useful when:
    ///   - Only single-character dictionaries are applied (e.g. `st`, `ts`);
    ///   - You don’t want to build a [`StarterUnion`] upfront;
    ///   - You want to reuse an output buffer and avoid an extra wrapper allocation.
    ///
    /// # Parameters
    /// - `text_chars`: Input text, pre-split into chars.
    /// - `dictionaries`: Slice of dictionary references ([`DictMaxLen`]).
    /// - `max_word_length`: Maximum phrase length across the dictionaries.
    /// - `result`: Destination buffer to append converted output into.
    ///
    /// # Notes
    ///
    /// - This function **appends** into `result`; it does not clear it first.
    /// - Callers that need a fresh output string should create and preallocate
    ///   the buffer before calling this method.
    ///
    /// # See also
    /// - [`convert_by_union_into`]: Optimized version that uses a [`StarterUnion`] mask/cap table.
    #[inline]
    fn convert_by_into(
        &self,
        text_chars: &[char],
        dictionaries: &[&DictMaxLen],
        max_word_length: usize,
        result: &mut String,
    ) {
        if text_chars.is_empty() {
            return;
        }

        let text_length = text_chars.len();
        if text_length == 1 && is_delimiter(text_chars[0]) {
            result.push(text_chars[0]);
            return;
        }

        let mut start_pos = 0;

        while start_pos < text_length {
            let max_length = max_word_length.min(text_length - start_pos);
            let mut best_match_length = 0usize;
            let mut best_match: &str = "";

            // Greedy: try longest length first.
            for length in (1..=max_length).rev() {
                let candidate = &text_chars[start_pos..start_pos + length];

                for dictionary in dictionaries {
                    if !dictionary.has_key_len(length) {
                        continue;
                    }
                    if let Some(value) = dictionary.map.get(candidate) {
                        best_match_length = length;
                        best_match = value;
                        break;
                    }
                }

                if best_match_length > 0 {
                    break;
                }
            }

            if best_match_length == 0 {
                // No dictionary hit: emit single char and move on.
                result.push(text_chars[start_pos]);
                start_pos += 1;
                continue;
            }

            result.push_str(best_match);
            start_pos += best_match_length;
        }
    }

    /// Returns whether parallel segment conversion is currently enabled.
    ///
    /// When parallel mode is enabled, the converter will use Rayon to process
    /// segmented text concurrently. This can improve performance on large inputs
    /// but may introduce overhead on small strings.
    ///
    /// # Returns
    /// `true` if parallel processing is enabled; `false` otherwise.
    ///
    /// # Example
    /// ```rust
    /// use opencc_fmmseg::OpenCC;
    /// let cc = OpenCC::new();
    /// assert_eq!(cc.get_parallel(), true);
    /// ```
    pub fn get_parallel(&self) -> bool {
        self.is_parallel
    }

    /// Sets whether to enable or disable parallel segment conversion.
    ///
    /// This controls whether Rayon parallel iterators will be used during
    /// segment replacement. Set this to `false` if you want to reduce CPU usage
    /// or avoid background threading (e.g., in UI applications).
    ///
    /// # Arguments
    /// * `is_parallel` - `true` to enable parallelism, `false` to disable it.
    ///
    /// # Example
    /// ```rust
    /// use opencc_fmmseg::OpenCC;
    /// let mut cc = OpenCC::new();
    /// cc.set_parallel(false);
    /// assert!(!cc.get_parallel());
    /// ```
    pub fn set_parallel(&mut self, is_parallel: bool) {
        self.is_parallel = is_parallel;
    }

    /// Returns whether Unicode Ideographic Description Sequences (IDS) are preserved
    /// during conversion.
    ///
    /// When enabled, complete IDS expressions such as `⿰氵漢` or `⿱⿰口口馬` are
    /// treated as protected units and are not converted internally.
    ///
    /// Default: `false`.
    ///
    /// # See also
    ///
    /// - [`set_preserve_ids`](Self::set_preserve_ids)
    pub fn get_preserve_ids(&self) -> bool {
        self.is_preserve_ids
    }

    /// Enables or disables preservation of Unicode Ideographic Description
    /// Sequences (IDS) during conversion.
    ///
    /// When enabled, complete IDS expressions are emitted unchanged instead of
    /// converting their component characters. Incomplete or malformed IDS
    /// expressions are still processed normally.
    ///
    /// Default: `false`.
    ///
    /// # Parameters
    ///
    /// - `value`:
    ///   - `true`: preserve complete IDS sequences.
    ///   - `false`: convert IDS component characters normally.
    ///
    /// # Examples
    ///
    /// ```rust
    /// use opencc_fmmseg::OpenCC;
    ///
    /// let mut cc = OpenCC::new();
    ///
    /// cc.set_preserve_ids(true);
    /// assert!(cc.get_preserve_ids());
    /// ```
    pub fn set_preserve_ids(&mut self, value: bool) {
        self.is_preserve_ids = value;
    }

    /// Applies a single dictionary round using the shared segment-replace engine.
    ///
    /// This is a small internal adapter that wires one round of dictionaries and
    /// its cached [`StarterUnion`] into [`DictRefs`], then executes the common
    /// `segment_replace_with_union` closure.
    #[inline]
    fn apply_dicts_1(&self, input: &str, round_1: &[&DictMaxLen], u1: Arc<StarterUnion>) -> String {
        Self::clear_last_error();
        DictRefs::new(round_1, u1).apply_segment_replace(input, |input, refs, max_len, union| {
            self.segment_replace_with_union(input, refs, max_len, union)
        })
    }

    /// Applies a two-round conversion pipeline with shared orchestration.
    ///
    /// The caller supplies both dictionary slices and their corresponding cached
    /// unions. This helper keeps the public conversion entrypoints compact while
    /// preserving the same round ordering and replacement logic.
    #[inline]
    fn apply_dicts_2(
        &self,
        input: &str,
        round_1: &[&DictMaxLen],
        u1: Arc<StarterUnion>,
        round_2: &[&DictMaxLen],
        u2: Arc<StarterUnion>,
    ) -> String {
        Self::clear_last_error();
        DictRefs::new(round_1, u1)
            .with_round_2(round_2, u2)
            .apply_segment_replace(input, |input, refs, max_len, union| {
                self.segment_replace_with_union(input, refs, max_len, union)
            })
    }

    /// Applies a three-round conversion pipeline with shared orchestration.
    #[allow(clippy::too_many_arguments)]
    #[inline]
    fn apply_dicts_3(
        &self,
        input: &str,
        round_1: &[&DictMaxLen],
        u1: Arc<StarterUnion>,
        round_2: &[&DictMaxLen],
        u2: Arc<StarterUnion>,
        round_3: &[&DictMaxLen],
        u3: Arc<StarterUnion>,
    ) -> String {
        Self::clear_last_error();

        DictRefs::new(round_1, u1)
            .with_round_2(round_2, u2)
            .with_round_3(round_3, u3)
            .apply_segment_replace(input, |input, refs, max_len, union| {
                self.segment_replace_with_union(input, refs, max_len, union)
            })
    }

    /// Applies a primary dictionary round followed by optional
    /// Simplified-to-Traditional punctuation normalization.
    #[inline]
    fn apply_dicts_1_with_st_punctuation(
        &self,
        input: &str,
        punctuation: bool,
        round_1: &[&DictMaxLen],
        u1: Arc<StarterUnion>,
    ) -> String {
        if punctuation {
            let round_2 = [&self.dictionary.st_punctuations];
            let u2 = self.dictionary.union_for(UnionKey::StPunctOnly);
            self.apply_dicts_2(input, round_1, u1, &round_2, u2)
        } else {
            self.apply_dicts_1(input, round_1, u1)
        }
    }

    /// Applies a shared S2T-style first round with optional punctuation maps.
    ///
    /// This helper selects either the 2-dictionary (`st_phrases`,
    /// `st_characters`) or 3-dictionary (`+ st_punctuations`) first-round stack
    /// array based on `punctuation`, then forwards to [`apply_dicts_2`].
    #[inline]
    fn apply_st_round_2(
        &self,
        input: &str,
        punctuation: bool,
        u1: Arc<StarterUnion>,
        round_2: &[&DictMaxLen],
        u2: Arc<StarterUnion>,
    ) -> String {
        if punctuation {
            let round_1 = [
                &self.dictionary.st_phrases,
                &self.dictionary.st_characters,
                &self.dictionary.st_punctuations,
            ];
            self.apply_dicts_2(input, &round_1, u1, round_2, u2)
        } else {
            let round_1 = [&self.dictionary.st_phrases, &self.dictionary.st_characters];
            self.apply_dicts_2(input, &round_1, u1, round_2, u2)
        }
    }

    /// Applies a shared T2S-style second round with optional punctuation maps.
    ///
    /// This helper selects either the 2-dictionary (`ts_phrases`,
    /// `ts_characters`) or 3-dictionary (`+ ts_punctuations`) second-round stack
    /// array based on `punctuation`, then forwards to [`apply_dicts_2`].
    #[inline]
    fn apply_ts_round_2(
        &self,
        input: &str,
        punctuation: bool,
        round_1: &[&DictMaxLen],
        u1: Arc<StarterUnion>,
        u2: Arc<StarterUnion>,
    ) -> String {
        if punctuation {
            let round_2 = [
                &self.dictionary.ts_phrases,
                &self.dictionary.ts_characters,
                &self.dictionary.ts_punctuations,
            ];
            self.apply_dicts_2(input, round_1, u1, &round_2, u2)
        } else {
            let round_2 = [&self.dictionary.ts_phrases, &self.dictionary.ts_characters];
            self.apply_dicts_2(input, round_1, u1, &round_2, u2)
        }
    }

    /// Applies a shared S2T-style first round with optional punctuation maps.
    ///
    /// This helper selects either the 2-dictionary (`st_phrases`,
    /// `st_characters`) or 3-dictionary (`+ st_punctuations`) first-round stack
    /// based on `punctuation`, then forwards to [`apply_dicts_3`].
    #[allow(clippy::too_many_arguments)]
    #[inline]
    fn apply_st_round_3(
        &self,
        input: &str,
        punctuation: bool,
        u1: Arc<StarterUnion>,
        round_2: &[&DictMaxLen],
        u2: Arc<StarterUnion>,
        round_3: &[&DictMaxLen],
        u3: Arc<StarterUnion>,
    ) -> String {
        if punctuation {
            let round_1 = [
                &self.dictionary.st_phrases,
                &self.dictionary.st_characters,
                &self.dictionary.st_punctuations,
            ];
            self.apply_dicts_3(input, &round_1, u1, round_2, u2, round_3, u3)
        } else {
            let round_1 = [&self.dictionary.st_phrases, &self.dictionary.st_characters];
            self.apply_dicts_3(input, &round_1, u1, round_2, u2, round_3, u3)
        }
    }

    /// Applies a shared T2S-style third round with optional punctuation maps.
    ///
    /// This helper selects either the 2-dictionary (`ts_phrases`,
    /// `ts_characters`) or 3-dictionary (`+ ts_punctuations`) third-round stack
    /// based on `punctuation`, then forwards to [`apply_dicts_3`].
    #[allow(clippy::too_many_arguments)]
    #[inline]
    fn apply_ts_round_3(
        &self,
        input: &str,
        punctuation: bool,
        round_1: &[&DictMaxLen],
        u1: Arc<StarterUnion>,
        round_2: &[&DictMaxLen],
        u2: Arc<StarterUnion>,
        u3: Arc<StarterUnion>,
    ) -> String {
        if punctuation {
            let round_3 = [
                &self.dictionary.ts_phrases,
                &self.dictionary.ts_characters,
                &self.dictionary.ts_punctuations,
            ];
            self.apply_dicts_3(input, round_1, u1, round_2, u2, &round_3, u3)
        } else {
            let round_3 = [&self.dictionary.ts_phrases, &self.dictionary.ts_characters];
            self.apply_dicts_3(input, round_1, u1, round_2, u2, &round_3, u3)
        }
    }

    /// Applies two conversion rounds followed by an optional punctuation round.
    ///
    /// When `punctuation` is enabled, `st_punctuations` is applied as a third
    /// round using the shared punctuation-only starter union. Otherwise, only
    /// the first two rounds are applied.
    #[inline]
    fn apply_st_punctuation_only_round_3(
        &self,
        input: &str,
        punctuation: bool,
        round_1: &[&DictMaxLen],
        u1: Arc<StarterUnion>,
        round_2: &[&DictMaxLen],
        u2: Arc<StarterUnion>,
    ) -> String {
        if punctuation {
            let round_3 = [&self.dictionary.st_punctuations];
            let u3 = self.dictionary.union_for(UnionKey::StPunctOnly);

            self.apply_dicts_3(input, round_1, u1, round_2, u2, &round_3, u3)
        } else {
            self.apply_dicts_2(input, round_1, u1, round_2, u2)
        }
    }

    /// Converts Simplified Chinese text to Traditional Chinese.
    ///
    /// This function performs dictionary-based segment replacement using two levels of dictionaries:
    /// - Phrase-level mappings (`st_phrases`)
    /// - Character-level mappings (`st_characters`)
    ///
    /// If `punctuation` is enabled, an additional punctuation-level dictionary (`st_punctuations`)
    /// is included in the conversion pipeline. The input is segmented based on configured delimiters,
    /// and each non-delimiter segment is processed using longest-match rules.
    ///
    /// This function is parallelized when the `is_parallel` flag is set (default is `true`),
    /// making it suitable for high-performance conversion of large inputs.
    ///
    /// # Arguments
    /// * `input` - A string slice containing Simplified Chinese text.
    /// * `punctuation` - Whether to convert punctuation symbols as well.
    ///
    /// # Returns
    /// A `String` containing the Traditional Chinese equivalent of the input.
    ///
    /// # Example
    /// ```rust
    /// use opencc_fmmseg::OpenCC;
    ///
    /// let cc = OpenCC::new();
    /// let result = cc.s2t("汉字转换测试", false);
    /// assert_eq!(result, "漢字轉換測試");
    /// ```
    pub fn s2t(&self, input: &str, punctuation: bool) -> String {
        let union = self
            .dictionary
            .union_for(UnionKey::S2T { punct: punctuation });

        if punctuation {
            let round_1 = [
                &self.dictionary.st_phrases,
                &self.dictionary.st_characters,
                &self.dictionary.st_punctuations,
            ];
            self.apply_dicts_1(input, &round_1, union)
        } else {
            let round_1 = [&self.dictionary.st_phrases, &self.dictionary.st_characters];
            self.apply_dicts_1(input, &round_1, union)
        }
    }

    /// Converts Traditional Chinese text to Simplified Chinese (T2S).
    ///
    /// This method performs dictionary-based segment replacement using:
    /// - Phrase-level mappings (`ts_phrases`)
    /// - Character-level mappings (`ts_characters`)
    ///
    /// If `punctuation` is `true`, an additional punctuation-level dictionary
    /// (`ts_punctuations`) is also applied. The input is first split by
    /// configured delimiters, then each non-delimiter segment is processed
    /// using a longest-match strategy over the configured dictionaries.
    ///
    /// As with [`OpenCC::s2t`], this uses the shared `DictRefs` and
    /// `StarterUnion` metadata and may run in parallel depending on the
    /// `OpenCC` configuration.
    ///
    /// # Arguments
    ///
    /// * `input` - Traditional Chinese text to convert.
    /// * `punctuation` - Whether to convert punctuation symbols in addition to
    ///   phrases and characters.
    ///
    /// # Returns
    ///
    /// Simplified Chinese text obtained after applying all mappings.
    pub fn t2s(&self, input: &str, punctuation: bool) -> String {
        let union = self
            .dictionary
            .union_for(UnionKey::T2S { punct: punctuation });

        if punctuation {
            let round_1 = [
                &self.dictionary.ts_phrases,
                &self.dictionary.ts_characters,
                &self.dictionary.ts_punctuations,
            ];
            self.apply_dicts_1(input, &round_1, union)
        } else {
            let round_1 = [&self.dictionary.ts_phrases, &self.dictionary.ts_characters];
            self.apply_dicts_1(input, &round_1, union)
        }
    }

    /// Converts Simplified Chinese text to Taiwanese Traditional (S → T → Tw).
    ///
    /// This method performs a **two-round** dictionary-based conversion:
    ///
    /// 1. **Round 1 (S2T core)**
    ///    Applies Simplified-to-Traditional mappings using:
    ///    - Phrase-level mappings (`st_phrases`)
    ///    - Character-level mappings (`st_characters`)
    ///    - Optionally punctuation-level mappings (`st_punctuations`) when
    ///      `punctuation` is `true`
    ///
    /// 2. **Round 2 (Taiwan-specific variants)**
    ///    Refines the Traditional output into Taiwanese-specific forms using:
    ///    - Taiwanese variant mappings (`tw_variants`)
    ///
    /// Internally this uses precomputed starter metadata from `union_for`
    /// (via `UnionKey::S2T` and `UnionKey::TwVariantsPair`) and runs over
    /// segmented input using longest-match replacement.
    ///
    /// # Arguments
    ///
    /// * `input` - Simplified Chinese text to convert.
    /// * `punctuation` - Whether to convert punctuation symbols in addition to
    ///   phrases and characters.
    ///
    /// # Returns
    ///
    /// Taiwanese Traditional Chinese text after applying both S2T and
    /// Taiwanese variant mappings.
    pub fn s2tw(&self, input: &str, punctuation: bool) -> String {
        let u1 = self
            .dictionary
            .union_for(UnionKey::S2T { punct: punctuation });
        let round_2 = [
            &self.dictionary.tw_variants_phrases,
            &self.dictionary.tw_variants,
        ];
        let u2 = self.dictionary.union_for(UnionKey::TwVariantsPair);

        self.apply_st_round_2(input, punctuation, u1, &round_2, u2)
    }

    /// Converts Taiwanese Traditional text to Simplified Chinese (Tw → T → S).
    ///
    /// This method performs a **two-round** dictionary-based conversion that
    /// reverses the `s2tw` pipeline:
    ///
    /// 1. **Round 1 (Taiwanese variant normalization)**
    ///    Maps Taiwanese-specific variants back to general Traditional using:
    ///    - Phrase-level reverse mappings (`tw_variants_rev_phrases`)
    ///    - Character-level reverse mappings (`tw_variants_rev`)
    ///
    /// 2. **Round 2 (T2S core)**
    ///    Converts the normalized Traditional text to Simplified Chinese using:
    ///    - Phrase-level mappings (`ts_phrases`)
    ///    - Character-level mappings (`ts_characters`)
    ///    - Optionally punctuation-level mappings (`ts_punctuations`) when
    ///      `punctuation` is `true`
    ///
    /// Starter metadata is obtained from `union_for` (via `UnionKey::TwRevPair`
    /// and `UnionKey::T2S`) and reused across segments for efficient longest-match replacement.
    ///
    /// # Arguments
    ///
    /// * `input` - Taiwanese Traditional Chinese text to convert.
    /// * `punctuation` - Whether to convert punctuation symbols in addition to
    ///   phrases and characters.
    ///
    /// # Returns
    ///
    /// Simplified Chinese text after normalizing Taiwanese variants and
    /// applying T2S mappings.
    pub fn tw2s(&self, input: &str, punctuation: bool) -> String {
        let u1 = self.dictionary.union_for(UnionKey::TwRevPair);
        let u2 = self
            .dictionary
            .union_for(UnionKey::T2S { punct: punctuation });

        self.apply_ts_round_2(
            input,
            punctuation,
            &[
                &self.dictionary.tw_variants_rev_phrases,
                &self.dictionary.tw_variants_rev,
            ],
            u1,
            u2,
        )
    }

    /// Converts Simplified Chinese text to Taiwanese Traditional with idioms (S → Tw).
    ///
    /// This method performs a **two-round** dictionary-based conversion:
    ///
    /// 1. **Round 1 (S2T core)**
    ///    Converts Simplified Chinese to Traditional Chinese.
    ///
    ///    Applies Simplified-to-Traditional mappings using:
    ///    - Phrase-level mappings (`st_phrases`)
    ///    - Character-level mappings (`st_characters`)
    ///    - Optionally punctuation-level mappings (`st_punctuations`) when
    ///      `punctuation` is `true`
    ///
    /// 2. **Round 2 (Taiwan phrase/variant normalization)**
    ///    Normalizes Traditional Chinese into Taiwan phrases and variants.
    ///
    ///    Adjusts the Traditional output into Taiwanese-style idioms, phrases,
    ///    and variants using:
    ///    - Taiwanese phrase mappings (`tw_phrases`)
    ///    - Taiwanese variant phrase mappings (`tw_variants_phrases`)
    ///    - Taiwanese variant mappings (`tw_variants`)
    ///
    /// Both rounds share precomputed starter metadata obtained via
    /// `union_for` (`UnionKey::S2T` and `UnionKey::TwTriple`) and run
    /// over segmented input with longest-match replacement for high throughput.
    ///
    /// # Arguments
    ///
    /// * `input` - Simplified Chinese text to convert.
    /// * `punctuation` - Whether to convert punctuation symbols alongside
    ///   phrases and characters.
    ///
    /// # Returns
    ///
    /// Taiwanese Traditional Chinese text with idioms and variants applied.
    pub fn s2twp(&self, input: &str, punctuation: bool) -> String {
        let u1 = self
            .dictionary
            .union_for(UnionKey::S2T { punct: punctuation });

        let round_2 = [
            &self.dictionary.tw_phrases,
            &self.dictionary.tw_variants_phrases,
            &self.dictionary.tw_variants,
        ];
        let u2 = self.dictionary.union_for(UnionKey::TwTriple);

        self.apply_st_round_2(input, punctuation, u1, &round_2, u2)
    }

    /// Converts Simplified Chinese text to Hong Kong Traditional with phrases (S → T → HKP).
    ///
    /// This mirrors [`OpenCC::s2twp`] with Hong Kong phrase and variant dictionaries:
    ///
    /// 1. **Round 1 (S2T core)** applies Simplified-to-Traditional mappings.
    /// 2. **Round 2 (Hong Kong phrases + variants)** applies:
    ///    - Hong Kong phrase mappings (`hk_phrases`)
    ///    - Hong Kong variant phrase mappings (`hk_variants_phrases`)
    ///    - Hong Kong variant mappings (`hk_variants`)
    pub fn s2hkp(&self, input: &str, punctuation: bool) -> String {
        let u1 = self
            .dictionary
            .union_for(UnionKey::S2T { punct: punctuation });

        let round_2 = [
            &self.dictionary.hk_phrases,
            &self.dictionary.hk_variants_phrases,
            &self.dictionary.hk_variants,
        ];
        let u2 = self.dictionary.union_for(UnionKey::HkTriple);

        self.apply_st_round_2(input, punctuation, u1, &round_2, u2)
    }

    /// Converts Taiwanese Traditional text with idioms to Simplified Chinese (Tw-phrases → T → S).
    ///
    /// This method reverses the `s2twp` pipeline using a **two-round** conversion:
    ///
    /// 1. **Round 1 (Taiwan-specific idiom and variant normalization)**
    ///    Normalizes Taiwanese-style idioms and variants back to general
    ///    Traditional forms using:
    ///    - Reverse Taiwanese idiom/phrase mappings (`tw_phrases_rev`)
    ///    - Reverse Taiwanese variant phrase mappings (`tw_variants_rev_phrases`)
    ///    - Reverse Taiwanese variant character mappings (`tw_variants_rev`)
    ///
    /// 2. **Round 2 (T2S core)**
    ///    Converts the normalized Traditional text to Simplified Chinese using:
    ///    - Phrase-level mappings (`ts_phrases`)
    ///    - Character-level mappings (`ts_characters`)
    ///    - Optionally punctuation-level mappings (`ts_punctuations`) when
    ///      `punctuation` is `true`
    ///
    /// Starter metadata is provided by `union_for` with
    /// `UnionKey::TwRevTriple` for the first round and
    /// `UnionKey::T2S` for the second round, enabling efficient
    /// longest-match replacement across segments.
    ///
    /// # Arguments
    ///
    /// * `input` - Taiwanese Traditional Chinese text (with idioms) to convert.
    /// * `punctuation` - Whether to convert punctuation symbols alongside
    ///   phrases and characters.
    ///
    /// # Returns
    ///
    /// Simplified Chinese text after normalizing Taiwanese idioms and
    /// applying T2S mappings.
    pub fn tw2sp(&self, input: &str, punctuation: bool) -> String {
        let round_1 = [
            &self.dictionary.tw_phrases_rev,
            &self.dictionary.tw_variants_rev_phrases,
            &self.dictionary.tw_variants_rev,
        ];
        let u1 = self.dictionary.union_for(UnionKey::TwRevTriple);
        let u2 = self
            .dictionary
            .union_for(UnionKey::T2S { punct: punctuation });

        self.apply_ts_round_2(input, punctuation, &round_1, u1, u2)
    }

    /// Converts Hong Kong Traditional text with phrases to Simplified Chinese (HKP → T → S).
    ///
    /// This mirrors [`OpenCC::tw2sp`] with Hong Kong reverse phrase and variant
    /// dictionaries:
    ///
    /// 1. **Round 1 (Hong Kong phrase + variant reverse)** applies:
    ///    - Hong Kong reverse phrase mappings (`hk_phrases_rev`)
    ///    - Hong Kong reverse variant phrase mappings (`hk_variants_rev_phrases`)
    ///    - Hong Kong reverse variant mappings (`hk_variants_rev`)
    /// 2. **Round 2 (T2S core)** applies Traditional-to-Simplified mappings.
    pub fn hk2sp(&self, input: &str, punctuation: bool) -> String {
        let round_1 = [
            &self.dictionary.hk_phrases_rev,
            &self.dictionary.hk_variants_rev_phrases,
            &self.dictionary.hk_variants_rev,
        ];
        let u1 = self.dictionary.union_for(UnionKey::HkRevTriple);
        let u2 = self
            .dictionary
            .union_for(UnionKey::T2S { punct: punctuation });

        self.apply_ts_round_2(input, punctuation, &round_1, u1, u2)
    }

    /// Converts Simplified Chinese text to Hong Kong Traditional (S → T → HK).
    ///
    /// This method performs a **two-round** dictionary-based conversion:
    ///
    /// 1. **Round 1 (S2T core)**
    ///    Applies Simplified-to-Traditional mappings using:
    ///    - Phrase-level mappings (`st_phrases`)
    ///    - Character-level mappings (`st_characters`)
    ///    - Optionally punctuation-level mappings (`st_punctuations`) when
    ///      `punctuation` is `true`
    ///
    /// 2. **Round 2 (Hong Kong-specific variants)**
    ///    Refines the Traditional output into Hong Kong–specific forms using:
    ///    - Hong Kong variant mappings (`hk_variants`)
    ///
    /// Both rounds reuse precomputed starter metadata obtained from `union_for`
    /// (`UnionKey::S2T` and `UnionKey::HkVariantsPair`) and operate on
    /// segmented input with longest-match replacement.
    ///
    /// # Arguments
    ///
    /// * `input` - Simplified Chinese text to convert.
    /// * `punctuation` - Whether to convert punctuation symbols in addition to
    ///   phrases and characters.
    ///
    /// # Returns
    ///
    /// Hong Kong Traditional Chinese text after applying S2T and HK variant
    /// mappings.
    pub fn s2hk(&self, input: &str, punctuation: bool) -> String {
        let u1 = self
            .dictionary
            .union_for(UnionKey::S2T { punct: punctuation });
        let round_2 = [
            &self.dictionary.hk_variants_phrases,
            &self.dictionary.hk_variants,
        ];
        let u2 = self.dictionary.union_for(UnionKey::HkVariantsPair);
        self.apply_st_round_2(input, punctuation, u1, &round_2, u2)
    }

    /// Converts Hong Kong Traditional text to Simplified Chinese (HK → T → S).
    ///
    /// This method reverses the `s2hk` pipeline using a **two-round**
    /// dictionary-based conversion:
    ///
    /// 1. **Round 1 (HK variant normalization)**
    ///    Normalizes Hong Kong–specific forms back to general Traditional using:
    ///    - Reverse HK variant phrase mappings (`hk_variants_rev_phrases`)
    ///    - Reverse HK variant character mappings (`hk_variants_rev`)
    ///
    /// 2. **Round 2 (T2S core)**
    ///    Converts the normalized Traditional text to Simplified Chinese using:
    ///    - Phrase-level mappings (`ts_phrases`)
    ///    - Character-level mappings (`ts_characters`)
    ///    - Optionally punctuation-level mappings (`ts_punctuations`) when
    ///      `punctuation` is `true`
    ///
    /// Starter metadata is provided via `union_for` using `UnionKey::HkRevPair`
    /// and `UnionKey::T2S`, enabling efficient longest-match replacement.
    ///
    /// # Arguments
    ///
    /// * `input` - Hong Kong Traditional Chinese text to convert.
    /// * `punctuation` - Whether to convert punctuation symbols in addition to
    ///   phrases and characters.
    ///
    /// # Returns
    ///
    /// Simplified Chinese text after normalizing HK variants and applying T2S
    /// mappings.
    pub fn hk2s(&self, input: &str, punctuation: bool) -> String {
        let round_1 = [
            &self.dictionary.hk_variants_rev_phrases,
            &self.dictionary.hk_variants_rev,
        ];
        let u1 = self.dictionary.union_for(UnionKey::HkRevPair);
        let u2 = self
            .dictionary
            .union_for(UnionKey::T2S { punct: punctuation });
        self.apply_ts_round_2(input, punctuation, &round_1, u1, u2)
    }

    /// Converts general Traditional Chinese text to Taiwanese Traditional variants (T → Tw).
    ///
    /// The primary dictionary-based conversion pass
    /// rewrites general Traditional forms into Taiwanese-specific variants
    /// using:
    ///
    /// - Taiwanese variant mappings (`tw_variants`)
    ///
    /// Starter metadata is obtained via `union_for(UnionKey::TwVariantsPair)`
    /// and applied over segmented input with longest-match replacement.
    ///
    /// # Arguments
    ///
    /// * `input` - Traditional Chinese text to convert into Taiwanese variants.
    /// * `punctuation` - Whether to convert Simplified-style quotation marks to
    ///   Traditional-style quotation marks after the variant conversion.
    ///
    /// # Returns
    ///
    /// Taiwanese Traditional Chinese text with character/word forms adjusted
    /// according to `tw_variants`.
    pub fn t2tw(&self, input: &str, punctuation: bool) -> String {
        let round_1 = [
            &self.dictionary.tw_variants_phrases,
            &self.dictionary.tw_variants,
        ];
        let u1 = self.dictionary.union_for(UnionKey::TwVariantsPair);
        self.apply_dicts_1_with_st_punctuation(input, punctuation, &round_1, u1)
    }

    /// Converts general Traditional Chinese text to idiomatic Taiwanese Traditional (T → TWP).
    ///
    /// The primary conversion pass performs longest-match replacement over the
    /// Taiwanese phrase (`tw_phrases`), variant phrase
    /// (`tw_variants_phrases`), and variant character (`tw_variants`)
    /// dictionaries. Starter metadata for all three dictionaries is shared
    /// through `union_for(UnionKey::TwTriple)`.
    ///
    /// # Arguments
    ///
    /// * `input` - Traditional Chinese text to convert into Taiwanese idiomatic
    ///   and variant forms.
    /// * `punctuation` - Whether to convert Simplified-style quotation marks to
    ///   Traditional-style quotation marks after the phrase/variant conversion.
    ///
    /// # Returns
    ///
    /// Taiwanese Traditional Chinese text with both idioms and variants applied.
    pub fn t2twp(&self, input: &str, punctuation: bool) -> String {
        let round_1 = [
            &self.dictionary.tw_phrases,
            &self.dictionary.tw_variants_phrases,
            &self.dictionary.tw_variants,
        ];
        let u1 = self.dictionary.union_for(UnionKey::TwTriple);
        self.apply_dicts_1_with_st_punctuation(input, punctuation, &round_1, u1)
    }

    /// Converts Taiwanese Traditional text to general Traditional (Tw → T).
    ///
    /// The primary dictionary-based normalization pass
    /// maps Taiwanese-specific variants back to general Traditional Chinese
    /// using:
    ///
    /// - Reverse Taiwanese variant phrase mappings (`tw_variants_rev_phrases`)
    /// - Reverse Taiwanese variant character mappings (`tw_variants_rev`)
    ///
    /// Starter metadata is obtained via `union_for(UnionKey::TwRevPair)` and
    /// applied over segmented input with longest-match replacement.
    ///
    /// # Arguments
    ///
    /// * `input` - Taiwanese Traditional Chinese text to normalize.
    /// * `punctuation` - Whether to convert Simplified-style quotation marks to
    ///   Traditional-style quotation marks after normalization.
    ///
    /// # Returns
    ///
    /// General Traditional Chinese text with Taiwanese variants normalized.
    pub fn tw2t(&self, input: &str, punctuation: bool) -> String {
        let round_1 = [
            &self.dictionary.tw_variants_rev_phrases,
            &self.dictionary.tw_variants_rev,
        ];
        let u1 = self.dictionary.union_for(UnionKey::TwRevPair);
        self.apply_dicts_1_with_st_punctuation(input, punctuation, &round_1, u1)
    }

    /// Converts idiomatic Taiwanese Traditional text to general Traditional (TWP → T).
    ///
    /// The primary conversion pass performs longest-match replacement over the
    /// reverse Taiwanese phrase (`tw_phrases_rev`), reverse variant phrase
    /// (`tw_variants_rev_phrases`), and reverse variant character
    /// (`tw_variants_rev`) dictionaries. Starter metadata for all three
    /// dictionaries is shared through `union_for(UnionKey::TwRevTriple)`.
    ///
    /// # Arguments
    ///
    /// * `input` - Taiwanese Traditional Chinese text (including idioms) to
    ///   normalize.
    /// * `punctuation` - Whether to convert Simplified-style quotation marks to
    ///   Traditional-style quotation marks after normalization.
    ///
    /// # Returns
    ///
    /// General Traditional Chinese text with both Taiwanese variants and
    /// idioms normalized.
    pub fn tw2tp(&self, input: &str, punctuation: bool) -> String {
        let round_1 = [
            &self.dictionary.tw_phrases_rev,
            &self.dictionary.tw_variants_rev_phrases,
            &self.dictionary.tw_variants_rev,
        ];
        let u1 = self.dictionary.union_for(UnionKey::TwRevTriple);
        self.apply_dicts_1_with_st_punctuation(input, punctuation, &round_1, u1)
    }

    /// Converts general Traditional Chinese text to Hong Kong Traditional variants (T → HK).
    ///
    /// The primary dictionary-based conversion pass
    /// rewrites general Traditional forms into Hong Kong–specific variants
    /// using:
    ///
    /// - Hong Kong variant mappings (`hk_variants`)
    ///
    /// Starter metadata is obtained via `union_for(UnionKey::HkVariantsPair)`
    /// and applied over segmented input with longest-match replacement.
    ///
    /// # Arguments
    ///
    /// * `input` - Traditional Chinese text to convert into Hong Kong variants.
    /// * `punctuation` - Whether to convert Simplified-style quotation marks to
    ///   Traditional-style quotation marks after the variant conversion.
    ///
    /// # Returns
    ///
    /// Hong Kong Traditional Chinese text with character/word forms adjusted
    /// according to `hk_variants`.
    pub fn t2hk(&self, input: &str, punctuation: bool) -> String {
        let round_1 = [
            &self.dictionary.hk_variants_phrases,
            &self.dictionary.hk_variants,
        ];
        let u1 = self.dictionary.union_for(UnionKey::HkVariantsPair);
        self.apply_dicts_1_with_st_punctuation(input, punctuation, &round_1, u1)
    }

    /// Converts general Traditional Chinese text to idiomatic Hong Kong Traditional (T → HKP).
    ///
    /// The primary conversion pass performs longest-match replacement over the Hong
    /// Kong phrase (`hk_phrases`), variant phrase (`hk_variants_phrases`), and
    /// variant character (`hk_variants`) dictionaries. Starter metadata for
    /// all three dictionaries is shared through
    /// `union_for(UnionKey::HkTriple)`.
    ///
    /// # Arguments
    ///
    /// * `input` - General Traditional Chinese text to convert into idiomatic
    ///   Hong Kong Traditional.
    /// * `punctuation` - Whether to convert Simplified-style quotation marks to
    ///   Traditional-style quotation marks after the phrase/variant conversion.
    ///
    /// # Returns
    ///
    /// Idiomatic Hong Kong Traditional text with phrase and variant mappings
    /// applied.
    pub fn t2hkp(&self, input: &str, punctuation: bool) -> String {
        let round_1 = [
            &self.dictionary.hk_phrases,
            &self.dictionary.hk_variants_phrases,
            &self.dictionary.hk_variants,
        ];
        let u1 = self.dictionary.union_for(UnionKey::HkTriple);
        self.apply_dicts_1_with_st_punctuation(input, punctuation, &round_1, u1)
    }
    /// Converts Hong Kong Traditional text to general Traditional (HK → T).
    ///
    /// The primary dictionary-based normalization pass
    /// maps Hong Kong–specific variants back to general Traditional Chinese
    /// using:
    ///
    /// - Reverse HK variant phrase mappings (`hk_variants_rev_phrases`)
    /// - Reverse HK variant character mappings (`hk_variants_rev`)
    ///
    /// Starter metadata is obtained via `union_for(UnionKey::HkRevPair)` and
    /// reused across segments for efficient longest-match replacement.
    ///
    /// # Arguments
    ///
    /// * `input` - Hong Kong Traditional Chinese text to normalize.
    /// * `punctuation` - Whether to convert Simplified-style quotation marks to
    ///   Traditional-style quotation marks after normalization.
    ///
    /// # Returns
    ///
    /// General Traditional Chinese text with Hong Kong variants normalized.
    pub fn hk2t(&self, input: &str, punctuation: bool) -> String {
        let round_1 = [
            &self.dictionary.hk_variants_rev_phrases,
            &self.dictionary.hk_variants_rev,
        ];
        let u1 = self.dictionary.union_for(UnionKey::HkRevPair);
        self.apply_dicts_1_with_st_punctuation(input, punctuation, &round_1, u1)
    }

    /// Converts idiomatic Hong Kong Traditional text to general Traditional (HKP → T).
    ///
    /// The primary conversion pass performs longest-match replacement over the
    /// reverse Hong Kong phrase (`hk_phrases_rev`), reverse variant phrase
    /// (`hk_variants_rev_phrases`), and reverse variant character
    /// (`hk_variants_rev`) dictionaries. Starter metadata for all three
    /// dictionaries is shared through `union_for(UnionKey::HkRevTriple)`.
    ///
    /// # Arguments
    ///
    /// * `input` - Idiomatic Hong Kong Traditional text to normalize.
    /// * `punctuation` - Whether to convert Simplified-style quotation marks to
    ///   Traditional-style quotation marks after normalization.
    ///
    /// # Returns
    ///
    /// General Traditional Chinese text with Hong Kong phrases and variants
    /// normalized.
    pub fn hk2tp(&self, input: &str, punctuation: bool) -> String {
        let round_1 = [
            &self.dictionary.hk_phrases_rev,
            &self.dictionary.hk_variants_rev_phrases,
            &self.dictionary.hk_variants_rev,
        ];
        let u1 = self.dictionary.union_for(UnionKey::HkRevTriple);
        self.apply_dicts_1_with_st_punctuation(input, punctuation, &round_1, u1)
    }
    /// Converts Japanese Kyūjitai (traditional kanji forms) to Shinjitai.
    ///
    /// The primary dictionary-based conversion pass
    /// rewrites Kyūjitai-style characters into their modern Shinjitai forms
    /// using:
    ///
    /// - Japanese Shinjitai reverse character mappings (`jps_characters_rev`)
    ///
    /// Starter metadata is obtained via `union_for(UnionKey::JpsCharactersRev)`
    /// and applied over segmented input with longest-match replacement.
    ///
    /// # Arguments
    ///
    /// * `input` - Text containing Kyūjitai-style characters to convert.
    /// * `punctuation` - Whether to convert Simplified-style quotation marks to
    ///   Traditional-style quotation marks after kanji conversion.
    ///
    /// # Returns
    ///
    /// Text where Kyūjitai characters have been replaced with their
    /// corresponding Shinjitai forms.
    pub fn t2jp(&self, input: &str, punctuation: bool) -> String {
        let round_1 = [&self.dictionary.jps_characters_rev];
        let u1 = self.dictionary.union_for(UnionKey::JpsCharactersRev);
        self.apply_dicts_1_with_st_punctuation(input, punctuation, &round_1, u1)
    }

    /// Converts Japanese Shinjitai to Kyūjitai (modern → traditional kanji forms).
    ///
    /// The primary dictionary-based conversion pass
    /// maps modern Shinjitai forms back to their Kyūjitai or Traditional
    /// Chinese equivalents using:
    ///
    /// - Japanese Shinjitai phrase mappings (`jps_phrases`)
    /// - Japanese Shinjitai character mappings (`jps_characters`)
    ///
    /// Starter metadata is obtained via `union_for(UnionKey::JpsPair)` and
    /// reused across segments for efficient longest-match replacement.
    ///
    /// # Arguments
    ///
    /// * `input` - Text containing Shinjitai characters to convert.
    /// * `punctuation` - Whether to convert Simplified-style quotation marks to
    ///   Traditional-style quotation marks after kanji conversion.
    ///
    /// # Returns
    ///
    /// Text where Shinjitai forms are converted back to Kyūjitai or their
    /// corresponding Traditional forms.
    pub fn jp2t(&self, input: &str, punctuation: bool) -> String {
        let round_1 = [
            &self.dictionary.jps_phrases,
            &self.dictionary.jps_characters,
        ];
        let u1 = self.dictionary.union_for(UnionKey::JpsPair);
        self.apply_dicts_1_with_st_punctuation(input, punctuation, &round_1, u1)
    }

    /// Converts Simplified Chinese to Small Seal Script.
    ///
    /// The conversion is performed in three sequential rounds:
    ///
    /// 1. Simplified → Traditional phrases and characters (`st_phrases`, `st_characters`).
    /// 2. Same-character variant bridging → regular-script transcriptions (`seal_variants`).
    /// 3. Regular-script transcriptions → Small Seal Script (`seal_characters_rev`).
    ///
    /// When `punctuation` is enabled, Simplified → Traditional punctuation
    /// mappings (`st_punctuations`) are included in the first round.
    ///
    /// Variant bridging preserves character identity; it does not perform historical
    /// 本字/假借 substitutions.
    pub fn s2seal(&self, input: &str, punctuation: bool) -> String {
        let u1 = self
            .dictionary
            .union_for(UnionKey::S2T { punct: punctuation });

        let round_2 = [&self.dictionary.seal_variants];
        let u2 = self.dictionary.union_for(UnionKey::SealVariantsOnly);

        let round_3 = [&self.dictionary.seal_characters_rev];
        let u3 = self.dictionary.union_for(UnionKey::SealCharactersRevOnly);

        self.apply_st_round_3(input, punctuation, u1, &round_2, u2, &round_3, u3)
    }

    /// Converts Traditional Chinese to Small Seal Script.
    ///
    /// The conversion is performed in two sequential rounds:
    ///
    /// 1. Same-character variant bridging → regular-script transcriptions (`seal_variants`).
    /// 2. Regular-script transcriptions → Small Seal Script (`seal_characters_rev`).
    ///
    /// When `punctuation` is enabled, Simplified → Traditional punctuation
    /// mappings are applied as a third round.
    ///
    /// Variant bridging preserves character identity; it does not perform historical
    /// 本字/假借 substitutions.
    pub fn t2seal(&self, input: &str, punctuation: bool) -> String {
        let round_1 = [&self.dictionary.seal_variants];
        let u1 = self.dictionary.union_for(UnionKey::SealVariantsOnly);

        let round_2 = [&self.dictionary.seal_characters_rev];
        let u2 = self.dictionary.union_for(UnionKey::SealCharactersRevOnly);

        self.apply_st_punctuation_only_round_3(input, punctuation, &round_1, u1, &round_2, u2)
    }

    /// Converts Small Seal Script to Simplified Chinese.
    ///
    /// The conversion is performed in three sequential rounds:
    ///
    /// 1. Small Seal Script → regular-script transcriptions (`seal_characters`).
    /// 2. Same-character variant bridging → standard Traditional forms (`seal_variants_rev`).
    /// 3. Traditional → Simplified phrases and characters (`ts_phrases`, `ts_characters`).
    ///
    /// When `punctuation` is enabled, Traditional → Simplified punctuation
    /// mappings (`ts_punctuations`) are included in the third round.
    pub fn seal2s(&self, input: &str, punctuation: bool) -> String {
        let round_1 = [&self.dictionary.seal_characters];
        let u1 = self.dictionary.union_for(UnionKey::SealCharactersOnly);

        let round_2 = [&self.dictionary.seal_variants_rev];
        let u2 = self.dictionary.union_for(UnionKey::SealVariantsRevOnly);

        let u3 = self
            .dictionary
            .union_for(UnionKey::T2S { punct: punctuation });

        self.apply_ts_round_3(input, punctuation, &round_1, u1, &round_2, u2, u3)
    }

    /// Converts Small Seal Script to Traditional Chinese.
    ///
    /// The conversion is performed in two sequential rounds:
    ///
    /// 1. Small Seal Script → regular-script transcriptions (`seal_characters`).
    /// 2. Same-character variant bridging → standard Traditional forms (`seal_variants_rev`).
    ///
    /// When `punctuation` is enabled, Simplified → Traditional punctuation
    /// mappings are applied as a third round.
    pub fn seal2t(&self, input: &str, punctuation: bool) -> String {
        let round_1 = [&self.dictionary.seal_characters];
        let u1 = self.dictionary.union_for(UnionKey::SealCharactersOnly);

        let round_2 = [&self.dictionary.seal_variants_rev];
        let u2 = self.dictionary.union_for(UnionKey::SealVariantsRevOnly);

        self.apply_st_punctuation_only_round_3(input, punctuation, &round_1, u1, &round_2, u2)
    }

    /// Converts Chinese text using a configuration name (`&str`, case-insensitive).
    ///
    /// Accepts OpenCC-style config names such as `"s2t"` or `"t2s"`.
    /// Matching is ASCII case-insensitive. Leading or trailing whitespace makes
    /// the name invalid. Use [`Self::convert_with_config`] with a typed configuration.
    ///
    /// # Arguments
    ///
    /// * `input` - UTF-8 text to convert.
    /// * `config` - Configuration name (case-insensitive), e.g. `"s2t"`.
    /// * `punctuation` - Whether to apply punctuation conversion.
    ///
    /// # Returns
    ///
    /// Returns the converted text. If `config` is invalid, it returns the string
    /// `"Invalid config: {config}"` and stores the same message in the process-wide
    /// [last-error slot](Self::get_last_error). Use [`OpenccConfig::parse`] first
    /// to handle an invalid name separately from converted text.
    ///
    /// # Example
    ///
    /// ```rust
    /// use opencc_fmmseg::OpenCC;
    ///
    /// let converter = OpenCC::new();
    /// let simplified = "汉字转换测试";
    /// let traditional = converter.convert(simplified, "s2t", false);
    /// assert_eq!(traditional, "漢字轉換測試");
    /// ```
    pub fn convert(&self, input: &str, config: &str, punctuation: bool) -> String {
        match OpenccConfig::try_from(config) {
            Ok(cfg) => self.convert_with_config(input, cfg, punctuation),
            Err(_) => {
                Self::set_last_error(&format!("Invalid config: {}", config));
                format!("Invalid config: {}", config)
            }
        }
    }

    /// Converts Chinese text using a strongly-typed [`OpenccConfig`].
    ///
    /// This method avoids string parsing and is the recommended API for Rust callers.
    /// It also maps cleanly to the C FFI numeric config (`opencc_config_t`).
    ///
    /// # Arguments
    ///
    /// * `input` - UTF-8 text to convert.
    /// * `config_id` - Conversion configuration.
    /// * `punctuation` - Whether to apply punctuation conversion for the
    ///   selected output style.
    ///
    /// # Example
    ///
    /// ```rust
    /// use opencc_fmmseg::{OpenccConfig, OpenCC};
    ///
    /// let converter = OpenCC::new();
    /// let out = converter.convert_with_config("汉字转换测试", OpenccConfig::S2t, false);
    /// assert_eq!(out, "漢字轉換測試");
    /// ```
    pub fn convert_with_config(
        &self,
        input: &str,
        config_id: OpenccConfig,
        punctuation: bool,
    ) -> String {
        match config_id {
            OpenccConfig::S2t => self.s2t(input, punctuation),
            OpenccConfig::S2tw => self.s2tw(input, punctuation),
            OpenccConfig::S2twp => self.s2twp(input, punctuation),
            OpenccConfig::S2hk => self.s2hk(input, punctuation),
            OpenccConfig::S2hkp => self.s2hkp(input, punctuation),
            OpenccConfig::T2s => self.t2s(input, punctuation),
            OpenccConfig::T2tw => self.t2tw(input, punctuation),
            OpenccConfig::T2twp => self.t2twp(input, punctuation),
            OpenccConfig::T2hk => self.t2hk(input, punctuation),
            OpenccConfig::T2hkp => self.t2hkp(input, punctuation),
            OpenccConfig::Tw2s => self.tw2s(input, punctuation),
            OpenccConfig::Tw2sp => self.tw2sp(input, punctuation),
            OpenccConfig::Tw2t => self.tw2t(input, punctuation),
            OpenccConfig::Tw2tp => self.tw2tp(input, punctuation),
            OpenccConfig::Hk2s => self.hk2s(input, punctuation),
            OpenccConfig::Hk2sp => self.hk2sp(input, punctuation),
            OpenccConfig::Hk2t => self.hk2t(input, punctuation),
            OpenccConfig::Hk2tp => self.hk2tp(input, punctuation),
            OpenccConfig::Jp2t => self.jp2t(input, punctuation),
            OpenccConfig::T2jp => self.t2jp(input, punctuation),
            OpenccConfig::S2seal => self.s2seal(input, punctuation),
            OpenccConfig::T2seal => self.t2seal(input, punctuation),
            OpenccConfig::Seal2s => self.seal2s(input, punctuation),
            OpenccConfig::Seal2t => self.seal2t(input, punctuation),
        }
    }

    /// Helper: Converts text using a single-character dictionary and returns a new [`String`].
    ///
    /// This is a thin wrapper around [`convert_by_into`] specialized for
    /// character-level (max length = 1) dictionary application.
    ///
    /// # Behavior
    /// - Processes the input one character at a time.
    /// - For each character, applies the dictionary mapping if present.
    /// - Falls back to the original character if no mapping exists.
    ///
    /// # Performance
    /// - Single-pass, no phrase matching.
    /// - Minimal overhead compared to full FMM conversion.
    /// - Pre-allocates output buffer (`len * 4`) to avoid reallocations.
    ///
    /// # Arguments
    /// - `input`: Input text.
    /// - `dict`: Single-character dictionary ([`DictMaxLen`]).
    ///
    /// # Returns
    /// A newly allocated [`String`] containing the converted text.
    ///
    /// # See also
    /// - [`convert_by_into`]: General FMM-based conversion with phrase support.
    #[inline]
    fn convert_single_char_dict(&self, input: &str, dict: &DictMaxLen) -> String {
        let dict_refs = [dict];
        let chars: Vec<char> = input.chars().collect();
        let mut result = String::with_capacity(chars.len() * 4);
        self.convert_by_into(&chars, &dict_refs, 1, &mut result);
        result
    }

    /// Internal: Fast character-level Simplified → Traditional conversion.
    ///
    /// Applies only the `st_characters` dictionary, mapping each character
    /// independently to its Traditional form if available.
    ///
    /// # Behavior
    /// - Character-by-character conversion (no phrase matching).
    /// - Unmapped characters are preserved as-is.
    ///
    /// # Performance
    /// - Single-pass, low overhead.
    /// - Suitable for fast checks (e.g., `zho_check()`).
    ///
    /// # Arguments
    /// - `input`: Simplified Chinese input string.
    ///
    /// # Returns
    /// A [`String`] with characters converted using `st_characters`.
    ///
    /// # Notes
    /// - Bypasses phrase-level and punctuation dictionaries.
    /// - Internally uses [`convert_single_char_dict`].
    #[inline]
    fn st(&self, input: &str) -> String {
        self.convert_single_char_dict(input, &self.dictionary.st_characters)
    }

    /// Internal: Fast character-level Traditional → Simplified conversion.
    ///
    /// Applies only the `ts_characters` dictionary, mapping each character
    /// independently to its Simplified form if available.
    ///
    /// # Behavior
    /// - Character-by-character conversion (no phrase matching).
    /// - Unmapped characters are preserved as-is.
    ///
    /// # Performance
    /// - Single-pass, low overhead.
    /// - Suitable for script detection or lightweight filtering.
    ///
    /// # Arguments
    /// - `input`: Traditional Chinese input string.
    ///
    /// # Returns
    /// A [`String`] with characters converted using `ts_characters`.
    ///
    /// # Notes
    /// - This is a minimal-pass conversion (no phrases or punctuation handling).
    /// - Internally uses [`convert_single_char_dict`].
    #[inline]
    fn ts(&self, input: &str) -> String {
        self.convert_single_char_dict(input, &self.dictionary.ts_characters)
    }

    /// Detects the likely Chinese script type of the input text.
    ///
    /// Samples up to the first 1,000 UTF-8 bytes, filters common ASCII
    /// characters and selected symbols, then tests up to 200 bytes of the
    /// filtered sample against the character dictionaries. Both limits respect
    /// UTF-8 character boundaries.
    ///
    /// - `1` if Traditional-to-Simplified character conversion changes the sample.
    /// - `2` if only Simplified-to-Traditional character conversion changes it.
    /// - `0` if neither conversion changes it, including empty input.
    ///
    /// Mixed-script samples can return `1` because the Traditional check runs first.
    ///
    /// # Examples
    /// ```rust
    /// use opencc_fmmseg::OpenCC;
    /// let cc = OpenCC::new();
    /// assert_eq!(cc.zho_check("漢字"), 1); // Traditional
    /// assert_eq!(cc.zho_check("汉字"), 2); // Simplified
    /// assert_eq!(cc.zho_check("hello"), 0); // Neither
    /// ```
    pub fn zho_check(&self, input: &str) -> i32 {
        if input.is_empty() {
            return 0;
        }

        // Pick the smaller of (1000, input length).
        let check_len = find_max_utf8_length(input, 1000);

        let stripped = strip_regex().replace_all(&input[..check_len], "");
        let max_bytes = find_max_utf8_length(&stripped, 200);
        let strip_text = &stripped[..max_bytes];

        if strip_text != self.ts(strip_text) {
            1
        } else if strip_text != self.st(strip_text) {
            2
        } else {
            0
        }
    }

    /// Normalizes CJK Compatibility Ideographs with the built-in Unicode table.
    ///
    /// It performs an optional Unicode compatibility normalization pre-pass and
    /// does not change
    /// this [`OpenCC`] instance, the selected OpenCC config, conversion
    /// dictionaries, segmentation behavior, script detection, or punctuation
    /// conversion.
    ///
    /// Use this before [`OpenCC::convert`] or [`OpenCC::convert_with_config`]
    /// when input may contain CJK Compatibility Ideographs such as `金` and you
    /// want upstream OpenCC-compatible behavior. Unmapped compatibility
    /// ideographs remain unchanged.
    ///
    /// DeTofu is the opposite side of the pipeline: compatibility ideograph
    /// normalization is a pre-processing step, while [`OpenCC::detofu`] is an
    /// optional post-processing display fallback.
    ///
    /// # Examples
    ///
    /// ```rust
    /// use opencc_fmmseg::OpenCC;
    ///
    /// let cc = OpenCC::new();
    /// assert_eq!(cc.normalize_compat("金庸"), "金庸");
    /// ```
    ///
    /// Normalize, convert, then optionally apply DeTofu for display fallback:
    ///
    /// ```rust
    /// use opencc_fmmseg::{DetofuLevel, OpenCC};
    ///
    /// let cc = OpenCC::new();
    /// let normalized = cc.normalize_compat("金庸小說");
    /// let converted = cc.convert(&normalized, "s2t", false);
    /// let display = cc.detofu(&converted, DetofuLevel::ExtB);
    ///
    /// assert_eq!(display, "金庸小說");
    /// ```
    pub fn normalize_compat(&self, text: &str) -> String {
        compat_ideographs::normalize_compat_ideographs(text)
    }

    /// Like [`Self::normalize_compat`], returning [`Cow::Borrowed`] when
    /// `text` is unchanged and [`Cow::Owned`] when a character changes.
    ///
    /// The result's lifetime is tied to `text`.
    pub fn normalize_compat_cow<'a>(&self, text: &'a str) -> Cow<'a, str> {
        compat_ideographs::CompatIdeographs::builtin().normalize_cow(text)
    }

    /// Applies the full built-in compatibility normalization pre-pass.
    ///
    /// This combines the standard CJK Compatibility Ideograph mappings with the
    /// curated mappings from `data/Unicode_Compatibility.txt`.
    ///
    /// It is the extended form of [`OpenCC::normalize_compat`]. In addition to
    /// Unicode CJK Compatibility Ideographs, it normalizes selected Unicode
    /// radicals, glyph variants, punctuation forms, and known text-extraction
    /// artifacts used by this crate's curated compatibility table.
    ///
    /// This operation is independent of OpenCC conversion. It does not change this
    /// [`OpenCC`] instance, the selected config, dictionaries, segmentation,
    /// script detection, IDS handling, or punctuation conversion.
    ///
    /// Every curated mapping is one Unicode scalar value to one Unicode scalar
    /// value. Unmapped characters are preserved unchanged.
    ///
    /// Use this as a pre-processing step before [`OpenCC::convert`] or
    /// [`OpenCC::convert_with_config`] when input may contain broader Unicode or
    /// extracted-text compatibility forms, such as text produced by PDF or
    /// document extraction.
    ///
    /// # Examples
    ///
    /// ```rust
    /// use opencc_fmmseg::OpenCC;
    ///
    /// let cc = OpenCC::new();
    ///
    /// // Includes ordinary CJK Compatibility Ideograph normalization.
    /// assert_eq!(cc.normalize_compat_extended("金庸"), "金庸");
    /// ```
    ///
    /// The extended table is applied together with the built-in compatibility
    /// ideograph table:
    ///
    /// ```rust
    /// use opencc_fmmseg::OpenCC;
    ///
    /// let cc = OpenCC::new();
    /// let normalized = cc.normalize_compat_extended("金庸聼");
    ///
    /// assert_eq!(normalized, "金庸聽");
    /// ```
    ///
    /// A typical processing pipeline is compatibility normalization first,
    /// OpenCC conversion second, and optional DeTofu display fallback last:
    ///
    /// ```rust
    /// use opencc_fmmseg::{DetofuLevel, OpenCC};
    ///
    /// let cc = OpenCC::new();
    /// let normalized = cc.normalize_compat_extended("金庸小說");
    /// let converted = cc.convert(&normalized, "s2t", false);
    /// let display = cc.detofu(&converted, DetofuLevel::ExtB);
    ///
    /// assert_eq!(display, "金庸小說");
    /// ```
    pub fn normalize_compat_extended(&self, text: &str) -> String {
        crate::unicode_compat::normalize_unicode_compat_all(text)
    }

    /// Like [`Self::normalize_compat_extended`], returning [`Cow::Borrowed`]
    /// when `text` is unchanged and [`Cow::Owned`] when a character changes.
    ///
    /// CJK Compatibility Ideograph mappings take precedence over the curated
    /// table. Each input character is mapped at most once.
    pub fn normalize_compat_extended_cow<'a>(&self, text: &'a str) -> Cow<'a, str> {
        crate::unicode_compat::UnicodeCompat::builtin().normalize_all_cow(text)
    }

    /// Normalizes text using only the curated Unicode compatibility table.
    ///
    /// This applies mappings from `data/Unicode_Compatibility.txt` without
    /// applying the built-in CJK Compatibility Ideograph table used by
    /// [`OpenCC::normalize_compat`].
    ///
    /// This lower-level helper is useful when callers specifically want the
    /// crate's curated Unicode normalization rules without also normalizing
    /// characters from the CJK Compatibility Ideographs blocks.
    ///
    /// The mapping table contains only one-Unicode-scalar-to-one-Unicode-scalar
    /// replacements. Unmapped characters are copied unchanged, and this method
    /// does not modify this [`OpenCC`] instance or participate in OpenCC
    /// dictionary conversion.
    ///
    /// Most applications that want the complete compatibility pre-processing
    /// behavior should prefer [`OpenCC::normalize_compat_extended`].
    ///
    /// # Examples
    ///
    /// ```rust
    /// use opencc_fmmseg::OpenCC;
    ///
    /// let cc = OpenCC::new();
    ///
    /// assert_eq!(cc.normalize_unicode_compat("聼"), "聽");
    /// ```
    ///
    /// Unlike [`OpenCC::normalize_compat_extended`], this method does not apply
    /// the CJK Compatibility Ideograph table:
    ///
    /// ```rust
    /// use opencc_fmmseg::OpenCC;
    ///
    /// let cc = OpenCC::new();
    ///
    /// assert_eq!(cc.normalize_unicode_compat("金"), "金");
    /// assert_eq!(cc.normalize_compat_extended("金"), "金");
    /// ```
    pub fn normalize_unicode_compat(&self, text: &str) -> String {
        crate::unicode_compat::normalize_unicode_compat(text)
    }

    /// Applies the curated table from [`Self::normalize_unicode_compat`],
    /// returning [`Cow::Borrowed`] when `text` is unchanged and
    /// [`Cow::Owned`] when a character changes.
    pub fn normalize_unicode_compat_cow<'a>(&self, text: &'a str) -> Cow<'a, str> {
        crate::unicode_compat::UnicodeCompat::builtin().normalize_cow(text)
    }

    /// Converts non-BMP CJK extension characters to display-safe fallbacks.
    ///
    /// This applies the shared built-in DeTofu fallback table. It is intended
    /// for environments with incomplete rare-character font coverage, such as
    /// some systems, browsers, e-book readers, document viewers, or mobile
    /// platforms where non-BMP CJK extension characters may render as tofu boxes
    /// (□) or missing-glyph placeholders.
    ///
    /// DeTofu is a display compatibility pass. It does not modify OpenCC
    /// conversion dictionaries, phrase matching, regional variant selection,
    /// script detection, or punctuation conversion.
    ///
    /// For converted text, apply DeTofu after [`OpenCC::convert`] or
    /// [`OpenCC::convert_with_config`].
    ///
    /// The `level` parameter controls which CJK Extension blocks are replaced:
    ///
    /// - `ExtB` → ExtB and above
    /// - `ExtC` → ExtC and above
    /// - `ExtD` → ExtD and above
    /// - ...
    /// - `ExtI` → ExtI only
    ///
    /// # Examples
    ///
    /// Convert text normally:
    ///
    /// ```rust
    /// use opencc_fmmseg::OpenCC;
    ///
    /// let cc = OpenCC::new();
    ///
    /// let converted = cc.convert(
    ///     "儼驂騑於上路，訪風景於崇阿",
    ///     "t2s",
    ///     false,
    /// );
    ///
    /// assert_eq!(converted, "俨骖𬴂于上路，访风景于崇阿");
    /// ```
    ///
    /// Apply DeTofu directly when text already contains rare extension
    /// characters:
    ///
    /// ```rust
    /// use opencc_fmmseg::{DetofuLevel, OpenCC};
    ///
    /// let cc = OpenCC::new();
    /// let safe = cc.detofu("骖𬴂", DetofuLevel::ExtB);
    ///
    /// assert_eq!(safe, "骖騑");
    /// ```
    ///
    /// Combine OpenCC conversion and DeTofu for tofu-safe display output:
    ///
    /// ```rust
    /// use opencc_fmmseg::{DetofuLevel, OpenCC};
    ///
    /// let cc = OpenCC::new();
    ///
    /// let converted = cc.convert(
    ///     "儼驂騑於上路，訪風景於崇阿",
    ///     "t2s",
    ///     false,
    /// );
    ///
    /// let safe = cc.detofu(&converted, DetofuLevel::ExtB);
    ///
    /// assert_eq!(safe, "俨骖騑于上路，访风景于崇阿");
    /// ```
    pub fn detofu(&self, text: &str, level: DetofuLevel) -> String {
        detofu::detofu(text, level)
    }

    /// Applies the built-in fallbacks from [`Self::detofu`], returning
    /// [`Cow::Borrowed`] when `text` is unchanged and [`Cow::Owned`] when
    /// an eligible mapping changes it.
    pub fn detofu_cow<'a>(&self, text: &'a str, level: DetofuLevel) -> Cow<'a, str> {
        detofu::detofu_cow(text, level)
    }

    /// Converts built-in non-BMP CJK extension characters into
    /// display-compatible fallback characters and appends the result to
    /// `output`.
    ///
    /// This is the allocation-reuse counterpart of [`OpenCC::detofu`].
    /// The built-in DeTofu table is initialized once and shared across calls.
    ///
    /// The function appends to `output`; it does not clear existing contents.
    /// Call [`String::clear`] first when reusing a buffer for an independent
    /// result.
    ///
    /// DeTofu is independent of this `OpenCC` instance's conversion
    /// dictionaries. The method is provided as a convenient high-level entry
    /// point for callers that already use `OpenCC`.
    ///
    /// # Examples
    ///
    /// ```rust
    /// use opencc_fmmseg::{DetofuLevel, OpenCC};
    ///
    /// let cc = OpenCC::new();
    /// let mut output = String::new();
    ///
    /// cc.detofu_into("骖𬴂", DetofuLevel::ExtB, &mut output);
    ///
    /// assert_eq!(output, "骖騑");
    /// ```
    pub fn detofu_into(&self, input: &str, level: DetofuLevel, output: &mut String) {
        detofu::detofu_into(input, level, output);
    }

    /// Converts non-BMP CJK extension characters using the built-in DeTofu
    /// mappings plus a user-supplied fallback file.
    ///
    /// Custom mappings are merged with the built-in table. If the same tofu-risk
    /// character exists in both sources, the custom file takes precedence.
    ///
    /// The file format is UTF-8 text with one mapping per line:
    ///
    /// ```text
    /// 𣭲    氄    B
    /// ```
    ///
    /// Format:
    ///
    /// ```text
    /// tofu_char<TAB>fallback_char<TAB>extension
    /// ```
    ///
    /// The extension column accepts either the compact form (`B`–`I`) or the
    /// legacy form (`ExtB`–`ExtI`).
    ///
    /// Lines beginning with `#` and blank lines are ignored.
    ///
    /// # Example
    ///
    /// ```rust,no_run
    /// use opencc_fmmseg::{DetofuLevel, OpenCC};
    ///
    /// let cc = OpenCC::new();
    ///
    /// let safe = cc.detofu_with_custom_file(
    ///     "𣭲毛",
    ///     DetofuLevel::ExtB,
    ///     "custom_tofu.txt",
    /// )?;
    ///
    /// assert_eq!(safe, "氄毛");
    ///
    /// # Ok::<(), std::io::Error>(())
    /// ```
    pub fn detofu_with_custom_file<P: AsRef<Path>>(
        &self,
        input: &str,
        level: DetofuLevel,
        path: P,
    ) -> std::io::Result<String> {
        let map = DetofuMap::builtin(level).with_custom_file(path)?;
        Ok(map.detofu(input))
    }

    /// Converts non-BMP CJK extension characters using the built-in DeTofu
    /// mappings plus user-supplied fallback pairs.
    ///
    /// Custom pairs are merged with the built-in table. If the same tofu-risk
    /// character exists in both sources, the custom pair takes precedence.
    ///
    /// Unlike custom fallback files, direct pairs do not carry an extension column,
    /// so they are always added to the selected map.
    ///
    /// # Example
    ///
    /// ```rust
    /// use opencc_fmmseg::{DetofuLevel, OpenCC};
    ///
    /// let cc = OpenCC::new();
    ///
    /// let safe = cc.detofu_with_custom_pairs(
    ///     "𣭲毛",
    ///     DetofuLevel::ExtB,
    ///     &[('𣭲', '氄')],
    /// );
    ///
    /// assert_eq!(safe, "氄毛");
    /// ```
    pub fn detofu_with_custom_pairs(
        &self,
        input: &str,
        level: DetofuLevel,
        pairs: &[(char, char)],
    ) -> String {
        DetofuMap::builtin(level)
            .with_custom_pairs(pairs)
            .detofu(input)
    }

    /// Converts a subset of Chinese quotation punctuation between Simplified
    /// and Traditional forms.
    ///
    /// This helper performs a simple regex-based replacement of four quote
    /// characters:
    ///
    /// - `“”‘’` (Simplified-style quotes)
    /// - `「」『』` (Traditional-style quotes)
    ///
    /// If `config` begins with `'s'`, the function converts Simplified quotes
    /// to Traditional forms. Otherwise, it performs the reverse mapping.
    ///
    /// This function is retained only for backward compatibility and is not
    /// used by the main OpenCC conversion pipeline, which relies on dictionary-based punctuation mappings instead.
    ///
    /// # Deprecated
    ///
    /// This punctuation converter is deprecated and should not be used in new
    /// code. It exists only to silence missing-docs warnings for legacy
    /// compatibility.
    #[allow(dead_code)]
    fn convert_punctuation(text: &str, config: &str) -> String {
        let mut s2t_punctuation_chars: FxHashMap<&str, &str> = FxHashMap::default();
        s2t_punctuation_chars.insert("“", "「");
        s2t_punctuation_chars.insert("”", "」");
        s2t_punctuation_chars.insert("‘", "『");
        s2t_punctuation_chars.insert("’", "』");

        let t2s_punctuation_chars: FxHashMap<&str, &str> = s2t_punctuation_chars
            .iter()
            .map(|(&k, &v)| (v, k))
            .collect();

        let mapping = if config.starts_with('s') {
            &s2t_punctuation_chars
        } else {
            &t2s_punctuation_chars
        };

        let pattern = mapping
            .keys()
            .map(|k| regex::escape(k))
            .collect::<Vec<_>>()
            .join("|");

        let regex = Regex::new(&pattern).unwrap();

        regex
            .replace_all(text, |caps: &regex::Captures| {
                mapping[caps.get(0).unwrap().as_str()]
            })
            .into_owned()
    }

    // Records an error message as the most recent OpenCC runtime error.
    // Passing an empty string clears the current error state. The C API has
    // independent thread-local error storage.
    pub(crate) fn set_last_error(err_msg: &str) {
        let mut last_error = last_error_slot().lock().unwrap();

        if err_msg.is_empty() {
            *last_error = None;
        } else {
            *last_error = Some(err_msg.to_string());
        }
    }

    /// Retrieves the most recently recorded error message, if any.
    ///
    /// This reports the process-wide `OpenCC` error state. It can be used after
    /// calling [`Self::convert`] or an `OpenCC` dictionary-loading constructor to
    /// inspect non-fatal failures, such as falling back to an empty dictionary.
    /// Successful conversions clear this state. The C API maintains independent,
    /// thread-local error storage and exposes it through `opencc_last_error()`.
    ///
    /// # Returns
    /// An `Option<String>` containing the error message, or `None` if no error was recorded.
    ///
    /// # Example
    /// ```rust
    /// use opencc_fmmseg::OpenCC;
    /// if let Some(err) = OpenCC::get_last_error() {
    ///     eprintln!("⚠️ OpenCC warning: {err}");
    /// }
    /// ```
    pub fn get_last_error() -> Option<String> {
        let last_error = last_error_slot().lock().unwrap();
        last_error.clone()
    }

    /// Clears the most recently recorded OpenCC runtime error.
    ///
    /// This function resets the process-wide `OpenCC` error state.
    /// After calling this, [`get_last_error`](Self::get_last_error) will return `None`
    /// until a new error is recorded.
    ///
    /// This does not affect the C API's independent thread-local error state.
    ///
    /// ## Typical use cases
    ///
    /// - Resetting the error state after displaying an error to the user.
    /// - Ensuring a clean error state before starting a new conversion batch.
    /// - Avoiding stale error messages in long-running or interactive applications.
    ///
    /// ## Example
    ///
    /// ```rust
    /// use opencc_fmmseg::OpenCC;
    ///
    /// let converter = OpenCC::new();
    /// let result = converter.convert("汉字", "invalid", false);
    /// assert_eq!(result, "Invalid config: invalid");
    /// assert!(OpenCC::get_last_error().is_some());
    ///
    /// OpenCC::clear_last_error();
    /// assert!(OpenCC::get_last_error().is_none());
    /// ```
    /// # Since
    ///
    /// Available since **v0.8.4**.
    pub fn clear_last_error() {
        let mut last_error = last_error_slot().lock().unwrap();
        *last_error = None;
    }
}

/// Creates an [`OpenCC`] instance using the default configuration.
///
/// This is equivalent to calling [`OpenCC::new`].
///
/// # Examples
///
/// ```
/// use opencc_fmmseg::OpenCC;
///
/// let opencc = OpenCC::default();
/// assert_eq!(opencc.convert("汉字", "s2t", false), "漢字");
/// ```
impl Default for OpenCC {
    fn default() -> Self {
        Self::new()
    }
}

#[test]
fn second_scalar_gate_does_not_filter_a_different_first_dictionary() {
    let mut dictionary = DictionaryMaxlength::default();
    dictionary.st_phrases = DictMaxLen::build_from_pairs([("甲乙".into(), "甲".into())]);
    dictionary.st_characters = DictMaxLen::build_from_pairs([("甲丙".into(), "丁".into())]);
    let converter = OpenCC::from_dictionary(dictionary.finish());
    let dictionary = &converter.dictionary;
    let union = dictionary.union_for(UnionKey::S2T { punct: false });
    assert!(!union.second_scalar.as_ref().unwrap().allows('甲', '丙'));
    let reversed = [&dictionary.st_characters, &dictionary.st_phrases];
    let mut output = String::new();
    converter.convert_by_union_into(&['甲', '丙'], &reversed, 2, &union, &mut output);
    assert_eq!(output, "丁");
}

// Optional local diagnostic harness.
// Disabled for release because benches/seal_diagnostic.rs
// is not included in the published crate.
//
// #[cfg(test)]
// #[path = "../benches/seal_diagnostic.rs"]
// mod seal_diagnostic;
