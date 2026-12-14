# STPhrases second-scalar gate experiment

The retained implementation is V1, with a dictionary identity guard and cache invalidation after dictionary index rebuilds. The baseline is master at 6859cea5ac4e977dd3f1f6671606b786a72dadcd. V2 is rejected. This branch is for local review.

## Implementation and review

V1 builds one lazy 128 KiB bit table from the loaded STPhrases keys. A bucket selected by the first Unicode scalar contains bits for possible second scalars. Collisions can only admit extra dictionary probes. The FMM loop evaluates the filter after the existing union and dictionary starter/length checks, on its first eligible STPhrases candidate of length at least two, then reuses the verdict for the remaining lengths at that input position. The existing dictionary priority, candidate ordering, segmentation, and final hash-map lookup are preserved.

The S2T-style rounds currently put STPhrases first. The final implementation also checks the identity of dictionary zero once at dispatch before entering the gated loop. If the order changes, it takes the ungated path. A regression test puts a different phrase dictionary first and confirms that a prefix present only in that dictionary still converts.

The plain and punctuation-enabled unions share an immutable filter initialized through OnceLock. Custom pair and custom file append/override rebuild the affected dictionary indexes and invalidate the union cache. The index rebuild entry point also invalidates the cache, including when finish is used after replacing a public dictionary slot. A test warms both punctuation variants before modifying the slot, then verifies that the rebuilt union has a new filter. The focused conversion tests cover embedded, plaintext, and CBOR loading, a 72-scalar key, supplementary scalars, append, override, and empty reset. The filter is rebuilt from the effective runtime dictionary and is excluded from the serialized format. There are no probe counters, timing hooks, public knobs, or V2 activation code in the shipped conversion path.

## Original warm experiments

Seven paired trials per case used the same release profile and inputs. The original V1 large S2T/S2TW/S2TWP rows gained 9.7–15.1% on ChangFeng and 5.7–17.3% on extracted 56-books. Mixed Chinese/ASCII lost 5.4–8.4%, and the phrase-heavy synthetic case lost 3.8–7.8%. Two separate S2T diagnostics attributed 51.5–52.9% fewer eligible STPhrases hash probes to V1 on the large literary inputs, versus 11.4% on mixed input. V1's first S2T call paid about 0.32 ms of lazy construction.

V2 tried enabling the gate only when at least two distinct multi-scalar STPhrases lengths fit the current cap. The rerun tested baseline, V1, and V2 together. V2 still gained 2.4–10.4% on large literary cases, but mixed input lost 6.2–13.9% against baseline. V2 versus V1 mixed-input medians ranged from −0.9% to +1.3%, with all paired IQRs crossing zero. It performed 10,000 mixed-input activation checks to skip 1,000 prefix checks and restored 1,000 of the dictionary hashes avoided by V1. The equal-probe control had a paired median change of −3.8% [−5.9%, +1.1%]. V2 also added 64 KiB of persistent payload, and first-use median latency increased from 0.566 to 0.834 ms in the three-build run. This cost produced no consistent mixed-input gain and reduced several literary gains.

## Final validation methodology

The final comparisons use the baseline and hardened V1 built independently with Rust 1.100.0, locked dependencies, and the same release profile. The Office measurements invoke this repository's real opencc-rs office command on the original packages, with four Rayon threads, including process startup, loading, ZIP unpacking, XML conversion, repacking, and file I/O. Each fixture and configuration uses seven paired fresh processes. Archive parity compares uncompressed member bytes. The short-text benchmark uses a warmed serial converter and nine pairs of fresh processes. Each timing window is at least 55 ms. The WASM benchmark uses release wasm32-unknown-unknown builds of the Rust core called through a small serial Node/V8 harness, outside browser integration and JavaScript text decoding. It uses seven paired trials. Brackets show the first and third quartiles. Percentage changes use matched trials, with positive values indicating faster conversion.

## Package-level Office and EPUB conversion

| Office fixture / config | N | Baseline ms [Q1, Q3] | V1 ms [Q1, Q3] | V1 paired throughput change (%) [Q1, Q3] |
|---|---:|---:|---:|---:|
| 56-books s2t | 7 | 1089.4 [1081.8, 1118.9] | 1068.5 [1058.9, 1084.4] | 2.9 [1.5, 4.9] |
| 56-books s2twp | 7 | 1148.0 [1140.0, 1191.3] | 1144.3 [1118.1, 1161.8] | 3.3 [0.9, 4.7] |
| OneDay s2t | 7 | 40.1 [40.0, 42.2] | 40.1 [39.3, 40.5] | 0.0 [-0.7, 4.9] |
| large-doc s2t | 7 | 152.2 [149.2, 157.1] | 152.9 [151.0, 154.9] | 1.2 [-1.6, 2.1] |
| slides s2t | 7 | 41.6 [37.9, 42.7] | 39.8 [39.6, 41.1] | -1.3 [-6.5, 10.6] |
| sheet s2t | 7 | 39.0 [37.6, 41.7] | 40.1 [38.8, 40.9] | 1.6 [-3.7, 4.8] |

All six fixture/configuration pairs produced identical ZIP member names and contents across baseline and V1 in every trial. The final packaged archives were also identical byte for byte. Each 56-books output had 1,750 members, of which 1,509 differed from the input. The OneDay DOCX, PPTX, and XLSX each had one converted member. The synthetic large DOCX had one member and no converted text. On this host, the practical EPUB speedup was about 3%, while the small Office cases were dominated by fresh-process and dictionary startup costs.

## Repeated native short-text conversion

| Short input / config | N | Baseline ns per call [Q1, Q3] | V1 ns per call [Q1, Q3] | V1 paired throughput change (%) [Q1, Q3] |
|---|---:|---:|---:|---:|
| short-zh s2t | 9 | 620 [595, 640] | 605 [544, 610] | 1.6 [-2.7, 17.1] |
| short-zh s2tw | 9 | 839 [833, 860] | 791 [776, 835] | 7.0 [-1.1, 10.2] |
| short-zh s2twp | 9 | 927 [910, 950] | 870 [862, 888] | 5.1 [2.4, 10.8] |
| short-zh t2s | 9 | 222 [221, 223] | 226 [224, 227] | -0.6 [-2.8, -0.1] |
| short-mixed s2t | 9 | 465 [461, 506] | 475 [471, 490] | -1.2 [-2.2, 3.2] |
| short-mixed s2tw | 9 | 811 [801, 865] | 836 [822, 893] | -1.5 [-6.4, -0.3] |
| short-mixed s2twp | 9 | 921 [886, 932] | 938 [910, 994] | -1.8 [-6.3, -0.6] |
| short-mixed t2s | 9 | 353 [324, 364] | 347 [333, 364] | -1.3 [-3.1, 1.0] |
| ascii s2t | 9 | 377 [374, 403] | 400 [394, 420] | -2.8 [-7.9, -2.2] |
| ascii s2tw | 9 | 734 [726, 768] | 787 [772, 816] | -7.2 [-8.1, -2.4] |
| ascii s2twp | 9 | 812 [799, 845] | 844 [807, 875] | -1.3 [-7.6, 1.3] |
| ascii t2s | 9 | 373 [369, 383] | 398 [391, 415] | -6.3 [-11.1, -3.1] |

The short Chinese input gained 1.6–7.0% in the three S2T configurations, with paired IQRs crossing zero for S2T and S2TW. The mixed short input lost 1.2–1.8%, and the ASCII input lost 1.3–7.2%, in those configurations. This does not reproduce the full size of the earlier long mixed-input loss, but confirms that deployment workload matters. T2S performs no gate checks. The ASCII T2S control also drifted downward in this sub-microsecond benchmark, so the size of an individual short-call difference cannot be attributed solely to the gate.

## WebAssembly

Node v26.15.0 ran the Rust release module with serial conversion. Baseline and V1 produced byte-identical results on all eight input/configuration pairs. Timed conversion excludes copying input into module memory and decoding output in JavaScript. The constructor measurement precedes the lazy first gate build.

| WASM short input | N | Baseline ns per call [Q1, Q3] | V1 ns per call [Q1, Q3] | V1 paired throughput change (%) [Q1, Q3] |
|---|---:|---:|---:|---:|
| short-zh | 7 | 770 [743, 784] | 731 [720, 784] | 2.5 [0.0, 3.4] |
| short-mixed | 7 | 542 [538, 558] | 589 [577, 606] | -5.4 [-9.0, -4.6] |
| ascii | 7 | 323 [321, 361] | 364 [349, 375] | -7.3 [-10.1, -1.0] |
| supplementary | 7 | 378 [373, 395] | 440 [432, 451] | -12.3 [-18.3, -10.2] |

| WASM literary input | N | Baseline MiB/s [Q1, Q3] | V1 MiB/s [Q1, Q3] | V1 paired throughput change (%) [Q1, Q3] |
|---|---:|---:|---:|---:|
| 56-books-s2t | 7 | 40.9 [40.4, 40.9] | 46.0 [42.9, 46.2] | 11.4 [8.6, 13.4] |
| 56-books-s2tw | 7 | 36.1 [35.8, 36.5] | 40.4 [39.2, 40.7] | 10.9 [6.8, 12.5] |
| 56-books-s2twp | 7 | 31.7 [31.2, 32.1] | 34.9 [33.9, 35.1] | 8.6 [6.9, 9.9] |
| 56-books-t2s | 7 | 198.6 [196.1, 198.8] | 193.7 [186.0, 197.3] | -0.9 [-3.4, 1.1] |

| WASM constructor | N | Baseline ms [Q1, Q3] | V1 ms [Q1, Q3] | V1 paired throughput change (%) [Q1, Q3] |
|---|---:|---:|---:|---:|
| init | 7 | 34.7 [23.0, 35.3] | 34.7 [24.8, 36.9] | -13.1 [-35.7, 42.3] |

The large literary gain carried over to WASM, with paired median gains of 8.6–11.4% in the three target configurations. Short mixed and ASCII cases were 5.4% and 7.3% slower, and the tested supplementary-containing short phrase was 12.3% slower. These are Node/V8 core measurements on a single host. The WASM module grew from 1,177,963 to 1,179,345 bytes.

## Disposition and evidence

Retain V1 for manual review as the stronger literary candidate. Package-level gains are smaller than raw text gains, and V1 has reproducible short-input and mixed-input costs. V2 remains rejected. The evidence bundle contains both original reports, raw samples and diagnostics, local fixture hashes, the baseline archive, the original V1 and V2 source overlays, and the hardened V1 source overlay.



## Final regression verification

- The stable workspace suite recorded 393 passed and 23 ignored.
- The Rust 1.75.0 all-features workspace test command used by CI, excluding doctests, recorded 363 passed and 10 ignored. The separate Rust 1.75.0 core crate suite, including doctests, recorded 274 passed and 18 ignored. A Rust 1.75.0 library check for wasm32-unknown-unknown passed.
- All nine Python regression tests passed against a freshly built V1 C API DLL loaded from a scratch package.
- Text parity passed all 88 comparisons against the original master outputs, covering both corpora, six configurations, punctuation on and off, and serial and parallel settings. Repeated native short-text results also matched baseline, and the WASM test independently matched all eight cases.
- Baseline and master still refer to the same commit. The experiment branch and its changes are local and unstaged.

