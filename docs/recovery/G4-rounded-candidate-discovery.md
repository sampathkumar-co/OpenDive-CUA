# G4 rounded-control review candidate discovery

The review inventory now detects bounded rounded faces, outlined controls, and compact connected high-contrast marks that can represent borderless icons. It merges close inner fill and outer outline proposals, preserves separate neighboring controls, and reports truncation. It still treats icons as unknown marks. The model selects a host-issued ID, and label placement avoids covering the icon. The strict rectangular detector used by action-capable paths retains its existing criteria. Gemini proposals remain review-only.

The previous detector required all pixels along the rectangular perimeter to match one color. Rounded corners violated that requirement on all five archived layouts, and the prior Live replay received no candidate IDs. The revised review inventory distinguishes a symmetric taper from a complete rectangle. Its contrast-based mark proposals tolerate some borderless controls while remaining bounded and query-independent.

## Actual development results

| Cohort | Discovery at IoU ≥ .5 | Gemini 4 Live strict result | Tool latency median / p95 | Full observation median / p95 |
| --- | ---: | ---: | ---: | ---: |
| Same five archived layouts without frame IDs | 3/3 present targets | 5/5, up from 0/5 | 953 / 1,582 ms | 3,451 / 8,561 ms |
| Six public Windows screenshots, first Live run on this cohort | 1/6 | 1/6 | 899 / 1,231 ms | 3,878 / 5,940 ms |
| Existing 32-screen public pilot, offline, prior image-budget adaptation | 1/32, up from 0/32 | Offline only | No model | Collector p95 115.099 ms |
| Same six public screenshots, offline native-scale tiles | 2/6 | Offline only | No model | 217 tiles, zero over budget |

All eleven cloud observations passed host correlation. The archived series located the caption and both padlock positions at IoU 0.984 to 0.985, and correctly rejected the absent and duplicate targets. The fresh series used six different Windows applications from the prepared ScreenSpot-Pro pilot. It succeeded on the EViews Close control. The uncovered targets led to two wrong candidate proposals and three incorrect not_found responses. These are failures for present targets. None became an action.

The fresh cloud run used complete frames resized to the existing pixel and upload budgets. Each of the five missed target boxes fell below the 16-pixel minimum dimension after resizing. The offline native-tile check scanned the whole original screen with a fixed overlapping grid, independent of instructions and reference boxes. It recovered the Illustrator text control and increased EViews overlap to 0.805. The AutoCAD icon reached IoU 0.329 among 1,090 candidates. The other three remained at zero overlap. Native-scale discovery recovered one additional text control, while general real-screen icon discovery remained unresolved. The detector still depends on usable contours or connected contrast, and tile aggregation alone can produce too many choices.

The fixed pilot images and source hashes are in the previously prepared manifest. Full-screen annotations used only candidates discovered from pixels. The experiment retains exact source IDs, model input digests, candidate geometry, and raw tool arguments. It supplies no target coordinates to the model. The result does not meet the original 250 ms perception requirement, including when only post-question proposal latency is counted. Nearest-rank p95 is the observed maximum in these small cohorts. The frozen suite, original failures and thresholds were preserved.

The billing-disabled project handled eleven image uploads without retry or paid fallback. The provider reported 28,246 total tokens on archive replay and 33,337 on the fresh Windows cohort. Remaining free quota was unavailable. No other model, private screenshot, continuous upload, or physical action was used in this pass.

## Reproduction

Use the Windows MSVC release, the existing Python environment with Pillow and websockets, and fresh output paths. The cloud flags require confirmation of the existing billing-disabled project.

```powershell
cargo test --release --target x86_64-pc-windows-msvc --all-features --locked --offline
python -B tools/test_bound_live.py
python -B tools/test_voice_live.py
python -B tools/benchmark_live_candidate_replay.py OPENDIVE_EXE archive-replay.jsonl --confirmed-free-project
python -B tools/benchmark_live_candidate_replay.py OPENDIVE_EXE fresh-windows.jsonl --public-pilot PILOT_DIRECTORY --confirmed-free-project
python -B tools/benchmark_screenspot_candidate_recall.py PILOT_DIRECTORY OPENDIVE_EXE --budget-fit
python -B tools/benchmark_native_tile_recall.py OPENDIVE_EXE PILOT_DIRECTORY native-tile-recall.jsonl
```

The initial release used for inference and 32-image recall reported executable SHA-256 0ea74588a3c1aa6a2c32081abdbf16780b3cb260906b810192d1d69a0ff97079. The regression build later replaced the release artifact. A separate offline check matched the delivered executable's image digests and complete candidate inventories for all eleven model inputs. See evidence/g4-rounded-candidates-dev for raw output and artifact checksums.

The Windows regressions passed 254 Rust tests with 11 ignored. All seven bound-review and annotation tests and all fourteen existing voice tests passed.
