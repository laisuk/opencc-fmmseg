# opencc-fmmseg

[![GitHub release](https://img.shields.io/github/v/release/laisuk/opencc-fmmseg?sort=semver)](https://github.com/laisuk/opencc-fmmseg/releases)
[![Crates.io](https://img.shields.io/crates/v/opencc-fmmseg)](https://crates.io/crates/opencc-fmmseg)
[![Docs.rs](https://docs.rs/opencc-fmmseg/badge.svg)](https://docs.rs/opencc-fmmseg)
![Crates.io](https://img.shields.io/crates/d/opencc-fmmseg)
[![Latest Downloads](https://img.shields.io/github/downloads/laisuk/opencc-fmmseg/latest/total.svg)](https://github.com/laisuk/opencc-fmmseg/releases/latest)
[![License](https://img.shields.io/crates/l/opencc-fmmseg)](https://github.com/laisuk/opencc-fmmseg/blob/master/LICENSE)
![Build Status](https://github.com/laisuk/opencc-fmmseg/actions/workflows/build_test.yml/badge.svg)

**opencc-fmmseg** is a high-performance Rust-based engine for Chinese text conversion.    
It combines [OpenCC](https://github.com/BYVoid/OpenCC)'s lexicons with an
optimized [Forward Maximum Matching (FMM)](https://en.wikipedia.org/wiki/Maximum_matching) algorithm to deliver fast,
accurate, and deployment-friendly conversion — with **no runtime I/O required**.

### ✨ Key Capabilities

- 🔁 **Traditional ↔ Simplified Chinese conversion**
- 🔤 **Lexicon-based word segmentation (FMM)**
- ⚡ **No runtime dictionary file I/O (embedded Zstd)**
- 🧩 **Easy integration via Rust, C/C++, and Python bindings**

### 🎯 Ideal For

- NLP preprocessing pipelines
- OCR and subtitle post-processing
- Ebook / document conversion (EPUB and Office)
- Cross-platform CLI tools and system integration

---

## 🦀 Example (Rust)

```rust
use opencc_fmmseg::OpenCC;

fn main() {
    let input = "汉字转换测试";
    let opencc = OpenCC::new();
    let output = opencc.convert(input, "s2t", false);
    println!("{}", output);  // 漢字轉換測試
}
```

---

## 📦 Download

Grab the latest version for your platform from the [**Releases**](https://github.com/laisuk/opencc-fmmseg/releases)
page:

| Platform   | Download Link                                                                                        |
|------------|------------------------------------------------------------------------------------------------------|
| 🪟 Windows | [opencc-fmmseg-{latest}-windows-x64.zip](https://github.com/laisuk/opencc-fmmseg/releases/latest)    |
| 🐧 Linux   | [opencc-fmmseg-{latest}-linux-x64.tar.gz](https://github.com/laisuk/opencc-fmmseg/releases/latest)   |
| 🍎 macOS   | [opencc-fmmseg-{latest}-macos-arm64.tar.gz](https://github.com/laisuk/opencc-fmmseg/releases/latest) |

Each archive contains:

```bash
README.txt
version.txt
bin/ # Command-line tools
lib/ # Shared library (.dll / .so / .dylib)
include/ # C API header + C++ helper header
```

## ✨ Features

- 📦 **Unified CLI & Library** — Convert between Simplified and Traditional Chinese via a single, consistent interface.
- 🔍 **Lexicon-driven segmentation** — Uses `OpenCC` dictionaries with maximum-matching (FMM) and phrase-level masking
  for
  accurate linguistic conversion.
- ⚡ **High performance** — Optimized with **Rayon parallelism**, private bit-mask gating, and zero-copy string views for
  near-native throughput.
- 🧠 **Smart gating engine** — Automatically skips impossible probes using global and per-starter length masks, ensuring
  consistent O (n) scaling.
- 🧩 **Modular integration** — Usable as a **Rust crate**, **C API (FFI)**, or **Qt/.NET/Python binding** with identical
  behavior across platforms.
- 🛠️ **Lightweight runtime** — Pure Rust core with embedded dictionaries and no runtime dictionary I/O.
- 📄 **Cross-platform ready** — Builds cleanly on **Windows**, **Linux**, and **macOS** (x86_64 / ARM64), with CLI and
  shared-library distributions.

---

## Live Demo

Try **opencc-fmmseg** directly in your browser:

👉 **[Open CJK Conversion Tool](https://laisuk.github.io/opencc-fmmseg-wasm/)**

Convert Simplified/Traditional Chinese text interactively with support for multiple conversion configurations, custom
dictionaries, Unicode compatibility normalization, and DeTofu processing.

The browser demo also supports:

- **Document conversion:** Convert TXT, Markdown, DOCX, XLSX, PPTX, ODT, ODS, ODP, and EPUB files while preserving
  supported document structures and formatting.
- **Text extraction:** Extract text from EPUB, DOCX, ODT, and PDF files directly into the editor for further Chinese
  conversion.
- **PDF processing:** Extract PDF text using PDFium, with optional CJK paragraph reflow, page headers, custom heading
  patterns, and untrusted text filtering.
- **PDF-to-TXT conversion:** Drop a PDF into the document conversion area to extract its text, apply `OpenCC`
  conversion,
  and download the result as UTF-8 TXT.
- **Encoding detection:** Automatically detect common CJK text encodings, including UTF-8, UTF-16, GB18030, Big5, and
  Shift-JIS.

All processing runs **locally in your browser using WebAssembly**. Files are never uploaded to a server. PDFium and
document extraction components are loaded on demand.

The demo is powered by [`opencc-fmmseg-wasm`](https://github.com/laisuk/opencc-fmmseg-wasm), which uses `opencc-fmmseg`
as its Chinese conversion backend, alongside reusable Rust document extraction helpers and PDFium for PDF text
extraction.

---

## Installation

```bash
git clone https://github.com/laisuk/opencc-fmmseg
cd opencc-fmmseg
cargo build --release --workspace
```

---

## 📚 Library Usage

Add `opencc-fmmseg` to your project's `Cargo.toml`.

```toml
[dependencies]
opencc-fmmseg = "0.13.2"
```

### Small Seal Script and dictionary generation

The Rust API supports all 24 configurations through `OpenccConfig`, string names,
and direct helpers. The Seal configurations are `s2seal`, `t2seal`, `seal2s`, and `seal2t`.

```rust
use opencc_fmmseg::{OpenCC, OpenccConfig};

fn main() {
    let converter = OpenCC::new();
    let seal = converter.convert_with_config("小篆", OpenccConfig::T2seal, false);
    assert_eq!(converter.seal2t(&seal, false), "小篆");
}
```

Unmapped characters pass through unchanged. Seal output needs a font covering
its characters. Dictionary mappings can be many-to-one, so arbitrary round trips
are not guaranteed to preserve the original text.

**Migration from v0.12:** `DictionaryMaxlength::save_cbor_compressed` now requires
`dictionary-build`. Enable it only when generating compressed dictionary artifacts:

```toml
[dependencies]
opencc-fmmseg = { version = "0.13.2", features = ["dictionary-build"] }
```

Normal conversion, custom overlays, compressed dictionary loading, and uncompressed
CBOR serialization remain available without this feature. Runtime decompression
uses the built-in pure-Rust decoder; the feature enables the native Zstandard encoder.
See the [public API reference](https://docs.rs/opencc-fmmseg) and
[custom dictionary guide](CUSTOM_DICT_USER_GUIDE.md).

### Public Rust API paths

The crate root is the single public entry point. Import supported APIs directly from `opencc_fmmseg`, including the
advanced dictionary types:

```rust
use opencc_fmmseg::{
    DictMaxLen, DictionaryError, DictionaryMaxlength,
};

fn main() -> Result<(), DictionaryError> {
    let dict = DictMaxLen::build_from_pairs(vec![("汉".into(), "漢".into())]);
    assert_eq!(dict.get(&['汉']), Some("漢"));
    let _dictionary = DictionaryMaxlength::default();
    Ok(())
}
```

`DictMaxLen` keeps its backing map and matching indexes private. Use
`build_from_pairs`, `append_pairs`, and `replace_pairs` for safe updates, and
`get`, `iter`, `len`, `is_empty`, `min_key_len`, and `max_key_len` for read-only inspection.

Implementation modules and accelerators such as `dictionary_lib`,
`dictionary_maxlength`, `starter_union`, and `StarterUnion` are private. Downstream code should not use their former
nested paths; the crate-root re-exports above are the supported, docs.rs-visible dictionary API.

All direct Rust conversion helpers use the same `(input, punctuation)` shape. For example:

```rust
use opencc_fmmseg::OpenCC;

fn main() {
    let converter = OpenCC::new();

    assert_eq!(converter.s2t("“汉字”", true), "「漢字」");
    assert_eq!(converter.t2tw("“滑鼠”", true), "「滑鼠」");
    assert_eq!(converter.jp2t("“広国”", false), "“廣國”");
}
```

The `punctuation` argument is required on every direct helper. Set it to `true` to normalize punctuation for the output
style, or `false` to preserve punctuation. The configuration-based `convert(...)` and `convert_with_config(...)` APIs
retain their existing signatures.

Then use it in your code:

```rust
use opencc_fmmseg::{OpenCC};
use opencc_fmmseg::OpenccConfig;

fn main() {
    // ---------------------------------------------------------------------
    // Sample UTF-8 input (same spirit as C / C++ demos)
    // ---------------------------------------------------------------------
    let input_text = "意大利邻国法兰西罗浮宫里收藏的“蒙娜丽莎的微笑”画像是旷世之作。";

    println!("Text:");
    println!("{}", input_text);
    println!();

    // ---------------------------------------------------------------------
    // Create OpenCC instance
    // ---------------------------------------------------------------------
    let converter = OpenCC::new();

    // Detect script
    let input_code = converter.zho_check(input_text);
    println!("Text Code: {}", input_code);

    // ---------------------------------------------------------------------
    // Test 1: Legacy string-based config (convert)
    // ---------------------------------------------------------------------
    let config_str = "s2twp";
    let punct = true;

    println!();
    println!(
        "== Test 1: convert(config = \"{}\", punctuation = {}) ==",
        config_str, punct
    );

    let output1 = converter.convert(input_text, config_str, punct);
    println!("Converted:");
    println!("{}", output1);
    println!("Converted Code: {}", converter.zho_check(&output1));
    println!(
        "Last Error: {}",
        OpenCC::get_last_error().unwrap_or_else(|| "<none>".to_string())
    );

    // ---------------------------------------------------------------------
    // Test 2: Strongly typed config (convert_with_config)
    // ---------------------------------------------------------------------
    let config_enum = OpenccConfig::S2twp;

    println!();
    println!(
        "== Test 2: convert_with_config(config = {:?}, punctuation = {}) ==",
        config_enum, punct
    );

    let output2 = converter.convert_with_config(input_text, config_enum, punct);
    println!("Converted:");
    println!("{}", output2);
    println!("Converted Code: {}", converter.zho_check(&output2));
    println!(
        "Last Error: {}",
        OpenCC::get_last_error().unwrap_or_else(|| "<none>".to_string())
    );

    // ---------------------------------------------------------------------
    // Test 3: Invalid config (string) — self-protected
    // ---------------------------------------------------------------------
    let invalid_config = "what_is_this";

    println!();
    println!(
        "== Test 3: invalid string config (\"{}\") ==",
        invalid_config
    );

    let output3 = converter.convert(input_text, invalid_config, true);
    println!("Returned:");
    println!("{}", output3);
    println!(
        "Last Error: {}",
        OpenCC::get_last_error().unwrap_or_else(|| "<none>".to_string())
    );

    // ---------------------------------------------------------------------
    // Test 4: Clear last error and verify state reset
    // ---------------------------------------------------------------------
    println!();
    println!("== Test 4: clear_last_error() ==");

    OpenCC::clear_last_error();

    println!(
        "Last Error after clear: {}",
        OpenCC::get_last_error().unwrap_or_else(|| "<none>".to_string())
    );

    // ---------------------------------------------------------------------
    // Summary
    // ---------------------------------------------------------------------
    println!();
    println!("All tests completed.");
}

```

Output:

```
Text:
意大利邻国法兰西罗浮宫里收藏的“蒙娜丽莎的微笑”画像是旷世之作。

Text Code: 2

== Test 1: convert(config = "s2twp", punctuation = true) ==
Converted:
義大利鄰國法蘭西羅浮宮裡收藏的「蒙娜麗莎的微笑」畫像是曠世之作。
Converted Code: 1
Last Error: <none>

== Test 2: convert_with_config(config = S2twp, punctuation = true) ==
Converted:
義大利鄰國法蘭西羅浮宮裡收藏的「蒙娜麗莎的微笑」畫像是曠世之作。
Converted Code: 1
Last Error: <none>

== Test 3: invalid string config ("what_is_this") ==
Returned:
Invalid config: what_is_this
Last Error: Invalid config: what_is_this

== Test 4: clear_last_error() ==
Last Error after clear: <none>
```

For additional Rust examples covering custom dictionaries, Unicode compatibility normalization, DeTofu, the recommended
normalization → conversion → DeTofu pipeline, and Small Seal Script conversion, see the full [
`examples/use_opencc_fmmseg_test.rs`](https://raw.githubusercontent.com/laisuk/opencc-fmmseg/master/examples/use_opencc_fmmseg_test.rs)
example.

The extended example includes Tests 5–8 and demonstrates the newer APIs and configurations.

---

## Unicode compatibility normalization

`opencc-fmmseg` provides optional Unicode compatibility normalization as a **pre-processing** step before `OpenCC`
segmentation and conversion. This is useful for legacy text, extracted PDF/document text, and other input that may
contain compatibility or presentation-oriented Unicode forms.

Three Rust APIs are available:

- `OpenCC::normalize_compat(...)` — normalize Unicode CJK Compatibility Ideographs only, using the built-in
  `CJK_Compatibility_Ideographs.txt` table.
- `OpenCC::normalize_unicode_compat(...)` — apply only the curated `Unicode_Compatibility.txt` table.
- `OpenCC::normalize_compat_extended(...)` — apply the full compatibility pre-pass: CJK Compatibility Ideographs plus
  the curated Unicode compatibility table.

The existing `normalize_compat(...)` behavior is unchanged. Callers that want the broader normalization can opt in to
`normalize_compat_extended(...)` without changing existing code.

### CJK Compatibility Ideographs

Some legacy text contains Unicode CJK Compatibility Ideographs such as `金`. These are uncommon in ordinary Chinese
text, but callers that need upstream OpenCC-compatible behavior can normalize them before conversion:

```rust
use opencc_fmmseg::OpenCC;

fn main() {
    let cc = OpenCC::new();
    let normalized = cc.normalize_compat("天龍八部書裡的喬峰是契丹人");

    assert_eq!(normalized, "天龍八部書裡的喬峰是契丹人");
}
```

Use it explicitly before conversion when needed:

```rust
use opencc_fmmseg::{OpenCC, OpenccConfig};

fn main() {
    let cc = OpenCC::new();
    let input = "天龍八部書裡的喬峰是契丹人";
    let normalized = cc.normalize_compat(input);
    let converted = cc.convert_with_config(&normalized, OpenccConfig::T2s, false);

    assert_eq!(converted, "天龙八部书里的乔峰是契丹人");
}
```

### Extended Unicode compatibility normalization

`normalize_compat_extended(...)` combines the CJK Compatibility Ideograph table with the curated
`Unicode_Compatibility.txt` mappings. The extended table covers selected Unicode radicals, glyph variants, punctuation
forms, and known text-extraction artifacts useful when cleaning Chinese text from documents and PDFs.

```rust
use opencc_fmmseg::OpenCC;

fn main() {
    let cc = OpenCC::new();

    let normalized = cc.normalize_compat_extended("天龍八部書裡的聼眾");
    assert_eq!(normalized, "天龍八部書裡的聽眾");
}
```

The extended normalization can be used in the same pre-processing pipeline before conversion:

```rust
use opencc_fmmseg::{OpenCC, OpenccConfig};

fn main() {
    let cc = OpenCC::new();
    let input = "天龍八部書裡的聼眾";

    let normalized = cc.normalize_compat_extended(input);
    let converted = cc.convert_with_config(&normalized, OpenccConfig::T2s, false);

    assert_eq!(converted, "天龙八部书里的听众");
}
```

For advanced callers that need only the curated table, `normalize_unicode_compat(...)` intentionally skips the CJK
Compatibility Ideograph table:

```rust
use opencc_fmmseg::OpenCC;

fn main() {
    let cc = OpenCC::new();

    assert_eq!(cc.normalize_unicode_compat("聼"), "聽");
    assert_eq!(cc.normalize_unicode_compat("金"), "金");
    assert_eq!(cc.normalize_compat_extended("金"), "金");
}
```

All curated extended mappings are one Unicode scalar value to one Unicode scalar value. Unmapped characters are
preserved unchanged. These APIs are independent of `OpenCC` conversion dictionaries, segmentation, regional variants,
IDS
handling, script detection, and punctuation conversion.

Compatibility normalization remains optional because it changes Unicode code points and some callers need exact
code-point preservation. The recommended processing order when all compatibility features are needed is:

```text
compatibility normalization -> OpenCC conversion -> DeTofu display fallback
```

Use `normalize_compat(...)` for the standard compatibility-ideograph pass, or `normalize_compat_extended(...)` when
working with broader legacy/document-extraction forms. DeTofu remains a separate **post-processing** display fallback
for rare CJK extension characters.

---

### Borrowing unchanged normalization results

Use `normalize_compat_cow`, `normalize_unicode_compat_cow`, or
`normalize_compat_extended_cow` when a pipeline can accept borrowed text. Each
returns `Cow<'a, str>` borrowing only from its input when no scalar changes.
On the first replacement it allocates, copies the unchanged UTF-8 prefix, and
processes the remaining input. Combined normalization still gives CJK compatibility
mappings precedence and never remaps a replacement through the extended table.

```rust
use opencc_fmmseg::{DetofuLevel, OpenCC};
use std::borrow::Cow;

fn main() {
    let cc = OpenCC::new();
    let normalized = cc.normalize_compat_extended_cow("普通漢字");
    assert!(matches!(normalized, Cow::Borrowed(_)));
    let converted = cc.convert(normalized.as_ref(), "t2s", false);
    let output = match cc.detofu_cow(&converted, DetofuLevel::ExtB) {
        Cow::Borrowed(_) => converted,
        Cow::Owned(output) => output,
    };
    assert_eq!(output, "普通汉字");
}
```

Existing normalization and DeTofu methods still return `String`. Calling
`into_owned()` on a borrowed result also copies it; to save an intermediate
allocation, pass `as_ref()` onward or retain an existing owned buffer as above.
Built-in tables may allocate on first initialization even when the result is borrowed.
`DetofuMap::detofu_cow` supports the same approach with custom mappings. See the
[DeTofu guide](DETOFU_USER_GUIDE.md#borrowed-results-and-buffer-reuse) and
[benchmark review](https://github.com/laisuk/opencc-fmmseg/blob/v0.13.1/benches/allocation_review.md) for details and
measured tradeoffs.

The CLI uses these borrowed paths automatically with its existing normalization
and DeTofu flags. No flags or defaults change, and conversion/punctuation still
runs between normalization and DeTofu. Existing Rust signatures and the C ABI are preserved.

## DeTofu: tofu-safe fallback for rare CJK characters

DeTofu is an optional post-conversion display-compatibility pass for rare CJK extension characters that may render as
tofu boxes on some systems, fonts, browsers, document viewers, mobile devices, or e-book readers.

This is an advanced compatibility feature rather than common `OpenCC` conversion usage. See the
[DeTofu User Guide](DETOFU_USER_GUIDE.md) for Rust APIs, threshold behavior, custom fallback pairs, and custom fallback
files.

---

## 🧩 C/C++ Integration (`opencc_fmmseg_capi`)

You can also use `opencc-fmmseg` via a **C API** for integration with **C/C++ projects**.

The zip includes:

- {lib}`opencc_fmmseg_capi.`{so,dylib,dll}
- C API: `include/opencc_fmmseg_capi.h`
- Header-only C++ helper: `include/OpenccFmmsegHelper.hpp`

### C++ RAII Helper (Recommended)

For C++ projects, `OpenccFmmsegHelper.hpp` provides a **header-only RAII wrapper**
around the C API.

- Owns a native handle created by `opencc_new()`
- Automatically releases it via `opencc_delete()` in `~OpenccFmmsegHelper()`
- Move-only (non-copyable), exception-safe, leak-free
- No manual handle management required
- The ordinary string-view overloads borrow the input by byte length and preserve
  embedded NULs. The helper releases native outputs after constructing the result.

```cpp
#include "OpenccFmmsegHelper.hpp"

OpenccFmmsegHelper opencc;
opencc.setConfigId(OPENCC_CONFIG_S2T);

std::string out = opencc.convert_cfg("汉字转换测试");
```

This helper is a thin, zero-overhead wrapper over the C API and **does not**
require linking against any additional C++ library.

---

### Example 1 (minimal C usage)

```c
#include <stdio.h>
#include "opencc_fmmseg_capi.h"

int main(void) {
    void *handle = opencc_new();

    const char *config = "s2t";
    const char *input  = u8"汉字";

    char *result = opencc_convert(handle, input, config, false);

    printf("Input    : %s\n", input);
    printf("Converted: %s\n", result);

    opencc_string_free(result);
    opencc_delete(handle);
    return 0;
}
```

### Example 2 (detection + conversion)

```c
#include <stdio.h>
#include <stdbool.h>
#include "opencc_fmmseg_capi.h"

int main(int argc, char **argv) {
    void *opencc = opencc_new();

    bool is_parallel = opencc_get_parallel(opencc);
    printf("OpenCC is_parallel: %d\n", is_parallel);

    const char *config = u8"s2twp";
    const char *text   = u8"意大利邻国法兰西罗浮宫里收藏的“蒙娜丽莎的微笑”画像是旷世之作。";

    printf("Text: %s\n", text);

    int code = opencc_zho_check(opencc, text);
    printf("Text Code: %d\n", code);

    char *result = opencc_convert(opencc, text, config, true);
    code = opencc_zho_check(opencc, result);

    char *last_error = opencc_last_error();

    printf("Converted: %s\n", result);
    printf("Text Code: %d\n", code);
    printf("Last Error: %s\n", last_error == NULL ? "No error" : last_error);

    if (last_error != NULL) opencc_error_free(last_error);
    if (result     != NULL) opencc_string_free(result);
    opencc_delete(opencc);

    return 0;
}

```

### Output

```
OpenCC is_parallel: 1
Text: 意大利邻国法兰西罗浮宫里收藏的“蒙娜丽莎的微笑”画像是旷世之作。
Text Code: 2
Converted: 義大利鄰國法蘭西羅浮宮裡收藏的「蒙娜麗莎的微笑」畫像是曠世之作。
Text Code: 1
Last Error: No error
```

### Notes

- `opencc_new()` creates and initializes a new OpenCC-FMMSEG instance.

- `opencc_convert(...)` is the **legacy string-based API**:
    - Uses a string config such as `"s2t"`, `"t2s"`, `"s2twp"`.
    - If the config is invalid, the conversion is **blocked** and an error string (`"Invalid config: ..."`) is returned.
    - On success, any previous error state is automatically cleared.

- `opencc_convert_cfg(...)` is the **recommended API** for new code:
    - Uses a numeric config (`opencc_config_t`) instead of strings.
    - Avoids runtime string parsing and is more FFI-friendly.
    - Invalid configs return a readable error string and set the last error.

- `opencc_convert_cfg_mem(...)` is an **advanced buffer-based API**:
    - Designed for bindings and performance-sensitive code.
    - Uses a size-query + caller-allocated buffer pattern.
    - Output length is **data-dependent and cannot be predicted** without running a first pass of the conversion logic.
    - The required buffer size (including `'\0'`) is reported via `out_required`.
    - The output buffer is **owned and freed by the caller**.
    - For guaranteed success, callers should first perform a **size-query**
      call with `out_buf = NULL` and `out_cap = 0`.
    - For one-pass usage, callers may provide a buffer larger than the input (e.g. input length + ~10%), but must be
      prepared to retry if the buffer is insufficient.
    - This API does **not** replace the `char*`-returning APIs.

- `opencc_convert_cfg_utf8(...)` is an optional single-pass API for
  length-delimited UTF-8. It returns a success flag and an owned
  `opencc_utf8_buffer_t` whose `data` and `len` describe the exact output bytes,
  including embedded NULs. Initialize the descriptor with `{0}`, use its
  byte length when consuming the result, and call `opencc_utf8_buffer_free(&result)`
  before reusing it. Successful empty results have zero length and NULL data.
  On failure, retrieve `opencc_last_error()` on the calling thread.

- `punctuation` accepts standard C Boolean values (`true` / `false`)
  via `<stdbool.h>`.

- `opencc_string_free(...)` must be used to free strings returned by:
    - `opencc_convert(...)`
    - `opencc_convert_cfg(...)`

- `opencc_error_free(...)` frees memory returned by `opencc_last_error()` **only**. It does **not** clear the calling
  thread's error state.

- `opencc_clear_last_error()` clears the **calling thread's C API error state**:
    - It does not affect errors recorded by other threads.
    - After calling this, `opencc_last_error()` will return `"No error"` on that thread.
    - This function **does not free** any previously returned error strings.
    - It cannot replace `opencc_error_free()`.

- `opencc_last_error()` returns the calling thread's most recent C API error:
    - Retrieve it on the same thread immediately after a failed call.
    - Returns an independently allocated string; it does not expose internal thread-local storage.
    - Returns `"No error"` if no error is recorded for that thread.
    - The returned string must always be freed with `opencc_error_free()`.

- `opencc_delete(...)` destroys the `OpenCC` instance and frees its resources.

- `opencc_zho_check(...)` detects the script of the input text:
    - `1` = Traditional Chinese
    - `2` = Simplified Chinese
    - `0` = Other / Undetermined

- Parallel mode can be queried using `opencc_get_parallel()` and modified using `opencc_set_parallel(...)`.

---

## 🚀 CLI Usage

The CLI tool will be located at:

```
target/release/
```

```bash
opencc-rs          # CLI plain text and Office document text converter
opencc-clip        # Convert from clipboard, auto detect config
dict-generate      # Generate dictionary ZSTD, CBOR or JSON files
```

Use `-v` or `--version` with `opencc-rs` and `dict-generate` to print their version information.

## Usage

### `opencc-rs convert`

```
Convert plain text using OpenCC

Usage: opencc-rs.exe convert [OPTIONS] --config <config>

Options:
  -i, --input <file>                  Input file (use stdin if omitted for non-office documents)
  -o, --output <file>                 Output file (use stdout if omitted for non-office documents)
  -c, --config <config>               Conversion configuration (s2t | s2tw | s2twp | s2hk | s2hkp | t2s | t2tw | t2twp | t2hk | t2hkp | tw2s | tw2sp | tw2t | tw2tp | hk2s | hk2sp | hk2t | hk2tp | jp2t | t2jp | s2seal | t2seal | seal2s | seal2t)
  -p, --punct                         Enable punctuation conversion
  -n, --norm-compat                   Normalize CJK Compatibility Ideographs before conversion.
  -E, --norm-compat-extended          Normalize extended Unicode compatibility forms before conversion.
      --detofu [<LEVEL>]              Apply tofu-safe fallback after conversion: all, ext-b, ext-c, ext-d, ext-e, ext-f, ext-g, ext-h, ext-i
      --detofu-file <FILE>            Load additional DeTofu fallback mappings from a UTF-8 text file. Custom mappings override built-in mappings (requires --detofu)
  -D, --custom-dict <SLOT:MODE:FILE>  Custom dictionary file, e.g. HKPhrasesRev:append:my_hk_dict.txt (slot names are ASCII case-insensitive)
      --keep-ids                      Preserve Unicode IDS expressions during conversion
  -q, --quiet                        Suppress input encoding detection messages
      --in-enc <encoding>             Input encoding (default: auto for files, UTF-8 for stdin)
      --out-enc <encoding>            Output encoding: UTF-8, UTF-16LE (Unicode), UTF-16BE, GB18030, GBK, GB2312, Big5, Shift-JIS, etc. (UTF-16 output includes BOM) [default: UTF-8]
  -h, --help                          Print help
```

`--out-enc` accepts `cp1200` and `Unicode` for UTF-16LE and `cp1201` and
`UnicodeFFFE` for UTF-16BE. If a legacy encoding cannot represent a character,
the CLI writes an HTML numeric character reference and warns on stderr.

```bash
opencc-rs convert -c s2t -i input.txt -o output.txt --out-enc UTF-16LE
```

### `opencc-rs office`

```
Convert Office or EPUB documents using OpenCC

Usage: opencc-rs.exe office [OPTIONS] --config <config>

Options:
  -i, --input <file>                  Input file (use stdin if omitted for non-office documents)
  -o, --output <file>                 Output file (use stdout if omitted for non-office documents)
  -c, --config <config>               Conversion configuration (s2t | s2tw | s2twp | s2hk | s2hkp | t2s | t2tw | t2twp | t2hk | t2hkp | tw2s | tw2sp | tw2t | tw2tp | hk2s | hk2sp | hk2t | hk2tp | jp2t | t2jp | s2seal | t2seal | seal2s | seal2t)
  -p, --punct                         Enable punctuation conversion
  -n, --norm-compat                   Normalize CJK Compatibility Ideographs before conversion.
  -E, --norm-compat-extended          Normalize extended Unicode compatibility forms before conversion.
      --detofu [<LEVEL>]              Apply tofu-safe fallback after conversion: all, ext-b, ext-c, ext-d, ext-e, ext-f, ext-g, ext-h, ext-i
      --detofu-file <FILE>            Load additional DeTofu fallback mappings from a UTF-8 text file. Custom mappings override built-in mappings (requires --detofu)
  -D, --custom-dict <SLOT:MODE:FILE>  Custom dictionary file, e.g. HKPhrasesRev:append:my_hk_dict.txt (slot names are ASCII case-insensitive)
  -f, --format <ext>                  Force document format: docx, odt, epub...
  -k, --keep-font                     Preserve original font styles
  -F, --convert-filename              Convert the output filename using the selected OpenCC configuration
  -h, --help                          Print help
```

### `dict-generate`

```
Dict Generator: Dictionary Artifacts Generator from dictionaries in ./dicts/

Usage: dict-generate.exe [OPTIONS]

Options:
  -f, --format <format>               Dictionary format: [zstd|cbor|json] [default: zstd] [possible values: zstd, cbor, json]
      --pretty                        Pretty-print JSON when --format json
  -o, --output <filename>             Write generated dictionary to <filename>. If not specified, a default filename is used.
  -b, --base-dir <dir>                Base directory containing OpenCC dictionary TXT files [default: dicts]
  -D, --custom-dict <SLOT:MODE:FILE>  Custom dictionary file, e.g. HKPhrasesRev:append:my_hk_dict.txt (slot names are ASCII case-insensitive)
  -h, --help                          Print help

Examples:

dict-generate --format cbor --output dictionary_maxlength.cbor
dict-generate --format zstd --output dictionary_maxlength.zstd

The generated CBOR can be loaded with DictionaryMaxlength::deserialize_from_cbor().
```

### Example

#### Plain Text

```bash
./opencc-rs convert -c s2t -i text_simplified.txt -o text_traditional.txt
"俨骖𬴂于上路" | ./opencc-rs convert -c t2s --detofu all
"𣭲毛" | ./opencc-rs convert -c t2s --detofu ext-b --detofu-file custom_tofu.txt
"這個細路哥很靈活" | ./opencc-rs convert -c hk2sp --custom-dict HKPhrasesRev:append:my_hk_dict.txt
```

Example `custom_tofu.txt`:

```text
𣭲	氄	B
```

Example `my_hk_dict.txt`:

```text
# Custom Dictionary
細路哥	小男孩
```

#### Office Documents or EPUB

- Supported OpenDocument formats: `.docx`, `.xlsx`, `.pptx`, `.odt`, `.ods`, `.odp`, `.epub`

```bash
./opencc-rs office -c s2t --punct --format docx -i doc_simplified.docx -o doc_traditional.docx
```

- Supported conversions:
    - `s2t` – Simplified to Traditional
    - `s2tw` – Simplified to Traditional Taiwan
    - `s2twp` – Simplified to Traditional Taiwan with regional terms
    - `s2hk` – Simplified to Traditional Hong Kong
    - `s2hkp` – Simplified to Traditional Hong Kong with regional terms
    - `t2s` – Traditional to Simplified
    - `t2tw` – Traditional to Traditional Taiwan
    - `t2twp` – Traditional to Traditional Taiwan with regional terms
    - `t2hk` – Traditional to Traditional Hong Kong
    - `t2hkp` – Traditional to Traditional Hong Kong with regional terms
    - `tw2s` – Traditional Taiwan to Simplified
    - `tw2sp` – Traditional Taiwan to Simplified with regional terms
    - `tw2t` – Traditional Taiwan to general Traditional
    - `tw2tp` – Traditional Taiwan with regional terms to general Traditional
    - `hk2s` – Traditional Hong Kong to Simplified
    - `hk2sp` – Traditional Hong Kong to Simplified with regional terms
    - `hk2t` – Traditional Hong Kong to general Traditional
    - `hk2tp` – Traditional Hong Kong with regional terms to general Traditional
    - `jp2t` – Japanese Shinjitai to Traditional Chinese
    - `t2jp` – Traditional Chinese to Japanese Shinjitai
    - `s2seal` – Simplified Chinese to Seal script
    - `t2seal` – Traditional Chinese to Seal script
    - `seal2s` – Seal script to Simplified Chinese
    - `seal2t` – Seal script to Traditional Chinese

### Lexicons

By default, it uses bundled OpenCC-compatible lexicons embedded as Zstd, with no runtime dictionary I/O. You can also
provide your own lexicon dictionary generated by the `dict-generate` CLI tool.

For advanced custom dictionaries, `DictionaryMaxlength` supports pair-based and `OpenCC` plaintext file injection,
append/override merge modes, alternate dictionary base directories, and direct `OpenCC::from_dictionary()` construction.
Character, variant, and punctuation slots require one Unicode scalar per key and replacement.
For example, use `STCharacters` for `汉` → `漢` and `STPhrases` for `软件` → `軟體` in the `s2t` pipeline.
File overlays select the first replacement candidate and report the path and line number for invalid entries.

Public `DictSlot` customization includes regional phrase slots such as `HKPhrases` and `HKPhrasesRev`, Japanese
Shinjitai slots exposed as `JPSCharacters`, `JPSCharactersRev`, and `JPSPhrases`, plus phrase-variant slots such as
`TWVariantsPhrases` and `HKVariantsPhrases`, which are applied before variant character fallback. Missing plaintext
`HKPhrases.txt` / `HKPhrasesRev.txt` files are treated as empty slots for backward compatibility. See
the [Custom Dictionary User Guide](CUSTOM_DICT_USER_GUIDE.md).

---

## Project Structure

- `src/lib.rs` – Main library with segmentation logic.
- `capi/opencc-fmmseg-capi` C API source and demo.
- `tools/opencc-rs/src/main.rs` – CLI tool (`opencc-rs`) implementation.
- `dicts/` – `OpenCC` text lexicons which converted into Zstd compressed CBOR format.

## 🛠 Built With

- Rust + Cargo Workspaces
- OpenCC-compatible dictionaries
- Parallelized FMM segmentation
- GitHub Actions cross-platform release automation

---

## 🚀 Benchmark Results: `opencc-fmmseg` Conversion Speed

Tested using [Criterion.rs](https://bheisler.github.io/criterion.rs/book/) on up to 1 million characters with
punctuation disabled (`punctuation = false`), built in **release mode** with **Rayon enabled** via
`cargo +stable bench --bench opencc_fmmseg_bench`.

Results from **v0.11.3** on a normal desktop session with background applications running:

| Input Size | s2t Mean Time | t2s Mean Time |
|------------|--------------:|--------------:|
| 100        |     2.6731 µs |     1.1291 µs |
| 1,000      |     38.596 µs |     26.867 µs |
| 10,000     |     175.94 µs |     119.13 µs |
| 100,000    |     1.0235 ms |     623.20 µs |
| 1,000,000  |     11.548 ms |     7.9065 ms |

---

📊 **Throughput Interpretation**

- **t2s:** ≈ 126 million chars/sec
- **s2t:** ≈ 87 million chars/sec
- Equivalent to **~260–379 MB/s** UTF-8 Chinese text throughput
- ≈ **173–253 full-length novels** (500 k chars each) per second
- ≈ **1 GB of text** converted in under **4 seconds**

At this level, CPU saturation is negligible — **I/O or interop overhead** (file/clipboard/network) usually dominates
runtime.  
The v0.11.3 result is effectively unchanged from the previous 0.9.x large-input benchmark, while carrying expanded
dictionary coverage and additional bundled data. The **mask-first gating** (`key_length_mask` + `starter_len_mask`)
continues to deliver stable near-linear scaling across large text corpora.

![Benchmark Chart](https://raw.githubusercontent.com/laisuk/opencc-fmmseg/master/benches/opencc_fmmseg_benchmark_0113.png)

### 🏅 Highlights

![Safe & Parallel](https://img.shields.io/badge/Safe%20%26%20Parallel-Yes-ff69b4)

---

## Projects That Use opencc-fmmseg

- [opencc-fmmseg-gui](https://github.com/laisuk/opencc-fmmseg-gui): A modern cross-platform Chinese text converter GUI
  built with `Tauri` + `Vite` and powered by the Rust `opencc-fmmseg` engine.

- [opencc-fmmseg-wasm](https://github.com/laisuk/opencc-fmmseg-wasm): WebAssembly bindings for `opencc-fmmseg`,
  providing 24 Chinese conversion configurations, custom dictionaries, Unicode compatibility normalization,
  DeTofu, and Office/EPUB conversion for browsers and JavaScript runtimes. Includes a fully client-side
  [live demo](https://laisuk.github.io/opencc-fmmseg-wasm/) featuring PDFium-powered PDF text extraction,
  CJK paragraph reflow, document text extraction, automatic encoding detection, and a responsive CodeMirror
  editor. Also provides a zero-dependency Node.js CLI.

---

## Credits

- [OpenCC](https://github.com/BYVoid/OpenCC) by [BYVoid](https://github.com/BYVoid) – Lexicon source.

## 📜 License

- MIT License.
- © Laisuk Lai.
- See [LICENSE](./LICENSE) for details.
- See [THIRD_PARTY_NOTICES.md](./THIRD_PARTY_NOTICES.md) for bundled `OpenCC` lexicons (_Apache License 2.0_).

## *💬 Feedback / Contributions*

- Issues, suggestions, and constructive feedback are welcome.
- If you find this tool useful, please ⭐ star the repo or fork it.
