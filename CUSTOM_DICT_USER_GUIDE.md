# CUSTOM_DICT_USER_GUIDE.md

This guide explains how to extend the `opencc-fmmseg` conversion dictionaries from Rust, C, or C++ with custom terms
while keeping normal OpenCC behavior and terminology intact.

## Overview

Custom dictionaries let you add or adjust conversion entries used by `opencc-fmmseg` during Chinese text conversion.
They are useful when the built-in OpenCC lexicons are correct in general, but your application needs a few
domain-specific terms, regional preferences, or project-specific overrides.

Common use cases include:

- enterprise terminology
- regional terms
- subtitle corrections
- OCR post-processing
- game localization
- AI terminology
- NLP preprocessing
- personal phrase preferences

The custom dictionary system extends OpenCC lexicons. It does not replace the OpenCC conversion model or introduce a
separate conversion engine. Custom entries are merged into selected OpenCC dictionary slots, then used by the normal
optimized conversion pipeline.

After custom dictionaries are loaded, `DictionaryMaxlength` automatically rebuilds the maximum phrase lengths, starter
indexes, and derived lookup structures needed by the FMM engine. Conversion remains the same high-level operation:
create an `OpenCC` instance, choose a config such as `s2t` or `t2s`, and convert text.

## OpenCC Compatibility

`opencc-fmmseg` uses standard OpenCC-style plaintext dictionary files. No proprietary custom dictionary format is
required, and existing OpenCC dictionary text files remain compatible.

The expected file format is:

```text
source<TAB>target
```

Example:

```text
帕兰蒂尔	柏蘭蒂爾
人工智能	人工智慧
```

Parsing behavior:

- Lines starting with `#` are ignored.
- Empty lines are ignored.
- A UTF-8 BOM is stripped from the first data line when present.
- Trailing line whitespace, including `\r`, is stripped.
- The first whitespace-separated token after the TAB is used as the target.
- A non-comment data line without a TAB separator is treated as malformed.

This matches OpenCC dictionary philosophy: dictionaries are simple source-to-target mappings, grouped by conversion
role.

## Understanding Dictionary Slots

Choosing the correct slot is the most important part of custom dictionary usage.

OpenCC dictionaries are not one global map. They are grouped into slots that serve different conversion directions and
conversion stages. A custom entry only affects conversions that use the slot you selected.

For example, `STPhrases` and `TSPhrases` are different slots:

- `STPhrases` means Simplified to Traditional phrase mappings.
- `TSPhrases` means Traditional to Simplified phrase mappings.

Putting a Simplified-to-Traditional phrase into `TSPhrases` may produce no effect for `s2t`, because `s2t` does not use
that slot for phrase conversion.

| Slot                   | Direction / Role                                   | Intended Usage                                                                                   | Example Pair                                       |
|------------------------|----------------------------------------------------|--------------------------------------------------------------------------------------------------|----------------------------------------------------|
| `STCharacters`         | Simplified -> Traditional characters               | Single-character Simplified-to-Traditional mappings                                              | `汉 -> 漢`                                         |
| `STPhrases`            | Simplified -> Traditional phrases                  | Multi-character phrase and terminology conversion for `s2t`, `s2tw`, `s2hk`, and related configs | `帕兰蒂尔 -> 柏蘭蒂爾`                             |
| `TSCharacters`         | Traditional -> Simplified characters               | Single-character Traditional-to-Simplified mappings                                              | `漢 -> 汉`                                         |
| `TSPhrases`            | Traditional -> Simplified phrases                  | Multi-character phrase and terminology conversion for `t2s`, `tw2s`, `hk2s`, and related configs | `人工智慧 -> 人工智能`                             |
| `TWPhrases`            | Traditional -> Taiwan phrases                      | Taiwan phrase preferences layered onto Traditional output                                        | `滑鼠 -> 滑鼠`                                     |
| `TWPhrasesRev`         | Taiwan -> Traditional reverse phrases              | Reverse phrase normalization from Taiwan-specific wording                                        | `-{Taiwan term}- -> -{Traditional term}-`          |
| `HKPhrases`            | Traditional -> Hong Kong phrases                   | Hong Kong phrase preferences layered onto Traditional output                                     | `小女孩 -> 妹丁`                                   |
| `HKPhrasesRev`         | Hong Kong -> Traditional reverse phrases           | Reverse phrase normalization from Hong Kong-specific wording                                     | `妹丁 -> 小女孩`                                   |
| `TWVariants`           | Traditional -> Taiwan variants                     | Taiwan regional character variants                                                               | `-{Traditional variant}- -> -{Taiwan variant}-`    |
| `TWVariantsPhrases`    | Traditional -> Taiwan phrase variants              | Taiwan regional phrase variants applied before character fallback                                | `-{Traditional phrase}- -> -{Taiwan phrase}-`      |
| `TWVariantsRev`        | Taiwan -> Traditional reverse variants             | Reverse conversion from Taiwan variants                                                          | `-{Taiwan variant}- -> -{Traditional variant}-`    |
| `TWVariantsRevPhrases` | Taiwan -> Traditional reverse phrase variants      | Reverse phrase-level Taiwan variants                                                             | `-{Taiwan phrase}- -> -{Traditional phrase}-`      |
| `HKVariants`           | Traditional -> Hong Kong variants                  | Hong Kong regional character variants                                                            | `-{Traditional variant}- -> -{Hong Kong variant}-` |
| `HKVariantsPhrases`    | Traditional -> Hong Kong phrase variants           | Hong Kong regional phrase variants applied before character fallback                             | `-{Traditional phrase}- -> -{Hong Kong phrase}-`   |
| `HKVariantsRev`        | Hong Kong -> Traditional reverse variants          | Reverse conversion from Hong Kong variants                                                       | `-{Hong Kong variant}- -> -{Traditional variant}-` |
| `HKVariantsRevPhrases` | Hong Kong -> Traditional reverse phrase variants   | Reverse phrase-level Hong Kong variants                                                          | `-{Hong Kong phrase}- -> -{Traditional phrase}-`   |
| `JPSCharacters`        | Japanese Shinjitai characters                      | Japanese Shinjitai character mappings                                                            | `-{old form}- -> -{new form}-`                     |
| `JPSCharactersRev`     | Japanese Shinjitai reverse characters              | Japanese Shinjitai reverse character mappings                                                    | `-{Traditional form}- -> -{Japanese form}-`        |
| `JPSPhrases`           | Japanese Shinjitai phrases                         | Japanese Shinjitai phrase mappings                                                               | `-{old phrase}- -> -{new phrase}-`                 |
| `SealCharacters`       | Seal -> regular-script transcriptions              | Used by `seal2s` and `seal2t`                                                                    | Seal character -> transcription                    |
| `SealCharactersRev`    | Regular-script transcriptions -> Seal              | Used by `s2seal` and `t2seal`                                                                    | Transcription -> Seal character                    |
| `SealVariants`         | Traditional forms -> regular-script transcriptions | Variant bridging before Seal output                                                              | Same-character variant mapping                     |
| `SealVariantsRev`      | Regular-script transcriptions -> Traditional forms | Variant bridging after Seal input                                                                | Same-character reverse variant mapping             |
| `STPunctuations`       | Simplified -> Traditional punctuation              | Punctuation conversion for Simplified-to-Traditional workflows                                   | `“ -> 「`                                          |
| `TSPunctuations`       | Traditional -> Simplified punctuation              | Punctuation conversion for Traditional-to-Simplified workflows                                   | `「 -> “`                                          |

These are the canonical public slot names used by the Rust API and CLI. CLI slot parsing is ASCII case-insensitive and
ignores surrounding whitespace. Physical dictionary filenames are separate implementation details: for example, the
`JPSCharacters`, `JPSCharactersRev`, and `JPSPhrases` slots are loaded from the existing
`JPShinjitaiCharacters.txt`, `JPShinjitaiCharactersRev.txt`, and `JPShinjitaiPhrases.txt` files. As of v0.12.0, neither
the physical filename stems nor names with the `.txt` suffix are accepted as slot identifiers.

For most terminology customization:

- Use `STPhrases` for Simplified-to-Traditional terms.
- Use `TSPhrases` for Traditional-to-Simplified terms.
- Use `TWVariantsPhrases`, `TWVariants`, or `TWPhrases` only when you specifically need Taiwan regional behavior.
- Use `HKPhrases`, `HKPhrasesRev`, `HKVariantsPhrases`, or `HKVariants` only when you specifically need Hong Kong
  regional behavior.
- Use punctuation slots only for punctuation conversion behavior.

If a custom entry appears to do nothing, first check that it was placed in the slot used by your conversion config.

### Single-scalar custom entries

The following character-level slots require exactly one Unicode scalar in each custom source key and effective
replacement.

- `STCharacters`, `TSCharacters`
- `HKVariants`, `HKVariantsRev`, `TWVariants`, `TWVariantsRev`
- `JPSCharacters`, `JPSCharactersRev`
- `SealCharacters`, `SealCharactersRev`, `SealVariants`, `SealVariantsRev`
- `STPunctuations`, `TSPunctuations`

The bundled character-level dictionaries conform to this contract. Identity mappings such as `漢 -> 漢` and
supplementary Unicode mappings such as `𠀀 -> 𠮷` are valid. A sequence of more than one Unicode scalar is invalid
even when it displays as a single grapheme.

In-memory custom pairs use the supplied replacement string as-is. For a custom plaintext file, the existing first
whitespace-separated replacement candidate is validated. Additional candidates are ignored as usual. For example,
`汉<TAB>漢 漢字` is valid because the selected replacement is `漢`, while `汉<TAB>漢字 漢` is invalid.

This contract is scoped to construction-time and post-load custom dictionary specifications. Invalid in-memory pairs
return
`DictionaryError::IoError` with `InvalidData`. Invalid file entries return `DictionaryError::LoadFileError` with the
file path and line number. Append, override, empty reset, and duplicate handling continue to follow the existing merge
rules. Phrase slots such as `STPhrases`, `TWVariantsPhrases`, and `JPSPhrases` support multi-scalar mappings.

### TWVariantsPhrases / HKVariantsPhrases

Regional phrase-level variant retention dictionaries applied before single-character regional variant conversion.

These dictionaries help preserve region-specific phrase semantics before fallback character-level conversion occurs. Use
`TWVariantsPhrases` for Taiwan regional phrase variants and `HKVariantsPhrases` for Hong Kong regional phrase variants
when the phrase should win over character-level `TWVariants` or `HKVariants` entries.

## Custom Dictionary Merge Modes

Custom entries are merged into a slot with one of two modes.

### Append

`CustomDictMode::Append` merges custom pairs into the selected slot. If the same source key appears more than once, the
later value wins. The construction-time `from_dicts_custom()` helper applies the same source-key behavior while building
each slot from the built-in OpenCC pairs plus custom pairs.

Use append when you want to extend OpenCC without replacing the selected slot.

```rust
use opencc_fmmseg::{
    CustomDictMode, CustomDictSpec, DictSlot, DictionaryMaxlength, OpenCC,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dictionary = DictionaryMaxlength::from_dicts_custom(&[
        CustomDictSpec {
            slot: DictSlot::STPhrases,
            pairs: vec![("帕兰蒂尔".to_string(), "柏蘭蒂爾".to_string())],
            mode: CustomDictMode::Append,
        },
    ])?;

    let opencc = OpenCC::from_dictionary(dictionary);
    println!("{}", opencc.convert("帕兰蒂尔", "s2t", false));

    Ok(())
}
```

### Override

In the post-load APIs, `CustomDictMode::Override` clears the selected slot first, then inserts the custom pairs. The
construction-time `from_dicts_custom()` helper applies custom values while building the standard dictionary set.

Use override when your project intentionally replaces the selected built-in slot with a custom dictionary.

```rust
use opencc_fmmseg::{
    CustomDictMode, CustomDictSpec, DictSlot, DictionaryMaxlength, OpenCC,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dictionary = DictionaryMaxlength::from_dicts_custom(&[
        CustomDictSpec {
            slot: DictSlot::STPhrases,
            pairs: vec![("人工智能".to_string(), "人工智慧".to_string())],
            mode: CustomDictMode::Override,
        },
    ])?;

    let opencc = OpenCC::from_dictionary(dictionary);
    println!("{}", opencc.convert("人工智能公司", "s2t", false));

    Ok(())
}
```

## Pair-Based Custom Dictionaries

Use `CustomDictSpec` when you already have dictionary pairs in memory.

This is suitable for:

- embedded applications
- WebAssembly
- database-loaded terms
- generated dictionaries
- tests
- `include_str!()` workflows
- environments where file I/O is unavailable or undesirable

### Single Phrase Override

```rust
use opencc_fmmseg::{
    CustomDictMode, CustomDictSpec, DictSlot, DictionaryMaxlength, OpenCC,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dictionary = DictionaryMaxlength::from_dicts_custom(&[
        CustomDictSpec {
            slot: DictSlot::STPhrases,
            pairs: vec![("帕兰蒂尔".to_string(), "柏蘭蒂爾".to_string())],
            mode: CustomDictMode::Override,
        },
    ])?;

    let opencc = OpenCC::from_dictionary(dictionary);
    let output = opencc.convert("帕兰蒂尔是一家AI公司。", "s2t", false);

    println!("{output}");
    Ok(())
}
```

### Multiple Slots

Add entries to each direction separately. `STPhrases` does not automatically imply `TSPhrases`.

```rust
use opencc_fmmseg::{
    CustomDictMode, CustomDictSpec, DictSlot, DictionaryMaxlength, OpenCC,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dictionary = DictionaryMaxlength::from_dicts_custom(&[
        CustomDictSpec {
            slot: DictSlot::STPhrases,
            pairs: vec![("云原生平台".to_string(), "雲原生平台".to_string())],
            mode: CustomDictMode::Append,
        },
        CustomDictSpec {
            slot: DictSlot::TSPhrases,
            pairs: vec![("雲原生平台".to_string(), "云原生平台".to_string())],
            mode: CustomDictMode::Append,
        },
    ])?;

    let opencc = OpenCC::from_dictionary(dictionary);

    println!("{}", opencc.convert("云原生平台", "s2t", false));
    println!("{}", opencc.convert("雲原生平台", "t2s", false));

    Ok(())
}
```

### Runtime-Generated Dictionaries

```rust
use opencc_fmmseg::{
    CustomDictMode, CustomDictSpec, DictSlot, DictionaryMaxlength, OpenCC,
};

fn enterprise_terms() -> Vec<(String, String)> {
    vec![
        ("知识图谱平台".to_string(), "知識圖譜平台".to_string()),
        ("智能体编排".to_string(), "智慧體編排".to_string()),
    ]
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dictionary = DictionaryMaxlength::from_dicts_custom(&[
        CustomDictSpec {
            slot: DictSlot::STPhrases,
            pairs: enterprise_terms(),
            mode: CustomDictMode::Append,
        },
    ])?;

    let opencc = OpenCC::from_dictionary(dictionary);
    println!("{}", opencc.convert("知识图谱平台支持智能体编排。", "s2t", false));

    Ok(())
}
```

### Dynamically Generated Pairs

```rust
use opencc_fmmseg::{
    CustomDictMode, CustomDictSpec, DictSlot, DictionaryMaxlength, OpenCC,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let product_names = ["HyperGraph", "ModelOps", "VectorHub"];

    let pairs = product_names
        .iter()
        .map(|name| (name.to_string(), name.to_string()))
        .collect::<Vec<_>>();

    let dictionary = DictionaryMaxlength::from_dicts_custom(&[
        CustomDictSpec {
            slot: DictSlot::STPhrases,
            pairs,
            mode: CustomDictMode::Append,
        },
    ])?;

    let opencc = OpenCC::from_dictionary(dictionary);
    println!("{}", opencc.convert("HyperGraph 与 VectorHub", "s2t", false));

    Ok(())
}
```

## File-Based Custom Dictionaries

Use `CustomDictFileSpec` when your custom entries live in OpenCC-style plaintext files.

```rust
use opencc_fmmseg::{
    CustomDictFileSpec, CustomDictMode, DictSlot, DictionaryMaxlength, OpenCC,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dictionary = DictionaryMaxlength::from_dicts_custom_files(&[
        CustomDictFileSpec {
            slot: DictSlot::STPhrases,
            files: vec!["custom_dicts/company_st_phrases.txt"],
            mode: CustomDictMode::Override,
        },
    ])?;

    let opencc = OpenCC::from_dictionary(dictionary);
    println!("{}", opencc.convert("帕兰蒂尔是一家人工智能公司。", "s2t", false));

    Ok(())
}
```

### Single File

`custom_dicts/company_st_phrases.txt`:

```text
# Simplified -> Traditional enterprise terms
帕兰蒂尔	柏蘭蒂爾
人工智能公司	人工智慧公司
```

Rust:

```rust
use opencc_fmmseg::{
    CustomDictFileSpec, CustomDictMode, DictSlot, DictionaryMaxlength, OpenCC,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dictionary = DictionaryMaxlength::from_dicts_custom_files(&[
        CustomDictFileSpec {
            slot: DictSlot::STPhrases,
            files: vec!["custom_dicts/company_st_phrases.txt"],
            mode: CustomDictMode::Override,
        },
    ])?;

    let opencc = OpenCC::from_dictionary(dictionary);
    println!("{}", opencc.convert("人工智能公司", "s2t", false));

    Ok(())
}
```

### Multiple Files

Files are loaded sequentially in the order provided. After all files for a spec are parsed, their pairs are merged into
the target slot using the selected mode.

```rust
use opencc_fmmseg::{
    CustomDictFileSpec, CustomDictMode, DictSlot, DictionaryMaxlength, OpenCC,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dictionary = DictionaryMaxlength::from_dicts_custom_files(&[
        CustomDictFileSpec {
            slot: DictSlot::STPhrases,
            files: vec![
                "custom_dicts/brand_terms.txt",
                "custom_dicts/product_terms.txt",
                "custom_dicts/subtitle_fixes.txt",
            ],
            mode: CustomDictMode::Append,
        },
    ])?;

    let opencc = OpenCC::from_dictionary(dictionary);
    println!("{}", opencc.convert("帕兰蒂尔的 HyperGraph 平台", "s2t", false));

    Ok(())
}
```

### Multi-Slot Files

```rust
use opencc_fmmseg::{
    CustomDictFileSpec, CustomDictMode, DictSlot, DictionaryMaxlength, OpenCC,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dictionary = DictionaryMaxlength::from_dicts_custom_files(&[
        CustomDictFileSpec {
            slot: DictSlot::STPhrases,
            files: vec!["custom_dicts/s2t_terms.txt"],
            mode: CustomDictMode::Append,
        },
        CustomDictFileSpec {
            slot: DictSlot::TSPhrases,
            files: vec!["custom_dicts/t2s_terms.txt"],
            mode: CustomDictMode::Append,
        },
        CustomDictFileSpec {
            slot: DictSlot::TWVariants,
            files: vec!["custom_dicts/tw_variants.txt"],
            mode: CustomDictMode::Override,
        },
    ])?;

    let opencc = OpenCC::from_dictionary(dictionary);
    println!("{}", opencc.convert("云原生平台", "s2t", false));
    println!("{}", opencc.convert("雲原生平台", "t2s", false));

    Ok(())
}
```

## Building an OpenCC Instance

`OpenCC::from_dictionary()` creates an `OpenCC` converter from a prepared `DictionaryMaxlength`.

The usual pattern is:

1. Build or load a `DictionaryMaxlength`.
2. Create an `OpenCC` instance with `OpenCC::from_dictionary()`.
3. Convert text normally.

```rust
use opencc_fmmseg::{
    CustomDictMode, CustomDictSpec, DictSlot, DictionaryMaxlength, OpenCC,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dictionary = DictionaryMaxlength::from_dicts_custom(&[
        CustomDictSpec {
            slot: DictSlot::STPhrases,
            pairs: vec![
                ("帕兰蒂尔".to_string(), "柏蘭蒂爾".to_string()),
                ("大语言模型".to_string(), "大型語言模型".to_string()),
            ],
            mode: CustomDictMode::Override,
        },
    ])?;

    let opencc = OpenCC::from_dictionary(dictionary);

    let input = "帕兰蒂尔正在测试大语言模型。";
    let output = opencc.convert(input, "s2t", false);

    println!("{output}");
    Ok(())
}
```

For reverse conversion, add reverse-direction entries to `TSPhrases`:

```rust
use opencc_fmmseg::{
    CustomDictMode, CustomDictSpec, DictSlot, DictionaryMaxlength, OpenCC,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dictionary = DictionaryMaxlength::from_dicts_custom(&[
        CustomDictSpec {
            slot: DictSlot::STPhrases,
            pairs: vec![("大语言模型".to_string(), "大型語言模型".to_string())],
            mode: CustomDictMode::Append,
        },
        CustomDictSpec {
            slot: DictSlot::TSPhrases,
            pairs: vec![("大型語言模型".to_string(), "大语言模型".to_string())],
            mode: CustomDictMode::Append,
        },
    ])?;

    let opencc = OpenCC::from_dictionary(dictionary);

    assert_eq!(opencc.convert("大语言模型", "s2t", false), "大型語言模型");
    assert_eq!(opencc.convert("大型語言模型", "t2s", false), "大语言模型");

    Ok(())
}
```

## Post-Load Customization

Use `with_custom_dicts()` or `with_custom_dict_files()` when you want to start from an already loaded
`DictionaryMaxlength`, such as `from_zstd()`, `deserialize_from_cbor()`,
`load_cbor_compressed()`, or a plaintext dictionary constructor. The returned dictionary is ready to pass into
`OpenCC::from_dictionary()`.

Custom dictionaries use OpenCC-compatible source → target semantics. The selected `DictSlot` still matters because
custom entries affect only that slot and the conversion config path that reads it. Custom dictionaries are applied
before runtime conversion begins.

Append mode merges pairs into the selected slot. When custom pairs conflict with existing entries or with earlier custom
pairs, the later value wins. Override mode clears the selected slot first, then inserts the custom pairs.

Indexes, masks, and length metadata are rebuilt once during customization. After `OpenCC::from_dictionary()` is created,
conversion uses the normal fast immutable lookup path.

### In-Memory Post-Load Pairs

```rust
use opencc_fmmseg::{
    CustomDictMode, CustomDictSpec, DictSlot, DictionaryMaxlength, OpenCC,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let specs = [
        CustomDictSpec {
            slot: DictSlot::STPhrases,
            pairs: vec![
                ("帕兰蒂尔".to_string(), "帕蘭蒂爾".to_string()),
                ("帕兰蒂尔".to_string(), "柏蘭蒂爾".to_string()),
            ],
            mode: CustomDictMode::Append,
        },
    ];

    let dict = DictionaryMaxlength::from_zstd()?.with_custom_dicts(&specs)?;
    let opencc = OpenCC::from_dictionary(dict);

    assert_eq!(opencc.convert("帕兰蒂尔", "s2t", false), "柏蘭蒂爾");
    Ok(())
}
```

### File-Based Post-Load Dictionaries

```rust
use std::fs;

use opencc_fmmseg::{
    CustomDictFileSpec, CustomDictMode, DictSlot, DictionaryMaxlength, OpenCC,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::temp_dir().join("opencc_fmmseg_custom_dict_example");
    fs::create_dir_all(&dir)?;

    let brands = dir.join("brand_terms.txt");
    let products = dir.join("product_terms.txt");

    fs::write(&brands, "帕兰蒂尔\t帕蘭蒂爾\n")?;
    fs::write(&products, "帕兰蒂尔\t柏蘭蒂爾\n大语言模型\t大型語言模型\n")?;

    let file_specs = [
        CustomDictFileSpec {
            slot: DictSlot::STPhrases,
            files: vec![brands, products],
            mode: CustomDictMode::Append,
        },
    ];

    let dict = DictionaryMaxlength::from_zstd()?.with_custom_dict_files(&file_specs)?;
    let opencc = OpenCC::from_dictionary(dict);

    assert_eq!(opencc.convert("帕兰蒂尔的大语言模型", "s2t", false), "柏蘭蒂爾的大型語言模型");
    Ok(())
}
```

### Post-Load Override

```rust
use opencc_fmmseg::{
    CustomDictMode, CustomDictSpec, DictSlot, DictionaryMaxlength, OpenCC,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let specs = [
        CustomDictSpec {
            slot: DictSlot::STPhrases,
            pairs: vec![("人工智能".to_string(), "人工智慧".to_string())],
            mode: CustomDictMode::Override,
        },
    ];

    let dict = DictionaryMaxlength::from_zstd()?.with_custom_dicts(&specs)?;
    let opencc = OpenCC::from_dictionary(dict);

    assert_eq!(opencc.convert("人工智能", "s2t", false), "人工智慧");
    Ok(())
}
```

## C API

The C API provides `opencc_new_custom()` for constructing an immutable converter from the embedded dictionaries plus
in-memory custom mappings. It is the C equivalent of loading the embedded dictionary and applying pair-based custom
dictionaries before creating an `OpenCC` instance.

Include [
`capi/include/opencc_fmmseg_capi.h`](https://github.com/laisuk/opencc-fmmseg/blob/master/capi/include/opencc_fmmseg_capi.h)
and use these types:

| C API type or function      | Purpose                                                                  |
|-----------------------------|--------------------------------------------------------------------------|
| `opencc_custom_pair_t`      | One borrowed, UTF-8 `source`/`target` mapping.                           |
| `opencc_custom_dict_spec_t` | A slot, merge mode, pair-array pointer, and pair count.                  |
| `opencc_dict_slot_t`        | ABI-stable 32-bit slot identifier.                                       |
| `opencc_custom_dict_mode_t` | ABI-stable 32-bit append/override identifier.                            |
| `opencc_new_custom()`       | Copies the specifications and returns a fully initialized converter.     |
| `opencc_delete()`           | Releases a converter created by `opencc_new()` or `opencc_new_custom()`. |

The C slot constants follow the slots described in [Understanding Dictionary Slots](#understanding-dictionary-slots).
Common choices are:

- `OPENCC_DICT_SLOT_ST_PHRASES` for Simplified-to-Traditional terms
- `OPENCC_DICT_SLOT_TS_PHRASES` for Traditional-to-Simplified terms
- `OPENCC_DICT_SLOT_TW_VARIANTS_PHRASES` and `OPENCC_DICT_SLOT_HK_VARIANTS_PHRASES` for regional phrase variants
- `OPENCC_DICT_SLOT_ST_CHARACTERS` and `OPENCC_DICT_SLOT_TS_CHARACTERS` for character mappings

All 21 constants are declared and documented in `opencc_fmmseg_capi.h`. Use the named constants rather than their
numeric values so the intent remains clear.

### C Example

This example adds both directions explicitly and verifies a round trip. Custom dictionaries are directional: adding an
`STPhrases` mapping does not synthesize its `TSPhrases` inverse.

```c
#include <stdbool.h>
#include <stdio.h>
#include <string.h>

#include "opencc_fmmseg_capi.h"

static void print_last_error(void) {
    char *message = opencc_last_error();
    if (message != NULL) {
        fprintf(stderr, "OpenCC error: %s\n", message);
        opencc_error_free(message);
    }
}

int main(void) {
    const opencc_custom_pair_t st_pairs[] = {
        { "帕兰蒂尔", "柏蘭蒂爾" },
        { "软件",     "軟體" }
    };

    const opencc_custom_pair_t ts_pairs[] = {
        { "柏蘭蒂爾", "帕兰蒂尔" },
        { "軟體",     "软件" }
    };

    const opencc_custom_dict_spec_t specs[] = {
        {
            OPENCC_DICT_SLOT_ST_PHRASES,
            OPENCC_CUSTOM_DICT_APPEND,
            st_pairs,
            sizeof(st_pairs) / sizeof(st_pairs[0])
        },
        {
            OPENCC_DICT_SLOT_TS_PHRASES,
            OPENCC_CUSTOM_DICT_APPEND,
            ts_pairs,
            sizeof(ts_pairs) / sizeof(ts_pairs[0])
        }
    };

    void *opencc = opencc_new_custom(
        specs,
        sizeof(specs) / sizeof(specs[0])
    );
    if (opencc == NULL) {
        print_last_error();
        return 1;
    }

    const char *source = "帕兰蒂尔是一家软件公司。";
    char *traditional = opencc_convert_cfg(
        opencc, source, OPENCC_CONFIG_S2T, false
    );
    if (traditional == NULL) {
        print_last_error();
        opencc_delete(opencc);
        return 1;
    }

    char *simplified = opencc_convert_cfg(
        opencc, traditional, OPENCC_CONFIG_T2S, false
    );
    if (simplified == NULL) {
        print_last_error();
        opencc_string_free(traditional);
        opencc_delete(opencc);
        return 1;
    }

    printf("Source:      %s\n", source);
    printf("Traditional: %s\n", traditional);
    printf("Round trip:  %s (%s)\n", simplified,
           strcmp(source, simplified) == 0 ? "PASS" : "FAIL");

    opencc_string_free(simplified);
    opencc_string_free(traditional);
    opencc_delete(opencc);
    return 0;
}
```

Use `opencc_string_free()` only for conversion results and `opencc_error_free()` only for strings returned by
`opencc_last_error()`. `opencc_delete()` is the preferred instance destructor; `opencc_free()` remains only as a
deprecated compatibility alias.

### Direct C API from C++

The same ABI can be called directly from C++. The declarations are C++-safe, but ownership rules remain those of the C
API. The following small RAII aliases make every early return safe:

```cpp
#include <iostream>
#include <memory>

#include "opencc_fmmseg_capi.h"

struct OpenccDeleter {
    void operator()(void *p) const noexcept { opencc_delete(p); }
};

struct OpenccStringDeleter {
    void operator()(char *p) const noexcept { opencc_string_free(p); }
};

using OpenccPtr = std::unique_ptr<void, OpenccDeleter>;
using OpenccStringPtr = std::unique_ptr<char, OpenccStringDeleter>;

int main() {
    const opencc_custom_pair_t pairs[] = {
        { "帕兰蒂尔", "柏蘭蒂爾" },
        { "软件",     "軟體" }
    };
    const opencc_custom_dict_spec_t specs[] = {
        {
            OPENCC_DICT_SLOT_ST_PHRASES,
            OPENCC_CUSTOM_DICT_APPEND,
            pairs,
            sizeof(pairs) / sizeof(pairs[0])
        }
    };

    OpenccPtr opencc(opencc_new_custom(
        specs, sizeof(specs) / sizeof(specs[0])
    ));
    if (!opencc) {
        char *error = opencc_last_error();
        std::cerr << (error != nullptr ? error : "OpenCC initialization failed") << '\n';
        opencc_error_free(error);
        return 1;
    }

    OpenccStringPtr output(opencc_convert_cfg(
        opencc.get(),
        "帕兰蒂尔是一家软件公司。",
        OPENCC_CONFIG_S2T,
        false
    ));
    if (!output) {
        char *error = opencc_last_error();
        std::cerr << (error != nullptr ? error : "OpenCC conversion failed") << '\n';
        opencc_error_free(error);
        return 1;
    }

    std::cout << output.get() << '\n';
    return 0;
}
```

Passing `NULL` to `opencc_delete()`, `opencc_string_free()`, and `opencc_error_free()` is safe, which keeps the custom
deleters simple.

### Header-Only C++ RAII Helper

[
`capi/include/OpenccFmmsegHelper.hpp`](https://github.com/laisuk/opencc-fmmseg/blob/master/capi/include/OpenccFmmsegHelper.hpp)
is the higher-level C++ option. Its custom
dictionary constructor accepts owned `std::string` and `std::vector` values, translates them to the C structs, and
automatically releases the native instance. The helper is movable but not copyable.

```cpp
#include <exception>
#include <iostream>
#include <string>
#include <vector>

#include "OpenccFmmsegHelper.hpp"

int main() {
    try {
        const std::vector<OpenccFmmsegHelper::CustomDictSpec> custom_dicts = {
            {
                OPENCC_DICT_SLOT_ST_PHRASES,
                OPENCC_CUSTOM_DICT_APPEND,
                {
                    { "帕兰蒂尔", "柏蘭蒂爾" },
                    { "软件",     "軟體" }
                }
            },
            {
                OPENCC_DICT_SLOT_TS_PHRASES,
                OPENCC_CUSTOM_DICT_APPEND,
                {
                    { "柏蘭蒂爾", "帕兰蒂尔" },
                    { "軟體",     "软件" }
                }
            }
        };

        const OpenccFmmsegHelper opencc(custom_dicts);
        const std::string source = "帕兰蒂尔是一家软件公司。";
        const std::string traditional =
            opencc.convert_cfg(source, OPENCC_CONFIG_S2T);
        const std::string simplified =
            opencc.convert_cfg(traditional, OPENCC_CONFIG_T2S);

        std::cout << traditional << '\n';
        std::cout << simplified << '\n';
    } catch (const std::exception &error) {
        // Construction and custom-dictionary validation errors throw.
        std::cerr << error.what() << '\n';
        return 1;
    }

    return 0;
}
```

The helper throws `std::runtime_error` if native construction fails. Its conversion methods return a `std::string`; if
the native conversion returns `NULL`, they return the current native error text rather than throwing. Applications that
need a separate success/error channel should use the direct C API.

### C API Ownership and Validation

`opencc_new_custom()` borrows all input pointers only for the duration of the call and copies the specifications, pair
arrays, source strings, and target strings. After successful construction, callers may immediately free, reuse, or let
those inputs go out of scope. The resulting converter and its rebuilt lookup structures remain immutable.

The following inputs are rejected. The constructor returns `NULL`, and the diagnostic can be retrieved with
`opencc_last_error()` on the same calling thread immediately after failure. The returned string is independently
allocated and must be released with `opencc_error_free()`:

- `specs == NULL` when `spec_count > 0`
- an unknown slot or merge-mode value
- `pairs == NULL` when `pair_count > 0`
- a `NULL` source or target pointer
- a source or target that is not valid, null-terminated UTF-8

An empty pair array is valid when `pair_count` is zero. `opencc_new_custom(NULL, 0)` is also valid and is equivalent to
`opencc_new()`.

The C API currently accepts in-memory pairs only. To use an OpenCC plaintext dictionary file from C or C++, parse it
using the rules in [OpenCC Compatibility](#opencc-compatibility), keep the resulting strings alive while building the C
struct arrays, and pass those arrays to `opencc_new_custom()`. The constructor copies the strings before returning.

### C and C++ Build Notes

Link against the `opencc_fmmseg_capi` shared library and make its header available to the compiler. For example, from a
directory containing the header and Windows import library:

```text
gcc -o custom_dict_c custom_dict_c.c -I . -L . -lopencc_fmmseg_capi
g++ -std=c++17 -o custom_dict_cpp custom_dict_cpp.cpp -I . -L . -lopencc_fmmseg_capi
cl /utf-8 /I. custom_dict_c.c /link opencc_fmmseg_capi.dll.lib
cl /std:c++17 /utf-8 /EHsc /I. custom_dict_cpp.cpp /link opencc_fmmseg_capi.dll.lib
```

Keep `opencc_fmmseg_capi.dll` beside the Windows executable or otherwise on the DLL search path. Save source files as
UTF-8 and enable the compiler's UTF-8 source/execution character set when using Chinese literals. The C++ examples use
C++17 deliberately: in C++20, `u8"..."` has type `const char8_t[]` and cannot be passed directly to APIs accepting
`const char *`. Plain UTF-8 literals with `/utf-8`, as shown above, avoid that mismatch.

## Non-BMP / Tofu-Risk Character Fallbacks

Some Unicode characters, especially rare CJK Extension characters outside the Basic Multilingual Plane (BMP), may render
as tofu (`□`) or missing-glyph boxes on older platforms, browsers, embedded systems, PDF renderers, or fonts.

This is primarily a font rendering problem, not a Unicode encoding problem. The text can still be valid Unicode even if
a specific display environment cannot show one of its characters.

Examples:

| Traditional | Simplified | Risk                    |
|-------------|------------|-------------------------|
| `驂騑`      | `骖𬴂`     | `𬴂` may render as tofu |
| `齧合`      | `啮𫜩`     | `𫜩` may render as tofu |

### DeTofu Custom Pairs Are Separate

DeTofu custom pairs are separate from OpenCC custom dictionaries. OpenCC custom dictionaries affect conversion
dictionaries, phrase matching, and replacement behavior. DeTofu custom pairs affect only the optional post-conversion
display fallback pass.

DeTofu does not modify OpenCC dictionary data, segmentation, phrase matching, regional variant selection, punctuation
conversion, or script detection. Use custom dictionaries for linguistic or conversion changes. Use DeTofu custom pairs
or custom fallback files for display compatibility fallbacks.

```rust
use opencc_fmmseg::{DetofuLevel, OpenCC};

fn main() {
    let cc = OpenCC::new();

    let converted = cc.convert("儼驂騑於上路，訪風景於崇阿", "t2s", false);
    let safe = cc.detofu_with_custom_pairs(
        &converted,
        DetofuLevel::ExtB,
        &[('𬴂', '騑')],
    );

    assert_eq!(safe, "俨骖騑于上路，访风景于崇阿");
}
```

In these situations, some applications may prefer a BMP-safe compatibility fallback for specific terms or characters.
Instead of modifying upstream OpenCC dictionaries or maintaining duplicated extension dictionary files, prefer DeTofu
custom pairs or custom fallback files when the goal is display compatibility only.

```rust
use opencc_fmmseg::{DetofuLevel, OpenCC};

fn main() {
    let cc = OpenCC::new();

    let safe = cc.detofu_with_custom_pairs(
        "骖𬴂 啮𫜩",
        DetofuLevel::ExtB,
        &[('𬴂', '騑'), ('𫜩', '齧')],
    );

    assert_eq!(safe, "骖騑 啮齧");
}
```

For a Simplified-to-Traditional conversion change, put Simplified source characters into `STCharacters` or `STPhrases`.
For a Traditional-to-Simplified conversion change, put Traditional source characters into `TSCharacters` or `TSPhrases`.
Choose the slot that matches the direction you want to affect. Use this only when you want OpenCC conversion behavior
itself to change, not just the optional display fallback pass.

This approach:

- keeps upstream OpenCC dictionaries clean
- avoids maintaining duplicated extension dictionary files
- preserves OpenCC-compatible conversion behavior
- allows platform-specific compatibility fallbacks
- can be enabled only when needed

`opencc-fmmseg` intentionally avoids restructuring canonical OpenCC dictionaries solely for rendering limitations on
specific platforms. The engine keeps the original Unicode mappings intact while allowing optional user-controlled
fallback layers through DeTofu.

Advanced users may selectively fall back only specific Unicode ranges or compatibility targets, such as:

- CJK Extension C
- CJK Extension D
- known tofu-risk characters on iOS/macOS
- legacy Windows font compatibility targets

This allows preserving modern Unicode output on capable systems while still supporting older rendering environments.

Notes:

- Tofu (`□`) usually indicates missing font glyph support, not invalid Unicode.
- Modern platforms continue improving Unicode coverage over time.
- Some systems may correctly display one extension block but not another.
- Fallback behavior is entirely optional and user-controlled.

### Practical TSCharacters Fallbacks

`TSCharacters` fallbacks are often the most practical tofu-avoidance layer because rare non-BMP characters may appear
after converting Traditional Chinese to Simplified Chinese.

| Traditional | Default Simplified | Risk                    |
|-------------|--------------------|-------------------------|
| `驂騑`      | `骖𬴂`             | `𬴂` may render as tofu |
| `齧`        | `𫜩`               | `𫜩` may render as tofu |

If your target platform has poor font support for these characters, you can intentionally prefer BMP-safe output for
selected characters:

```rust
use opencc_fmmseg::{
    CustomDictMode, CustomDictSpec, DictSlot, DictionaryMaxlength, OpenCC,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dict = DictionaryMaxlength::from_zstd()?.with_custom_dicts(&[
        CustomDictSpec {
            slot: DictSlot::TSCharacters,
            pairs: vec![
                ("騑".to_string(), "騑".to_string()), // preserve BMP form; avoid 𬴂
                ("齧".to_string(), "啮".to_string()), // BMP-safe fallback; avoid 𫜩
            ],
            mode: CustomDictMode::Append,
        },
    ])?;

    let opencc = OpenCC::from_dictionary(dict);

    assert_eq!(opencc.convert("騑", "t2s", false), "騑");
    assert_eq!(opencc.convert("齧", "t2s", false), "啮");

    Ok(())
}
```

Conceptually:

```text
齧 -> 啮  (avoid 𫜩)
騑 -> 騑  (avoid 𬴂)
```

This lets users deliberately trade some rare canonical Simplified forms for:

- better font compatibility
- reduced tofu risk
- safer browser and mobile rendering
- legacy platform support

For `t2s`, `tw2s`, `tw2sp`, and `hk2s`, the normal T2S conversion stack probes `TSPhrases` before `TSCharacters`. Custom
entries added to `TSCharacters` therefore affect character-level fallback behavior when no longer phrase match takes
precedence. Within `TSCharacters` itself, append mode uses last-wins semantics, so custom fallback entries can override
built-in character mappings in a user-controlled way.

## Alternate Dictionary Directories

`DictionaryMaxlength::from_dicts_at()` loads the standard OpenCC plaintext dictionary set from an alternate base
directory instead of the default `dicts/`.

Use this when you maintain a custom OpenCC dictionary directory, ship dictionaries outside the crate, or need a portable
deployment layout.

Expected structure:

```text
my_opencc_dicts/
  STCharacters.txt
  STPhrases.txt
  TSCharacters.txt
  TSPhrases.txt
  TWPhrases.txt
  TWPhrasesRev.txt
  HKPhrases.txt        # optional; missing file loads as an empty slot
  HKPhrasesRev.txt     # optional; missing file loads as an empty slot
  TWVariantsPhrases.txt
  TWVariants.txt
  TWVariantsRev.txt
  TWVariantsRevPhrases.txt
  HKVariantsPhrases.txt
  HKVariants.txt
  HKVariantsRev.txt
  HKVariantsRevPhrases.txt
  JPShinjitaiCharacters.txt
  JPShinjitaiCharactersRev.txt
  JPShinjitaiPhrases.txt
  STPunctuations.txt
  TSPunctuations.txt
```

Example:

```rust
use opencc_fmmseg::{DictionaryMaxlength, OpenCC};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dictionary = DictionaryMaxlength::from_dicts_at("my_opencc_dicts")?;
    let opencc = OpenCC::from_dictionary(dictionary);

    println!("{}", opencc.convert("汉字转换", "s2t", false));

    Ok(())
}
```

## dict-generate Workflow

For production, prefer generating a compact dictionary artifact from plaintext dictionaries.

Recommended workflow:

```text
custom_dicts/*.txt
    |
    v
dict-generate -b custom_dicts -f zstd
    |
    v
dictionary_maxlength.zstd
    |
    v
deploy artifact
```

During development, plaintext files are convenient because they are easy to review and edit. For deployment, generated
Zstd or CBOR artifacts avoid repeated plaintext parsing and provide faster startup.

### Generate Zstd

```bash
dict-generate --base-dir custom_dicts --format zstd --output dictionary_maxlength.zstd
```

Short form:

```bash
dict-generate -b custom_dicts -f zstd -o dictionary_maxlength.zstd
```

### Generate CBOR

```bash
dict-generate -b custom_dicts -f cbor -o dictionary_maxlength.cbor
```

### Generate JSON

JSON is useful for inspection, debugging, or tooling.

```bash
dict-generate -b custom_dicts -f json -o dictionary_maxlength.json --pretty
```

### Alternate Base Directory

The `-b` / `--base-dir` option points to the directory containing OpenCC dictionary `.txt` files.

```bash
dict-generate --base-dir vendor/opencc-dicts --format zstd
```

### Loading Generated Artifacts

Use the standard artifact loaders for generated dictionaries:

```rust
use opencc_fmmseg::{DictionaryMaxlength, OpenCC};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dictionary = DictionaryMaxlength::load_cbor_compressed("dictionary_maxlength.zstd")?;
    let opencc = OpenCC::from_dictionary(dictionary);

    println!("{}", opencc.convert("汉字转换", "s2t", false));

    Ok(())
}
```

```rust
use opencc_fmmseg::{DictionaryMaxlength, OpenCC};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dictionary = DictionaryMaxlength::deserialize_from_cbor("dictionary_maxlength.cbor")?;
    let opencc = OpenCC::from_dictionary(dictionary);

    println!("{}", opencc.convert("汉字转换", "s2t", false));

    Ok(())
}
```

## Performance Notes

Custom dictionary loading happens during dictionary construction only.  
Pair parsing, file parsing, and merge work are not repeated during each conversion.

After construction:

- maximum phrase lengths are rebuilt
- starter indexes are rebuilt
- union caches are prepared by the normal dictionary pipeline
- conversion uses the same optimized lookup path as built-in dictionaries

For most applications, custom pair merging cost is negligible compared with large conversion workloads.  
If startup time matters, generate and deploy a Zstd or CBOR artifact.

## Limitations and Notes

- Dictionaries are immutable after `OpenCC` construction.
- C API dictionaries created by `opencc_new_custom()` are also immutable and accept in-memory pairs only.
- Runtime hot-reload injection is not currently provided.
- Prepare and customize dictionaries before constructing `OpenCC`.
- Malformed dictionary lines produce errors.
- Choosing the wrong `DictSlot` may produce no effect or unexpected conversion behavior.
- Prefer:
    - `DictionaryMaxlength::from_zstd()?.with_custom_dicts(...)`
    - `DictionaryMaxlength::from_zstd()?.with_custom_dict_files(...)`
    - `DictionaryMaxlength::deserialize_from_cbor(path)?.with_custom_dicts(...)`
- Avoid proliferating loader-specific `*_custom()` constructors.

If you need runtime updates, rebuild a new `DictionaryMaxlength` and create a new `OpenCC` instance.

## Best Practices

- Prefer `CustomDictMode::Append` when you want to add terms while keeping the selected slot intact.
- Use `CustomDictMode::Override` sparingly and document why the selected slot is being replaced.
- Keep enterprise, product, regional, subtitle, OCR, and test terms in separate files.
- Keep direction-specific files separate, such as `s2t_terms.txt` and `t2s_terms.txt`.
- Generate Zstd artifacts for production deployments.
- Test custom conversions with representative input.
- Maintain slot discipline: match the slot to the conversion direction and regional behavior you expect.
- Keep custom dictionaries UTF-8 encoded.
- In C and direct C++, check `opencc_new_custom()` for `NULL` and release the retrieved error with
  `opencc_error_free()`.
- In C and direct C++, pair every successful constructor with `opencc_delete()` and every conversion result with
  `opencc_string_free()`.

## API Reference Summary

| API                                              | Kind     | Purpose                                                                                 |
|--------------------------------------------------|----------|-----------------------------------------------------------------------------------------|
| `CustomDictSpec`                                 | Struct   | Pair-based custom dictionary spec for one `DictSlot`.                                   |
| `CustomDictFileSpec`                             | Struct   | File-based custom dictionary spec for one `DictSlot`.                                   |
| `CustomDictMode`                                 | Enum     | Selects `Append` or `Override` merge behavior.                                          |
| `DictSlot`                                       | Enum     | Identifies the OpenCC dictionary slot to customize.                                     |
| `DictionaryMaxlength::from_dicts_custom()`       | Function | Loads the default plaintext dictionary directory and applies in-memory custom pairs.    |
| `DictionaryMaxlength::from_dicts_custom_files()` | Function | Loads the default plaintext dictionary directory and applies custom OpenCC-style files. |
| `DictionaryMaxlength::from_dicts_at()`           | Function | Loads a complete OpenCC-style dictionary directory from an alternate base path.         |
| `DictionaryMaxlength::with_custom_dicts()`       | Function | Applies in-memory custom pairs to an already loaded dictionary.                         |
| `DictionaryMaxlength::with_custom_dict_files()`  | Function | Applies custom OpenCC-style files to an already loaded dictionary.                      |
| `OpenCC::from_dictionary()`                      | Function | Creates an `OpenCC` converter from a prepared `DictionaryMaxlength`.                    |
| `opencc_custom_pair_t`                           | C struct | Describes one borrowed UTF-8 custom source-target pair.                                 |
| `opencc_custom_dict_spec_t`                      | C struct | Describes the slot, merge mode, and pair array used by the C constructor.               |
| `opencc_new_custom()`                            | C API    | Creates an immutable C API converter with copied in-memory custom mappings.             |
| `opencc_delete()`                                | C API    | Releases a C API converter, including one created with custom mappings.                 |
| `OpenccFmmsegHelper(CustomDictSpec...)`          | C++      | Provides header-only RAII construction and ownership for custom mappings.               |

## Conclusion

Custom dictionaries in `opencc-fmmseg` are designed to extend OpenCC safely. They let you preserve compatibility with
existing OpenCC dictionary ecosystems while adding project-specific terminology, regional preferences, and deployment
workflows.

Use the slot system carefully, choose append or override deliberately, and generate compact artifacts for production
when startup performance matters.
