# Manual layouts from manufacturer photos (2026-12-27)

These presets describe key positions only. They do not identify a keyboard,
read analog travel or change its support status. Select them manually with
**Automatic layout** turned off. None has been checked on hardware.

The drawings and photo references come from [d9911, PR #24](https://github.com/PashOK7/HallJoy/pull/24).
Key codes are the standard usages of the printed labels, not values read from
a device. Vertical spacing of a separated function row is approximate.

| Preset | Keys | Photo source |
| --- | --- | --- |
| IQUNIX EZ75 HE ANSI | 82 | [EZ75 and EZ80](https://iqunix.com/products/iqunix-ez80-he) |
| IQUNIX EZ80 HE ANSI | 87 | [EZ75 and EZ80](https://iqunix.com/products/iqunix-ez80-he) |
| IQUNIX EZ60 HE ANSI | 61 | [EZ60 and EZ63](https://iqunix.com/products/iqunix-ez60-ez63-he) |
| IQUNIX EZ63 HE ANSI | 64 | [EZ60 and EZ63](https://iqunix.com/products/iqunix-ez60-ez63-he) |
| Akko 3061S HE ANSI | 61 | [3061S HE](https://en.akkogear.com/product/3061s-he-shine-through-magnetic-keyboard/) |
| MelGeek MADE84 Pro ANSI | 84 | [MADE84 Pro](https://www.melgeek.com/products/made84-pro) |
| Razer Huntsman V3 HE Magnetic Mini 65% ANSI | 68 | [Mini 65%](https://www.razer.com/sg-en/gaming-keyboards/razer-huntsman-v3-he-magnetic-mini-65-8khz) |
| LUMINKEY Magger68 HE Performance ANSI | 68 | [Magger68 Performance](https://www.luminkey.com/products/magger68-performance-he-magnetic-keyboard) |
| Varmilo Minilo75 HE ANSI | 81 | [Minilo75 HE](https://varmilo.com/products/minilo75-he) |
| EPOMAKER HE30 | 36 | [HE30](https://epomaker.com/products/epomaker-he30) |

The [IQUNIX configurator](https://ez.iqunix.com/) places **Super** at
`03/0B` on EZ63 (ShiftRight, usage 229) and `05/05` on EZ80 (MetaRight,
usage 231). HallJoy uses these physical assignments for bindings. The
[static application data](https://ez.iqunix.com/assets/index-DNzUMZzt.js)
checked on 2026-12-28 had SHA-256
`f191c5e30f684502a838341a1cd868e871ea5e900c4b0f5a238737df935ac17a`.
The actual USB output of remapped keys can differ.

Akko 3061S HE and IQUNIX EZ60 HE use the same drawing. They remain separate
presets because they are different devices.

## Not added

| Keyboard | Open question |
| --- | --- |
| GamaKay TK68 HE | The [photo](https://gamakay.com/es/products/gamakay-tk68-he-65-teclado-personalizado-inalambrico-con-efecto-hall) shows a grave key in place of Esc, and `'` and `;` swapped. Needs codes from a device. |
| Varmilo Muse65 HE | The first key has only a picture, and the right column differs between [versions](https://varmilo.com/products/muse65). |
| Razer Reclusa Mini 65%; Huntsman V3 HE Magnetic Tenkeyless | Rows not yet compared with a photo of the exact model. |
| Keychron Q11 HE 1K; Q16 HE 8K | Need the manufacturer's key map. |
| Lemokey L1 HE; MelGeek Centauri80 HE | Need to separate keys from the roller and screen controls. |
| MelGeek MADE68 Ultra V2; Logitech G515 RAPID TKL | Need a photo of the exact revision and region. |
