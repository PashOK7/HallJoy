# Compact control fonts

The two original font files in this directory come from
[Microsoft Selawik 1.01](https://github.com/microsoft/Selawik/releases/tag/1.01).
The [license and copyright](../../../THIRD_PARTY_NOTICES.md#microsoft-selawik)
are included with every application and package. Upstream
[license](https://github.com/microsoft/Selawik/blob/89362e84731d1f5777fa078fd4d5ebbd339e4378/LICENSE.txt).
The license is SIL OFL 1.1 with the Reserved Font Name Selawik.
The two faces are unmodified. Keep these files together with the notice.
No system font from Windows is copied into the program.

| File | SHA-256 |
| --- | --- |
| [Selawik_Release.zip](https://github.com/microsoft/Selawik/releases/download/1.01/Selawik_Release.zip) | 3f62c51e05e3b5a1e6241cf92a371f0be2ea1183aa87b30718bbd40832a8d423 |
| selawk.ttf | e9d98518d8ac2817782a9a382430463a2e0793ea68350b695bb727d9a830ee1c |
| selawkb.ttf | f0db5e174a90e0956ad7d2844bdca1d5e6da92ec65b2c04e57ba9b180668c904 |
| Upstream LICENSE.txt | 77b7c2506d4efb22e09c8ccf10159f4956eab3ef7c007fef95de136bcf45300c |

## Interface fallback fonts

The renamed HallJoyFallback subsets in `fallback/` come from Noto Sans,
Arabic, Bengali, Devanagari, JP, KR, SC and TC in the
[Google Fonts OFL directory](https://github.com/google/fonts/tree/main/ofl).
See [licenses and attribution](../../../THIRD_PARTY_NOTICES.md#noto-interface-fonts).
The source SHA-256 values are pinned in `tools/subset_language_fonts.py`.
With fonttools 4.60.1 installed, run
`python tools/subset_language_fonts.py PATH_TO_GOOGLE_FONTS/ofl NEW_OUTPUT_DIR`.
Review the files before replacing the subsets. Run the desktop language
coverage checks whenever the catalog or any font changes. Normal builds
require neither Python font packages nor network access for fonts.
