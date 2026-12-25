# HallJoy 1.7.1 Windows x64 · local preparation · 2026-12-25

The owner paused the broader [Windows parity work](WINDOWS_PARITY_FIXES_2026-12-25.md) for a local Windows package from the current shared Rust sources. Keep [1.7.0](RELEASE_1.7.0_PUBLICATION_2026-12-16.md) as the publication baseline. Review the [draft notes](../releases/RELEASE_NOTES_v1.7.1.md) before any publication. No public release, tag, repository push, message, Sheet edit or non-Windows package is part of this step.

The reference for release changes is commit ea10194 of 1.7.0. The private 1.7.0.0 Rust image immediately before this work had different content. The new Windows file and product version is 1.7.1.0. Both version files use the exact bytes prepared by the release tool. The published index, release state and next-release page remain untouched. Local rollback snapshot `.local/backups/parity-20261225/before_171.zip` contains 1,326 hash-verified files, including the previous working EXE, the shared source at the pause and both version files. SHA-256 `02068f0e703624cf763bdc22f35b2acf724969eac945c8c4e26ed7bc3b09320d`. Check file hashes and preserve subsequent changes before any rollback.

## Compatibility review

Read Main (sheet 0) on 2026-12-25. Checked 683 model rows and their effective status colors. The read-only snapshot is in `.local/backups/parity-20261225/sheet171.json`, SHA-256 `3d83b454b70395e3a13b886b3de6d625f1f681bad75db4c15b889b3f070c1209`. The sheet check passed for 113 Supported layout records and all 285 experimental notice records. Column C on each reviewed row has list validation and the same effective background as B. The following values were read without edits.

| Main row | Model | Status and scope |
| --- | --- | --- |
| 32 | [Akko 5075 V3 HE](AKKO_5075_V3_HE_2026-12-05.md) | Supported USB 2807. Receiver 3151:5038 is experimental. |
| 209, 210 | [Dark Project Frame 83 Fable and Grim](DARK_PROJECT_FRAME83_2026-12-22.md) | No usable analog found on the examined stock firmware. |
| 396 | [IPI Cloud98](IPI_CLOUD98_2026-12-17.md) | Supported USB ANSI. |
| 589 | [MonsGeek FUN60 Pro](FUN60_PRO_2304_2026-10-07.md) | Supported USB. Receiver 3151:5026 with remote 2785 is experimental. |
| 680 | [Redragon K556RGB-M](REDRAGON_K556RGB_M_2026-12-22.md) | Supported wired Dharma ABNT2. |
| 683 | [Redragon K617 HE](REDRAGON_K617_HE_2026-12-22.md) | Implemented, awaiting hardware testing. USB M and MP, ANSI, ISO and ABNT2. |
| 693 | [Redragon Otiim Magnetic K729RGB-M](REDRAGON_OTIIM_K729_2026-12-14.md) | Supported USB. Tester report for ANSI and firmware replay for ABNT2. |

## Checks at the pause

The hidden Windows test surfaces passed 16 desktop and editor steps and 48 extents each on hardware and software with 336 pixels checked per renderer. Transition sampling passed at 60, 144 and 240 Hz. These are isolated numeric checks. No actual OBS recording, physical keyboard run under game load or owner visual acceptance of the new binary is implied. The audit remains paused and the original findings are retained.

## Local result

The ordinary Windows x64 build ran once with `tools/build_release.ps1 -RunNativeChecks` and one Cargo job. Prelink checks, 486 core tests and 197 application tests passed. Ten optional test entries are skipped in those default suites. Four of the hidden renderer tests ran separately before the version change. No physical WinMM or ViGEm device test was requested. Compiler and test jobs shared a 25% CPU limit, below-normal priority and a 6 GiB memory ceiling per job tree. The optimized compiler tree peaked at 1,036.4 MiB commit and the separate reference profile test tree at 5,796.3 MiB.

The Windows dependency check saw 294 first-party files, including 260 from the shared app and core. The candidate passed the complete catalog, 55 command checks with MIDI, 54 reconstructed delivery cases, profile transactions, startup recovery (19 scenarios and repeat startup), and embedded notices for 99 crates. The compiled layout catalog digest was `3106c7efc56c0de00eaa0bcc5998e6acb17805befa87b3620394bb55fb2ede22`. The joint sheet and compiled catalog check passed for 113 Supported entries. The image includes 288 source variants and 248 visible choices. Across the wider experimental list the layout coverage audit counted 88 existing, 44 complete, 149 missing and 4 partial entries. These coverage labels concern physical geometry. All models in the draft keyboard section have presets in the candidate.

The loopback fixture in the release image received 24 Space transitions per transport. Local stream median and maximum were 0.105 ms and 0.180 ms. Long-poll median and maximum were 0.158 ms and 0.225 ms. The times run from test pipe write to receipt from the socket. They exclude hardware sensing, browser composition, OBS and game latency. The client-limit and origin checks also passed. Refresh a previously loaded OBS browser source once.

The publisher replaced the verified working image and restored the previously running app. Path-only inspection found the restored instance at the expected location. `tools/package_release.ps1` created the standard package. An independent check compared all five ZIP entries against their local sources, both checksum manifests, and the optimized, staged, working and packaged binaries. The EXE is 4,255,744 bytes larger than the published 1.7.0 image.

| Artifact | Bytes | SHA-256 |
| --- | ---: | --- |
| `build/bin/Release/x64/HallJoy.exe` | 19,312,128 | `b7afaa8f72d945938b7b48f6aaaa95c7bf342facd59383cd077b99ba54bde017` |
| `build/packages/HallJoy-1.7.1-Windows-x64/HallJoy-1.7.1-Windows-x64.zip` | 9,342,110 | `436b7867f74ba28180a5a5f5cccee3d553db3c69f81044a8199644d226abd9b9` |

For a later approved publication, recheck current keyboard decisions, use the standard publication procedure and require the reviewed executable hash. The archive is a local convenience. The ordinary Windows application remains portable. The local package and the release notes are ready for owner review.

## Publication review, 2026-12-25

The owner tested the areas of concern, reported normal behavior and authorized publication. Keep the remaining audit items open. The Windows package above is the reviewed build. The publication compares its SHA-256 with the tested image before upload and checks the four release asset digests on GitHub. The ZIP stays local.

Rechecked Main sheet 0 before publication. All 683 model rows were unchanged, including the eight rows listed above. List validation and effective colors matched the preparation readback. No status edits were needed. The upstream egui MIT text at revision 44cdd653e2317d300fb8a6c9c36b03f23991e803 matched the staged notice byte for byte. The privacy scan permits its public copyright line only at that path with the pinned file digest. Tests reject a changed file, altered line and another path.
