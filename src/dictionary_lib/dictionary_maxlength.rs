//! Internal module for managing and loading OpenCC dictionaries.
//!
//! This module defines the [`DictionaryMaxlength`] struct, which stores all necessary
//! dictionaries and associated metadata used by the OpenCC text conversion engine.
//! Each dictionary is paired with a maximum word length for efficient forward maximum
//! matching (FMM) during segment-based replacement.
//!
//! Users generally interact with this indirectly via the `OpenCC` interface, but
//! advanced users may access it for custom loading, serialization, or optimization.

use crate::rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};
use serde_cbor::{from_reader, from_slice};
use std::error::Error;
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::sync::Mutex;
use std::{fs, io};

use super::union_cache::Unions;
use crate::dictionary_lib::{DictMaxLen, DictSlot};
use crate::{CustomDictFileSpec, CustomDictMode, CustomDictSpec};

// Define a global mutable variable to store the error message
static LAST_ERROR: Mutex<Option<String>> = Mutex::new(None);

/// Represents a collection of OpenCC dictionaries paired with their maximum word lengths.
///
/// This structure is used internally by the `OpenCC` engine to support fast,
/// segment-based forward maximum matching (FMM) for Chinese text conversion.
/// Each dictionary maps a phrase or character to its target form and tracks the
/// longest entry for lookup performance.
///
/// ## Built-in dictionary (default)
///
/// This crate ships **only one** prebuilt dictionary artifact:
///
/// - `dictionary_maxlength.zstd` (CBOR data compressed with Zstandard)
///
/// This is the **default dictionary** used by higher-level APIs and is sufficient
/// for most users. It provides fast, deterministic loading while keeping the
/// crate size reasonable.
///
/// The built-in `dictionary_maxlength.zstd` contains a standard
/// Zstandard-compressed CBOR payload; advanced users may decompress it
/// to obtain the raw `dictionary_maxlength.cbor` if needed.
///
/// ## Custom / regenerated dictionary artifacts
///
/// To avoid excessive crate size growth, the published crate does **not** ship:
///
/// - an uncompressed `dictionary_maxlength.cbor`
/// - JSON dictionary representations
///
/// If you need a custom dictionary (e.g. modified source `.txt` files, debugging,
/// or inspection), generate it locally using the `dict-generate` CLI tool from
/// the `opencc-fmmseg` workspace, then load it at runtime.
///
/// ### Generate
///
/// ```text
/// # Run in a directory that contains `dicts/` (OpenCC .txt dictionaries)
/// dict-generate --format cbor --output dictionary_maxlength.cbor
/// ```
///
/// ### Load
///
/// ```no_run
/// # use opencc_fmmseg::DictionaryMaxlength;
/// let dict = DictionaryMaxlength::deserialize_from_cbor("dictionary_maxlength.cbor")?;
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// The generated CBOR file is schema-compatible with the built-in Zstd-compressed
/// dictionary and can be used as a drop-in replacement.
#[derive(Serialize, Deserialize, Debug)]
pub struct DictionaryMaxlength {
    /// Simplified-to-Traditional character mappings.
    #[serde(default)]
    pub st_characters: DictMaxLen,
    /// Simplified-to-Traditional phrase mappings.
    #[serde(default)]
    pub st_phrases: DictMaxLen,
    /// Traditional-to-Simplified character mappings.
    #[serde(default)]
    pub ts_characters: DictMaxLen,
    /// Traditional-to-Simplified phrase mappings.
    #[serde(default)]
    pub ts_phrases: DictMaxLen,
    /// Traditional-to-Taiwan phrase mappings.
    #[serde(default)]
    pub tw_phrases: DictMaxLen,
    /// Taiwan-to-Traditional reverse phrase mappings.
    #[serde(default)]
    pub tw_phrases_rev: DictMaxLen,
    /// Traditional-to-Hong Kong phrase mappings.
    #[serde(default)]
    pub hk_phrases: DictMaxLen,
    /// Hong Kong-to-Traditional reverse phrase mappings.
    #[serde(default)]
    pub hk_phrases_rev: DictMaxLen,
    /// Traditional-to-Taiwan regional phrase-variant mappings.
    #[serde(default)]
    pub tw_variants_phrases: DictMaxLen,
    /// Traditional-to-Taiwan regional character-variant mappings.
    #[serde(default)]
    pub tw_variants: DictMaxLen,
    /// Taiwan-to-Traditional reverse character-variant mappings.
    #[serde(default)]
    pub tw_variants_rev: DictMaxLen,
    /// Taiwan-to-Traditional reverse phrase-variant mappings.
    #[serde(default)]
    pub tw_variants_rev_phrases: DictMaxLen,
    /// Traditional-to-Hong Kong regional phrase-variant mappings.
    #[serde(default)]
    pub hk_variants_phrases: DictMaxLen,
    /// Traditional-to-Hong Kong regional character-variant mappings.
    #[serde(default)]
    pub hk_variants: DictMaxLen,
    /// Hong Kong-to-Traditional reverse character-variant mappings.
    #[serde(default)]
    pub hk_variants_rev: DictMaxLen,
    /// Hong Kong-to-Traditional reverse phrase-variant mappings.
    #[serde(default)]
    pub hk_variants_rev_phrases: DictMaxLen,
    /// Japanese Shinjitai-to-Kyūjitai character mappings.
    #[serde(default)]
    pub jps_characters: DictMaxLen,
    /// Kyūjitai-to-Japanese Shinjitai reverse character mappings.
    #[serde(default)]
    pub jps_characters_rev: DictMaxLen,
    /// Japanese Shinjitai-to-Kyūjitai phrase mappings.
    #[serde(default)]
    pub jps_phrases: DictMaxLen,
    /// Small Seal Script-to-regular-script transcription mappings.
    #[serde(default)]
    pub seal_characters: DictMaxLen,
    /// Regular-script transcription-to-Small Seal Script reverse character mappings.
    #[serde(default)]
    pub seal_characters_rev: DictMaxLen,
    /// Same-character variant bridging from standard Traditional forms to regular-script
    /// transcriptions used by Seal mappings; no historical 本字/假借 substitutions.
    #[serde(default)]
    pub seal_variants: DictMaxLen,
    /// Reverse same-character variant bridging from regular-script transcriptions
    /// to standard Traditional forms after Small Seal Script decoding.
    #[serde(default)]
    pub seal_variants_rev: DictMaxLen,
    /// Simplified-to-Traditional punctuation mappings.
    #[serde(default)]
    pub st_punctuations: DictMaxLen,
    /// Traditional-to-Simplified punctuation mappings.
    #[serde(default)]
    pub ts_punctuations: DictMaxLen,

    #[serde(skip)]
    #[serde(default)]
    pub(super) unions: Unions,
}

impl DictionaryMaxlength {
    /// Loads the default embedded Zstd-compressed dictionary.
    ///
    /// This constructor initializes a [`DictionaryMaxlength`] instance using the
    /// built-in, precompiled Zstd-compressed dictionary blob bundled with the
    /// crate.
    ///
    /// It is the recommended way to create a dictionary instance for normal
    /// application usage, as it provides:
    ///
    /// - Fast startup
    /// - Zero file-system access
    /// - A guaranteed, version-matched dictionary set
    ///
    /// On failure, this method stores a human-readable message in the process-wide
    /// `DictionaryMaxlength` error buffer for retrieval with [`Self::get_last_error`].
    ///
    /// # Returns
    ///
    /// - `Ok(Self)` if the embedded Zstd dictionary is successfully decoded
    /// - `Err(DictionaryError)` if decompression or parsing fails
    ///
    /// # Notes
    ///
    /// This method is a thin wrapper around [`from_zstd`](Self::from_zstd),
    /// preserving its error while adding richer diagnostics.
    pub fn new() -> Result<Self, DictionaryError> {
        Self::from_zstd().map_err(|err| {
            let msg = format!("Failed to load dictionary from Zstd: {}", err);
            Self::set_last_error(&msg);
            err
        })
    }

    /// Loads the default dictionary from an **embedded Zstd-compressed CBOR blob**.
    ///
    /// Decodes the artifact compiled into the binary and calls [`Self::finish`]
    /// to prepare the dictionary for conversion. This performs no runtime file
    /// I/O and requires no optional Cargo features.
    ///
    /// # Example
    /// ```
    /// use opencc_fmmseg::DictionaryMaxlength;
    ///
    /// let dicts = DictionaryMaxlength::from_zstd().unwrap();
    /// assert!(!dicts.st_characters.is_empty());
    /// ```
    ///
    /// # Errors
    /// - [`DictionaryError::IoError`] if Zstd decompression fails.
    /// - [`DictionaryError::CborParseError`] if CBOR deserialization fails.
    ///
    /// # See also
    /// - [`Self::from_dicts`] parses the bundled plaintext dictionaries.
    /// - [`Self::load_cbor_compressed`] loads an external compressed artifact.
    pub fn from_zstd() -> Result<Self, DictionaryError> {
        let compressed_data = include_bytes!("dicts/dictionary_maxlength.zstd");

        let decompressed = crate::zstd::decompress(compressed_data).map_err(|err| {
            DictionaryError::IoError(io::Error::new(io::ErrorKind::InvalidData, err.to_string()))
        })?;

        let dictionary: DictionaryMaxlength =
            from_slice(&decompressed).map_err(DictionaryError::CborParseError)?;

        Ok(dictionary.finish())
    }

    /// Loads the dictionary from an embedded CBOR blob.
    ///
    /// ⚠️ **Deprecated**: the crate no longer ships the embedded
    /// `dicts/dictionary_maxlength.cbor` to reduce crate size.
    ///
    /// ### Recommended usage
    ///
    /// If you are **not using a custom dictionary**, prefer
    /// [`from_zstd`](Self::from_zstd), which loads the built-in
    /// Zstd-compressed dictionary bundled with the crate. This is the
    /// fastest and most convenient option for most users.
    ///
    /// ### Historical behavior
    ///
    /// This function previously loaded a CBOR dictionary embedded at
    /// compile time via:
    ///
    /// ```text
    /// dicts/dictionary_maxlength.cbor
    /// ```
    ///
    /// using `include_bytes!()`. That file is **no longer included** in
    /// published crate sources.
    ///
    /// ### Migration
    ///
    /// Use an externally generated CBOR dictionary instead.
    ///
    /// 1) Generate `dictionary_maxlength.cbor` (recommended via CLI):
    ///
    /// ```text
    /// dict-generate --format cbor --output dictionary_maxlength.cbor
    /// ```
    ///
    /// 2) Load it at runtime:
    ///
    /// - [`deserialize_from_cbor`](Self::deserialize_from_cbor)
    #[deprecated(
        since = "0.9.0",
        note = "Embedded CBOR is no longer shipped. Use from_zstd() for the default dictionary, or deserialize_from_cbor() with a generated CBOR file."
    )]
    pub fn from_cbor() -> Result<Self, DictionaryError> {
        // Historical / conventional location
        let path = Path::new("dicts/dictionary_maxlength.cbor");

        if !path.exists() {
            Self::set_last_error(
                "dictionary_maxlength.cbor not found at dicts/. \
This crate no longer ships embedded CBOR. \
Generate it via dict-generate or use deserialize_from_cbor(path).",
            );

            return Err(DictionaryError::IoError(io::Error::new(
                io::ErrorKind::NotFound,
                "dictionary_maxlength.cbor not found",
            )));
        }

        let cbor_data = fs::read(path).map_err(|err| {
            Self::set_last_error(&format!(
                "Failed to read CBOR file ({}): {}",
                path.display(),
                err
            ));
            DictionaryError::IoError(err)
        })?;

        let dictionary: DictionaryMaxlength = from_slice(&cbor_data).map_err(|err| {
            Self::set_last_error(&format!("Failed to parse CBOR: {}", err));
            DictionaryError::CborParseError(err)
        })?;

        Ok(dictionary.finish())
    }

    /// Loads all dictionaries from plaintext `.txt` lexicon files in the `dicts/` directory.
    ///
    /// This method reads the OpenCC-compatible source dictionaries from disk and builds
    /// a full [`DictionaryMaxlength`] with populated [`DictMaxLen`] instances for each table.
    ///
    /// # Expected directory structure
    ///
    /// The base directory is `"dicts"` (relative to the process working directory).
    /// It must contain the standard OpenCC text dictionary files:
    ///
    /// ```bash
    /// dicts/
    /// ├── STCharacters.txt
    /// ├── STPhrases.txt
    /// ├── TSCharacters.txt
    /// ├── TSPhrases.txt
    /// ├── TWPhrases.txt
    /// ├── TWPhrasesRev.txt
    /// ├── TWVariantsPhrases.txt
    /// ├── TWVariants.txt
    /// ├── TWVariantsRev.txt
    /// ├── TWVariantsRevPhrases.txt
    /// ├── HKPhrases.txt
    /// ├── HKPhrasesRev.txt
    /// ├── HKVariantsPhrases.txt
    /// ├── HKVariants.txt
    /// ├── HKVariantsRev.txt
    /// ├── HKVariantsRevPhrases.txt
    /// ├── JPShinjitaiCharacters.txt
    /// ├── JPShinjitaiCharactersRev.txt
    /// ├── JPShinjitaiPhrases.txt
    /// ├── SealCharacters.txt
    /// ├── SealCharactersRev.txt
    /// ├── SealVariants.txt
    /// ├── SealVariantsRev.txt
    /// ├── STPunctuations.txt
    /// └── TSPunctuations.txt
    /// ```
    ///
    /// # File format
    ///
    /// Each `.txt` file contains tab-separated key-value pairs:
    /// ```bash
    /// # This is a comment
    /// 你好\t您好
    /// 世界\t世間
    /// ```
    ///
    /// - Lines starting with `#` are ignored.
    /// - Empty lines are ignored.
    /// - Leading/trailing carriage returns (`\r`) are stripped automatically.
    /// - A UTF-8 BOM (`\u{FEFF}`) is stripped if present in the first data line.
    /// - The **first whitespace-separated token** after the TAB is taken as the value;
    ///   the rest of the line (if any) is ignored.
    ///
    /// # Behavior
    ///
    /// - Builds each [`DictMaxLen`] using [`DictMaxLen::build_from_pairs`], which
    ///   also populates starter indexes.
    /// - Returns an error if any data line is missing a TAB separator.
    /// - Returns an error if a file cannot be read.
    ///
    /// # Usage
    /// ```
    /// use opencc_fmmseg::DictionaryMaxlength;
    ///
    /// let dicts = DictionaryMaxlength::from_dicts().unwrap();
    /// assert!(!dicts.st_characters.is_empty());
    /// assert!(!dicts.ts_phrases.is_empty());
    /// ```
    ///
    /// # Errors
    /// - [`DictionaryError::IoError`] if a dictionary file cannot be read.
    /// - [`DictionaryError::LoadFileError`] if a data line is malformed (missing TAB).
    ///
    /// # See also
    /// - [`populate_all`](#method.populate_all) — rebuilds starter indexes after bulk edits.
    /// - [`finish`](#method.finish) — chaining version of `populate_all` after deserialization.
    pub fn from_dicts() -> Result<Self, DictionaryError> {
        Self::from_dicts_custom(&[])
    }

    /// Populates starter indexes for all inner [`DictMaxLen`] tables in this structure.
    ///
    /// This rebuilds private starter indexes on each dictionary field,
    /// rebuilding both the **BMP length masks** (`first_len_mask64`) and the **per-starter
    /// maximum length arrays** (`first_char_max_len`).
    ///
    /// This method should be run after any bulk changes to dictionary contents,
    /// especially after deserialization or internal/bulk reconstruction of `map`/`starter_cap`.
    ///
    /// # Behavior
    /// - Only affects runtime accelerator fields; does not modify `map`, `max_len`, or `starter_cap`.
    /// - Skips non-BMP starter characters in each dictionary for efficiency.
    ///
    /// # When to use
    /// - Immediately after loading from disk or a serialized format.
    /// - After programmatically inserting or removing multiple entries from any dictionary.
    ///
    /// # Example
    /// ```
    /// use opencc_fmmseg::DictionaryMaxlength;
    /// # let mut dicts = DictionaryMaxlength::default(); // assume default exists
    /// dicts.populate_all();
    /// assert!(dicts.st_characters.is_empty());
    /// assert!(dicts.ts_characters.is_empty());
    /// ```
    pub fn populate_all(&mut self) {
        self.st_characters.populate_starter_indexes();
        self.st_phrases.populate_starter_indexes();
        self.ts_characters.populate_starter_indexes();
        self.ts_phrases.populate_starter_indexes();
        self.tw_phrases.populate_starter_indexes();
        self.tw_phrases_rev.populate_starter_indexes();
        self.hk_phrases.populate_starter_indexes();
        self.hk_phrases_rev.populate_starter_indexes();
        self.tw_variants_phrases.populate_starter_indexes();
        self.tw_variants.populate_starter_indexes();
        self.tw_variants_rev.populate_starter_indexes();
        self.tw_variants_rev_phrases.populate_starter_indexes();
        self.hk_variants_phrases.populate_starter_indexes();
        self.hk_variants.populate_starter_indexes();
        self.hk_variants_rev.populate_starter_indexes();
        self.hk_variants_rev_phrases.populate_starter_indexes();
        self.jps_characters.populate_starter_indexes();
        self.jps_characters_rev.populate_starter_indexes();
        self.jps_phrases.populate_starter_indexes();
        self.seal_characters.populate_starter_indexes();
        self.seal_characters_rev.populate_starter_indexes();
        self.seal_variants.populate_starter_indexes();
        self.seal_variants_rev.populate_starter_indexes();
        self.st_punctuations.populate_starter_indexes();
        self.ts_punctuations.populate_starter_indexes();
        self.clear_unions();
    }

    /// Finalizes internal metadata after deserialization or bulk loading.
    ///
    /// Dictionary structures loaded from CBOR, Zstd-compressed CBOR, or plaintext
    /// sources may not have their derived fields populated yet (such as maximum
    /// key lengths, starter masks, or other precomputed lookup metadata).
    ///
    /// This method performs the required post-processing by invoking
    /// [`populate_all`](Self::populate_all), ensuring that:
    ///
    /// - All `DictMaxLen` tables have accurate `max_len` values
    /// - Starter masks used by the internal union cache are correctly computed
    /// - Internal structures required for longest-match segmentation are prepared
    ///
    /// Once finalized, the dictionary instance is fully ready for high-performance
    /// conversions via `OpenCC`.
    ///
    /// # Returns
    ///
    /// Returns `self` after populating all derived fields, allowing chaining with
    /// constructors or deserializers.
    ///
    /// # Examples
    ///
    /// ```rust
    /// use opencc_fmmseg::{DictMaxLen, DictionaryMaxlength};
    ///
    /// let mut dictionary = DictionaryMaxlength::from_zstd()?;
    /// dictionary.st_phrases = DictMaxLen::build_from_pairs([
    ///     ("自定义词".to_string(), "自訂詞".to_string()),
    /// ]);
    /// let dictionary = dictionary.finish();
    /// # Ok::<(), opencc_fmmseg::DictionaryError>(())
    /// ```
    #[inline]
    pub fn finish(mut self) -> Self {
        self.populate_all();
        self
    }
    /// Validates that every dictionary has populated starter indexes.
    ///
    /// Available only in debug builds, this helper verifies the runtime lookup
    /// accelerators after loading or modifying dictionary data.
    ///
    /// # Panics
    ///
    /// Panics if any contained dictionary has not been fully populated.
    #[cfg(debug_assertions)]
    pub fn debug_assert_populated(&self) {
        let all = [
            &self.st_characters,
            &self.st_phrases,
            &self.ts_characters,
            &self.ts_phrases,
            &self.tw_phrases,
            &self.tw_phrases_rev,
            &self.hk_phrases,
            &self.hk_phrases_rev,
            &self.tw_variants_phrases,
            &self.tw_variants,
            &self.tw_variants_rev,
            &self.tw_variants_rev_phrases,
            &self.hk_variants_phrases,
            &self.hk_variants,
            &self.hk_variants_rev,
            &self.hk_variants_rev_phrases,
            &self.jps_characters,
            &self.jps_characters_rev,
            &self.jps_phrases,
            &self.seal_characters,
            &self.seal_characters_rev,
            &self.seal_variants,
            &self.seal_variants_rev,
            &self.st_punctuations,
            &self.ts_punctuations,
        ];
        for d in all {
            debug_assert!(
                d.is_populated(),
                "Starter indexes not populated for a DictMaxLen"
            );
        }
    }

    /// Exports all internal dictionaries as plaintext `.txt` files.
    ///
    /// This utility writes each dictionary (phrases, characters, variants, and
    /// reverse mappings) into a human-readable UTF-8 text file inside the
    /// specified directory.
    ///
    /// Each output file uses the format:
    ///
    /// ```text
    /// <key>\t<value>
    /// ```
    ///
    /// where:
    ///
    /// - `key` is reconstructed from the internal `Box<[char]>` representation
    /// - `value` is the mapped string
    ///
    /// Dictionaries exported include:
    ///
    /// - Simplified → Traditional (phrases/characters/punctuation)
    /// - Traditional → Simplified (phrases/characters/punctuation)
    /// - Taiwanese phrases, variants, and reverse mappings
    /// - Hong Kong variants and reverse mappings
    /// - Japanese Shinjitai/Kyūjitai mappings
    ///
    /// The function creates the target directory if it does not already exist.
    ///
    /// # Arguments
    ///
    /// * `base_dir` — Directory path where dictionary `.txt` files will be
    ///   written. The directory will be created if necessary.
    ///
    /// # Returns
    ///
    /// - `Ok(())` if all files were successfully written
    /// - `Err` if file creation or writing fails
    ///
    /// # Notes
    ///
    /// This method is mainly intended for debugging, verification, and for users
    /// who want access to the raw dictionary data in plain text form.
    pub fn to_dicts(&self, base_dir: &str) -> Result<(), Box<dyn Error>> {
        let dict_map: FxHashMap<&str, &FxHashMap<Box<[char]>, Box<str>>> = [
            ("STCharacters.txt", &self.st_characters.map),
            ("STPhrases.txt", &self.st_phrases.map),
            ("TSCharacters.txt", &self.ts_characters.map),
            ("TSPhrases.txt", &self.ts_phrases.map),
            ("TWPhrases.txt", &self.tw_phrases.map),
            ("TWPhrasesRev.txt", &self.tw_phrases_rev.map),
            ("HKPhrases.txt", &self.hk_phrases.map),
            ("HKPhrasesRev.txt", &self.hk_phrases_rev.map),
            ("TWVariantsPhrases.txt", &self.tw_variants_phrases.map),
            ("TWVariants.txt", &self.tw_variants.map),
            ("TWVariantsRev.txt", &self.tw_variants_rev.map),
            (
                "TWVariantsRevPhrases.txt",
                &self.tw_variants_rev_phrases.map,
            ),
            ("HKVariantsPhrases.txt", &self.hk_variants_phrases.map),
            ("HKVariants.txt", &self.hk_variants.map),
            ("HKVariantsRev.txt", &self.hk_variants_rev.map),
            (
                "HKVariantsRevPhrases.txt",
                &self.hk_variants_rev_phrases.map,
            ),
            ("JPShinjitaiCharacters.txt", &self.jps_characters.map),
            ("JPShinjitaiCharactersRev.txt", &self.jps_characters_rev.map),
            ("JPShinjitaiPhrases.txt", &self.jps_phrases.map),
            ("SealCharacters.txt", &self.seal_characters.map),
            ("SealCharactersRev.txt", &self.seal_characters_rev.map),
            ("SealVariants.txt", &self.seal_variants.map),
            ("SealVariantsRev.txt", &self.seal_variants_rev.map),
            ("STPunctuations.txt", &self.st_punctuations.map),
            ("TSPunctuations.txt", &self.ts_punctuations.map),
        ]
        .into_iter()
        .collect();

        fs::create_dir_all(base_dir)?; // ensure base_dir exists

        for (filename, dict) in dict_map {
            let path = Path::new(base_dir).join(filename);
            let mut file = File::create(&path)?;

            for (key, value) in dict {
                // Convert &[char] → String for writing
                let key_str: String = key.iter().collect();
                writeln!(file, "{}\t{}", key_str, value)?;
            }
        }

        Ok(())
    }

    // ------ Custom Dictionary Start -----

    /// Loads all dictionaries from plaintext `.txt` lexicon files in the default
    /// `dicts/` directory and applies optional custom dictionary overrides.
    ///
    /// This is the core constructor for building a [`DictionaryMaxlength`] from
    /// OpenCC-compatible plaintext dictionary files.
    ///
    /// Custom dictionary pairs are merged before internal starter indexes and
    /// maximum phrase lengths are rebuilt.
    ///
    /// # Base directory
    ///
    /// The default base directory is:
    ///
    /// ```text
    /// dicts/
    /// ```
    ///
    /// relative to the current process working directory.
    ///
    /// # Custom dictionary behavior
    ///
    /// Custom dictionaries are merged into the selected [`DictSlot`] using
    /// [`CustomDictMode::Append`] or [`CustomDictMode::Override`].
    ///
    /// # Example
    ///
    /// ```rust
    /// use opencc_fmmseg::{
    ///     CustomDictMode,
    ///     CustomDictSpec,
    ///     DictSlot,
    ///     DictionaryMaxlength,
    /// };
    ///
    /// let dictionary = DictionaryMaxlength::from_dicts_custom(&[
    ///     CustomDictSpec {
    ///         slot: DictSlot::STPhrases,
    ///         pairs: vec![
    ///             ("帕兰蒂尔".to_string(), "柏蘭蒂爾".to_string()),
    ///         ],
    ///         mode: CustomDictMode::Override,
    ///     }
    /// ]).unwrap();
    ///
    /// assert!(!dictionary.st_phrases.is_empty());
    /// ```
    ///
    /// # Notes
    ///
    /// This method internally delegates to:
    ///
    /// - `DictionaryMaxlength::from_dicts_custom_at()`
    ///
    /// using the default `"dicts"` directory.
    ///
    /// # Errors
    ///
    /// - [`DictionaryError::IoError`] if a dictionary file cannot be read or a
    ///   custom character-only pair violates the single-scalar contract.
    /// - [`DictionaryError::LoadFileError`] if a data line is malformed.
    ///
    /// # See Also
    ///
    /// - [`DictionaryMaxlength::from_dicts()`]
    /// - [`DictionaryMaxlength::from_dicts_custom_files()`]
    /// - [`CustomDictSpec`]
    /// - [`CustomDictMode`]
    /// - [`DictSlot`]
    pub fn from_dicts_custom(specs: &[CustomDictSpec]) -> Result<Self, DictionaryError> {
        Self::from_dicts_custom_at("dicts", specs)
    }

    /// Loads custom dictionaries from one or more OpenCC-style plaintext files.
    ///
    /// This is a convenience wrapper around
    /// [`DictionaryMaxlength::from_dicts_custom()`].
    ///
    /// Each file is parsed using the standard OpenCC dictionary format:
    ///
    /// ```text
    /// source<TAB>target
    /// ```
    ///
    /// # Example
    ///
    /// ```rust,no_run
    /// use opencc_fmmseg::{
    ///     CustomDictFileSpec,
    ///     CustomDictMode,
    ///     DictSlot,
    ///     DictionaryMaxlength,
    /// };
    ///
    /// let dictionary = DictionaryMaxlength::from_dicts_custom_files(&[
    ///     CustomDictFileSpec {
    ///         slot: DictSlot::STPhrases,
    ///         files: vec!["./my_terms.txt"],
    ///         mode: CustomDictMode::Override,
    ///     }
    /// ]).unwrap();
    ///
    /// assert!(!dictionary.st_phrases.is_empty());
    /// ```
    ///
    /// # Multiple files
    ///
    /// Multiple files may be provided for the same slot:
    ///
    /// ```rust,no_run
    /// use opencc_fmmseg::{
    ///     CustomDictFileSpec,
    ///     CustomDictMode,
    ///     DictSlot,
    ///     DictionaryMaxlength,
    /// };
    ///
    /// let dictionary = DictionaryMaxlength::from_dicts_custom_files(&[
    ///     CustomDictFileSpec {
    ///         slot: DictSlot::STPhrases,
    ///         files: vec![
    ///             "./brand_terms.txt",
    ///             "./product_terms.txt",
    ///         ],
    ///         mode: CustomDictMode::Append,
    ///     }
    /// ]).unwrap();
    ///
    /// assert!(!dictionary.st_phrases.is_empty());
    /// ```
    ///
    /// Files are loaded sequentially in the provided order.
    ///
    /// # Errors
    ///
    /// - [`DictionaryError::IoError`] if a file cannot be read.
    /// - [`DictionaryError::LoadFileError`] if a line is malformed or a custom
    ///   character-only key or selected replacement is not a single scalar.
    ///
    /// # See Also
    ///
    /// - [`DictionaryMaxlength::from_dicts_custom()`]
    /// - [`CustomDictFileSpec`]
    /// - [`CustomDictMode`]
    /// - [`DictSlot`]
    pub fn from_dicts_custom_files<P>(
        specs: &[CustomDictFileSpec<P>],
    ) -> Result<Self, DictionaryError>
    where
        P: AsRef<Path>,
    {
        let pair_specs = specs
            .iter()
            .map(|spec| {
                let mut pairs = Vec::new();

                for file in &spec.files {
                    pairs.extend(Self::load_pairs_from_path(file, Some(spec.slot))?);
                }

                Ok(CustomDictSpec {
                    slot: spec.slot,
                    pairs,
                    mode: spec.mode,
                })
            })
            .collect::<Result<Vec<_>, DictionaryError>>()?;

        Self::from_dicts_custom(&pair_specs)
    }

    /// Loads dictionaries from an alternate base directory.
    ///
    /// This behaves similarly to [`DictionaryMaxlength::from_dicts()`], except
    /// the OpenCC plaintext dictionary files are loaded from the specified
    /// directory instead of the default `dicts/`.
    ///
    /// # Example
    ///
    /// ```rust,no_run
    /// use opencc_fmmseg::DictionaryMaxlength;
    ///
    /// let dictionary = DictionaryMaxlength::from_dicts_at("./my_opencc_dicts")
    ///     .unwrap();
    ///
    /// assert!(!dictionary.st_phrases.is_empty());
    /// ```
    ///
    /// # Expected structure
    ///
    /// The provided directory should contain the standard OpenCC dictionary files:
    ///
    /// ```text
    /// STCharacters.txt
    /// STPhrases.txt
    /// TSCharacters.txt
    /// TSPhrases.txt
    /// ...
    /// ```
    ///
    /// # Errors
    ///
    /// - [`DictionaryError::IoError`] if a dictionary file cannot be read.
    /// - [`DictionaryError::LoadFileError`] if a line is malformed.
    ///
    /// # See Also
    ///
    /// - [`DictionaryMaxlength::from_dicts()`]
    /// - [`DictionaryMaxlength::from_dicts_custom()`]
    pub fn from_dicts_at<P: AsRef<Path>>(base_dir: P) -> Result<Self, DictionaryError> {
        Self::from_dicts_custom_at(base_dir, &[])
    }

    /// Core plaintext dictionary constructor used by all `from_dicts*` loaders.
    ///
    /// This method loads the standard OpenCC-style `.txt` dictionary files from
    /// `base_dir`, applies optional custom dictionary specs at the raw pair level,
    /// and then builds each [`DictMaxLen`] slot from the final merged pairs.
    ///
    /// Custom entries are merged before [`DictMaxLen::build_from_pairs`] is called,
    /// so max phrase lengths and starter indexes are rebuilt from the complete
    /// final dictionary data.
    ///
    /// Public wrappers:
    ///
    /// - [`DictionaryMaxlength::from_dicts`]
    /// - [`DictionaryMaxlength::from_dicts_at`]
    /// - [`DictionaryMaxlength::from_dicts_custom`]
    /// - [`DictionaryMaxlength::from_dicts_custom_files`]
    ///
    /// # Merge flow
    ///
    /// ```text
    /// base .txt file
    ///   -> raw Vec<(String, String)>
    ///   -> apply custom append/override pairs for the matching DictSlot
    ///   -> DictMaxLen::build_from_pairs(...)
    ///   -> populated dictionary slot
    /// ```
    ///
    /// # Notes
    ///
    /// This function intentionally rebuilds every slot from pairs instead of
    /// mutating existing [`DictMaxLen`] values. This keeps starter indexes,
    /// max-length metadata, and runtime lookup structures consistent.
    ///
    /// `unions` is initialized with [`Default::default`] because it is a runtime-only
    /// cache and should be rebuilt lazily by conversion logic when needed.
    ///
    /// # Errors
    ///
    /// Returns [`DictionaryError::IoError`] if `base_dir` does not exist or a
    /// dictionary file cannot be opened/read.
    ///
    /// Returns [`DictionaryError::LoadFileError`] if a dictionary line is malformed.
    fn from_dicts_custom_at<P: AsRef<Path>>(
        base_dir: P,
        specs: &[CustomDictSpec],
    ) -> Result<Self, DictionaryError> {
        let base_dir = base_dir.as_ref();

        if !base_dir.exists() {
            let msg = format!("Base directory not found: {}", base_dir.display());
            Self::set_last_error(&msg);
            return Err(DictionaryError::IoError(io::Error::new(
                io::ErrorKind::NotFound,
                msg,
            )));
        }

        for spec in specs {
            validate_custom_pairs(spec.slot, &spec.pairs)?;
        }

        fn load_slot(
            base_dir: &Path,
            filename: &str,
            specs: &[CustomDictSpec],
            slot: DictSlot,
        ) -> Result<DictMaxLen, DictionaryError> {
            let pairs = DictionaryMaxlength::load_pairs(base_dir, filename)?;
            let pairs = apply_custom_pairs(pairs, specs, slot);
            Ok(DictMaxLen::build_from_pairs(pairs))
        }

        fn load_optional_slot(
            base_dir: &Path,
            filename: &str,
            specs: &[CustomDictSpec],
            slot: DictSlot,
        ) -> Result<DictMaxLen, DictionaryError> {
            let path = base_dir.join(filename);
            let pairs = if path.exists() {
                DictionaryMaxlength::load_pairs_from_path(path, None)?
            } else {
                Vec::new()
            };
            let pairs = apply_custom_pairs(pairs, specs, slot);
            Ok(DictMaxLen::build_from_pairs(pairs))
        }

        Ok(DictionaryMaxlength {
            st_characters: load_slot(base_dir, "STCharacters.txt", specs, DictSlot::STCharacters)?,
            st_phrases: load_slot(base_dir, "STPhrases.txt", specs, DictSlot::STPhrases)?,
            ts_characters: load_slot(base_dir, "TSCharacters.txt", specs, DictSlot::TSCharacters)?,
            ts_phrases: load_slot(base_dir, "TSPhrases.txt", specs, DictSlot::TSPhrases)?,

            tw_phrases: load_slot(base_dir, "TWPhrases.txt", specs, DictSlot::TWPhrases)?,
            tw_phrases_rev: load_slot(base_dir, "TWPhrasesRev.txt", specs, DictSlot::TWPhrasesRev)?,
            hk_phrases: load_optional_slot(base_dir, "HKPhrases.txt", specs, DictSlot::HKPhrases)?,
            hk_phrases_rev: load_optional_slot(
                base_dir,
                "HKPhrasesRev.txt",
                specs,
                DictSlot::HKPhrasesRev,
            )?,
            tw_variants_phrases: load_optional_slot(
                base_dir,
                "TWVariantsPhrases.txt",
                specs,
                DictSlot::TWVariantsPhrases,
            )?,
            tw_variants: load_slot(base_dir, "TWVariants.txt", specs, DictSlot::TWVariants)?,
            tw_variants_rev: load_slot(
                base_dir,
                "TWVariantsRev.txt",
                specs,
                DictSlot::TWVariantsRev,
            )?,
            tw_variants_rev_phrases: load_slot(
                base_dir,
                "TWVariantsRevPhrases.txt",
                specs,
                DictSlot::TWVariantsRevPhrases,
            )?,

            hk_variants_phrases: load_optional_slot(
                base_dir,
                "HKVariantsPhrases.txt",
                specs,
                DictSlot::HKVariantsPhrases,
            )?,
            hk_variants: load_slot(base_dir, "HKVariants.txt", specs, DictSlot::HKVariants)?,
            hk_variants_rev: load_slot(
                base_dir,
                "HKVariantsRev.txt",
                specs,
                DictSlot::HKVariantsRev,
            )?,
            hk_variants_rev_phrases: load_slot(
                base_dir,
                "HKVariantsRevPhrases.txt",
                specs,
                DictSlot::HKVariantsRevPhrases,
            )?,

            jps_characters: load_slot(
                base_dir,
                "JPShinjitaiCharacters.txt",
                specs,
                DictSlot::JPSCharacters,
            )?,
            jps_characters_rev: load_slot(
                base_dir,
                "JPShinjitaiCharactersRev.txt",
                specs,
                DictSlot::JPSCharactersRev,
            )?,
            jps_phrases: load_slot(
                base_dir,
                "JPShinjitaiPhrases.txt",
                specs,
                DictSlot::JPSPhrases,
            )?,

            seal_characters: load_slot(
                base_dir,
                "SealCharacters.txt",
                specs,
                DictSlot::SealCharacters,
            )?,
            seal_characters_rev: load_slot(
                base_dir,
                "SealCharactersRev.txt",
                specs,
                DictSlot::SealCharactersRev,
            )?,
            seal_variants: load_slot(base_dir, "SealVariants.txt", specs, DictSlot::SealVariants)?,
            seal_variants_rev: load_slot(
                base_dir,
                "SealVariantsRev.txt",
                specs,
                DictSlot::SealVariantsRev,
            )?,

            st_punctuations: load_slot(
                base_dir,
                "STPunctuations.txt",
                specs,
                DictSlot::STPunctuations,
            )?,
            ts_punctuations: load_slot(
                base_dir,
                "TSPunctuations.txt",
                specs,
                DictSlot::TSPunctuations,
            )?,

            unions: Default::default(),
        })
    }

    /// Loads raw dictionary pairs from a file inside a base directory.
    ///
    /// This is a small convenience wrapper around
    /// [`DictionaryMaxlength::load_pairs_from_path`] that joins
    /// `base_dir` and `filename`.
    ///
    /// # Notes
    ///
    /// The returned pairs are not yet converted into [`DictMaxLen`].
    /// Callers typically pass the result into:
    ///
    /// - [`apply_custom_pairs`]
    /// - [`DictMaxLen::build_from_pairs`]
    ///
    /// # File format
    ///
    /// Expected format:
    ///
    /// ```text
    /// source<TAB>target
    /// ```
    ///
    /// Comment lines starting with `#` and empty lines are ignored.
    fn load_pairs<P: AsRef<Path>>(
        base_dir: P,
        filename: &str,
    ) -> Result<Vec<(String, String)>, DictionaryError> {
        let path = base_dir.as_ref().join(filename);
        Self::load_pairs_from_path(path, None)
    }

    /// Loads raw `(source, target)` dictionary pairs from an OpenCC-style
    /// plaintext dictionary file.
    ///
    /// This parser is shared by:
    ///
    /// - [`DictionaryMaxlength::from_dicts`]
    /// - [`DictionaryMaxlength::from_dicts_at`]
    /// - [`DictionaryMaxlength::from_dicts_custom`]
    /// - [`DictionaryMaxlength::from_dicts_custom_files`]
    ///
    /// # Supported format
    ///
    /// ```text
    /// # comment
    /// 你好<TAB>您好
    /// 世界<TAB>世間
    /// ```
    ///
    /// # Parsing behavior
    ///
    /// - Empty lines are ignored.
    /// - Lines starting with `#` are ignored.
    /// - Trailing `\r` and whitespace are stripped automatically.
    /// - UTF-8 BOM (`\u{FEFF}`) is stripped if present on the first physical line.
    /// - The first whitespace-separated token after the TAB is used as the value.
    /// - Additional tokens after the first value are ignored.
    /// - For a custom character-only slot, the key and selected value must each
    ///   contain exactly one Unicode scalar.
    ///
    /// # Errors
    ///
    /// Returns [`DictionaryError::LoadFileError`] if a non-comment line is missing
    /// a TAB separator.
    ///
    /// Returns [`DictionaryError::IoError`] if the file cannot be opened or read.
    ///
    /// # Notes
    ///
    /// This function only parses raw pairs and does not populate starter indexes
    /// or build [`DictMaxLen`] structures.
    fn load_pairs_from_path<P: AsRef<Path>>(
        path: P,
        custom_slot: Option<DictSlot>,
    ) -> Result<Vec<(String, String)>, DictionaryError> {
        let path = path.as_ref();
        let path_str = path.display().to_string();

        let file = File::open(path)?;
        let reader = BufReader::new(file);

        let mut pairs = Vec::new();

        for (lineno, raw_line) in reader.lines().enumerate() {
            let raw_line = raw_line?;
            let mut line = raw_line.trim_end();

            // UTF-8 BOM is only valid at the beginning of the file.
            if lineno == 0 {
                if let Some(rest) = line.strip_prefix('\u{FEFF}') {
                    line = rest;
                }
            }

            if line.is_empty() || line.starts_with('#') {
                continue;
            }

            let Some((k, v)) = line.split_once('\t') else {
                return Err(DictionaryError::LoadFileError {
                    path: path_str.clone(),
                    lineno: lineno + 1,
                    message: "missing TAB separator".to_string(),
                });
            };

            let first_value = v.split_whitespace().next().unwrap_or("");
            if let Some(slot) = custom_slot {
                validate_custom_pair(slot, k, first_value).map_err(|message| {
                    DictionaryError::LoadFileError {
                        path: path_str.clone(),
                        lineno: lineno + 1,
                        message,
                    }
                })?;
            }
            pairs.push((k.to_owned(), first_value.to_owned()));
        }

        Ok(pairs)
    }

    // ------ Custom Dictionary End -----

    /// Serializes this dictionary to a CBOR file.
    ///
    /// This writes a compact binary snapshot of the entire [`DictionaryMaxlength`]
    /// using `serde_cbor`.
    ///
    /// ## Intended use
    ///
    /// - Cache a fully-built dictionary for fast startup
    /// - Distribute a prebuilt dictionary artifact outside the crate
    /// - Produce the CBOR used by [`deserialize_from_cbor`](Self::deserialize_from_cbor)
    ///
    /// ## What’s inside
    ///
    /// - All phrase/character maps
    /// - Variant and reverse-variant tables
    /// - Any metadata currently present in the struct
    ///
    /// ## Error diagnostics
    ///
    /// On failure, a human-readable message is written to the process-wide
    /// `DictionaryMaxlength` last-error buffer for retrieval with [`Self::get_last_error`].
    pub fn serialize_to_cbor<P: AsRef<Path>>(&self, path: P) -> Result<(), DictionaryError> {
        let cbor_data = serde_cbor::to_vec(self).map_err(|err| {
            let msg = format!("Failed to serialize to CBOR: {}", err);
            Self::set_last_error(&msg);
            DictionaryError::CborParseError(err)
        })?;

        fs::write(&path, cbor_data).map_err(|err| {
            let msg = format!("Failed to write CBOR file: {}", err);
            Self::set_last_error(&msg);
            DictionaryError::IoError(err)
        })?;

        Ok(())
    }

    /// Deserializes a dictionary from a CBOR file.
    ///
    /// This reads a CBOR-encoded [`DictionaryMaxlength`] produced by
    /// [`serialize_to_cbor`](Self::serialize_to_cbor) or the `dict-generate` CLI.
    ///
    /// After decoding, the dictionary is finalized via [`finish`](Self::finish)
    /// (e.g., max-key-length metadata used by longest-match segmentation).
    ///
    /// ## Error diagnostics
    ///
    /// On failure, a human-readable message is written to the process-wide
    /// `DictionaryMaxlength` last-error buffer for retrieval with [`Self::get_last_error`].
    pub fn deserialize_from_cbor<P: AsRef<Path>>(path: P) -> Result<Self, DictionaryError> {
        let file = File::open(&path).map_err(|err| {
            let msg = format!("Failed to read CBOR file: {}", err);
            Self::set_last_error(&msg);
            DictionaryError::IoError(err)
        })?;
        let reader = BufReader::new(file);

        let dictionary: DictionaryMaxlength = from_reader(reader).map_err(|err| {
            let msg = format!("Failed to deserialize CBOR: {}", err);
            Self::set_last_error(&msg);
            DictionaryError::CborParseError(err)
        })?;

        Ok(dictionary.finish())
    }

    // Stores a dictionary error in the process-wide DictionaryMaxlength error slot.
    // This storage is independent of the C API's thread-local error slot.
    pub(crate) fn set_last_error(err_msg: &str) {
        let mut last_error = LAST_ERROR.lock().unwrap();
        *last_error = Some(err_msg.to_string());
    }

    /// Returns the most recently recorded error message, if any.
    ///
    /// This function reads the process-wide `DictionaryMaxlength` error state populated by
    /// failures during dictionary loading, parsing, serialization, and
    /// external-resource I/O. This state is separate from the [`crate::OpenCC`]
    /// error state. The C API also maintains a separate thread-local error
    /// state and does not read or write this storage.
    ///
    /// # Returns
    ///
    /// - `Some(String)` containing the last error message
    /// - `None` if no error has been recorded
    ///
    /// The returned string is cloned from the stored message. A successful
    /// dictionary operation does not necessarily clear a previously recorded
    /// message; callers should primarily use the returned [`Result`] to determine
    /// whether the current operation succeeded.
    pub fn get_last_error() -> Option<String> {
        let last_error = LAST_ERROR.lock().unwrap();
        last_error.clone()
    }

    /// Saves the dictionary to a Zstd-compressed CBOR file.
    ///
    /// This function serializes the entire [`DictionaryMaxlength`] structure into
    /// CBOR format using `serde_cbor` and compresses it with Zstd (compression
    /// level `19`) for efficient storage.
    ///
    /// The resulting file is suitable for:
    ///
    /// - Distributing custom dictionary builds
    /// - Loading via [`load_cbor_compressed`](Self::load_cbor_compressed)
    /// - Embedding as an asset in external applications
    ///
    /// Unlike [`serialize_to_cbor`](Self::serialize_to_cbor), this function
    /// serializes the dictionary to CBOR in memory and then compresses the
    /// complete CBOR payload with Zstd. Using one-shot compression allows the
    /// resulting Zstd frame to include its uncompressed content size.
    ///
    /// # Arguments
    ///
    /// * `dictionary` — The dictionary instance to serialize.
    /// * `path` — Destination file path for the compressed CBOR output.
    ///
    /// # Returns
    ///
    /// - `Ok(())` on success
    /// - `Err(DictionaryError)` if serialization or I/O fails
    ///
    /// # Notes
    ///
    /// The dictionary is written **as-is** without calling [`finish`](Self::finish),
    /// assuming it is already in a finalized state.
    ///
    /// # Feature
    ///
    /// Requires the `dictionary-build` Cargo feature, which enables the native
    /// Zstandard encoder. Runtime dictionary loading does not require it.
    #[cfg(feature = "dictionary-build")]
    #[cfg_attr(docsrs, doc(cfg(feature = "dictionary-build")))]
    pub fn save_cbor_compressed(
        dictionary: &DictionaryMaxlength,
        path: &str,
    ) -> Result<(), DictionaryError> {
        let cbor = serde_cbor::to_vec(dictionary).map_err(DictionaryError::CborParseError)?;

        let compressed = zstd::bulk::compress(&cbor, 19).map_err(DictionaryError::IoError)?;

        fs::write(path, compressed).map_err(DictionaryError::IoError)?;

        Ok(())
    }

    /// Loads the dictionary from a Zstd-compressed CBOR file.
    ///
    /// Reads artifacts produced by `save_cbor_compressed` (available with the
    /// `dictionary-build` feature) or the `dict-generate` CLI. Loading does not
    /// require that feature and uses the built-in pure-Rust Zstandard decoder,
    /// which accepts frame windows up to 128 MiB.
    ///
    /// This function loads the dictionary by:
    ///
    /// 1. Opening the specified file
    /// 2. Decompressing its Zstd stream
    /// 3. Deserializing the embedded CBOR dictionary
    /// 4. Finalizing metadata via [`finish`](Self::finish)
    ///
    /// The result is a fully initialized [`DictionaryMaxlength`] ready for use
    /// by the OpenCC segmentation engine.
    ///
    /// # Arguments
    ///
    /// * `path` — Path to a Zstd-compressed CBOR dictionary
    ///   (e.g. `dictionary_maxlength.zstd`).
    ///
    /// # Errors
    ///
    /// - [`DictionaryError::IoError`] if the file cannot be read or Zstandard
    ///   decoding fails. Decode failures use [`io::ErrorKind::InvalidData`].
    /// - [`DictionaryError::CborParseError`] if the decoded bytes cannot be
    ///   deserialized as a dictionary.
    pub fn load_cbor_compressed(path: &str) -> Result<DictionaryMaxlength, DictionaryError> {
        let compressed = fs::read(path).map_err(DictionaryError::IoError)?;

        let decompressed = crate::zstd::decompress(&compressed).map_err(|err| {
            DictionaryError::IoError(io::Error::new(io::ErrorKind::InvalidData, err.to_string()))
        })?;

        let dictionary: DictionaryMaxlength =
            from_slice(&decompressed).map_err(DictionaryError::CborParseError)?;

        Ok(dictionary.finish())
    }

    // ------ New: Update dict map pairs dynamically ------

    fn slot_mut(&mut self, slot: DictSlot) -> &mut DictMaxLen {
        match slot {
            DictSlot::STCharacters => &mut self.st_characters,
            DictSlot::STPhrases => &mut self.st_phrases,
            DictSlot::TSCharacters => &mut self.ts_characters,
            DictSlot::TSPhrases => &mut self.ts_phrases,

            DictSlot::TWPhrases => &mut self.tw_phrases,
            DictSlot::TWPhrasesRev => &mut self.tw_phrases_rev,
            DictSlot::TWVariantsPhrases => &mut self.tw_variants_phrases,
            DictSlot::TWVariants => &mut self.tw_variants,
            DictSlot::TWVariantsRev => &mut self.tw_variants_rev,
            DictSlot::TWVariantsRevPhrases => &mut self.tw_variants_rev_phrases,

            DictSlot::HKPhrases => &mut self.hk_phrases,
            DictSlot::HKPhrasesRev => &mut self.hk_phrases_rev,
            DictSlot::HKVariantsPhrases => &mut self.hk_variants_phrases,
            DictSlot::HKVariants => &mut self.hk_variants,
            DictSlot::HKVariantsRev => &mut self.hk_variants_rev,
            DictSlot::HKVariantsRevPhrases => &mut self.hk_variants_rev_phrases,

            DictSlot::JPSCharacters => &mut self.jps_characters,
            DictSlot::JPSCharactersRev => &mut self.jps_characters_rev,
            DictSlot::JPSPhrases => &mut self.jps_phrases,

            DictSlot::SealCharacters => &mut self.seal_characters,
            DictSlot::SealCharactersRev => &mut self.seal_characters_rev,
            DictSlot::SealVariants => &mut self.seal_variants,
            DictSlot::SealVariantsRev => &mut self.seal_variants_rev,

            DictSlot::STPunctuations => &mut self.st_punctuations,
            DictSlot::TSPunctuations => &mut self.ts_punctuations,
        }
    }

    fn apply_custom_pairs_to_slot(
        slot: &mut DictMaxLen,
        pairs: &[(String, String)],
        mode: CustomDictMode,
    ) {
        match mode {
            CustomDictMode::Append => {
                slot.append_pairs(pairs.iter().map(|(k, v)| (k.as_str(), v.as_str())));
            }
            CustomDictMode::Override => {
                slot.replace_pairs(pairs.iter().map(|(k, v)| (k.as_str(), v.as_str())));
            }
        }
    }

    /// Applies in-memory custom dictionaries to an already loaded dictionary.
    ///
    /// This is useful after loading built-in data with constructors such as
    /// [`from_zstd`](Self::from_zstd), or after loading external serialized
    /// dictionaries with [`deserialize_from_cbor`](Self::deserialize_from_cbor).
    /// Specs are applied in slice order. [`CustomDictMode::Append`] keeps
    /// existing entries and replaces matching keys. [`CustomDictMode::Override`]
    /// clears the slot first. For duplicate keys, the last value wins.
    /// Pairs violating the single-scalar contract in character-only slots return
    /// [`DictionaryError::IoError`] with [`io::ErrorKind::InvalidData`].
    ///
    /// The affected slot metadata and starter indexes are rebuilt during
    /// customization. The returned dictionary is ready for
    /// [`OpenCC::from_dictionary`](crate::OpenCC::from_dictionary), and
    /// conversion hot paths remain immutable after construction.
    pub fn with_custom_dicts(mut self, specs: &[CustomDictSpec]) -> Result<Self, DictionaryError> {
        for spec in specs {
            validate_custom_pairs(spec.slot, &spec.pairs)?;
            let slot = self.slot_mut(spec.slot);
            Self::apply_custom_pairs_to_slot(slot, &spec.pairs, spec.mode);
        }

        self.clear_unions();
        Ok(self)
    }

    /// Applies file-based custom dictionaries to an already loaded dictionary.
    ///
    /// This is the file-I/O counterpart to [`with_custom_dicts`](Self::with_custom_dicts)
    /// and is useful after loading built-in data with constructors such as
    /// [`from_zstd`](Self::from_zstd), or after loading external serialized
    /// dictionaries with [`deserialize_from_cbor`](Self::deserialize_from_cbor).
    /// Specs and their files are processed in order. Each spec merges all of
    /// its files into the selected [`DictSlot`], with the last value winning
    /// for duplicate keys. [`CustomDictMode::Override`] clears the slot once
    /// per spec. Character-only slots require single-scalar keys and selected
    /// replacements. Invalid entries return [`DictionaryError::LoadFileError`]
    /// with the file path and line number.
    ///
    /// The affected slot metadata and starter indexes are rebuilt during
    /// customization. The returned dictionary is ready for
    /// [`OpenCC::from_dictionary`](crate::OpenCC::from_dictionary), and
    /// conversion hot paths remain immutable after construction.
    pub fn with_custom_dict_files<P>(
        mut self,
        specs: &[CustomDictFileSpec<P>],
    ) -> Result<Self, DictionaryError>
    where
        P: AsRef<Path>,
    {
        for spec in specs {
            let mut pairs = Vec::new();

            for file in &spec.files {
                pairs.extend(Self::load_pairs_from_path(file, Some(spec.slot))?);
            }

            let slot = self.slot_mut(spec.slot);
            Self::apply_custom_pairs_to_slot(slot, &pairs, spec.mode);
        }

        self.clear_unions();
        Ok(self)
    }
}

// Custom dictionary helpers

/// Validates the effective pair, after any file replacement candidate selection.
fn validate_custom_pair(slot: DictSlot, key: &str, value: &str) -> Result<(), String> {
    if slot.is_character_only() {
        if key.chars().count() != 1 {
            return Err(format!(
                "{} requires exactly one Unicode scalar in each key (got {:?})",
                slot.canonical_name(),
                key
            ));
        }
        if value.chars().count() != 1 {
            return Err(format!(
                "{} requires exactly one Unicode scalar in each replacement (got {:?} for key {:?})",
                slot.canonical_name(),
                value,
                key
            ));
        }
    }
    Ok(())
}

/// Validates in-memory custom pairs without changing their merge or value semantics.
fn validate_custom_pairs(
    slot: DictSlot,
    pairs: &[(String, String)],
) -> Result<(), DictionaryError> {
    if slot.is_character_only() {
        for (key, value) in pairs {
            validate_custom_pair(slot, key, value)
                .map_err(|message| io::Error::new(io::ErrorKind::InvalidData, message))?;
        }
    }
    Ok(())
}

/// Returns custom dictionary specs targeting the given slot.
fn specs_for_slot(
    specs: &[CustomDictSpec],
    slot: DictSlot,
) -> impl Iterator<Item = &CustomDictSpec> {
    specs.iter().filter(move |spec| spec.slot == slot)
}

/// Applies custom dictionary specs to raw dictionary pairs before building `DictMaxLen`.
///
/// Custom entries are merged at pair level so that `DictMaxLen::build_from_pairs()`
/// can rebuild max lengths and starter indexes from the final merged dictionary.
fn apply_custom_pairs(
    mut base_pairs: Vec<(String, String)>,
    specs: &[CustomDictSpec],
    slot: DictSlot,
) -> Vec<(String, String)> {
    for spec in specs_for_slot(specs, slot) {
        match spec.mode {
            CustomDictMode::Append => {
                let mut map: FxHashMap<String, String> = base_pairs.into_iter().collect();

                for (k, v) in &spec.pairs {
                    map.insert(k.clone(), v.clone());
                }

                base_pairs = map.into_iter().collect();
            }

            CustomDictMode::Override => {
                base_pairs = spec.pairs.clone();
            }
        }
    }

    base_pairs
}

impl Default for DictionaryMaxlength {
    /// Creates an empty `DictionaryMaxlength` with all dictionaries initialized
    /// to `DictMaxLen::default()`.
    ///
    /// This is primarily used as a fallback when dictionary loading fails, or
    /// for testing and placeholder scenarios where real dictionary data is not needed.
    ///
    /// Most users should prefer `DictionaryMaxlength::new()` or `from_zstd()` to load
    /// real data. This implementation ensures structural completeness but contains no mappings.
    fn default() -> Self {
        let dicts = Self {
            st_characters: DictMaxLen::default(),
            st_phrases: DictMaxLen::default(),
            ts_characters: DictMaxLen::default(),
            ts_phrases: DictMaxLen::default(),
            tw_phrases: DictMaxLen::default(),
            tw_phrases_rev: DictMaxLen::default(),
            tw_variants_phrases: DictMaxLen::default(),
            tw_variants: DictMaxLen::default(),
            tw_variants_rev: DictMaxLen::default(),
            tw_variants_rev_phrases: DictMaxLen::default(),
            hk_phrases: DictMaxLen::default(),
            hk_phrases_rev: DictMaxLen::default(),
            hk_variants_phrases: DictMaxLen::default(),
            hk_variants: DictMaxLen::default(),
            hk_variants_rev: DictMaxLen::default(),
            hk_variants_rev_phrases: DictMaxLen::default(),
            jps_characters: DictMaxLen::default(),
            jps_characters_rev: DictMaxLen::default(),
            jps_phrases: DictMaxLen::default(),
            seal_characters: DictMaxLen::default(),
            seal_characters_rev: DictMaxLen::default(),
            seal_variants: DictMaxLen::default(),
            seal_variants_rev: DictMaxLen::default(),
            st_punctuations: DictMaxLen::default(),
            ts_punctuations: DictMaxLen::default(),
            // runtime-only cache (serde-skipped)
            unions: Default::default(),
        };

        dicts.finish()
    }
}

/// Error type for dictionary loading, parsing, and serialization.
///
/// `DictionaryError` is used by the crate's dictionary APIs to wrap
/// low-level I/O failures, CBOR (de)serialization errors, and plaintext
/// dictionary format issues. It provides a single, ergonomic error type that
/// integrates with standard Rust error handling (`?`, `std::error::Error`).
///
/// # Variants
///
/// - [`DictionaryError::IoError`]
///   - Wraps a low-level [`io::Error`] from file access, reading, or writing,
///     or an [`io::ErrorKind::InvalidData`] error for an invalid in-memory
///     custom dictionary pair.
///
/// - [`DictionaryError::CborParseError`]
///   - Wraps a [`serde_cbor::Error`] that occurred while serializing or
///     deserializing CBOR dictionary data.
///
/// - [`DictionaryError::LoadFileError`]
///   - Reports a logical or format error while parsing a plaintext dictionary
///     file line-by-line (such as a missing TAB separator or invalid custom pair). Carries the
///     file path, the 1-based line number, and a short human-readable message.
///
/// # Usage
///
/// This error type is returned by methods such as:
///
/// - [`DictionaryMaxlength::from_zstd()`]
/// - [`DictionaryMaxlength::load_cbor_compressed()`]
/// - [`DictionaryMaxlength::from_dicts()`]
///
/// It also implements [`From`] for [`io::Error`] and [`serde_cbor::Error`],
/// allowing you to use the `?` operator directly on I/O and CBOR operations.
#[derive(Debug)]
pub enum DictionaryError {
    /// Low-level I/O error or invalid in-memory custom dictionary data.
    IoError(io::Error),

    /// CBOR serialization or deserialization failure.
    CborParseError(serde_cbor::Error),

    /// Text dictionary (.txt) format error while loading or parsing a file line-by-line.
    LoadFileError {
        /// Path of the dictionary file where the error occurred.
        path: String,
        /// 1-based line number in the file.
        lineno: usize,
        /// Short human-readable description of the issue.
        message: String,
    },
}

impl std::fmt::Display for DictionaryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DictionaryError::IoError(e) => write!(f, "I/O error: {}", e),
            DictionaryError::CborParseError(e) => write!(f, "Failed to parse CBOR: {}", e),
            DictionaryError::LoadFileError {
                path,
                lineno,
                message,
            } => {
                write!(f, "Error in {} at line {}: {}", path, lineno, message)
            }
        }
    }
}

impl Error for DictionaryError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            DictionaryError::IoError(e) => Some(e),
            DictionaryError::CborParseError(e) => Some(e),
            DictionaryError::LoadFileError { .. } => None,
        }
    }
}

// Automatic conversions for ergonomic `?` usage.
impl From<io::Error> for DictionaryError {
    fn from(err: io::Error) -> Self {
        DictionaryError::IoError(err)
    }
}

impl From<serde_cbor::Error> for DictionaryError {
    fn from(err: serde_cbor::Error) -> Self {
        DictionaryError::CborParseError(err)
    }
}
