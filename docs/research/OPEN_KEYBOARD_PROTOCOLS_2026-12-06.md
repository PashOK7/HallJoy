# External keyboard protocol survey — 2026-12-06

## OpenMouse integration

[OpenMouse keyboard-protocol at df812d6](https://github.com/OpenMouse-Project/keyboard-protocol/tree/df812d641bce46f7c3b6b4ff4f3927ede965acc1) supplies independent wire evidence for the M HUB ARM route. Its
[hardware notes](https://github.com/OpenMouse-Project/keyboard-protocol/blob/df812d641bce46f7c3b6b4ff4f3927ede965acc1/docs/mchose-support.md)
report live depth on the Ace 68 Air III `41E4:2132`, plus factory-map reads on
the Ace 68 V2 III `3837:3024` (both firmware build 116). The latter confirms the
map and configuration interface. The live stream check is from the Air III.

- Used the independently read HID usages as a bitmap assertion for both
  built-in maps. All 67 ordinary usages match. The upstream configurator's
  synthetic Fn usage is excluded from HallJoy's analog set.
- Used the 31 data bytes of the
  [Air III device-info reply](https://github.com/OpenMouse-Project/keyboard-protocol/blob/df812d641bce46f7c3b6b4ff4f3927ede965acc1/src/mchose/protocol.test.ts)
  in the existing Rust transport replay. Added the V2 III to the same test
  with build 116 identity and synthetic settings and depth frames. The test
  drives partial and full travel, independent release, neutral output and
  restoration of the flag the session enabled. No OpenMouse code or dependency
  was imported. See the [earlier HallJoy firmware evidence](../current/MCHOSE_ARM_FAMILY_2026-10-02.md).
- ATK/MADLIONS settings reads provide an additional reference for device
  identification and factory maps. The [ATK ledger](https://github.com/OpenMouse-Project/keyboard-protocol/blob/df812d641bce46f7c3b6b4ff4f3927ede965acc1/docs/atk-support.md)
  explicitly excludes live monitoring. The Wuque and Arbiter configuration
  tables also describe thresholds and Rapid Trigger settings.

## Additional sources

| Source | Evidence | Application to HallJoy |
| --- | --- | --- |
| [Aula HERO Configurator](https://github.com/nadsuus/aula-hero-configurator/blob/66b9b6e9ef0460e1f5d964a94ed46d9191bdded1/web/protocol.js#L403-L449) | Confirms the released/bottom order of `94 05`; a separate `98 01` stream supplies firmware-computed depth and ADC side by side. Covers the HERO84 HE family over USB. | Independent comparison for the HERO84 phantom-movement investigation. HallJoy's current `94 02` polling reads normal scan state. Establish session side effects and which variants emit the `98` reports before changing the production route. |
| [OpenHelity](https://github.com/sourgreis/openhelity/blob/d8958a550f5dcb4f5f0a0d03b8ed14f636c48b66/docs/protocol.md#key-travel-telemetry-report-0xa0) | ZUOYA HE30 `19F5:FD50`, 29 populated slots, captured factory actions and live `A0` depth. The author's hardware measurements found 0.02 mm units and roughly 15 ms updates. | Candidate for a new native route. Bytes 14–15 mirror depth on the captured packet, unlike the maximum field used by current M HUB routes. A separate range rule and exact identity are required, plus correct release handling and restoration of the persistent profile flag. This finding applies to the captured ZUOYA unit. |
| [KeyAxis](https://github.com/RigZeeel/KeyAxis/blob/53a7e1b267083ce8a979aea95635a4391962020a/PROTOCOL.md) | Live matrix events from the Redragon M68 / E-YOOSO HZ-68 route on `0416:7372`. Defines separate start/stop requests and a depth of 0–40. | Useful for the Witmod family. The VID/PID and vendor collection are shared with other HallJoy routes, and the startup packet contains per-position actuation data. A verified model identity and physical matrix are needed. |
| [HE Analog Gamepad](https://github.com/adapt-to-it/he-analog-gamepad/tree/6c2baa3e5fa6a5a9a088accd2740b0012ddb21e1) | Physical event-stream captures and maps for several ATTACK SHARK revisions, including R85 HE, X98 HE and X68HE. The R68 HE map comes from a capture; its upstream gameplay confirmation was still pending. | Compare the maps and ranges with our known board IDs. The capture app's event-stream range does not carry over to HallJoy's paged snapshot reader. |
| [Neo65 Analog Driver](https://github.com/nathancblack/neo65-analog-driver/blob/main/PROTOCOL.md) | Independent hardware evidence for live WASD over Neo65 Sonic HE+ `E560:EE65`, with Windows and Linux test reports. | Cross-check the existing Rust reader. The external test confirms four keys. |
| [PadForge protocol reference](https://github.com/hifihedgehog/PadForge/issues/468) | Windows controller remapper with native analog readers. Its [data provenance](https://padforge.org/docs/reference/analog-keyboards-internals/#data-files) pins HallJoy commit [378f9fe](https://github.com/PashOK7/HallJoy/commit/378f9fe) for generated tables, and [the C# RongYuan implementation](https://github.com/hifihedgehog/PadForge/blob/main/PadForge.Engine/Common/AnalogKeyboard/Routes/RongYuanRoutes.cs) credits the HallJoy port. | Trace shared routes back to the original source. PadForge documents simulated tests for its readers and no hardware validation of its own. Its separate Keychron stock firmware analysis identifies K3 HE travel scaling. The [v6.1.0 license](https://github.com/hifihedgehog/PadForge/blob/v6.1.0/LICENSE) credits HallJoy and reproduces AGPL-3.0. The release's [application project](https://github.com/hifihedgehog/PadForge/blob/v6.1.0/PadForge.App/PadForge.App.csproj) references the engine that carries the port. |

The offline Windows run of the shared Rust suite with `portable-hid-catalog`
passed 203 tests. The one WinMM hardware test was skipped by the suite. Both
MCHOSE regressions passed. Only test data and documentation changed.

## HallJoy coverage for Hall Analog Mapper's two models

| Model | HallJoy status in the working source | External evidence |
| --- | --- | --- |
| Everglide AE64 Pro, USB `1CA6:300A` | Eligible for generic SparkLink V2 admission. The Rust reader uses the same `04 03 01 <row>` polling command and requires valid device, layout and live travel replies. No dedicated AE64 Pro layout, named Supported status or HallJoy tester confirmation was found. | [Hall Analog Mapper's AE64 Pro adapter](https://github.com/z750sasr/he-kb-analog-mapper/blob/56fb0598bd690d41d8666e341940679b24925504/he_keyboard_mapper/keyboards/everglide_ae64pro/protocol.py). See also the [HallJoy catalog](../../src/HallJoyProject/HallJoy/sparklink_official_identities.h) and [Rust reader](../../src/HallJoyRust/src/sparklink_hid.rs). |
| EPOMAKER HE30, USB `19F5:FB4C` | No native HallJoy route for this exact USB identity was found. OpenHelity's ZUOYA HE30 `19F5:FD50` is a separate identity. | [Hall Analog Mapper's HE30 adapter](https://github.com/z750sasr/he-kb-analog-mapper/blob/56fb0598bd690d41d8666e341940679b24925504/he_keyboard_mapper/keyboards/he30/protocol.py) documents the `A0` depth reports, mapping triplets and temporary telemetry toggle. |

## Expanded GitHub reader inventory

Repositories below are linked to a source file or a hardware/protocol note. The
wording in the evidence column distinguishes tested depth from protocol claims.
Shared USB identifiers require the model and interface evidence noted below.

### Candidates for new native routes

| Repository | Evidence | Application to HallJoy |
| --- | --- | --- |
| [FIRE68 Configurator](https://github.com/safzanpirani/fire68-configurator/blob/895e5a200bb23bdec11b187369195131d386cb27/PROTOCOL.md#analog-travel-stream) | FIRE68 `373B:104E`. Bench trace shows press, saturation and release in `A0` reports. The runtime command starts the stream with the persistent debug flag off. | Compare the volatile start/stop path with the existing M HUB implementation. Slot index and firmware identity are specific to FIRE68. |
| [APEX Analog Triggers](https://github.com/Adarsh-Aravind/apex-analog-triggers/blob/394e877ef101cc535f3db3dc14c2051a60b8f5c9/apex_triggers/apex.py) | Ant Esports APEX200 `314B:1026`. Working host polls raw ADC pages with `0x5B`. W is hardware-mapped by the author; A/S/D are inferred from keymap order. | Promising read-only route. Complete the physical matrix and static released/bottom evidence for the other keys. |
| [KH75HE-GPE](https://github.com/RishikRVR/KH75HE-GPE/blob/87e91fd106b026f74702343f9a4ee44b44ac6b1f/KH75HE-GPE.py) | Kreo Hive 75 HE `28E9:3201`. Code switches a travel-test mode on the `FF87:0020` output collection and decodes report 7 on `FF88:0021`. | Review the effect of travel-test mode on normal typing. Preserve the separation of command and input interfaces. |
| [COOL 68 Open Driver](https://github.com/fernandoorteganu-glitch/Cool-68-open-driver--EN/blob/8f5ab198f3848b97526214c508d5a8731ff419e4/docs/PROTOCOL.md#live-key-travel) | Dareu COOL 68 `372E:1083`, firmware `0x0124`. Hardware notes show `98 01` frames with current distance and sensor count, about 20 reports/s and at most nine selected positions per request. | Related to the HERO-style stream. Use Dareu's device identity and map. The documentation gives a real update-rate limit. |
| [ZENT75-rs](https://github.com/VolanDeVovan/zent75-rs/blob/b86255980ce29c22cca9cae8734c4415843a42ae/docs/protocol.md#live-stream-be-fd) | Hovey Works / Wob Lab ZENT75-HE. Stock-protocol analysis describes `BE FD` frames with arrays of 83 filtered ADC and travel readings; normal streaming is tied to a heartbeat. | Complete-matrix lead. Normal stream and calibration have different frames, and calibration suppresses ordinary keyboard output. |
| [Device Hub](https://github.com/pity-zxcv/device-hub/blob/4ce19eb209573fe724cf82f1f5e1c304785ee5df/crates/devhub-hid/src/xsyd.rs) | Everglide SU66 Max `1CA6:3009`, tested by its author. Rust reader extracts firmware-computed stroke from autonomous row packets; separate packet kinds carry ADC and calibration. | Independent XSyd route to compare with the current Everglide/SU75 work. Validate exact transports and row layout for each model. |
| [Viber](https://github.com/Viber-KB/Viber/blob/1bdb2f918e765c76d6effdd25c0caf61d5d696d3/README.md#supported-keyboards) | AULA WIN 68 HE MAX and Epomaker G84 HE JIS. WebHID drivers implement live travel, and the repository has hardware transport tests and golden vectors. | Useful reference for the Epomaker JIS variant and receiver transport. It also provides an independent WIN68 MAX reader. |
| [Fighting Control Center](https://github.com/shybruh/FightingControlCenter-FCC/blob/ae205f78fe38842565eae1826da0536c53d49b1e/README.md#supported-keyboards) | Fighting68 HE `0C45:8030` and AJAZZ AK820 MAX HE `0C45:8033` have the author's end-to-end hardware verification, including live travel. | Use the verified Sonix revisions as evidence. The larger Sonix and RongYuan catalog is identified upstream as untested. |
| [HE Control](https://github.com/queiroz-labs/he-control/blob/34333d1d35de8e7f63b52ba9e31b8a235a2b00db/docs/PROTOCOLO-K767.md) | Redragon K767-WL-M PT. Documents report-9 live depth on USB `372E:105B` and the separate framing on receiver `372E:106C`. | Potential USB and 2.4 GHz route. Cataloged Bluetooth mode exposes no equivalent raw-HID channel in this source. |

### Independent readers and useful comparisons

| Repository | Evidence | Application to HallJoy |
| --- | --- | --- |
| [Aether-HE](https://github.com/MrWhosNexus/Aether-HE/blob/f38e69a723685a24b335e76d9049f73508e3512d/README.md) | AULA WIN60 HE, MINI 60 HE PRO and WIN68 HE. Full WIN68 layout and live travel traced from an owner's capture. | Useful for W669, MINI 60 and AULA framing comparisons. |
| [AnalogPedals](https://github.com/GAWD09/AnalogPedals/blob/e4e62a65a308dc9ca241784b0781ba3264190e2c/aula_protocol.py) | AULA WIN68 HE `2E3C:C365`, W669 live travel, input packet parser and explicit stream cleanup. | Direct comparison with the existing HallJoy WIN68 HE reader. |
| [AULA WIN68 HE Driver](https://github.com/tukwk/aula-win68-he-driver/blob/f70067cd69a12823bad2ff2856bc6e5a6f6b8264/win68_protocol.py) | Standalone Win32 HID reader for the WIN68 HE live-travel test and its start/stop exchange. | Additional independent W669 framing reference. |
| [Analog Keyboard to Gamepad](https://github.com/boriswilliams/Analog-Keyboard-to-Gamepad/blob/f4ba1956af6df7bf41e1030d6f25004d667b75e7/he_controller_bridge.py) | AULA WIN60 HE native stream reader; source also reports poll rate and raw reports in its debug view. | Cross-check WIN60 transport and release handling. |
| [R85HE Linux](https://github.com/TarikTopalovic/attackshark-r85he-linux/blob/0a57d2081844e601c3bac74883dc45d0498e766b/README.md) | Physical ATTACK SHARK R85HE test on board 3123. Linux reader uses separate HID collections for config feature reports and live input report 5. | Useful independent R85 HE split-collection evidence. |
| [Keys to Gamepad for AJAZZ](https://github.com/rodrigokdas/Keys-to-Gamepad-for-AJAZZ-Keyboard/blob/216e63842080ac4acd916a5b6d7efd28cbb989cb/ajazz/keyboard.py) | Wired AJAZZ AK680MAX `3151:502D`, board 2255. Live stream rendered for every key; original project reports testing that board. | Verify the HallJoy factory matrix and normalized event values against an independent implementation. |
| [VGN IoT Driver](https://github.com/pandazz77/vgn_iot_driver/blob/76d9dea40a2f72c42c0da77bc30deda865f9cfac/web/src/protocol/keyboard.ts) | VGN A75 HE configurator and Linux bridge. Source exposes the RongYuan `0x1B` travel subscription and depth-event parsing. | Compare identification and collection layout for VGN-branded RY5088 boards. |
| [Analog Input Overlay](https://github.com/gabrielmgvdev/analog-input-overlay/blob/828e1024cc923e3f3884e0ddbed0829726ae95b2/PROTOCOL.md) | MonsGeek FUN60 Pro `3151:502D` capture. Live input collection/report ID and travel positions documented. | Useful short independent RongYuan stream description and keepalive example. |
| [keypad-gamepad](https://github.com/jackuson14/keypad-gamepad/blob/HEAD/README.md) | MonsGeek M1 V5 HE tested by the author over USB `3151:5030` and 2.4 GHz `3151:5038`. Uses learned sensor indices and direct depth polling. | Useful RF comparator for the M1 V5 family. See the [earlier HallJoy review](../current/KEYPAD_GAMEPAD_REFERENCE_2026-09-22.md). |
| [monsgeek-akko-linux / sharkfin](https://github.com/echtzeit-solutions/monsgeek-akko-linux/blob/2ad20dc5e0e059aaab37758eef8e9e069712d47a/docs/PROTOCOL.md) | RongYuan wire-format documentation, per-device registries and extracted matrices. Live event and feature-query reference. | Original source for several other reader projects. Compare firmware board IDs and transport, especially when USB IDs are shared. |
| [MonsGeek App](https://github.com/ItsTatsuya/monsgeek-app/blob/f3f159067f6fbe56e9285219512ce60613190b2a/docs/PROTOCOL.md) | Rust configurator with a documented stream toggle and per-position calibration readout. Read-only protocol exercised on FUN60 PRO board 2304; the document does not establish a hardware stream test for every listed path. | Useful manufacturer-derived command and board identity comparison. |
| [HE Studio](https://github.com/karthikwho/he-studio/blob/36d0e9ef2fdb934c440a23e7d553192731f8b759/app/src-tauri/src/protocol/hall.rs) | RongYuan live stream and unit conversion are implemented. The project is based on sharkfin and adds device and receiver notes. | Compare ranges and event decoding; count the original evidence only once. |
| [Shark Pad](https://github.com/TaiDies/shark-pad/blob/4c656cd4da52252da302e4f414c58da516cd2529/README.md) | Author confirmed X68HE depth through the vendor IoT service; software includes a sensor-learning workflow. | Useful capture comparator and data-collection reference. Its host path relies on the vendor service. |
| [FUN60 Analog Plugin](https://github.com/Di0ks/fun60-analog-plugin/blob/0d693c19c0accda3d264f25500015e7fb74bb89c/README.md) | Rust/Linux USB reader for raw FUN60 Ultra depth, wrapped as a Wooting plugin. | Look at the underlying reader for RF/USB comparison without installing the plugin. |
| [HATOR GamePad Emulator](https://github.com/Da4nik-kh/Hator-Keyboard-Gamepad-Emulator/blob/57d8e2e5c9872bd0402b14aa9182b36115b1db3c/GamePadEmulator/Logic/HidManager.cs) | Direct RongYuan event reader for `379A:1803` and `379A:1804`. Decodes two-byte pressure and position from HID input. | Useful for comparing wired and dongle endpoints. The two PIDs alone do not prove which HallJoy board identity is attached. |
| [ace60-re](https://github.com/backaround/ace60-re/blob/e1782814b064f9cdaa51664f5c1ab8b686c03d5d/README.md) | MCHOSE Ace 60 `41E4:2101`. Repository documents and uses per-key raw ADC in the asynchronous stream. | Compare the raw sensor fields with HallJoy's existing processed-depth reader and known firmware range. |
| [HallEffectAnalogMapper](https://github.com/Richard121292/HallEffectAnalogMapper/blob/f201e099aaaf07c80684ce16ff0240f117352858/README.md) | Standalone MCHOSE Jet 75-oriented `A0` HID reader with key discovery and depth mapping. | Useful independent transport reference. An `A0` byte by itself is insufficient to identify a model. |
| [AnalogKeys (MADLIONS)](https://github.com/nisayera/AnalogKeys/blob/abaf1e4e7d2d124c97956984794a2cfc5001cd55/docs/protocol.md) | Direct Nano68 Pro USB readout, model-specific protocol notes and tester reports. | Already used as evidence in the [Nano68 Pro review](../current/MADLIONS_NANO68_PRO_2026-11-25.md). |
| [DrunkDeer SDK](https://github.com/deerios/DrunkDeerSDK/blob/80745d00e15acc7ddfcd47609db9b731154a89c7/README.md) | Native .NET HID SDK exposes live key height and a USB protocol analyzer; separates programmable and legacy firmware. | Compare report decoding and transaction behavior by firmware. |
| [RoadSobriety](https://github.com/duneshell/RoadSobriety/blob/0ef8060bf2595fbabb710db8af24a46e5f09e668/README.md) | Offline DrunkDeer configurator with its own live key monitor, Linux hidraw bridge and packet fixtures. | Compare exact model packets for A75, G75, G65, G60 and X60. |
| [Lodestone](https://github.com/qt715/lodestone/blob/a134d2e46b46df780d1d8798a17c9bb539cfa6bc/src/lib/protocol/analog.ts) | Direct Keychron `A9` real-time travel and profile reads from WebHID or native transport. | Check stock poll framing and units against the existing Keychron reader. |
| [EasyRazer](https://github.com/janeblower/easyrazer/blob/695830eb6d4f6a343d3e804c9d66ab4607fc1e09/docs/en/devices/huntsman-v2-analog/protocol.md) | Hardware evidence for Huntsman V2 Analog depth mode, plus separate V3 documents. The documented V2 driver mode suppresses normal typing. | Compare device output modes and V3 report variants. Preserve the typing behavior HallJoy expects. |
| [razer-analog-keyboard](https://github.com/Abbytech/razer-analog-keyboard/blob/7d51c211c52859ec6bd8884ff1257d1d7132fb2d/README.MD) | Linux userspace analog input in the Razer driver mode. | Useful provenance for Razer report behavior, with the same mode caveat. |
| [Apex Analog Mapper](https://github.com/lavindeep/apex-analog-mapper/blob/356ad8008ea7f01feaa7233f56603b603dff70f3/src/ApexMapper.Core/Sensors/KnownKeyboards.cs) | Direct SteelSeries sensor reader, with the author's exact verified Apex Pro TKL firmware versions and individual sensor calibration. | Compare sensor decoding and model IDs. Treat its explicit unverified and unsupported cases as such. |
| [OpenKeyboard](https://github.com/OpenKeyboard-Pr0ject/openkeyboard/blob/4029a069189e5542e86ebceaac9d95e8b95e885e/src/drivers/wooting/wooting-analog-key-source.ts) | Wooting native WebHID analog reader, alongside independently documented 80HE tests. | Reference for complete frames and physical-key mapping. |
| [analogkeys (TypeScript)](https://github.com/ihoflaz/analogkeys/blob/7dbdd442f2ac90a4725fb0380007fcc640c89a41/docs/protocol-research.md) | Direct WebHID protocol notes and experimental adapters, including Wooting V1/V2 and MCHOSE. | Compare frame handling and format variants, keeping experimental claims scoped to their cited evidence. |

### Foundations and qualified leads

| Repository | Evidence | Application to HallJoy |
| --- | --- | --- |
| [Wooting Analog SDK](https://github.com/WootingKb/wooting-analog-sdk/blob/be35a629bd79967012da4dcb731fa9e5a6d3c132/README.md) | Official Rust SDK and native Wooting USB plugin. | Protocol and legacy model baseline. |
| [AnalogSense JavaScript SDK](https://github.com/AnalogSense/JavaScript-SDK/blob/6cbcdd696d23c36cb63f5bb664a258e13b2ebfa7/AnalogSense.js) | Direct WebHID implementations for multiple brands. | Useful for original wire-format comparisons. |
| [AnalogSense UAP](https://github.com/AnalogSense/universal-analog-plugin/blob/9e9fd46a7d520b77858e7af615aa921a02525d54/README.md) | Native readers behind the legacy SDK bridge. | Historical protocol reference. HallJoy no longer ships the bridge. |
| [Soup](https://github.com/calamity-inc/Soup/blob/senpai/soup/AnalogueKeyboard.cpp) | C++ HID decoding for multiple analog keyboards including Wooting and Razer, with device-specific paths. | Read the `senpai` branch implementation and distinguish firmware-specific observations. |
| [SPAWN Universal](https://github.com/404oops/spawn-universal/blob/06096896180f3e695fdbeb90a9a8a8b158b3231c/README.md#verification) | Rust host implements live depth for Sonix SPAWN `0C45:8A01`; the repository explicitly says its live telemetry had not been exercised on hardware. | Potential source for the Sonix family, with a precise verification gap. |
| [Open Magger60](https://github.com/oliverwang1107/open-magger60/blob/7886149ca3dbf62ad3406f9dff9a96ac4d74e8f6/CONFIG_PROTOCOL.md) | Replacement firmware for Luminkey Magger60 HE with a real sensor-depth query defined for the host. | Useful custom-firmware path. Its open command set is evidence for the replacement image. |
| [Universal Analog Input](https://github.com/Ritonton/UniversalAnalogInput/blob/HEAD/README.md) | Reads true analog through the Wooting SDK and UAP. | Reference for a consumer application, with the underlying USB implementations attributed to their original repositories. |

## Further readers found by protocol and transport

Searches covered native HID and WebHID implementations, polling and unsolicited
reports, SDK consumers, sensor logging and open firmware. Model names were used
to establish the scope of each result. The inventory includes tested readers,
reader implementations and explicitly scoped negative or simulated evidence.

### Native HID readers

| Repository | Evidence | Application to HallJoy |
| --- | --- | --- |
| [Hall Analog Mapper](https://github.com/z750sasr/he-kb-analog-mapper/blob/56fb0598bd690d41d8666e341940679b24925504/README.md#supported-keyboards) | EPOMAKER HE30 `19F5:FB4C` and Everglide AE64 Pro `1CA6:300A`. Separate adapters parse HE30 `A0` telemetry and AE64 Pro row-poll replies. | Keep the EPOMAKER ID distinct from OpenHelity's ZUOYA HE30 `19F5:FD50`. Compare the AE64 Pro path with the other XSyd readers. |
| [NuPhy Tools](https://github.com/PantoYT/nuphy-tools/blob/5f69062072695eaf7b7e4f2646dcef07eee1c739/nuphyhid.py) | Field75 HE V2 `19F5:6132`, one wired unit tested. Packet notes distinguish fine depth, 0.01 mm travel, maximum, raw sensor and resting ADC. | Useful independently documented fields for checking our V2 Rust scale and release handling. |
| [CX68 Linux](https://github.com/areeb-ece/cx68-linux/blob/71f92da823ef5a3bfee55be1044267e76cb16142/docs/protocol.md) | iCAN CX68 / CamelTech CT-M68, `3151:502D`, board 2427 firmware `0x0400`. Hardware notes document both read-only paged `E5` and volatile `1B` input events. | Independent read paths and exact physical-device identification for a shared RongYuan USB tuple. |
| [Redragon Magnetic Keyboard Driver UI](https://github.com/FelipeRDEV/redragon-magnetic-keyboard-driver-UI/blob/1a57efe79c2368b870e113263c9c95e2839e82b7/redragon_protocol.py) | K729RGB-M ABNT2, firmware 1.07, `19F5:FB52` confirmed by the author. Direct output/input HID with asynchronous `A0` motion in 0.01 mm. | New regional model candidate. Keep the other listed USB IDs scoped to the vendor catalog until checked. |
| [AJAZZ AK680 V2 Toolkit](https://github.com/Arun-Misra/ajazz-ak680-v2-toolkit/blob/32764cb08f10b168a305befa1a60464a0772778e/GamepadPage.xaml.cs) | Windows app uses Sonix simulation-test telemetry for proportionate gamepad output. Its protocol declares paired start and stop commands. | Compare against the [HallJoy review of AK680 V2](../current/AJAZZ_AK680V2_FIRMWARE_2026-10-17.md). Check the exact revision and matrix before reusing the path. |
| [K617Mod](https://github.com/arshakhtar2004/K617Mod-WIP/blob/54dcf26b4bd23470654bc2c0543ce26e96b49da0/src/K617Mod.Core/Hid/K617HidSource.cs) | Redragon K617 HE on `2E3C:C365`, with physical test of an initiation packet and the resulting per-position depth reports. Code validates report type and range. | Cross-check W669 startup when ordinary typing works and the analog interface is silent. |
| [Analog Key Mapper (TK75)](https://github.com/SirRanjid/analog-key-mapper/blob/2346a7f5c68eedb437d4efae9f4fbaf0a0690708/src/Tk75TravelReport.cs) | GamaKay TK75 TMR travel decoding and a separate native USB monitor. The README identifies the previous hardware test as wired model 3591. | Independent check of the UK revision's depth decoding. That test does not extend to other revisions. |
| [Womier Driver](https://github.com/daangruijters/womier-driver/blob/951f190bdc15dec915418a4acb3dd4ba8fe8ce52/docs/protocol.md) | SK75 TMR board 2518, firmware 3.08. Reports per-key live input separately from the configuration collection, and documents the receiver relay. | Useful with the [existing HallJoy SK75 scope](../SUPPORTED_HARDWARE.md). Compare USB event samples and qualify receiver behavior separately. |
| [SK75 TMR Linux reader](https://github.com/SqrtMz/sk75-tmr-driver/blob/14d92c274c4961dfcbcb04e88ab618943915365a/PROTOCOL.md) | Linux readout uses paged feature replies for live depth on the `3151:5030` SK75 TMR. Includes live USB inventory and protocol evidence from the vendor driver. | Second measurement path for comparing scale and sensor order with Womier Driver's events. |
| [MCHOSE Ace 68 Analog](https://github.com/jason-hue/mchose-ace68-analog/blob/6c6dec2697307590025e1b0a6a879def6950de7a/PROTOCOL.md) | Ace 68 III `3837:3003`. Captured calibrated travel and separate ADC fields from the dedicated stream; the observed firmware stops sending standard keyboard reports while that stream runs. | Useful mode comparison. The raw ADC in this mode must not replace the ordinary-typing-preserving route without checking tradeoffs. |
| [Open HE MCHOSE — GLW notes](https://github.com/open-he-mchose/docs/blob/336ec9f76a32ff433f145f46b176bbe7e70d95e1/protocols/glw/depth-stream.md) | Jet 75 II firmware analysis and hardware observations distinguish fine depth, calibrated travel and ADC. Records stream quiet periods after host traffic and the original travel field's lag. | Useful for lag and release diagnosis. Confirm the applicable field and model curve per revision. |
| [Open HE MCHOSE — driver](https://github.com/open-he-mchose/driver/blob/9cbe347bd9c789ba4417cc5e6a634e153c8e30f8/README.md) | Native MCHOSE driver exposes live key depth from its CLI and desktop monitor. | Companion implementation for the GLW evidence above, from the same project. |
| [VGN A75Keyboard](https://github.com/HabibAlShaikh/A75Keyboard/blob/09488a7f85b92b22bc67fc3b2a279bd34c0824d6/a75ctl-rs/src/input.rs) | Native Rust driver normalizes the VGN A75 receiver and keyboard analog input for a live preview. The code labels its mm conversion approximate. | Independent transport reference for the VGN family; avoid assuming the preview scale is exact. |
| [Key Depth Monitor for macOS](https://github.com/enthru/macos-key-depth-monitor/blob/50fd2aef76c7a39b486033dd2ca9024e48b1289e/Sources/KeyDepthMonitor/DepthReportDecoder.swift) | Swift/IOHID implementation of RongYuan report-5 key depth for compatible MonsGeek/Akko boards. | Native macOS transport reference independent of a Windows SDK. |
| [Kreo Hive HE Gamepad](https://github.com/abylinjohnson/kreo-hive-he-gamepad/blob/f234ec414a30934e55dd6c0bdeb860198c431f20/main.py) | Second repository for Kreo `28E9:3201`, using direct USB HID and its own key-index table. | Compare the matrix and depth range with the existing KH75HE-GPE entry. |
| [Acheron](https://github.com/Tortenkopf/Acheron/blob/dda86c83ac7d566fc0468dcd313a9024be3d4080/daemon/src/capture/analog.rs) | Rust/Linux hidraw reader for the Razer Tartarus Pro with continuous key depth, software actuation and release. | Useful model-specific comparison and another native Linux input implementation. |
| [Tartarus Linux](https://github.com/ZidoDasZibro/tartarus-linux/blob/94514e1cc61e7b3e833424df366ef58be860ea5d/README.md) | Tartarus Pro `1532:0244`, report `0x06` contains depth for 20 keys. Native USB reader with axes and release processing. | Compare its mode and stream behavior against existing Tartarus support and Acheron. |
| [Open Tartarus Driver](https://github.com/ultramonaka/open-tartarus-driver/blob/984fd8f24461def2866a78301551e37f041ca261/research.md) | Windows Rust driver and protocol notes for all 20 Tartarus Pro sensors, with its own native USB activation. | Useful earlier reference for the cross-platform implementations. |
| [Razer Analog Linux](https://github.com/cidious/razer-analog-linux/blob/446feefc41bedf17ed8f1b6d0e798019d2ab7f3f/src/razer_analog_linux/protocol.py) | Huntsman V2 Analog `1532:0266`, direct raw travel in driver mode with host-side key events. | Additional evidence for the mode that replaces the device's ordinary input. |
| [aulactl](https://github.com/956zs/aulactl/blob/15995e56a2423ecfd89b290decb2d44a5fe4ff62/docs/feed.md) | AULA WIN60 HE W669 over Linux hidraw. The tool exposes per-key travel and inferred actuation events as a timestamped feed. | Compare liveness, repeated samples and release behavior with HallJoy's W669 implementation. |
| [evtrill](https://github.com/zakack/evtrill/blob/8ff8070bda28cd0ae47c648c4979fa9dc7c6afb7/evtrill.c) | Native Linux C code reads Wooting V1/V2 directly from hidraw, with depth and stroke reporting. No Wooting SDK in that reader. | Independent parser comparison for Wooting depth and namespace handling. |

### WebHID readers and other protocol evidence

| Repository | Evidence | Application to HallJoy |
| --- | --- | --- |
| [Everglide AE68 Pro Driver](https://github.com/inferno0230/everglide-ae68-pro-driver/blob/e519eec45613fb1148bdcbd894a7cf4d41c9c388/src/hid/keyboard.ts) | AE68 Pro row reads supply current Hall travel. The project's documentation reports a working 68-key live view around 20 Hz. | Scope to AE68 Pro; the AE68 Max and AE64 families have distinct identities. |
| [Open HE Config](https://github.com/darsaliq00/open-he-config/blob/553953598f7a224a5da6552fad726dc210bd7f5d/app/protocol.py) | Royal Kludge SparkLink reader documents calibrated live depth, raw sensor and threshold diagnostic fields separately. | Additional native Royal Kludge interface reference. Do not equate the broader device catalog with verified live travel. |
| [mewxus-driver](https://github.com/GeorgieWifey/mewxus-driver/blob/69554dddd5ec4e6ebb1983a5a57496e3934460d6/docs/PROTOCOL.md) | Yodall Nexus 61S. Reviewed vendor-derived transport notes for `FEED:5EEA` / `FEED:0EEA` and unsolicited `A0` travel feed. | Potential new adapter based on the published decoder. Verify the USB variant and scale on physical hardware. |
| [OpenDriver (AJAZZ)](https://github.com/swrd1337/OpenDriver/blob/9a6e33691104a65a9831b7a52ed38c723ffdec31/docs/PROTOCOL.md) | AK680 MAX with SparkPlayJoy `1CA4:0601`, live RM6X21 travel/ADC matrix. | Distinct from the cataloged RongYuan AK680 MAX board 2255. USB tuple and framing matter. |
| [madlions-control](https://github.com/NasirA1991/madlions-control/blob/6249bb9d576fac3b9a8f8a55bda8defd9f4aeaf0/docs/PROTOCOL.md) | MAD68 HE RGB `373B:1058`, protocol 9 hardware reference. Live subcommand returns a linearized travel value in 0.01 mm increments. | Independent depth route for a specific board. Keep it separate from other MAD68/Nano68 product IDs. |
| [DeerTune](https://github.com/N6l1/deer/blob/d7a00f6704c77735a8b2c37b1bd15f181156da32/README.md) | Browser native live readers for DrunkDeer and select MADLIONS devices. Cites the vendor and community protocol sources. | Another implementation to inspect for variation in packet handling; track the upstream provenance. |
| [HERO68 Config](https://github.com/MeWeGo/hero68-config/blob/caf1385daf42df039c5ca69793d33c3367791696/README.md) | AULA HERO68 configurator. Documents the `94 02` telemetry observed in calibration and the saved-range getter. | Confirms framing details. The calibration path is separate from HallJoy's normal-scan read-only poll. |
| [OpenAula](https://github.com/cvanelteren/OpenAula/blob/fc3a9200bffd62ac91ca3bf5b3aac56a906a530a/docs/HE_ALGORITHM.md) | Stock MINI60 HE Pro V1.53 analysis documents the live status report builder, per-position ADC, calibration tables and linearization. | Useful source for interpreting sensor values versus calculated travel in Mini60 HID reports. |
| [SteelSeriesGG-rs](https://github.com/Ven0m0/steelseriesgg-rs/blob/f0302a5f7ab324a6013d8a64b2393406ef32920b/docs/development/apex-pro-tkl-2023-gg-capture.md) | Physical capture of Apex Pro TKL 2023 `1038:1628`, including command collections, report sizes and negative observations from that firmware. | Useful protocol investigation, with settings captures and model-scoped negative evidence. This does not establish a general new live-depth route. |
| [AJAZZ Local](https://github.com/Nyaaaan-cyber/ajazz-local/blob/6f2939148edc833f13694e2118e24f147a231a20/README.md) | Documents a specific firmware 1.31 where normal live depth produced no usable data and calibration emits changing depths while mutating calibration. | Negative evidence that prevents claiming normal-use depth from calibration alone. |
| [Fizzctl](https://github.com/Gert-Steyn/fizzctl/blob/HEAD/README.md) | This Redragon Fizz revision reset when the author attempted to start its travel test. | Useful negative evidence for transport and behavior review. |
| [GravaStar configurator](https://github.com/sing2293/gravastar/blob/a6fd495789eeba6db6b7bfd888b03994e1562a22/README.md) | Vendor-derived live travel implementation for K98 Pro. The author states validation was against a simulator. | Treat the packets as a research lead awaiting physical confirmation. |

### Open firmware and consumer references

| Repository | Evidence | Application to HallJoy |
| --- | --- | --- |
| [minipad-firmware](https://github.com/minipadKB/minipad-firmware/blob/ba1b653c7f6ef656f70b7bfc32b03231da5a57e7/README.md) | The minipad firmware's serial API returns sensor values and magnet distance for its Hall-effect keys. | Genuine live ADC/position path for an open three-key keypad. |
| [minitool](https://github.com/minipadKB/minitool/blob/40eb4cb9bd81d1a3d6f5c1a485c574c3cbdcf478/README.md) | Command-line client displays the minipad's live Hall sensor data using the serial interface. | Host-side reference for the minipad serial protocol. |
| [O3C open firmware](https://github.com/PacAnimal/o3c-firmware/blob/4eead6ae20d358802da828110495c005e01e1b32/README.md) | Replacement firmware for the SayoDevice O3C exposes raw live sensor values on a dedicated USB HID interface with its own test VID/PID. | Independent custom-firmware path, separate from the stock Sayo report format. |
| [Keychron Vial](https://github.com/Tymon3310/keychron-vial/blob/4d585fe972d97196b7c68b2358663dd06aa10962/docs/firmware/analog-matrix-protocol.md#L370-L392) | Firmware protocol documents current raw travel, released/full ADC endpoints and one-key polling. | Source for Keychron transport and calibration semantics, with scope checked against each firmware. |
| [re-fun60-ultra-tmr](https://github.com/Afterlight0338/re-fun60-ultra-tmr/blob/777be8163e22551ee98733dc15a5618fdc21de99/README.md) | Replacement FUN60 Ultra TMR firmware for board 2307 has a web driver with live key travel. | Useful alternative firmware and stock comparisons for this exact board. |
| [tachywooting](https://github.com/Charestlab/tachywooting/blob/990050ac6d89237142f22146cb190731eaa45ddf/README.md) | Lab acquisition and logging tools use the Wooting Analog SDK for full trajectories. | Reference for timestamped measurements and physical test workflows. |
| [xenwooting](https://github.com/mcleinn/xenwooting/blob/cf3f889a0cf46561da3cbfc170557b81bdedc706/README.md) | Wooting Analog SDK consumer maps analog travel to multi-channel microtonal MIDI output. | Reference for analog-to-MIDI behavior, distinct from the direct USB transport. |
| [analog-wasd](https://github.com/munjkim/analog-wasd/blob/3a8a6b6be6a1092664180704ef52e78b8ebbb8d9/README.md) | Browser reads analog depths through the bundled AnalogSense JavaScript SDK to visualize steering. | Demonstrates live WASD visualization and vector mapping. It uses AnalogSense's existing USB readers. |

## Additional stock firmware and capacitive readers

This pass included stock and open sensor firmware, direct USB HID readers,
WebHID and native viewers, MIDI applications and alternate sensing technologies.
Hardware observations below apply to the stated device and transport.

### Distinct device routes and measured live input

| Repository | Evidence | Application to HallJoy |
| --- | --- | --- |
| [realforce-analog](https://github.com/marcusenochs/realforce-analog/blob/68305c3cb460c867c1f770e19b78ddb076f51c33/PROTOCOL.md) | Stock Topre REALFORCE R3SD11 `0853:0313`, firmware 0.12. Read-only `C5` sensor poll returns the current value and calibration-related fields. Left/Right slots were measured on the test device. | Capacitive route to investigate. The reference measures normalized movement without establishing distance in millimetres. Replies do not identify their source key, so correlation is sequential. |
| [FaKeFORCE](https://github.com/Cancer-of-Japan/FaKeFORCE-Mouse-Mode-and-Caps-Lock-LED-for-REALFORCE-RC1/blob/a468f628a6ca8c4f1dfc160f805bdcfb7023f989/docs/PROTOCOL.md) | RC1-oriented native HID program reads live per-key status records with current analog sample and observed endpoints. Its reference describes the wider R3 protocol family. | Independent Topre evidence. Verify commands, mapping and units for each exact model; the family description does not validate its entire catalog. |
| [OpenWraith](https://github.com/Zeruh31/openwraith/blob/988f76b512f986985d7dd05276d574b423d9ae67/docs/PROTOCOL.md#L1070-L1107) | Wraith W75 `2E3C:C368`, product `W75HEARGB`, firmware `V3.22.07`. Hardware captures show event-driven per-key motion, rest at zero and about 0.02 mm per reported unit. The vendor channel is `FF1B:0091`. | Candidate for an exact new variant on the W669-like stream. The source documents different length rules for long and short reports. The same VID/PID is also used by CIDOO C80. |
| [Magnetic_MIDI](https://github.com/peko/Magnetic_MIDI/blob/8f8ab63fe1f1f5c496b0b36e5051f9b32898bfe0/README.md) | Hardware evidence for CIDOO C80 `2E3C:C368` / `QK75EHEARGB`, MonsGeek FUN68 HE board 2811 and CAROTMAS Mars68 PRO board 2431. Includes depth captures, layouts and velocity code. | Useful input and MIDI comparison. The FUN68 recording is for the event route on board 2811. The C80 evidence concerns a separate model from Wraith W75 and CIDOO C75. |
| [Ranked HE Configurator](https://github.com/laughingrice/ranked_he_configurator/blob/cf287a4605ab9ddf99ce35185622d4e08369e93b/protocol.md) | Ranked M68 device profile `3532:B0A1`, with native live travel reading and measured behavior. The project found no configuration readback on the tested unit. | A separate native route candidate. Keep sensor evidence independent of the vendor utility's write-only settings. |
| [Orbit GravaStar](https://github.com/TookieBW/orbit-gravastar/blob/6e072d8fa11afb8b0fac72be0c91b74128a7f7c6/README.md) | Native Rust application with an author-tested Mercury V60 Pro ISO `1CA6:2C0E` and a live travel view. Other Mercury models are called out as untested. | Useful exact ISO evidence. The V75-family claim needs its own device confirmation. |
| [hidtune](https://github.com/evoziosk/hidtune/blob/5576a8bd8c014682a3660e71e1d5a6bb44327e54/README.md) | Rust/Linux AULA F75 HE configurator with hardware-verified live travel over USB-C. Configuration over the receiver was verified separately. | Independent test of the wired HFD route. Its receiver configuration result does not verify wireless analog input. |
| [AULA WIN68 Center](https://github.com/igor-2012-killer/aula-win68-center/blob/bc32e567c37d7bcb65dc7fbc1f79e34b0a76f56e/docs/PROTOCOL.md) | WIN68 HE Pro build `1.0.9` on `1CA2:1901`, native Rust sensor monitor. Documents sentinel values for invalid or empty cells. | Useful exact firmware comparison for our 6x21 path and diagnostics. |
| [MagMIDI](https://github.com/XiaoGanCN/MAD60-MIDI/blob/276711f5370bbbf1ecc70ab34d02158258746baa/docs/PROTOCOL.md#3-reading-live-key-travel) | MADLION MAD60 `373B:105D`. macOS IOHID tool reads ADC values from the vendor collection and implements velocity and a live depth view. | Useful independent source for MAD60 transport, invalid slots and MIDI note onset. |
| [steelmc / apex-analog](https://github.com/milescoviello/steelmc/blob/e94a946c1855423401bad61ca104058cd2818f2d/apex-analog/README.md#how-depth-works) | Direct Linux sensor reader for Apex Pro Gen 3 `1038:1640`, firmware 4.16.8, with measured results and explicit coverage limits. | Compare five-bank sensor polling and calibration with HallJoy. The code targets a specific model/firmware and the README separates simulated MIDI execution from hardware tests. |
| [MAX68HE Web and native plugin](https://github.com/1vogada/max68he-web/blob/b1b7498f77c90d213bb8ec147f0c253488855379/plugins/analog-sdk/protocol.js) | Attack Shark MAX68HE/X68MAX board 2755, `3151:502D`. Code separates live event depth and a snapshot command present on its open firmware. | Useful stock event reference. The custom snapshot opcode is separate evidence and cannot be assumed on stock firmware. |

### Additional implementations and scoped evidence

| Repository | Evidence | Application to HallJoy |
| --- | --- | --- |
| [AE64 Pro Webdriver](https://github.com/tuk3kCS/everglide-ae64-pro-webdriver/blob/9defc320eacc9918ffd0013e361e8b99796b842b/docs/AE64_PROTOCOL.md) | AE64 Pro live travel, per-row ADC and firmware-derived interpolation/scale. The analysis explicitly compares factory firmware with its custom revision. | Independent scale reference for generic HallJoy SparkLink V2. Keep any custom firmware commands scoped to that image. |
| [AE64 Pro Web Driver Clone](https://github.com/Punssama/AE64_PRO_WEB_DRIVER_CLONE/blob/23289530ca587b227aadcc8a92e188fb734ae732/README.md) | Separate browser reader for AE64 Pro `1CA6:300A`, with direct travel gauge and per-key actuation-state comparisons. | Independent confirmation of the model/common polling relationship. |
| [Jet75 Configurator](https://github.com/yukentsii/jet75-configurator/blob/76b07f0c54fd84ac9f53ea5d710530ec0d4411fd/README.md) | USB HID configurator with live travel preview, tested by the author against Jet 75 II `41E4:211A` firmware `0x0116`. | Separate implementation to compare with the current M HUB reader and earlier GLW notes. |
| [Atrium](https://github.com/MizProject/atrium/blob/1e435aa14656f10d0f9dd8ab70e4895076cd282d/README.md) | Native Rust daemon for AULA WIN60 HE `2E3C:C365` with a live 61-key view and a Unix socket. | Useful W669 host and stream architecture example. |
| [OpenAula desktop and web](https://github.com/shizunavn/OpenAula/blob/87446a8771ffa4100f85c8a740f683dd6daac737/docs/xsyd-protocol.md) | Different project from cvanelteren/OpenAula. It documents the 6x21 sensor path from the WIN68 HE MAX vendor protocol and its firmware analysis. | Source for unit and feature differences across AULA families. Read the protocol/validation notes for the limits of each runtime backend. |
| [mad68-linux](https://github.com/m3lonxd/mad68-linux/blob/b8819369da904342ffd91d25289e670db2920213/src/protocol.rs) | Rust HID protocol and telemetry graph for MADLIONS MAD68 HE `373B:1058`; upstream descriptions include related boards. | Independent implementation to compare for the exact MAD68 HE reader; other boards require their own protocol evidence. |
| [MonsGeek Studio](https://github.com/KeptCurve/monsgeek-studio/blob/e2d22e5f888437dea6d68a63727447f2bfd9f73b/README.md) | Native Linux live key test built around the RongYuan driver ecosystem. | Source for live viewer and stream behavior. Count underlying protocol provenance separately from the UI implementation. |
| [Magnetar](https://github.com/Boudbois2271/Magnetar/blob/e3a767538d28277db41e0a259725a00d3c7b0d67/akko-protocol-3151.md) | Documents separate TAC75 HE RongYuan `3151:502D` and BY Tech `38EE:0016` identities, with a travel UI and native drivers. | Good reference for avoiding cross-family inference from the commercial model name. |
| [KCRN](https://github.com/hanzpo/kcrn/blob/f61062472863574342a016639382fd8d2d7bca87/README.md) | Go Keychron configurator with live HE travel, device emulation and opt-in read-only hardware tests. | Independent host implementation for Keychron polling and transport. |
| [Tartarus MIDI](https://github.com/InfernoEye/tartarus-midi/blob/b995057e98dc6a509af3e7b4e2e0efa375dcea1a/src/main.rs) | Direct Rust HID input from Tartarus Pro `1532:0244`, mapped to note velocity and polyphonic pressure. | Independent comparison for aftertouch pacing, release and MIDI measurement from a native input loop. |
| [PMK](https://github.com/Charading/pmk/blob/f457485ba4244568f793008a5ccb39eed75e709d/README.md) | Open RP2040/RP2350 keyboard firmware and Nova host GUI with live ADC streaming. | Custom-firmware protocol example. No implication for stock keyboards from the shared microcontroller family. |
| [Anakeyn](https://github.com/Eironax/Anakeyn/blob/7fc4ee85bc3f3d25c4f9a9aaf663e591ef265c47/README.md) | SparkLink V2 WebHID configurator with live travel view and TX/RX inspector. | Useful as a packet inspection and transport reference. Hardware coverage is not assumed for listed families. |
| [CHUM](https://github.com/rams95blue/CHUM/blob/d2854c946f68f056bc337fc73c6712f0084ce440/README.md) | RY5088 trainer and a passive diagnostic that listens for travel events when the keyboard's stream is already running. | Candidate capture tool, rather than a new proven start-and-read route. |

## Analog mouse buttons over USB

Use the same criterion as for keyboards. A candidate must expose changing
per-button readings while the button travels and returns to rest. Record the
USB transport, firmware, native sample range and cadence separately from the
mouse's pointer report rate. An adjustable actuation threshold is insufficient
evidence for a live input source.

| Project or device | Evidence | Relevance to HallJoy |
| --- | --- | --- |
| [Superstrike SDK](https://github.com/fawhfi/superstrike-sdk/blob/e875b4bef31ed94a98933b0195dbc81135bea8b4/README.md) | Logitech G PRO X2 SUPERSTRIKE, USB LIGHTSPEED receiver `046D:C54D`, tested on Windows. HID++ feature `0x1B0C`, event 1, streams separate left and right 10-bit sensor codes. Around 60 Hz on the tested firmware. | The strongest reference for a native reader. Interpret the codes as relative sensor readings. Keep device normalization separate from the wire decoder. |
| [Mouse Pressure](https://github.com/benmklein/Mouse-Pressure/blob/666400c212a40c2df98075f4a681641bf7ae267b/docs/investigation/superstrike_actuation_raw_mapping.md) | Reads X2 raw values in monitoring mode 3 and compares adjacent 60 Hz samples with timestamped digital button edges. The app maps the values to Windows Ink pressure. | Useful for checking release, calibration, timing and native resolution against real measurements. |
| [OpenMouse](https://github.com/OpenMouse-Project/openmouse/blob/052485144e2669b299dea444832ff4e54bd68140/src/features/superstrike/HitsTestDialog.tsx) | HITS test subscribes to live depth reports for either main button and compares step crossing times. | Example consumer of the live stream, with measurements in logical steps. |
| [Nanostrike](https://github.com/jwake/nanostrike/blob/43fe359ad6bfde90a522c240b58ed621942ee9ef/docs/03-feature-1b0c-hits-analog-buttons.md) | macOS HID++ investigation documents X2 monitoring, timeout and the derived reporting layout for travel levels. | Useful when comparing transport and session lifecycle. Keep the report format distinct from the 10-bit mode in Mouse Pressure. |
| [NotLogi](https://github.com/aabdelghani/notlogi/blob/3621063864f0751eec4771d6146ff3a07351bf92/README.md#pro-x3-superstrike) | PRO X3 SUPERSTRIKE HITS test displays live switch travel. | X3 is a second candidate. Verify raw resolution, rate and receiver identity for X3 before selecting a shared decoder. |
| [Finalmouse Starlight X / OpenATK](https://github.com/SunnybeeXD/OpenATK/blob/2db53f9703b57842eedc75198479ebbcbfd067ed/docs/finalmouse-protocol.md#known-in-xpanel-but-not-used-here) | Xpanel protocol notes identify TMR calibration and live report commands 27–30 and 60. OpenATK documents those commands as unused in its own implementation. | Trace the report payload in Xpanel to establish the per-button range and cadence. |
| [Keychron G6 HE, G3 HE and T1 HE](https://www.keychron.com/blogs/news/why-keychron-is-building-an-he-mouse-series) | Keychron documents MagOptic switches and Launcher configuration with adjustable actuation and Rapid Trigger. | Candidates. A host reader for live button positions is still unverified in this survey. |
| [Open Haptic Mouse](https://github.com/lzvxck/open-haptic-mouse/blob/06f31710b189d2b729ee984fe26afb52f666229a/ohm-protocol/PROTOCOL.md) | Experimental Rust firmware and host protocol define a button position field. The [project README](https://github.com/lzvxck/open-haptic-mouse/blob/06f31710b189d2b729ee984fe26afb52f666229a/README.md) records simulated sensors and unverified USB operation on hardware. | Protocol design reference. |

The X2's monitored cadence is about one position sample every 17 ms on the
tested firmware. Keep the pointer polling rate out of any latency estimate for
the analog button stream.

## PadForge v6.1.0 versus the HallJoy working tree (2026-12-08)

Compared the released [PadForge data tables](https://github.com/hifihedgehog/PadForge/tree/v6.1.0/PadForge.Engine/Common/AnalogKeyboard/Data)
against the native HallJoy tables. Counted exact identities within the same
route. These counts do not represent verified retail models or transport modes.

- **RongYuan Stream.** All 253 canonical PadForge board/VID/PID triples are
  among HallJoy's 276. PadForge v6.1.0 contains only board 2949 of the seven
  currently catalogued M1 V5 TMR revisions.
- **Keychron and Lemokey.** PadForge has 43 USB identities and HallJoy 41.
  The two additional identities are K6 HE ISO (`3434:0E61`) and JIS
  (`3434:0E62`) from [paysdelest's Soup fork](https://github.com/paysdelest/Soup/blob/bb4e22a69c1a59e978fa083b1d8dae0bd406dc43/soup/AnalogueKeyboard.cpp#L380-L418).
  The [stock firmware review](https://padforge.org/docs/reference/analog-keyboards-internals/#notes-by-family)
  also adds findings for IDs we already know, including K3 HE travel scale,
  validation of the requested matrix position and 16-bit travel on HE 8K.
- **NuPhy.** The [stock A0 cadence review](../current/NUPHY_A0_CADENCE_2026-12-08.md)
  traces the Air75 HE and Air60 HE firmware gates and compares HallJoy's
  depth field with an Air75 HE capture. The PadForge table adds a WH80 receiver candidate `19F5:8F01`.
  Its documented travel fields differ from HallJoy's passive compatibility
  parser. Compare the original [Air75 HE WebHID exchange](https://github.com/calamity-inc/Soup/issues/156)
  and [WH80 travel reports](https://github.com/AnalogSense/universal-analog-plugin/issues/31)
  by exact PID and transport. Confirm report semantics and restoration of the
  telemetry setting before changing admission or depth scaling.
- **New reader candidates.** Finalmouse Centerpiece Pro `361D:0200` uses a
  [Soup fork reader](https://github.com/LeiterConsulting/Soup/blob/e73548eeaf351a9cdd717c56d6cc15cc26092019/soup/AnalogueKeyboard.cpp#L418).
  Redragon K709 HE `372E:105B` has an exact
  [AnalogSense Bytech reader](https://github.com/AnalogSense/JavaScript-SDK/blob/senpai/AnalogSense.js).
  [libhmk](https://github.com/peppapighs/libhmk) provides the firmware and
  layout sources for its HE16, HE60, HE60 v2 and M256-WHE targets.
  [KeyAxis](https://github.com/RigZeeel/KeyAxis/blob/53a7e1b267083ce8a979aea95635a4391962020a/PROTOCOL.md)
  remains a lead for Redragon M68/K712 RGB-M and E-YOOSO HZ-68 under a shared
  USB ID that needs exact model proof.
- **Razer and MADLIONS.** PadForge admits eight additional Huntsman V3 8KHz
  IDs based on Synapse Web and descriptors such as
  [OpenRazer #2633](https://github.com/openrazer/openrazer/issues/2633).
  Its cited public report-11 sample is idle. Its MADLIONS A0 list has 31 PID
  entries and seven with an explicit factory map, all Nano 68 Pro variants.
  The list is a comparison source for exact layouts and stream lifetime.
- **Known restrictions.** PadForge's documented Azoth 96 HE and Logitech
  `046D:C35B` paths expose one key at a time. They do not address HallJoy's
  limitations on simultaneous keys and reliable release.

[PadForge describes scripted tests](https://padforge.org/docs/reference/analog-keyboards-internals/#tests)
and no PadForge hardware verification for these analog readers. Use
manufacturer sources and independent samples to implement the relevant Rust
routes and to write transport replays. Review the license of each author’s
implementation and dataset before reusing material.
