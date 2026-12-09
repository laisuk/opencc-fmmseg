# Rust 1.75.0 compatibility guide

This guide applies to the v0.13.3 source tree. Rust **1.75.0** compatibility is the
development and test baseline for the edition 2021 `opencc-fmmseg` library.
The manifest deliberately omits `rust-version`. A local toolchain override may select Rust 1.75.0 for development; it
does not select a toolchain for downstream applications. This avoids imposing a new Cargo version gate on existing
users, but does not promise that compilers below 1.75.0 can build this release
or its resolved dependencies. Use the repository's
lockfile when reproducing its tested dependency graph. Older releases can have a
different dependency graph and may need their own release-specific guidance.

## What changed in v0.13.3

The exact Rayon dependency pins have been relaxed. The library now declares
`rayon = "1.10"` and no longer declares `rayon-core` directly. This allows
modern downstream applications to resolve newer compatible Rayon versions
without conflicting with the library's previous exact pins.

Rust 1.75.0 remains the development and test baseline. The repository retains
an MSRV-compatible lockfile; legacy downstream applications may need the
explicit compatibility pins described below.

## Reproduce a library build

Install and select the tested toolchain explicitly:

```sh
rustup toolchain install 1.75.0
cargo +1.75.0 --version
rustc +1.75.0 --version
cargo +1.75.0 build --locked -p opencc-fmmseg
```

From a checkout, exercise the supported library feature combinations with:

```sh
cargo +1.75.0 test --locked -p opencc-fmmseg
cargo +1.75.0 test --locked -p opencc-fmmseg --all-features
```

`--locked` prevents Cargo from changing the dependency resolution. It does not
supply missing dependency downloads. Add `--offline` only when the required crates
are already cached. Run these commands from the repository root.

## Features and native build tools

| Configuration    | Available functionality                                               | Native Zstandard build required? |
|------------------|-----------------------------------------------------------------------|----------------------------------|
| Default          | FMM Chinese conversion, normalization, DeTofu and custom dictionaries | No                               |
| `--all-features` | Runtime APIs plus `dictionary-build` pack-generation utilities        | Yes, for compression             |

Runtime dictionary decoding uses the bundled pure Rust Zstandard decoder and
requires no native Zstandard library. Normal target linker/platform tools are
still required. Enabling `dictionary-build` adds the native `zstd` / `zstd-sys`
compression dependency and its build-tool requirements. Pack generation also
requires plaintext dictionary sources, included under `dicts/` in the package.

## Dependency resolution for downstream applications

Starting with v0.13.3, the library declares `rayon = "1.10"` rather than an
exact version pin and no longer declares `rayon-core` directly. This allows
compatible Rayon updates and avoids conflicts with other libraries requiring
newer Rayon versions. Users of modern Rust toolchains do not need additional
Rayon pins for this library.

### Rust 1.75.0 users only

Fresh dependency resolution may select newer Rayon or Rayon Core releases that
require a newer compiler. If needed, add the following compatibility pins to
your application's `Cargo.toml`:

```toml
[dependencies]
opencc-fmmseg = "0.13.3"
rayon = "=1.10.0"
rayon-core = "=1.12.1"
```

Both pins matter: Rayon 1.10.0 can otherwise resolve a newer compatible
`rayon-core` release. These pins address Rayon compatibility only; other
resolved dependencies must also support Rust 1.75.0. If another dependency
requires a newer Rayon version, the application must resolve that conflict
or use a newer toolchain.

Applications targeting Rust 1.75.0 should retain their own compatible
`Cargo.lock` and verify it with Rust 1.75.0. The repository's lockfile does not
control a downstream application's dependency resolution. Library maintainers
should test dependency updates on the MSRV before committing a new lockfile.

If an existing application fails to build, inspect the package and dependency path
reported by Cargo:

```sh
cargo +1.75.0 tree -p opencc-fmmseg
cargo +1.75.0 tree -e features -p opencc-fmmseg
```

For a specific failing dependency, use `cargo +1.75.0 tree -i <crate-name>` from
the application workspace. Check whether the failure is a compiler requirement,
manifest/lockfile format, unavailable dependency download, or missing native tool.
If a compatible dependency version is needed, resolve that package deliberately
and retest; there is no blanket pin or patch list for unrelated application graphs.
A lockfile rewritten by newer Cargo may also use a format older Cargo cannot read;
keep the lockfile compatible with the oldest toolchain you support.

## Repository checks and policy scope

The repository's Build and Test workflow installs Rust 1.75.0 and tests the
locked workspace with all features. Push runs cover libraries, binaries,
integration tests and examples; pull-request and manual runs also include
doctests.

For the same full workspace check locally:

```sh
cargo +1.75.0 test --locked --workspace --all-features
```

The MSRV policy applies to the published Rust library. The current workspace is
also exercised on Rust 1.75 by CI, but companion applications and external front-ends
have their own platform and toolchain requirements. Compiler compatibility does not
establish compatibility with every operating system or target.

An MSRV increase should be an intentional, documented release decision. Retest the
library, feature combinations, documentation, and packaged sources when changing
vendored code or dependencies.
