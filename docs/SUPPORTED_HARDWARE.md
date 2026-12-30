**HATOR Skyfall 65 MAG Ultima 8K Wireless — Supported** over wired USB `379A:1803` or `379A:1809` for boards 2876/2919 (ANSI) and 2920 (ISO), using the 3.5 mm stock switch range. The `1809` stock 5.18 ISO board was tested on hardware. [Evidence and scope](current/RONGYUAN_BATCH_2_2026-09-24.md).

**HATOR Skyfall 80 MAG Ultra 8K — Supported** over wired USB `379A:1803` or `379A:1809` on boards 2853 and 2856, with automatic 82-key ANSI layout and 3.5 mm stock travel. The owner of a 2853 unit confirmed the updated build worked. Close SyncHUB when testing. The 80 MAG Ultima Wireless is a separate model. [Evidence and scope](current/RONGYUAN_BATCH_2_2026-09-24.md#skyfall-80-mag-ultra-8k-wired-2026-12-14).

**MADLIONS NANO68 Pro — Supported** over wired USB `373B:106D` with automatic ANSI layout and stock firmware 1.08 or 1.10. HallJoy reports a HID sharing conflict if it cannot acquire the access needed to start the stream. [Evidence and scope](current/MADLIONS_NANO68_PRO_2026-11-25.md).

**ATTACK SHARK R98 HE — Supported** for RY5088 board 3743 over wired USB `3151:5029`. The built-in 98-key ANSI layout is selected automatically. The tester confirmed proportional throttle and brake in ETS/ATS. [Hardware evidence](current/ATTACK_SHARK_R98HE_2026-12-05.md).

**MonsGeek MG75S HE — Supported** for board 1674, USB 3151:5009, RF v2.00 and ANSI. Karvin confirmed gameplay in Rocket League. Log30 records 83 mapped channels, 37 used and released, four simultaneous keys and both stick and trigger output. The alternate USB 3151:4035 remains experimental. Depth uses the firmware's quantized current cache. [Hardware evidence](current/MONSGEEK_MG75S_HE_2026-11-17.md).

> 2026-11-25 **FuryCube M30HE — Experimental** for wired USB `19F5:FB28`, exact stock firmware 1.11 (Nov 24 2025 build), first onboard profile. HallJoy reads independent per-key depth and selects the built-in 29-key layout. The firmware replay verifies first-profile enable and cleanup. Typing coexistence, full input range and releases require the tester's hardware run. [Firmware and build evidence](current/FURYCUBE_M30HE_LOG_2026-11-25.md).

> 2026-11-24 **ASUS ROG Falcata — No usable analog found** on stock M703 8.00.24 over USB or SpeedNova. The regular monitor exposes one key and the service acquisition can return stale or invalid readings without a timeout indicator. The app shows a named red notice on the dedicated wired USB identity. [Firmware review](current/ROG_FALCATA_M703_2026-11-24.md).

> 2026-12-26 **Akko 5075 V5 TMR — Supported** in the local Rust build. Wired ANSI board 3800 on USB 38EE:0001 has automatic layout selection. The tester confirmed in-game movement with Block Bound Keys enabled. [Implementation and evidence](current/AKKO_5075_V5_HE_2026-11-24.md#wired-tmr-confirmed-2026-12-26).

> 2026-11-27 **Akko 5075 V5 HE-B — Supported** over USB 38EE:0001 for board 3951, with automatic ANSI layout. Fen4xz verified analog travel, simultaneous keys, releases and gameplay on firmware 5.01. Boards 3779 (ANSI), 3964 and 4060 (ISO) retain Experimental status. [Hardware evidence](current/AKKO_5075_V5_HE_2026-11-24.md).

> 2026-11-28 **MonsGeek FUN87 HE — Supported** for board 4088 over USB 38EE:0001 with automatic 88-key ANSI layout. Stock firmware 5.03 was confirmed by the tester, including variable depth, simultaneous keys, releases and left-stick gamepad output. [Hardware evidence](current/MONSGEEK_FUN87_HE_4088_2026-11-28.md).

> 2026-11-28 **MonsGeek FUN60 Max** board 2306 is Experimental over USB (3151:5030) and 2.4 GHz (receiver 3151:502B), with automatic ANSI layout. The wireless trial uses factory assignments. [Evidence and coverage](current/MONSGEEK_FUN60_MAX_2306_2026-11-28.md).

> 2026-11-27 **URX Core 75HE — Supported** over USB 39AB:9016 with automatic ANSI layout for boards 4175, 4248 and 4325. Hardware confirmation covers board 4325 on firmware 5.00. The other two boards passed the production-path fixtures with their factory matrices. [Hardware evidence](current/URX_CORE_75HE_2026-11-26.md).

> 2026-11-17 HE1082.4GHz restart regression: log62 opens the receiver but fails before remote identity after a prior HallJoy session. Local1.6.19 adds fresh-channel identity fencing and pending-FC shutdown cleanup; tester confirmation is pending. USB/2.4GHz Supported scope remains the owner-approved decision. [Investigation and verification](current/HE108_RESTART_LOG62_2026-11-17.md).

> 2026-11-16 owner-approved Supported update for1.6.16: EPOMAKER HE108 over USB and2.4GHz, MonsGeek FUN60 Pro over USB, and MCHOSE Ace68 Air II/III over USB. Positive tester reports supersede the earlier pending-trial descriptions below. Exact built-in layouts and automatic identities are retained/added; testing notices are removed only for these tuples. Ace68 Air2 and Everglide SU75 Pro V2 are separate models and are not promoted by this feedback. [Release preparation and scope](current/RELEASE_1.6.16_PREPARATION_2026-11-16.md).

> 2026-11-14 **LANGTU BOOM68-USB ANSI — Supported** on USB stock firmware 1.10. Tester confirmed it works. The log verified the stock RAM route and all 67 physical channels, up to three keys active together and every exercised key returning to zero. The status getter on other firmware retains the trial notice. [Hardware evidence](current/BOOM68_USB_2026-11-14.md).

> 2026-11-14 **MCHOSE GT75 USB ANSI — Experimental**. Exact3837:302D backend uses04/05 state and a guarded06 debug-bit transaction;81 physical A0 channels includingFn, built-in auto-layout. V1.08 branch replay passes. The tester reported the November 14 build works on their keyboard. Detailed HallJoy.log and functional coverage remain pending. Source suppresses depths<=9 and snaps the last5 units to full. Normal exit restores HallJoy-owned debug flag; crash can leave it enabled. [Review](current/MCHOSE_GT75_2026-11-14.md).

> 2026-11-16 **Akko MOD007 V5 HE board3113** — Experimental USB3151:5029 E5/FE snapshots,80 physical keys and automatic ANSI layout. Log58 identifies this newer revision; the old2453 stream implementation remains separate. Retained4mm reference; stock firmware filters depth below20 raw units. Tester confirms working analog in log63; intermittent host communication failures reproduced in software and fixed locally, awaiting hardware retest. Range normalization remains qualified. [Review](current/AKKO_MOD007_V5_HE_2026-11-16.md).

> 2026-11-16 **AULA F75 HE — No usable analog found** (red). The owner ended stock trials after wired/receiver1.55 returned68 echoes and66 ACKs without depth, and deeper current-configurator/firmware review found no selected usable stock path. Normal builds show an exact-model red notice and do not issue F75 vendor requests. BOOM68-USB stays enabled. Research and in-memory firmware experiments are retained; this is not a proof of permanent impossibility. [Evidence](current/AULA_F75_HE_2026-11-13.md).

> 2026-09-28 Alumix 104 Yotei physical log47: the full 65-byte capture identifies the unknown FF68:61 class as strongly correlated with the already known selected-key 55FB sample. All 36 captures retaining a sensor index match the latest selected index; 687/861 unknown reports have zero bodies. This is no independent per-key matrix proof, and the selected stream is still stale during multi-key holds (108/117 windows). Exact model stays Research incomplete (gray); no support/gamepad promotion. The writer mislabeled a cleanup snapshot request as a banner event; this is corrected. See [the current investigation](current/ALUMIX104_YOTEI_LOG37_2026-09-27.md).
> 2026-09-28 Alumix104 revised research EXE after log46: exact FF68:61 changed unknown frames now enter ordinary HallJoy.log as bounded full 65-byte HEX payloads with nearby selected-sensor reference, so their 12 changing bytes can be decoded instead of merely counted. This raw-packet capture is limited to exact104 and disclosed in the window/log. Full ordinary build and diagnostics passed; physical result pending. Research incomplete status stays unchanged. See [the current investigation](current/ALUMIX104_YOTEI_LOG37_2026-09-27.md).
> 2026-09-28 Alumix104 physical log46: the new ordinary diagnostic found one variable unknown report class on FF68:61, but its 359 frames (305 zero body) are not decoded per-key depths. Among seven exact-product HID collections, FF67:61 has feature/output reports but no input stream. The selected 55FB path remained insufficient in 17/24 multi-letter freshness windows; no gamepad output was published. Exact-model Research incomplete status remains unchanged. See [the current investigation](current/ALUMIX104_YOTEI_LOG37_2026-09-27.md).
> 2026-09-28 Alumix104 physical log45 with tester-reported keyboard auto-calibration and stabilization disabled: prior batch68 EXE still received only 0x68 echoes (OFF18/18, ON1152/1152) and showed insufficient fresh simultaneous 55FB sensors in 13/16 multi-letter windows. HallJoy did not read the vendor setting state, so causality is unproven. The newer collection/unknown-frame diagnostic remains untested. Exact-model Research incomplete status and live Sheet status remain unchanged. See [the current investigation](current/ALUMIX104_YOTEI_LOG37_2026-09-27.md).
> 2026-09-28 Alumix104 next local research EXE: after log44 ruled out read-only calibration-off 0x68 as a depth source, the new ordinary build logs descriptor metadata for all exact-product HID collections and anonymous variation of previously unclassified frames in the existing HallJoy.log. It does not repeat 0x68, use digital keys for analog, enable calibration or publish gamepad depth. Physical results are pending. The exact-model live Sheet status remains gray Research incomplete; no release or support promotion. See [the current investigation](current/ALUMIX104_YOTEI_LOG37_2026-09-27.md).
> 2026-09-28 Alumix104 physical log44: the read-only seven-address 0x68 matrix query returned only exact echoes with simulation OFF (18/18 over 121 positions) and ON (1,981/1,981), despite 30 letter down/up events and live 55FB analog samples. It supplies no independent key depths in the tested calibration-off mode; no gamepad output was enabled. Other routes remain under investigation. Exact-model status stays gray Research incomplete in live Main!C644; no release/support claim. See [the current investigation](current/ALUMIX104_YOTEI_LOG37_2026-09-27.md).
> 2026-09-28 Alumix104 local read-only `0x68` matrix probe: seven requested physical positions per packet, bound keys first, all 121 positions covered with 0x66 OFF and then ON, echo responses rejected as analog values. The selected-key `0x55FB` stream is retained for comparison but does not drive the gamepad in this trial because log43 proved stale held values. Physical `0x68` results and typing coexistence are pending; exact-model status remains gray `Research incomplete` in Main!C644. No release or support claim. See [the current experiment](current/ALUMIX104_YOTEI_LOG37_2026-09-27.md).
> 2026-09-28 Alumix104 physical log43 confirms that the current 55FB mode omits some held sensors while continuing to stream other samples. HallJoy then holds an old positive value until its 1000 ms freshness limit, explaining observed release lag; shortening the limit would also drop omitted held keys. Peak six digital letters did not yield more than two freshly sampled analog sensors per 50 ms window. Research incomplete remains the exact-model status; seek an independent per-key analog source. No new support or publication claim.
> 2026-09-28 Alumix104 diagnostic update: a local exact-device trace now records source timing and repetition, explicit zeros, consumer depth, per-pad bindings and calculated/publication states. This instrumentation still needs a physical run and does not change the gray Research incomplete status in Main!C644.
> 2026-09-28 **Red Square Alumix 104 Yotei (Magnetite Ice) — Research incomplete** (gray). Exact 0C45:80AC / `Alumix 104 Yotei Magnetic` logs 41 and 42 physically confirm the 0x66/0x67 handshake, a high-rate 0x55FB stream and some measured analog gamepad output. The tester reports 0.5–1.5 s release delay and unstable simultaneous input: the second key can appear late, and six held keys switch on and off inconsistently. Log 42 contains 99,441 valid samples but only aggregate counters, so it cannot prove independent continuous depth for each held key. The local backend can retain the last positive sample for up to 1000 ms. A proposed digital key-up mask was rejected by the owner and removed: Rapid Trigger makes digital transitions unsuitable for calculating analog depth. The local 0x66/0x55FB gamepad trial remains research code, not a supported or limited-support claim; it should not be delivered as a completed integration. We are investigating a genuine per-key analog source. Range accuracy, remaps and typing coexistence remain unresolved. See [the log and source review](current/ALUMIX104_YOTEI_LOG37_2026-09-27.md). This finding does not extend to Alumix 68 or TKL Horizon.

> 2026-10-29 MCHOSE Mix 87 III: no longer bound to firmware 1.22. 1.22 keeps the exact fingerprint path; any other version is admitted with the factory key list and the M HUB data checks, and the version is logged. [Details](current/MCHOSE_MIX87III_FIRMWARE_VERSION_2026-10-29.md)

> 2026-09-27 Release1.6.5: **MCHOSE Mix 87 (III revision), stock1.22 - Supported** (green), by owner decision after tester confirmation. Analog mode automatically enables on start/resume and disables on pause/exit; both are persistent flag operations with readback. Shallow cutoff and serialized reports remain; no claim of unrestricted firmware. Mix87 I excluded. [Details](current/MCHOSE_MIX87_LOG35_2026-09-27.md).

> 2026-09-27 limited implementation retained: **MADLIONS MAD 68 V2 Dual — Analog available; low quality** (red). Tester confirms usable analog and loss of ordinary typing. Stock firmware also suppresses shallow input and delays small changes. Included in the ordinary local build, outside supported/experimental lists; warning alone does not force logging. [Details](current/MAD68_V2_DUAL_REVIEW_2026-09-27.md).

> 2026-10-24: ATTACK SHARK X82 HE (board 3086, USB) and MCHOSE Ace 60 Pro (41E4:2103, firmware 1.18) are Supported: users' logs from 1.6.12 builds show working analog to the gamepad (X82 HE: 83 keys, 0 failures, bound key drives the trigger; Ace 60 Pro: analog mode enabled, 60 keys, 0 failures, WASD on the left stick). Automatic layouts "ATTACK SHARK X82 HE ANSI" and "MCHOSE Ace 60 ANSI". [X82 HE](current/TESTER_LOGS_HE65V2_X82HE_2026-10-24.md), [Ace 60 Pro](current/TESTER_LOGS_ACE60PRO_TS61_2026-10-24.md)
> 2026-10-24: EPOMAKER HE65 V2 (board 3417, USB) is Supported: a user's HE65 V2 TMR log from 1.6.12 shows board 3417 connected on the RongYuan stream over USB (3151:5030, 66 keys, about 6,500 key updates, 0 failures). Over the 2.4 GHz receiver (3151:5038) there is no analog, as for other RongYuan keyboards. Automatic layout "EPOMAKER HE65 Mag + HE65 V2 ANSI". [Details](current/TESTER_LOGS_HE65V2_X82HE_2026-10-24.md)
> 2026-10-24 (earlier): EPOMAKER HE65 V2 (board 3417, 3151:5030, USB) was implemented on the RongYuan stream (yellow, testing notice): a user's HE65 V2 TMR answers board 3417 on its exact catalog identity (log from 1.6.11, not yet admitted there). Automatic layout "EPOMAKER HE65 Mag + HE65 V2 ANSI" (same geometry and key set as HE65 Mag). ATTACK SHARK X82HE: board 3086 is now also admitted on PID 5029 (a user's keyboard answers 3086 there; the catalog lists 5030), like R68 HE 3650. Both await a log with working analog. [Details](current/TESTER_LOGS_HE65V2_X82HE_2026-10-24.md)
> 2026-10-24: EPOMAKER HE75 V2 TMR (board 3613, USB) is Supported: a user's keyboard (3151:5030, firmware ID3613_V409) works in game (log and report). Official registries list the board on 3151:5054; 5030 is admitted as a reviewed USB alias backed by the device log. Automatic layout "EPOMAKER HE75 V2 TMR ANSI" (81 keys, gearhub geometry shared with HE75 V2). [Details](current/EPOMAKER_HE75V2TMR_2026-10-24.md)
> 2026-12-12: GamaKay TK75 TMR ANSI board 4226 is Supported over USB
> (`3151:5030`) and 2.4 GHz (`3151:5038`). Both connections require the
> verified board ID. The other TK75 TMR boards have separate
> coverage below. [Revision notes](current/GAMAKAY_2026-10-23.md#tk75-tmr-ansi-board-4226)

> 2026-10-24: GamaKay TK75 HE V2 board 3167 (US, 3151:5030, USB) is Supported: the tester's log shows board 3167 connected and the tester reports it works. Automatic layout "GamaKay TK75 HE + TK75 HE V2 ANSI". Board 3138 (UK/ISO) remains experimental with automatic UK ISO selection and partial tester feedback. [Details](current/GAMAKAY_2026-10-23.md)
> 2026-10-24: MonsGeek M2 V5 HE (board 2845, 3151:5030, USB) is Supported: a user reports it works. New automatic layout "MonsGeek M2 V5 HE ANSI" (98 keys) from the official MonsGeek web driver geometry; key set equals the factory matrix. [Details](current/MONSGEEK_M2V5HE_2026-10-24.md)
> MonsGeek M1 V5 TMR supports wired analog on the seven catalogued boards. ANSI boards are 2247, 2679, 2949 and 4212. ISO boards are 2536, 4158 and 4211. HallJoy selects the built-in layout automatically. Board 2949 has hardware confirmation. [Revision details](current/MONSGEEK_M1V5_TMR_LAG_2026-10-16.md)
> 2026-10-21: Womier SK75 TMR (board 2518, 3151:5030, USB) is Supported: a user reports it works perfectly (relayed by the owner). Built-in automatic layout "Womier SK75 TMR ANSI" (81 keys, RongYuan client geometry). Board 3804 (Europe revision, RAlt instead of RCtrl) has no source geometry: it streams the same way but keeps the testing notice and manual layout. IROK Mars68 Pro (board 2438, 3151:5029) is newly implemented on the RongYuan stream (client class on the same stream parent as FUN60 Ultra TMR), automatic 68-key layout, testing notice; awaiting a tester log. [Details](current/RONGYUAN_MARS68_SK75_FUN60_2026-10-21.md)
> 2026-12-11: MonsGeek FUN60 Ultra HE is Supported over wired USB on stock board 2387 (3151:5030), with automatic 61-key ANSI layout. Board 2381 (3151:502D) remains Experimental. Wireless analog remains unverified. [Firmware and coverage](current/FUN60_ULTRA_2352_2026-10-10.md#fun60-ultra-he-supported-on-board-2387-2026-12-11).
>
> 2026-10-11: MonsGeek FUN60 Ultra TMR (board 2352, 3151:5029, USB) is Supported: the tester's keyboard streams analog through the RongYuan stream path (61 keys, automatic layout). Full-travel scale stays 4 mm for hot-swapped 4 mm switches; with 3.5 mm switches the user sets the end deadzone. [Details](current/FUN60_ULTRA_2352_2026-10-10.md).
> 2026-09-26 (1.6.4): EPOMAKER HE108 (USB) is Supported following tester confirmation relayed by the owner. This supersedes its historical experimental entries below. Seven additional EPOMAKER layout presets; HE68 Mag geometry remains unresolved. [Details](current/EPOMAKER_HE108_2026-09-26.md).

> 2026-11-16: HE108 wireless feedback is negative; removing the missing-source banner did not mean working analog. No new log. Code review reproduces a pending E5 bootstrap preventing the1B stream attempt. USB support is retained;2.4GHz remains an unconfirmed trial. [Review and limits](current/EPOMAKER_HE108_RF_LOG54_2026-11-15.md#november16-screenshot-feedback--no-new-log).

> The revision2 tester integration starts the HE108 interrupt stream before optional table reads, handles terminal cleanup with an unanswered page, accepts split report capability descriptions and keeps a yellow wireless Open log notice after model proof. USB remains Supported; physical2.4GHz retest is pending. [Implementation](current/EPOMAKER_HE108_RF_LOG54_2026-11-15.md#revision2-stream-first-tester-build--2026-11-16).

> Log61 after reboot supersedes the log60 open conflict: exact HE1083365/0504 and receiver0802 identified, both stream-first starts send successfully, but no stream packets or positive table depth are observed in saved evidence. Later tester feedback confirms wireless analog works after PC reboot; the zero-valued log intervals do not negate that result. The existing wireless trial notice remains for unverified multikey/release/startup behavior; USB stays confirmed. [Latest confirmation](current/EPOMAKER_HE108_RF_LOG54_2026-11-15.md#tester-confirms-wireless-analog-after-reboot--2026-11-16). [Evidence](current/EPOMAKER_HE108_RF_LOG54_2026-11-15.md#log61-after-reboot--open-succeeds-no-depth-observed-2026-11-16).

> 2026-09-24 visual layout update: [41 existing experimental models](current/ALL_YELLOW_LAYOUTS_2026-09-24.md) gain exact ANSI presets and automatic selection. Some revisions/regions remain manual; protocol support statuses below are unchanged.

# HallJoy hardware compatibility

Current release: **1.6.4**. The additions previously marked local or unreleased
in the historical sections below are included in this release; experimental
statuses and model-specific requirements still apply.
See [release notes](releases/RELEASE_NOTES_v1.6.4.md).

## How to read this list

Implemented support does not mean every model, firmware and connection has been
physically tested. Native backends validate their expected interface and protocol;
a brand name or shared USB ID alone is insufficient. A layout describes physical
geometry and is not evidence of analogue support. Digital presses are not used
to synthesize analogue depth.

- **Tester-confirmed:** evidence exists for the named model and tested setup.
- **Implemented / protocol-reviewed:** a route exists, with limits recorded below;
  this does not claim a hardware test for each model.
- **Experimental:** enabled in the ordinary candidate where stated, with testing
  notices; not synonymous with a disabled diagnostic-only backend.
- **Disabled:** retained research or detection notices do not enable analogue input.

## Implemented model inventory

| Brand | Models | Notes |
|---|---|---|
| AJAZZ | **AK680 MAX HE** (USB) | Supported by owner decision after user confirmation. Exact existing RongYuan profiles2255/2336/2343/2371; built-in automatic68-key ANSI layout. [Evidence](current/AJAZZ_AK680MAX_SUPPORTED_2026-11-05.md). |
| AJAZZ | **AK820 MAX HE (wired, RGB)** | Wired-only 8K RGB version (firmware `SG8994HERGB`, 0416:7372; tester unit is the AJAZZ x NACODEX colourway), formerly listed as "AK820 MAX RGB" after the vendor driver name. The no-light wired (`SG8994HE`) and tri-mode screen versions are not admitted; native raw analog with automatic per-key ranges. Published in 1.6.2 after tester confirmation. |
| Aula | **WIN 60 HE MAX**, **WIN 60 HE**, **KP-TE153**, **MINI 60 HE**, **MINI 60 HE Pro**, **MINI 60 HE MAX** | MINI 60 models: wired USB. PRO support was added in 1.5.3 with tester-confirmed independent depths. Base MINI 60 HE (V1.18) and MAX (V1.52) are included in 1.6.1 using their verified common protocol. The 2.4 GHz receivers are not supported. |
| Aula (supported, wired USB) | **WIN 68 HE Standard** (`2E3C:C365`, SI2828) | Live W669 travel on 68 factory physical positions and automatic ANSI layout. Keyboard firmware remaps are separate from physical analog positions. The Rust build uses the official WIN68 travel query and waits for a valid sample before showing it as connected. [WIN68 USB report](protocols/AULA_WIN60HE_STANDARD_PROTOCOL.md#win-68-he-standard-usb-report-2026-12-02). |
| Aula (wired USB) | **HERO84 HE** | Supported for the exact ANSI model with UUID `110000000005` on `372E:103E`. Automatic "Aula HERO84 HE ANSI" layout. The tester log on USB firmware 2.16 confirms proportional WASD output and neutral after release. Version 1.6.19.1 uses an observed range. The working Rust source uses saved sensor endpoints. [Hardware evidence](current/HERO84_INTEGRATION_2026-09-19.md#wired-usb-0x0216-tester-report-2026-12-05) · [Fixed scale](current/HERO84_INTEGRATION_2026-09-19.md#fixed-sensor-range-from-saved-calibration-2026-12-06). |
| Aula (experimental, wired USB) | **HERO 68 HE**, **HERO 68 Air**, **HERO 68 MINI**, **HERO 99 HE**, **WIN 68 HE Ultra**, **WIN 60 HE PRO**, **WIN 68 HE PRO**, **WIN 68 HE MAX**, **HERO 68 HE PRO** | Complete input paths enabled with yellow notices. Known protocols, exact identities and automatic layouts; remaining range/firmware behavior awaits hardware feedback. No tester is required to use them. |
| ATTACK SHARK | **R85 HE**, **R98 HE**, **X65 Pro**, **X82 HE** | R98 HE: board 3743, wired USB `3151:5029`, automatic ANSI layout and tester-confirmed proportional throttle and brake in ETS/ATS.  X82 HE (board 3086, wired USB `3151:5029`; the vendor catalog lists `3151:5030`, also admitted): a user's 1.6.12 log shows the keyboard connected, 83 keys, about 27,000 updates, 0 failures, and a bound key driving the gamepad trigger through its full range; automatic layout "ATTACK SHARK X82 HE ANSI"; no testing notice. R85 HE: tester-confirmed wired analog, enabled in 1.6.2 with shared HID access; no testing notice. R85 Ultra remains experimental. X65 Pro: tester-confirmed analogue input and gameplay, including external gamepad output with Block Bound Keys enabled. |
| Chilkey (experimental, wired USB) | **Slice75 HE** | Native full-matrix travel,80 keys including Fn, automatic ANSI layout and live base assignments. Official1.1.7.3 firmware/protocol review; no physical test. Default3.3mm scale, alternate switches unverified. |
| Everglide (wired USB) | **SU75 Pro** (`1CA6:3002`) | Supported after tester confirmation (2026-10-02: connected, 126 mapped keys, 26,217 updates, 0 failures). SparkLink V2 platform (official driver xsyd.top, catalog class public v2): same device-info, layout and row-travel commands as the supported IROK/EWEADN SparkLink boards; exact identity admission. Key assignments are read from the keyboard. Built-in 81-key layout "Everglide SU75 Pro ANSI", automatically selected after board00300002 and live-depth proof. No testing notice. Producer firmware identifies this as the XS117 platform (V1 PCB). The seller's V2 PCB is marked SU75 Ultra: `1CA6:3007` / XS125, already admitted through the existing generic SparkLink V2 path with a yellow notice; a dedicated 81-key V2 ANSI preset is automatically selected after board00300007 and live-depth proof. Both proved SU75 identities retain physical analog through disabled/remapped assignments. See [implementation](current/EVERGLIDE_SU75_IMPLEMENTATION_2026-11-15.md). This does not extend the named Supported status to V2. [Original evidence](current/EVERGLIDE_SU75PRO_2026-10-02.md); [revision/firmware check](current/EVERGLIDE_SU75_REVISIONS_2026-11-14.md) |
| E-YOOSO (wired USB, ANSI) | **HZ-94** | Exact 7187_AUSXHERGB identity, 94 independent physical channels and automatic ANSI preset. Tester confirms Cyberpunk gameplay and analog Gamepad Tester response on 0416:7372, firmware V1_13_05. Log39: full reported range, simultaneous input, releases and zero backend failures. [Evidence](current/KEYBOARD_FEEDBACK_LOG39_41_2026-11-08.md). |
| FREEWOLF (wired USB) | **F68** | Supported by owner decision. Board 2634 on 3151:5029 and 3151:5030 uses the RongYuan stream and the automatic 67-key FREEWOLF F68 ANSI preset. The tester confirmed accurate travel on 3151:5029 with USB firmware 4.02 and 111,583 valid updates without backend failures. [Details](current/FREEWOLF_F68_2026-11-07.md) |
| Weikav (wired USB) | **EG75 HE** (`1CA6:5A01`) | Supported after a tester log (2026-10-26, HallJoy 1.6.12: connected through the generic SparkLink V2 path, 126 mapped keys, ~76,800 updates, 0 failures, full travel on the bound keys). SparkLink V2 platform (official driver 星闪悦动 / SparkLink PlayJoy; identity on the vendor's official keyboard list): same device-info, layout and row-travel commands as Everglide SU75 Pro; now an exact identity, no "not in the list" notice. Key assignments are read from the keyboard. Built-in 80-key layout "Weikav EG75 HE ANSI" (manual selection; SparkLink publishes no layout identity). [Details](current/WEIKAV_EG75HE_2026-10-26.md) |
| AULA (wired USB) | **AG75** (`38A6:28DE/28DF/28E0/28E1/28F0/28F1/28F2`) | Supported after a user report (2026-10-29, latest GitHub release: connected through the generic SparkLink V2 path, gamepad output working, Ultra edition). SparkLink V2 platform (AULA web driver on the SparkLink template); the PIDs are the official driver's AG75 list, all on the vendor's official keyboard list; now an exact identity, no "not in the list" notice. Key assignments are read from the keyboard. Built-in 81-key layout "Aula AG75 ANSI" from the official top view (manual selection; SparkLink publishes no layout identity). [Details](current/AULA_AG75_2026-10-29.md) |
| Fire Phoenix (wired USB) | **BK-X68** | **No firmware**. No verified firmware image is available for analysis. The wired test implementation (`0C45:80CC`, 68-key ANSI) misses simultaneous presses and can retain movement after release. [Scope and evidence](current/FIRE_PHOENIX_BK_X68_2026-12-12.md). |
| EPOMAKER (experimental, wired USB) | **HE80** | Exact HE80 device name and Sonix collection on `0C45:8092`. Native 82-key analog stream and automatic ANSI layout. HallJoy binds factory key positions. See [the HE80 evidence](current/EPOMAKER_HE80_2026-12-04.md). |
| EPOMAKER (supported, wired USB) | **Magcore 87** | USB at 369B:00B0 with an automatic 88-position ANSI layout. The tester confirmed gameplay on Windows. Windows and Linux read individual 8-bit travel values from stock firmware in normal keyboard mode. The transport queries one key at a time. Firmware 1.17 was replayed in emulation and the tester's firmware version and update rate remain unknown. See [the Magcore 87 evidence](current/EPOMAKER_MAGCORE_87_2026-12-09.md). |
| EPOMAKER (experimental, wired USB) | **G84 HE** | Two exact board revisions; native read-only depth snapshots,84 keys including Fn, automatic ANSI layout and base assignments. Default3.5mm scale; hardware/switch validation pending. |
| Akko | **5075 V3 HE, board 2807** | Supported over USB 3151:502F. The tester confirmed automatic 82-key ANSI selection, smooth partial travel and independent releases on 1.7.0. Experimental 2.4 GHz on receiver 3151:5038 in 1.7.1 requires remote board 2807. Radio depth is unconfirmed. [Issue investigation](current/AKKO_5075_V3_HE_2026-12-05.md). |
| Akko (experimental, wired USB) | **5087 V3 HE, board3131 / 3151:5029** | Read-only full-matrix E5/FE depth;87 keyboard positions including Fn, built-in ANSI auto-selection. Stock3.5mm normalization; exact target firmware and physical range/release validation pending. The calculator action is display-only. [Investigation](current/AKKO_5087_V3_HE_2026-11-13.md). |
| MonsGeek (experimental, wired USB) | **M1 V5 HE** | Exact HE board admission; native read-only depth snapshots,82 keys including Fn, automatic ANSI layout and base assignments. Default3.6mm scale; hardware/switch validation pending. TMR and wireless receivers are not included. |
| Irok | **MG75 Max**, **MG75 Pro (experimental)**, **NA87** | NA87 support added in 1.5.3, with tester feedback and logs. **NA87 Pro is a different model; exact JingTai V1 USB revisions now have local experimental support (see below).** MG75 Pro uses native SparkLink V1 travel reads with automatic layout and base-layer remaps; hardware testing is pending and an amber Discord testing notice is shown. |
| Redragon | **K673RGB-M**, **K673WB-RGB-M** | Exact W669 profiles exist for K673RGB-M BR/UK and K673WB-RGB-M US. BR has physical evidence; UK/US have source-profile and automated evidence. Other compatible magnetic models may work but are untested. |
| MADLIONS | **MAD 68 Pro R**, **MAD60HE**, **MAD68HE**, **MAD68R** | The tester confirmed that [MAD68 HE Lightless USB 373B:1057](current/MAD68HE_LIGHTLESS_2026-12-15.md) worked after the detection fix. Version 1.6.19.1 lacked this USB ID. |
| MADLIONS (wired USB) | **NANO68 Pro** | Supported on 373B:106D for stock 1.08 (Nov 8 2024) and 1.10 (Apr 8 2025). HallJoy selects the built-in 68-key ANSI layout after a valid A0 report. It can start the stream with shared readers when Windows grants sole writer access. Read-only sessions can listen to an already active stream. [Firmware review and tester scope](current/MADLIONS_NANO68_PRO_2026-11-25.md). |
| ATK | **Hex80** | — |
| ATK (wired USB) | **RS6 V2** | Supported. Exact `373B:1330`, BITYUAN read-only analog, 5x16 sensor matrix and automatic 68-key ANSI layout. Wired analog and stick output confirmed on Windows. The tested profile averaged about 100 Hz for priority analog groups. Uniform polling averaged about 25 scans/s. [Details](current/ATK_RS6_V2_2026-12-12.md). |
| Bloody (wired USB) | **MS98 Plus** | Experimental on 1956:BA49. Built-in ANSI layout with 99 positions. Reads calibrated A0 reports on interface 01 when the keyboard sends them. No profile writes. [Evidence and limitations](current/USB_RADIO_2026-12-28.md#bloody-ms98-plus). |
| ATK (wired USB) | **RS8 Air** | Supported. Stock BITYUAN `373B:12A0`, automatic 87-key ANSI layout. Windows USB operation confirmed. Adaptive polling prioritizes axes and triggers. No ISO or wireless claim. [Details](current/ATK_RS8_AIR_2026-12-26.md). |
| ATK (experimental, wired USB) | **EDGE 60 HE**, **60 RX**, **EDGE 63 HE**, **RS63 Air**, **RS6**, **RS6 Ultra**, **RS6+**, **RS6 Ultra+**, **RS6 Cube**, **68 V3**, **68 RX**, **RS6 Air**, **EDGE 75 HE**, **RS7 V2**, **RS7 V2 Ultra**, **RS7 Air**, **RS7 Turbo**, **RS7**, **68 V2 Pro** | Same `02 96 1C` travel buffer as Hex80 (ATK hub: BITYUAN and DUCKBREAD controllers), read-only; exact PIDs from the ATK hub; matrix size from the hub device filter; automatic layouts. Yellow notice; no tester yet. 75% boards: one top-row key without a reliable identity is not mapped. Not included: 68, 68 V2 (different controller), 68 V2 S, 75, RS7 Pro. [Details](current/ATK_HEX80_FAMILY_2026-10-01.md). |
| MCHOSE (wired USB) | **Jet 75 II** | Supported after tester confirmation (2026-10-02, "works perfectly", firmware 1.17). Exact `41E4:211A`; any firmware version whose protocol data checks pass (version is logged). Same M HUB analog report and saved analog-mode flag as Mix 87 III: enabled automatically at start/resume, disabled at pause/exit; 79 keys plus Fn, automatic ANSI layout; no testing notice. If the keyboard was just flashed or factory reset, it restarts once when the mode changes. [Details](current/MCHOSE_JET75_2026-10-02.md) |
| MCHOSE (wired USB) | **Ace 68 Air III** | Supported after tester confirmation (2026-10-05, HallJoy 1.6.7: connected, 67 keys, 0 failures). Exact `41E4:2132`; any firmware version whose protocol data checks pass (version is logged; tester firmware 1.16). Mix 87 III analog report and saved analog-mode flag: enabled automatically at start/resume, disabled at pause/exit; 67 keys plus Fn, automatic Ace 68 ANSI layout; no testing notice. Ace 68 Air II and Air 2 remain experimental. [Details](current/MCHOSE_ARM_FAMILY_2026-10-02.md) |
| MCHOSE (experimental, wired USB) | **Ace 60** | `41E4:2101`, stock 1.20 build Jan 10 2026, 61 channels and automatic ANSI layout. Enables the saved analog flag after checking the settings, restores its own flag on normal exit and keeps existing valid streams on other firmware. Tester log confirms live USB analog and proportional gamepad output on 1.20. Typing, normal-exit restoration and activation on other builds remain open. [Details](current/MCHOSE_ACE60_IMPLEMENTATION_2026-11-15.md) |
| MCHOSE (wired USB) | **Ace 60 Pro** | Supported after a user's log (2026-10-24, HallJoy 1.6.12 tester build): exact `41E4:2103`, firmware 1.18; profile base resolved by the firmware's own boot rule, analog mode enabled, 60 keys, 0 failures, bound WASD keys drive the left stick through the full range. Automatic "MCHOSE Ace 60 ANSI" layout; no testing notice. Ace 60 Pro Nordic, Ace 60X I and II remain experimental. [Details](current/TESTER_LOGS_ACE60PRO_TS61_2026-10-24.md) |
| MCHOSE (wired USB) | **Ace 68 GT** | Supported on 3837:3007, MI_01, with automatic GT ANSI layout. Stock 1.16 confirmed by tester. Firmware 1.13 and 117A use the same reviewed activation path. HallJoy checks the active profile and reboot flag, verifies its write by readback and attempts to restore its own change on normal exit. Other versions can supply A0 if already streaming. [Details](current/MCHOSE_FAMILY_SURVEY_2026-10-02.md#recovery-image-and-hardware-confirmation) |
| MCHOSE (experimental, wired USB) | **Ace 68** (I `41E4:2114`, II `41E4:2116` "Ace68-II", III `3837:3003`), **Ace 68 Air** (II, 2), **Ace 68 V2 III**, **Ace 68 Turbo 8K**, **Ace 75 8K**, **Ace 60 Pro Nordic** (ISO), **Ace 60X I**, **Ace 60X II**, **Jet 75 I**, **Mix 87 I**, **Zero75X** | Same M HUB analog report and saved analog-mode flag as Jet 75 II (RISC-V boards) or Mix 87 III (ARM boards); every official firmware image was compared with the supported model (commands, writer and flag; ARM writers replayed in an emulator). Enabled automatically at start/resume, disabled at pause/exit; automatic layouts. Any firmware version whose protocol data checks pass. Yellow notice; no tester yet. Not included: Ace 60 (ARM, different build), Ace 68 Turbo 16K, Ace 75 16K, Jet 75 III, GOD 60. [RISC-V](current/MCHOSE_RISCV_FAMILY_2026-10-02.md), [ARM](current/MCHOSE_ARM_FAMILY_2026-10-02.md) |
| MADLIONS (wired USB) | **MAD68 HE V2 Flagship** | Supported after tester confirmation (2026-09-30): analog, gameplay and Pause/Resume. Exact `373B:1125` on the Hex80-family `02 96 1C` travel buffer (firmware V103, 5x15 matrix, 68 keys including Fn), read-only; fixed 3.30 mm scale from firmware; automatic MAD68HE ANSI layout; no testing notice. Not the MAD 68 V2 Dual (`28E9:3265`). [Details](current/MAD68_HE_V2_FLAGSHIP_2026-09-30.md). |
| SayoDevice | **O3C** | O3C depth is tested. Automatic layout always has three independent keys, labelled from device bindings or Key 1/2/3 if unavailable. Manual layout uses Z/X/C. New binding reads await device validation. Other SayoDevice models are unconfirmed. |
| Royal Kludge (wired USB) | **RK68 HE** (`372E:10BF`) and **RK68 HE UK** (`372E:10C0`, ISO) | Same BY (hubx) platform and read-only addressed protocol as the IPI boards: exact UUID, live key map and device calibration are read at start; automatic ANSI/ISO layouts. RK68 HE firmware is not published: its key IDs come from the official RK web driver and equal the firmware ID tables of three published BY 68-key images. Supported after tester confirmation (2026-10-02: connected, 68 keys, 17,982 updates, 0 failures); no testing notice. The UK (ISO) unit shares the protocol and ships its own built-in layout. [Details](current/RK68HE_HUBX_2026-10-02.md) |
| IPI / QBZ | **Cloud98** (wired USB, ANSI) | Supported since 1.7.1. Reads both halves of the JingTai V1 matrix and the factory map. Automatic 98-key layout. Board 12020303 hex reported 8,586 updates with zero read failures and full travel on S. Close the web driver before connecting. [Protocol and scope](current/IPI_CLOUD98_2026-12-17.md) |
| IPI / QBZ | **QBZ75**, **Aurora 75**, **Aurora75 PRO**, **QBZ65**, **AURORA65**, **AURORA65W**, **RAIN65**, **flash68** | QBZ75 and its Aurora 75 protocol/layout alias are supported; physical evidence belongs to the QBZ75-compatible route. Other listed profiles have complete implementations with yellow notices; this does not claim individual hardware tests. AURORA65W receiver support is unverified. Plus variants are not included. |
| Razer | **Huntsman V2 Analog**, **Huntsman Mini Analog**, **Huntsman V3 Pro**, **Huntsman V3 Pro Mini**, **Huntsman V3 Pro Tenkeyless** | — |
| Keychron (experimental stock USB) | **K3 HE**, **Q1 HE 8K**, **Q3 HE 8K** (ANSI/ISO/JIS), **Q5 HE 8K**, **Q6 HE 8K** (ANSI) | Stock analog has passed software tests and awaits hardware testing. Expect a limited analog update rate because the firmware reports one key per request, with potentially slower updates when several keys are held. Existing FAR support is available when the firmware advertises it. [Stock compatibility scope](current/KEYCHRON_COMPOUND_LAYOUTS.md#stock-usb-implementation-2026-12-08) |
| Keychron | **Q1 HE**, **Q2 HE ANSI**, **Q3 HE**, **Q4 HE ANSI**, **Q5 HE**, **Q6 HE**, **Q12 HE**, **K2 HE**, **K4 HE**, **K6 HE ANSI**, **K8 HE**, **K10 HE** | Requires [custom firmware](https://analogsense.org/firmware/) where the catalog route is FAR-only. Ready-made images are available for some models. Source changes can be applied to Keychron's published firmware source and built for the exact model and variant. |
| Lemokey | **P1 HE ANSI**, **P1 HE ISO** | — |
| NuPhy | **Air60 HE**, **Air75 HE**, **Field75 HE** | Air75 HE ANSI is **Supported with custom firmware** over USB. See [firmware download and installation](#nuphy-air75-he-custom-firmware). |
| DrunkDeer | **A75**, **A75 Pro**, **G60**, **G65**, **G75** | — |
| Wooting | **60HE**, **60HE+**, **60HE v2**, **80HE**, **80HE+**, **One**, **Two**, **Two HE**, **UwU / UwU RGB** | Native HID reader for Wooting V1 and V2. See below for Split and UwU layouts. |
| YUNZII (wired USB) | **RT75 Pro** (`3151:5030`, boards 2865 / 3755) | Supported after a user's log (2026-10-28, HallJoy 1.6.11: connected through the rongyuan-stream path, board 2865, 81 keys, analog streaming, 0 failures; user confirmed working). Built-in **approximate** layout "YUNZII RT75 Pro ANSI" (81 keys): the vendor RT75 PRO geometry module was not captured, so geometry is adapted from the identical-key-set rongyuan 75% sibling Rampage ZENITH PRO with the Home key removed, and the key set is verified equal to the boards 2865/3755 factory matrix; positions are borrowed, no visual test claimed. Boards 3100 and 2445 are also sold as RT75 PRO but are different internal layouts (84 / 86 keys) and keep the protocol-match path only. [Details](current/YUNZII_RT75PRO_2026-10-28.md) |

**Akko TAC75 HE (BY) — Supported** for wired 38EE:0016 with a verified ATC75
BY UUID and automatic 83-key ANSI layout. The tester reported successful
operation after the corrected build. [Review and retest](current/AKKO_TAC75_HE_BY_2026-11-24.md).

## Local additions after 1.6.2 (unreleased)

The following wired USB integrations are enabled with yellow notices in the
local candidate. They are not included in the published 1.6.2 executable.
Detection, per-key analog values, HallJoy bindings and virtual gamepad output
are implemented. No physical testing of these models is claimed.

| Brand | Models | Exact reviewed boards |
|---|---|---|
| Akko | **MOD68 HE** (USB ANSI, board 3163, `3151:5029`) | Supported on the confirmed wired board. Built-in ANSI auto-layout and read-only depth polling. The tester confirmed gameplay, varying depth and releases. [Hardware evidence](current/AKKO_MOD68_3163_2026-12-02.md#physical-confirmation-on-board-3163). |
| Akko (experimental) | TAC75 HE (RongYuan) | USB board 2782 on `3151:502D` has a dedicated 83-key ANSI preset with automatic selection in the local Rust build. The 0504 report confirms stream activity. Bound gamepad output awaits hardware retest. [Implementation and evidence](current/AKKO_TAC75_RY_2026-12-26.md). |
| CHERRY XTRFY | MX 8.2 Pro TMR Wireless | Supported over USB (046A:012D) with magnetic switches. Auto-selects 2494 (ANSI) or 3098 (ISO-DE). The [hardware report](current/USB_RADIO_2026-12-28.md#wired-confirmation-2026-12-28) covers 3098. Wireless modes are unverified. |
| GamaKay | TK75 TMR | 3590 ANSI and 3591 ISO. See above for 4226. [Revision notes](current/GAMAKAY_2026-10-23.md#tk75-tmr-ansi-board-4226) |
| Keydous | NJ80-CP V3 HE, NJ81-CP V3 HE, NJ98-CP V4 HE | 3466, 3459, 3496 respectively |
| MonsGeek | FUN60 Pro | USB Supported on 2600, 2785 and 2304. Experimental 2.4 GHz mode requires receiver `3151:5026` and remote board 2463, 2600 or 2785 (61-key ANSI, factory mapping). [Wireless test](current/USB_RADIO_2026-12-28.md#monsgeek-fun60-pro). |
| MonsGeek | FUN68 HE | Wired ANSI 3151:5029, board 3091. The tester verified analog travel and release through the read-only snapshot backend. Automatic FUN68 HE ANSI layout. [Hardware evidence](current/FUN68_HE_AK980_MAX_TESTER_LOGS_2026-11-24.md). |
| Womier | SK75 TMR | 2518, 3804 |

Second local batch (same enabled stream, distinct factory maps):

| Brand | Models | Exact reviewed boards |
|---|---|---|
| Akko | MOD 007 V5 HE; Ray68 HE | 2453; 2743/2924 |
| GamaKay | NS68; TK75 HE | 2572/2638; 2334/2501 |
| MonsGeek | FUN68 HE (board 2811); M3 V5 HE | 2811 (3151:5030); 2874. Board 2811 retains the stream route. [Board and tester evidence](current/FUN68_HE_AK980_MAX_TESTER_LOGS_2026-11-24.md). |
| Womier | [M68 HE Pro](current/WOMIER_M68_HE_PRO_2026-11-17.md), wired ANSI | 3719 on 3151:5029 or 39AB:9016, automatic 67-key layout with display-only knob. Log65 confirms live travel and stick output on 39AB:9016, USB firmware 5.02. The tester build checks the live depth table on startup and alongside travel events. The latest tester log confirms idle depth detection before the first interrupt report. The tester still reports intermittent sticking. [Log review](current/KEYBOARD_TESTER_LOGS_2026-11-21.md). |

The initial batch used manual layouts/factory-position bindings. The Womier tester build now includes automatic layout selection and live assignment handling. They retain
the same yellow status, wired-only scope and provisional 4 mm full-travel scale.
No automatic geometry or physical-device test is claimed for this batch.

The new native RongYuan event stream is separate from the existing M1 V5 HE/G84
snapshot route. It requires matching board identity and USB collections, reads
base assignments without changing them, and preserves stationary key holds.
Full-travel normalization is provisionally 4 mm; exact switch ranges and firmware
behavior remain untested. Keydous requires its advertised precision enum.
Automatic geometry is supplied for TK75 TMR ANSI/ISO, M1 V5 TMR ANSI/ISO and FUN60 Ultra TMR ANSI;
other models can use manual layouts and factory-position bindings. Magnetic
switch positions only; mechanical switches do not gain analog sensing.
Wireless receivers/Bluetooth are not included.

Evidence and validation: [integration record](current/RESEARCH_STREAM_INTEGRATION_2026-09-24.md).

## AJAZZ AK980 MAX HE (USB 0C45:8043)

The exact wired magnetic model has an official 101-position ANSI preset and a
read-only diagnostic for multi-position depth. The current evidence does not
establish usable analog input on the stock firmware. [Probe and tester evidence](current/FUN68_HE_AK980_MAX_TESTER_LOGS_2026-11-24.md).

## Local Tartarus Pro addition (unreleased)

Razer Tartarus Pro (1532:0244) has a native passive reader for RID6 and its20
physical analog channels (256 raw levels). Razer Synapse must remain running to
provide the analog stream. The backend opens only the matching report collection
for shared read access and never sends a mode/configuration/lighting command.
Connected status requires a valid analog packet, not merely a matching USB device.
Tartarus V2/Chroma/original models are not included.

Bindings use factory-position labels (1..5,Tab/Q/W/E/R,Caps/A/S/D/F,
Shift/Z/X/C/Space); Synapse remaps are not imported. Manual layouts/custom presets
can display these keys. Wheel/d-pad/thumb digital controls are not promoted to
analog. No automatic geometry or physical test is claimed. Yellow notice is enabled.
See [implementation record](current/TARTARUS_PRO_INTEGRATION_2026-09-24.md).

## Additional routes and validation evidence

| Route | Current behavior and evidence | Remaining limits |
|---|---|---|
| ATTACK SHARK RY5088 | 37 exact reviewed board profiles enabled over wired USB, plus the R68 HE alternate USB identity established by log31 (local fix; analog retest pending); 16 automatic ANSI layout groups. X65 Pro tester reported independent depth and gameplay; R85 HE tester log confirms changing wired depth and successful shared access. | Other admitted revisions are enabled with yellow notices; no tester prerequisite. Factory/Fn maps only; custom remaps and receivers are not enabled. Provisional normalization and per-bank limits remain unresolved. The Supported models are listed above. Remaining admitted profiles retain a yellow testing notice. |
| WLMOUSE Ying75 | **Supported** (2026-10-05, tester log: connected, 84 keys, 7,182 travel updates in 15 s, 0 failures). Same JingTai route as IROK MG75 Pro (exact `36A7:F887` "WLKB YING 75"), 84 keys including Fn from the official firmware matrix, automatic ANSI layout, 3.3 mm scale (two switch types end at 3.4 mm); no testing notice. Close the WLMOUSE Web Hub tab while using HallJoy. [Details](current/WLMOUSE_YING75_2026-10-05.md) | Another program on the vendor interface (Web Hub) can stop the session. |
| IROK MG75 Pro | Separate native SparkLink V1 route, independent travel for 81 keys including Fn, automatic layout/base assignments, vendor 3.5 mm scale. Enabled with orange notice. | No physical tester result yet; not the MG75 Max V2 protocol. |
| AULA HERO / WIN experimental families | Exact identity, automatic ANSI layout, live/base maps, analog bindings and virtual gamepad enabled. HERO uses addressed travel; WIN PRO/MAX and HERO PRO use the existing RM6x21 full capability proof. | Yellow notices cover remaining range/firmware nuances. No tester prerequisite. See the [2026-09-22 integration](current/AULA_EXPERIMENTAL_SUPPORT_SYNC_2026-09-22.md). |
| [Dark Project ALU87B Gamma](current/DARK_PROJECT_ALU87B_GAMMA_2026-12-14.md) | Supported over wired USB 1CA4:0101, GK8440 board 02040101, automatic 87-key ANSI layout. | The original Windows build recorded about 65 complete updates per second on firmware 1.0.7 with simultaneous analog input and independent releases. The tester confirmed the optimized build works. Its update rate remains unmeasured. Firmware 1.0.6 verified by replay only. Close WEB LAB and the desktop configurator. |
| [Dark Project Frame 83 Grim / Fable](current/DARK_PROJECT_FRAME83_2026-12-22.md) | No usable analog found on wired USB 0C45:80F4 with stock 1.19 or 1.21. | Only calibration queued sensor data in replay. It bypassed ordinary key processing and requested persistent writes on exit. |
| GravaStar Mercury V75 / Pro / Lite | Legacy identities 1CA5:2201, 1CA5:2202, 1CA2:2201 plus board proof; 79-key geometry and session remaps. Owner confirms a user reported working support (2026-09-20). | The new confirmation does not identify every tested revision; do not extend it to all Pro/Lite/newer revisions. Earlier source/firmware evidence is retained. |

ATTACK SHARK X65 Pro ordinary support was approved on 2026-09-21. The isolated
Forza/Roblox input-switching report is no longer reproducing; no specific fix or
root cause is claimed. Broader family investigation remains deferred; model
support does not establish hardware testing of every revision or switch bank.

## Validation details and authoritative implementation records

- [NA87 and AULA MINI 60 HE Pro](current/NA87_MINI60_STANDARD_SUPPORT_2026-09-19.md):
  ordinary wired support with tester logs. NA87 Pro is a different model.
- AULA WIN 60 HE MAX and IROK MG75 Max have earlier physical test evidence.
  Redragon K673RGB-M evidence applies to the exact BR firmware, not every
  Redragon magnetic keyboard. Detailed original test records are preserved in
  the [historical hardware snapshot](archive/HARDWARE_STATUS_BEFORE_2026-09-20.md).
- [ATK Hex80](current/ATK_HEX80_NATIVE_FIXES_2026-09-14.md): corrected matrix
  slots, 87 factory keys including Fn, 32/128-byte payload handling and freshness.
- [IPI / QBZ](current/IPI_NATIVE_SUPPORT_2026-09-14.md): eight exact UUID
  profiles, complete maps, device calibration and Fn. Existing physical evidence
  covers the QBZ75-compatible route; other models await individual hardware testing. AURORA65W receiver forwarding is unverified.
- [MG75 Pro](current/MG75_PRO_INTEGRATION_2026-09-19.md),
  [HERO84](current/HERO84_INTEGRATION_2026-09-19.md), and
  [GravaStar](current/GRAVASTAR_LAYOUTS_2026-09-19.md): use these current
  integration records instead of earlier disabled/manual-only descriptions.
- [ATTACK SHARK exact revisions](current/ATTACK_SHARK_FAMILY_SUPPORT_2026-09-20.md),
  [all automatic layouts](current/ATTACK_SHARK_FAMILY_LAYOUTS_2026-09-20.md),
  and [remaining scale questions](current/ATTACK_SHARK_BANK_INIT_2026-09-20.md).
- [SayoDevice O3C](current/SAYO_O3C_CONFIG_2026-09-19.md): depth is tested;
  new config readback awaits hardware validation. Automatic mode always keeps
  three physical keys, with real labels when readable or Key 1/2/3 otherwise.
  Manual mode uses factory Z/X/C.
- [Keychron catalog](current/KEYCHRON_HE_LAYOUT_CATALOG.md): custom firmware
  is required for the discussed HE routes; do not promise stock-firmware support.
  Ready-made images cover some models; other exact variants require applying
  the published source changes and building matching firmware. Layout additions
  do not require repeating this already established protocol investigation.
- [Wooting split layouts](current/WOOTING_EXTENDED_LAYOUTS_2026-09-19.md):
  independent physical Space/Fn channels implemented; split hardware validation
  remains pending. Region/split selection is manual.

NuPhy BH65, Field75 HE V2, Halo65 HE and WH80 remain **Research incomplete** (gray). Their unresolved report-field mapping is not merely a range endpoint uncertainty, so they do not qualify for the implemented yellow category.

The complete [yellow model catalog](development/keyboard_support_notices.json) generates runtime notices and is checked against the live Sheet.

## NuPhy Air75 HE custom firmware

The wired **NuPhy Air75 HE ANSI** is **Supported with custom firmware**.
HallJoy reads per-key travel on Windows and Linux and automatically selects
the 84-key ANSI layout. A tester confirmed analog input with the HallJoy test
build. On stock firmware, HallJoy can still read key travel, but the firmware
reports one changed key at a time and may miss short presses.

Use the firmware project for the Air75 HE ANSI. It provides browser
installation and rollback instructions under Getting started.
[open-air75he v1.8.0 download](https://github.com/androettop/open-air75he/releases/tag/v1.8.0) · [Installation and rollback](https://github.com/androettop/open-air75he/tree/v1.8.0#getting-started).

[Implementation and scope](current/NUPHY_A0_CADENCE_2026-12-08.md#halljoy-support-for-open-air75he).

## Disabled research

IROK ND75 and ROG Azoth 96 HE are not enabled in ordinary builds. The earlier NA87 Pro hold is superseded for the exact JingTai V1 identities documented below.
Their retained research and device notices are not working support claims.

See the [complete layout catalog](KEYBOARD_LAYOUTS.md) for exact regional
variants and the [HallJoy Discord](https://discord.gg/X5QsZJdN5a) for reporting a
specific device result. Historical audits are evidence at their recorded date;
later integration records and owner decisions supersede their status statements.


## AJAZZ AK820 MAX HE (wired, RGB) — formerly "AK820 MAX RGB" (local candidate, 2026-09-22)

Ordinary Release now enables the tester-confirmed wired RGB route. Exact
admission is SG8994HERGB V1.13.17, including its trailing firmware padding.
No-light/Ultra/wireless variants are not covered. Raw sensor values use the
same session-local dynamic bounds and median filter as tester revision5;
normalized percentages are not calibrated millimetres. No forced logging,
calibration writes or diagnostic depth subscription. Live device assignments
and Fn are retained; no new automatic geometry preset is claimed.

See current/AJAZZ_AK820MAX_REVIEW_2026-09-20.md for evidence and validation.

## Local Neo65 Sonic HE+ addition (unreleased)

Native wired E560:EE65 ANSI / E560:EF65 ISO admission on FF60:61, 33-byte native
reports. All 67/68 factory positions including Fn are bound; six read-only D0 A6
pages cover the 80-slot matrix. Uses per-key switch travel and enabled top/bottom
dead zones read from D0 A9/AA, without changing calibration, mode or saved settings.
Unknown range/packet shape is rejected. No Synapse or manufacturer app required;
close NeoFlux while HallJoy owns the vendor collection. Curves/bindings/ViGEm are
normal HallJoy paths. Manual layouts use factory positions; device remaps and
automatic geometry are not imported. Validated by official firmware component
execution and host regression, not physical hardware. Firmware/switch behavior
remains experimental with a yellow notice.

[CritHit C-LAVA 81 PRO](current/CRITHIT_C_LAVA_81_PRO_2026-12-16.md)
is supported over wired USB 19F5:9054 with passive A0 travel, per-report
scaling and automatic 81-key ANSI layout selection. The issue reporter
confirmed simultaneous keyboard and gamepad input in a Windows game.

[Redragon Otiim Magnetic K729RGB-M](current/REDRAGON_OTIIM_K729_2026-12-14.md)
is supported over wired USB on Windows and Linux. The first valid travel event
selects ANSI (19F5:FB3A) or ABNT2 (19F5:FB52). A Windows tester confirmed
ANSI input. ABNT2 coverage is based on firmware 103 and protocol replay.
The local test build checks for missing travel automatically. If it can
identify the active keyboard profile, it saves only the travel reporting
flag in that profile when necessary. It never prompts for a profile.
A nonzero saved selection may be stale after power loss, so recovery waits
for a matching keyboard event in that case. Ordinary analog input remains
available regardless of the check. Automatic recovery needs hardware testing.

[Redragon Dharma K556RGB-M](current/REDRAGON_K556RGB_M_2026-12-22.md)
is Supported over USB (2E3C:C365) with the 106-key ABNT2 layout.
The local build received W669 travel, release and simultaneous input.
This fix is included in 1.7.1.

Redragon K617 HE (Fizz Magnetic) is Supported over USB (W669). Version 1.7.1
recognizes the M and MP variants and selects ANSI (61 keys), ISO (62)
or ABNT2 (63) on the first live event. Travel follows physical positions
even if digital assignments are missing, remapped or disabled. The original
1.7.0 release can miss newer revisions. A tester confirmed mapping, dead zones
and gamepad detection in games and online controller testers.
[Revision and test details](current/REDRAGON_K617_HE_2026-12-22.md)

Experimental Logitech G512 X 75 wired (`046D:C35F`) reads travel from magnetic switches.
ANSI is the default. Press the extra key next to left Shift to select ISO.
With six or more analog keys down, a split report can briefly leave the wrong
key active on release. [Evidence and limitations](current/LOGITECH_G512_X_75_2026-12-30.md)

Experimental Logitech G PRO X2 RAPID (`046D:C364`): HID++ feature `0x1B08` v2
reports simultaneous key depths. The tester log verifies all 84 key IDs. The
built-in ANSI TKL preset is selected automatically. [Details](current/LOGITECH_RAPID_2026-10-05.md)

Logitech G PRO X TKL RAPID (`046D:C35B`) is unsupported with the reviewed stock
firmware. On 170.4.20 the analog stream omitted W's release during an A+W
test, leaving the virtual stick engaged. The device needs a verified source of
independent simultaneous key depths before admission can be reconsidered.
[Log 35 analysis](current/LOGITECH_RAPID_2026-10-05.md#log-35-release-missing-from-the-analog-stream-with-ordered-reads-2026-11-07)

Experimental MelGeek MADE68 Air (`0416:0114`, 2026-10-12): live key travel for all 68 keys through the
vendor report mode (`set_report` 2 on the vendor collection `FF60:61`, the mode the MelGeek HIVE configurator uses on its
Calibrate/Detect tabs; no calibration). HallJoy switches the mode on while it runs (only when it reads 0) and writes 0 on exit.
Position 0..46 per key, change-driven bursts about every 50 ms (about 20 updates per second per key in mode 2). The key-id table
(68 ids, 65 verified on the keyboard by pairing with Windows key-downs, the rest from the photo) is built in and checked at run time;
the built-in ANSI layout (68 keys) is selected automatically. Each run also tries report mode 1 once and keeps it only when it is
clearly faster. Yellow notice "MelGeek MADE68 Air: hardware testing incomplete".
[Details](current/MELGEEK_MADE68_AIR_2026-10-12.md)

Switched off: Red Square Alumix 68 Yotei (Magnetite Ice) (`0C45:80A2`, RSQ-20058,
2026-10-12). Owner decision; Sheet status "Research frozen; tester needed" (gray). The AULA MINI 60 HE PRO has the same USB identity and
transport, and the Alumix backend had been probing and mislabeling it; the implementation (read-only
polling of the key-depth table on exact firmware v1.30) stays in the tree behind `kAdmitted=false`
and no build detects or talks to the device. [Details](current/ALUMIX68_RSQ20058_2026-10-06.md)

Red AJAZZ AK820 MAX HE, Sonix revision (`0C45:80B1`, Driveall "AK820MAX", 2026-10-08):
not supported. The model is not admitted by any build; the keyboard is not detected.
The implementation stays in the tree behind `Ak820Admitted=false` for a future decision.
Owner decision and the evidence that led to it: [details](current/AJAZZ_AK820MAX_SONIX_80B1_2026-10-08.md).
The Witmod unit (`0416:7372`) is Supported separately.

Generic support (2026-10-07): BY/IPI keyboards (`372E`) whose UUID is not in the
catalog, e.g. FuryCube M35HE (`372E:10A3`, UUID `0x110000000065`), connect with keys,
live map and calibration read from the keyboard; Logitech devices reporting HID++
`0x1B08` connect with run-time key learning. Yellow "Keyboard not in the list"
notice. [Details](current/GENERIC_PROTOCOL_SUPPORT_2026-10-07.md)

Generic SparkLink V2 (implemented 2026-10-12, enabled in 1.6.10): any keyboard whose VID:PID is in the SparkLink PlayJoy
vendor's official keyboard list (551 identities; IPI, AULA, Everglide and many other brands),
not named above, connects after the device-info reply and one live travel read succeed.
Key positions come from the keyboard; manual/default layout; same yellow notice. VID `3151`
is excluded. [Details](current/SPARKLINK_GENERIC_ADMISSION_2026-10-12.md)

Supported Redragon K686 HE (user confirmation, 2026-10-31) uses the same W669 transport with exact
official identities `7431USHEXYXK686JCARGB` (K686BG-RGB-M ANSI),
`7431BRHEXYXJCARGB` (K686BG-RGB-M ISO) and `7431UKHEXYXBJCARGB` (K686RGB-M ISO),
98/99-position factory maps and automatic layouts. The owner relayed that the
K686BG-RGB magnetic keyboard now works perfectly; prior controller issues are
closed by that confirmation. Regional profiles remain exact, not PID-only.
[Details](current/REDRAGON_K686_2026-10-05.md)

Supported Redragon Kumara RT Magnetic K552-M (user confirmation, 2026-10-31) uses the same W669 transport
(`2E3C:C365`) with exact official identities `7295USHEXYXJCARGB` (ANSI, 87 keys),
`7295UKHEXYXK552JCARGB` / `7295UKHEXYXXK552JCARGB` (ISO, 88) and `7295BRHEXYXK552JCARGB`
(ABNT2, 89), factory maps and automatic layouts. The tester confirmed ISO
identification, analog mapping, Gamepad Tester and Enter the Gungeon. Their system
used the Redragon K552 RGB M SP Installer V2 package, version 2.06; this is observed
test context, not an established universal driver requirement. UI observations and
Diablo IV / Need for Speed Heat input compatibility remain separate open reports.
[Details](current/REDRAGON_KUMARA_K552M_2026-10-28.md)

### Further native protocol additions (local, unreleased)

- EPOMAKER HE68 Lite: exact RongYuan boards2761/2762/2883/3664, factory matrices,
  existing1B event stream and precision handling. USB only; manual layout.
  Default3.4mm normalization matches the manufacturer's Clear Mag switch travel;
  switch replacements may require range validation. All keys, bindings and virtual
  gamepad enabled; experimental yellow notice. No physical-device test.
- IROK MG68 Plus, ND63 Ultra, ND68 Pro and RA68: official JingTai V2 row protocol,
  read-only device info/layout/travel queries through existing native SparkLink.
  Exact1CA6:052A/0531/052C/0528 FFB0:1 identities; live protocol admission required.
  Default3.5mm scale per official SDK, live base assignments, manual layouts.
  Enabled analog/bindings/gamepad with yellow notice. No physical-device tests.
  RA68 on the separate HuoChaiRen protocol is NOT included. MG75 Max stays confirmed.
- The later [Ace 60 integration](current/MCHOSE_ACE60_IMPLEMENTATION_2026-11-15.md)
  supersedes the September research-only status.


## Additional local experimental USB support (2026-09-24)

EPOMAKER HE75 Mag and GamaKay NS75 use the enabled RongYuan stream backend,
with exact board identities and manufacturer factory key maps. Detection,
independent analog values, bindings and virtual gamepad output are enabled.
Both show yellow notices: physical testing and switch-specific full-travel
normalization remain unverified (4 mm nominal range). Wired USB only; manual
layout selection. These additions are not in the published 1.6.2 release.


## Further local experimental USB profiles (2026-09-24)

EPOMAKER HE68 Mag (board2465), MonsGeek FUN75 (2648), MSI STRIKE 700 HE
(3409/3595): exact board+USB admission, factory-position analog, bindings and
virtual gamepad through backend22. MSI queries firmware precision. Nominal4mm
normalization remains switch-dependent and unverified. Other HE68 USB variants
are not inferred. FUN75 name comes from the pinned OEM catalog, not proof of a
retail launch. All use manual layouts and yellow notices.

IROK catalog entries Mars75 / Mars75 Pro / Mercury68 Max correspond to the
official IROK client CAROTMAS Mars75 / Mars75 PRO / Mer68_Max classes. Enabled
JingTai V2 notices for1CA6:052B/052D,FFB0:1 after existing semantic admission;
live key-map and independent row-depth reads,3.5mm nominal scale. Pro shares PID
with base Mars75 and uses the same protocol; no profile-specific behavior is
guessed from the PID. Firmware/range testing pending. Mercury68 SE is excluded
from this promotion because the catalog contains several incompatible protocols.
These are local additions, not published1.6.2 support.


## HE60 / HE75 V2 / Mercury68 SE additions (local, 2026-09-24)

EPOMAKER HE60 Wired (3691), HE60 Wireless (3692) and HE75 V2 (3518)
use exact RongYuan USB identities and factory maps. Wireless is a model name;
HallJoy support here requires a USB cable. HE75 V2 uses3.5mm nominal travel
from the official Creamy Jade specification; TMR is not included. HE60 uses
a provisional4mm nominal range; its official reservation page and OEM catalog
do not constitute a hardware test or confirmation of retail availability.
IROK/CAROTMAS Mercury68 SE (JingTai V2) uses1CA6:0540,FFB0:1 and the existing
3.5mm SparkLink live-row path. Other Mercury68 SE protocol variants remain
unpromoted. All four entries have enabled analog/bindings/gamepad, manual
layouts and yellow testing notices.


## AJAZZ AK680 MAX HE — Supported (2026-11-05)

Owner accepts a tester's report that AJAZZ AK680 Max works normally without
complaints and requests Supported status. The existing wired RongYuan stream22
implementation is retained: exact boards2255 (3151:502D) and2336/2343/2371
(3151:502F), complete per-key maps, bindings and gamepad output. Built-in68-key
ANSI preset "AJAZZ AK680 MAX HE + ALUX68 AIR + ALUX68 PRO ANSI" already has
automatic selection for every admitted AK680 MAX profile. Testing notices are
removed only for its exact token/PID pairs. ALUX68 AIR/PRO share the geometry but
retain their own experimental status. This does not admit AK680 V2/V3 or new
wireless transports. [Tester decision and validation](current/AJAZZ_AK680MAX_SUPPORTED_2026-11-05.md).

## Keydous NJ98-CP V4S TMR (local, 2026-11-05)

Exact board3793 / wired3151:5030 uses RongYuan stream and its automatic97-key
ANSI preset. Tester reports smooth wired gamepad output; log has9,635 updates
and zero backend failures. Feature precision takes priority with reviewed .01mm
fallback; scale remains4mm for switch replacement. Calculator/encoder actions
are excluded. Receiver3151:5038 proves remote3793 before model-specific commands.
Old RF tests establish genuine varying depths, releases and virtual gamepad input,
but 343–406ms sweeps were unsuitable for gaming. Revision2 removes320ms of fixed
host waits per sweep, publishes pages immediately, recovers transient busy states
without renegotiation, and attempts immediate1B streaming on an exact paired HID
input collection. A later November6 log confirms4,277 real RF stream samples,
no recorded stream I/O errors, varying gamepad output and releases; tester reports
tracking alright. Startup remains unstable: an earlier run had73 sharing-error32
opens, and reboot did not immediately restore either build. The successful run
has no open error. Unknown holder/state; no claim that the older build caused
recovery. Actual polling rate, long holds, typing and cleanup still need testing;
model remains Experimental. See [stream/startup evidence](current/KEYDOUS_NJ98_V4S_STREAM_2026-11-06.md).
No2k/8k analog rate or general gaming suitability is claimed.
[Revision3 host correction](current/KEYDOUS_NJ98_V4S_LIVENESS_2026-11-06.md) seeds
initial depth before enabling the stream, preserves unchanged holds/connection
using genuine F7 online replies, and retains neutralization on lost/offline radio.
It addresses false depth-age expiry; initial sharing-error32 contention remains
unresolved. Revision3 logs confirm quick startup and stable captured connection,
but the tester reports retained depths. [Revision4](current/KEYDOUS_NJ98_V4S_RECONCILE_2026-11-06.md)
fixes a reproducible unread-inbox/send-ready stall and moves table freshness
sequencing to actual command issue. The revision4 tester noticed no sticking.
The log shows two genuine table-zero corrections. It also shows an intermittent
startup with a receiver-reported offline transition, and the same94.3% output
ceiling seen in the earlier wired log with this profile. Revision5 requires an
actual depth packet to confirm streaming. Earlier table samples retain a bounded
lifetime even after another key confirms the stream. See the
[November 7 retest](current/KEYDOUS_NJ98_V4S_LOG31_2026-11-07.md).
[November11 revision6 report](current/KEYDOUS_NJ98_V4S_LOG51_2026-11-14.md)
shows a26s residual in both stream and accepted table replies. Saved received
zeros are applied; no skipped table zero is recorded. The exact RF/firmware/cache
cause remains unresolved. Wireless stays Experimental; no three-key cap is inferred.
[Revision7 host fix](current/KEYDOUS_NJ98_V4S_F7FC_FIX_2026-11-14.md) confirms
F7/FC response replacement without blind waits or rejecting status-looking depth
pages. Unconfirmed marker/metadata transport still attempts genuine1B input and
records the table limitation. No claim that upstream residuals are fixed.
[Revision7 tester result, November16](current/KEYDOUS_NJ98_V4S_LOG59_2026-11-16.md)
confirms working response synchronization but remaining4+ key sticking. A remote
reply wait blocks full-table repair for at least41s while streaming continues;
saved received zeros are applied. RF remains Experimental; USB confirmation retained.
[Revision8](current/KEYDOUS_NJ98_V4S_COMMAND_HANDOFF_2026-11-16.md) applies late
pages under their original stream-order ticket and restores the manufacturer10ms
remote-command handoff interval after reproducing a single-mailbox overwrite.
Independent interrupt input remains unpaced. In the November 21 retest,
the table stalled for about 61 seconds while stream input continued.
A residual 9.1% stick output was visible after a digital release. Wired USB
remains confirmed and 2.4 GHz remains Experimental.
The shared Rust driver now checks board 3793 again before retrying a
missing page once. A persistent failure ends the session. Hardware
validation of this recovery is pending.
See [wired implementation](current/KEYDOUS_NJ98_V4S_2026-11-05.md),
[initial receiver](current/KEYDOUS_NJ98_V4S_WIRELESS_2026-11-05.md) and
[gaming correction/evidence](current/KEYDOUS_NJ98_V4S_GAMING_2026-11-05.md).

## Keydous / Skyloong additions (local, 2026-09-24)

Keydous NJ68 Pro-CP (2515), Skyloong GK61 HE (2674), GK68 HE (2681),
GK75 HE (2450/2507) have enabled exact USB admission, factory-position analog,
bindings and virtual gamepad via the existing RongYuan stream backend.
Manual layouts and yellow notices; no physical testing claimed. NJ68 Pro-CP
uses3.5mm nominal travel for stock Gateron Jade Pro. Skyloong uses4mm nominal
travel, with switch variants unverified. Mechanical/optical namesakes, MIX
variants and unlisted firmware identities are not inferred from these profiles.


## Earlier Keydous USB profiles (local, 2026-09-24)

NJ81-CP (board2454,3151:5030) and NJ98-CP (2576,3151:502F) use enabled
RongYuan stream input with exact factory maps, bindings and virtual gamepad.
Manual layouts, yellow notices. These names follow the OEM catalog; no claim
is made that every historical revision shares this protocol. NJ98-CP V3 is
not promoted by name alone. NJ81 uses provisional3.5mm normalization for Jade
Pro; NJ98 uses the vendor3.3mm travel setting. Switch/firmware scale validation
remains pending. No physical tests or wireless support claimed.


## Akko V3 profiles (local, 2026-09-24)

MOD007S V3 HE (boards2683/2704) and MOD007B V3 HE (2871/2872), ANSI/ISO,
have enabled exact RongYuan USB admission, factory-position analog, bindings
and virtual gamepad. Manual layout selection and yellow notices. Nominal4mm
travel; switch range and hardware operation remain unverified. These exact V3
identities do not establish coverage of all MOD007B HE or Year of Dragon editions.
No firmware changes or wireless transport support are required/claimed.


### Local EPOMAKER HE65 Mag / HE108 extension (2026-09-24)

Experimental USB RongYuan stream support: HE65 Mag board2376 (3151:502F),
HE108 board3365 (3151:5030), exact factory matrices from 1f2b67b9.js and
87c45d0d.js. Both inherit the reviewed common stream unchanged. Independent
key analog, bindings and gamepad enabled; manual layouts, yellow notices.
HE65 Mag nominal4mm; HE108 stock Creamy Jade total travel3.3mm. Switch-specific
range and hardware validation remain pending. No wireless claim, HE65 Mec/V2
alias expansion, physical-test claim or GitHub publication.
Sources: https://epomaker.com/blogs/manuals/epomaker-he65-mag-manual and
https://epomaker.com/products/epomaker-he108 .


### Local RongYuan batch: 17 models / 22 revisions (2026-09-24)

USB analog, bindings and virtual gamepad enabled; yellow hardware/range notices,
manual layouts. Exact admitted revisions below; namesakes and wireless transport
are not implied. No physical-device test or firmware emulation is claimed.

| Brand | Model | Board | USB VID:PID | Nominal range |
|---|---|---|---|---|
| FL ESPORTS | GP75 HE | 2669 | 3151:5030 | 4000 um |
| FL ESPORTS | MK870 HE | 2703 | 3151:5030 | 4000 um |
| FL ESPORTS | NX68 Pro | 2447 | 3151:5030 | 4000 um |
| FL ESPORTS | Blend HE | 2699 | 3151:5029 | 4000 um |
| FL ESPORTS | X80 HE | 2988 | 3151:5030 | 4000 um |
| FL ESPORTS | X80 HE | 3335 | 3151:5029 | 4000 um |
| FL ESPORTS | NX108 | 3012 | 3151:5030 | 4000 um |
| FL ESPORTS | NX108 | 3336 | 3151:5029 | 4000 um |
| Syntech | Chronos 68 | 2446 | 3151:502D | 4000 um |
| Nyfter | Nyfboard HE 82K | 2752 | 3151:502F | 4000 um |
| Nyfter | Nyfboard HE 61K | 2960 | 3151:5029 | 4000 um |
| AIM1 | MATATAKI (US) | 2939 | 3151:5029 | 4000 um |
| AIM1 | MATATAKI (US) | 3026 | 3151:5029 | 4000 um |
| SAVIO | ASTRAL | 3151 | 3151:5029 | 4000 um |
| GAMEPOWER | Tirus HE80 | 3108 | 3151:5030 | 4000 um |
| GAMEPOWER | Tirus HE80 | 3725 | 3151:5029 | 4000 um |
| KYSONA | KM82 HE | 3340 | 3151:502D | 4000 um |
| OUSAID | HG68 HE | 3316 | 3151:5030 | 4000 um |
| OUSAID | HG68 HE | 3414 | 3151:5029 | 4000 um |
| MEETION | Magic A75 | 3367 | 3151:5029 | 3300 um |
| MEETION | Magic A68 | 3362 | 3151:502D | 3300 um |
| EvoFox | Ronin HS65 | 3669 | 3151:5029 | 4000 um |
| EvoFox | Ronin HS65 | 3934 | 3151:5029 | 3300 um |

[Ronin HS65](current/EVOFOX_RONIN_HS65_3934_2026-12-16.md) uses the wired
66-key ANSI preset on both boards. The paired board identity selects the
range. Hardware validation is pending.

Ranges are provisional except vendor explicit travel bounds; replaced switches
and firmware endpoint differences may need adjustment. AIM1 covers US only.
Nyfter scope is the exact factory profiles, without blanket 1.0/2.0 alias claims.
See current RONGYUAN_BATCH_2026-09-24.md for evidence and deferred candidates.

## RongYuan stream expansion: second batch (2026-09-24)

Later update: AK680 MAX HE is Supported following the2026-11-05 owner/tester
confirmation; its entry below preserves the original admission/range record.

Experimental wired USB support; detection, analog input, bindings and gamepad output enabled. No physical-device test is claimed. Exact factory matrices and board identities are pinned in `research/rongyuan-stream/`. Wireless transport is not admitted.

| Model | Board revisions | Normalization (mm) |
|---|---|---|
| AJAZZ AK680 MAX HE | 2255, 2336, 2343, 2371 | 4.0 |
| AJAZZ AK680MC | 2605, 2609, 2608 | 4.0 |
| AJAZZ ALUX60 | 2621, 2622, 3218 | 3.3 |
| AJAZZ ALUX68 AIR | 3025 | 4.0 |
| AJAZZ ALUX68 PRO | 2592, 2593, 2599 | 3.4 |
| AJAZZ NS67 | 2810 | 4.0 |
| AJAZZ NS67 PRO | 2746 | 4.0 |
| AJAZZ NS87 | 3065, 3112 | 4.0 |
| ARDOR GAMING Radiant | 2957 | 4.0 |
| ASTROMEDA AMGK80-001 | 3536, 3537 | 4.0 |
| DSPIXEL DS KEY | 2788, 3189 | 3.3 |
| DSPIXEL Magic 80 | 3714 | 3.3 |
| HATOR Skyfall 65 MAG Ultra 8K | 2917, 2918 | 3.5 |
| HATOR Skyfall 80 MAG Ultima 8K Wireless | 2800, 2857, 2858, 3627, 3628, 3629 | 3.5 |
| KiiBOOM Cybrix29 | 2886 | 4.0 |
| MAMBASNAKE M82 HE | 2335 | 3.4 |
| MAMBASNAKE X60 HE | 2368 | 4.0 |
| PIIFOX DEFENDER 68 | 2499 | 4.0 |
| PIIFOX ER75 PRO | 3473 | 4.0 |

Ranges without a vendor limit remain provisional (4 mm); they do not imply measured sensor travel. HATOR uses the stock 3.5 mm switches; ALUX60 and DSPIXEL use vendor 3.3 mm limits, ALUX68 PRO uses 3.4 mm. M82 HE uses the advertised 3.4 mm actuation span. Cybrix29 support covers analog keys, not analog knob depth. See `current/RONGYUAN_BATCH_2_2026-09-24.md` for admission evidence and exclusions.

## RongYuan stream expansion: third batch (2026-09-24)

Experimental wired USB support, enabled detection/analog/bindings/gamepad with yellow notices. Exact magnetic revisions only; no wireless or physical-test claim. Factory maps and identities are source-pinned. Full-scale normalization remains provisional 4 mm; switch-specific endpoints need confirmation.

| Model | Board revisions |
|---|---|
| Blackstorm Renegade HE | 3355 |
| EWEADN DEEP68 HE | 2578, 2710, 2711, 2955 |
| EWEADN DEEP80 HE (magnetic version) | 2574, 2652, 2653 |
| EWEADN DEEP80 Pro HE (magnetic version) | 2906 |
| EWEADN SEEK75 | 2799 |
| EWEADN ZAP68 HE | 2348, 2426, 3035, 3036 |
| EWEADN ZAP68 Ultra HE | 2554, 2510 |
| EWEADN ZAP87 HE | 3011 |
| FREEWOLF F68 PRO | 2594 |
| GAMEBOOSTER RAPID HE | 3278 |
| Oniverse Maegnus | 3267 |
| Rampage KAISEL | 3114 |
| Rampage ZENITH PRO | Supported: board 2310, USB 3151:502D, firmware 0307; tester confirms normal operation on 2026-11-23. Analog and gamepad release are logged; three late zero-depth corrections are retained in the report. Built-in ANSI layout; board 2466 remains unconfirmed. [Revision and axis details](current/RAMPAGE_ZENITH_PRO_2026-11-05.md) |
| Valkyrie VK Mag68 | 2320, 3390 |
| Valkyrie VK Mag68 Max | 3194 |
| Valkyrie VK Mag75 | 2246 |
| Valkyrie VK Mag75 Lite | 2234 |
| Valkyrie VK Mag75 Max | 2398 |
| Valkyrie VK Mag75 Pro | 2227 |
| Valkyrie VK NB68 | 2560 |
| Valkyrie VK NB68 Max | 2757, 3111 |

Valkyrie MAG/NB and EWEADN variants are selected by exact board IDs, not shared VID/PID or retail names. DEEP80 Max, ZAP68 Pro and SMART875 are not implicitly admitted. Oniverse uses factory physical positions despite AZERTY legends. Details and deferred candidates: `current/RONGYUAN_BATCH_3_2026-09-24.md`.

## RongYuan stream expansion: fourth batch (2026-09-24)

Experimental wired USB support, full detection/analog/bindings/gamepad path, yellow notice, no physical test claimed. Exact factory maps and revisions only; manual layout selection.

| Model | Board revisions | Normalization um |
|---|---|---|
| ANTGAMER AGK75 PRO | 2651, 2425, 2328, 2629 | 4000 |
| ANTGAMER AGK75 U2 | 2281, 3064, 2642, 3005, 3512 | 4000 |
| ANTGAMER AGK87 | 2114, 2330 | 3400 |
| EDRA EK368RT | 2835 | 4000 |
| G TUNE GMK82 | 2912 | 3300 |
| IDEEZ SWIFT X85 | 2756, 3481 | 4000 |
| LinkerFoo LF67R1 | 3068 | 4000 |
| MICROPACK K-68M | 2546 | 4000 |
| ROYALAXE X68 | 2485 | 4000 |
| SARU KX69HE | 3166 | 3300 |
| SARU KX78HE | 3243 | 3400 |
| Titan Nation TITAN68HE | 2116 | 3400 |
| URX Core 75HE | 4175, 4248, 4325 (USB 39AB:9016) | 3300 |
| URX Core68 HE | 3513 | 3400 |
| Veekos Shine60 HE | 2836, 2832 | 4000 |

3300/3400 values follow vendor setting limits or stock switch specifications, not our measurement. 4000 remains provisional. G TUNE GMK82 uses its JIS factory matrix. ANTGAMER AGK75 PRO/U2 are not a claim for every unqualified AGK75; AGK87 requires magnetic switches. TITAN68HE does not cover a TITAN60 replacement case or MADLIONS TITAN68 Turbo. See `current/RONGYUAN_BATCH_4_2026-09-24.md`.


## Local RongYuan batch 5 — 2026-09-24

Seven additional experimental models, 13 exact revisions. Wired USB analog,
bindings and gamepad output enabled; physical hardware untested.

| Brand | Model | Exact revisions |
|---|---|---|
| BOYI | H60 Pro | 2764, 2875 |
| MageGee | AIR68 | 3146 |
| MageGee | Captain87 JIS | 2789 |
| Sunsonny | N-J100 | 2780, 3294 |
| Royal Kludge | A72HE | 3332, 3333 |
| XINMENG | Zero 68 | 3611, 3587, 3598, 3609 |
| COLORFUL | QY98 Ultra | 3257 |

Captain87 scope is JIS only. BOYI includes ANSI/UK; XINMENG includes the four
listed wired/tri-mode revisions via USB. QY98 Ultra does not include mechanical
QY98/Pro. A72HE has two independently mapped revisions; its launcher/knob
controls are not depth keys. BOYI and Captain87 normalize to3300um from vendor
settings; other ranges provisionally4000um. Full evidence and tests:
[current checkpoint](current/RONGYUAN_BATCH_5_2026-09-24.md).


## Local reviewed RongYuan batch

Wired USB; experimental, no hardware-test claim.

| Brand | Model | Board | Evidence and normalization |
|---|---|---|---|
| ATWO | GK7 MX | 3475 | Exact OEM magnetic record, loader and pinned factory map; wired USB; see RONGYUAN_BATCH_6_2026-09-24.md; OEM travel setting max3.3mm |
| HAVIT | KB900L | 3570 | Exact OEM magnetic record, loader and pinned factory map; wired USB; see RONGYUAN_BATCH_6_2026-09-24.md; OEM travel setting max3.3mm |
| HAVIT | KB904L | 3588 | Exact OEM magnetic record, loader and pinned factory map; wired USB; see RONGYUAN_BATCH_6_2026-09-24.md; OEM travel setting max3.3mm |
| UluGames | Howl 75 | 3437 | Exact OEM magnetic record, loader and pinned factory map; wired USB; see RONGYUAN_BATCH_6_2026-09-24.md; Provisional4mm normalization; switch-specific full travel not measured |
| UluGames | Howl 75 | 3403 | Exact OEM magnetic record, loader and pinned factory map; wired USB; see RONGYUAN_BATCH_6_2026-09-24.md; Provisional4mm normalization; switch-specific full travel not measured |
| GamePro | MK160B MAX | 2930 | Exact OEM magnetic record, loader and pinned factory map; wired USB; see RONGYUAN_BATCH_6_2026-09-24.md; Provisional4mm normalization; switch-specific full travel not measured |
| LOMZ | 75S | 2737 | Exact OEM magnetic record, loader and pinned factory map; wired USB; see RONGYUAN_BATCH_6_2026-09-24.md; Provisional4mm normalization; switch-specific full travel not measured |
| LOMZ | 75S | 2828 | Exact OEM magnetic record, loader and pinned factory map; wired USB; see RONGYUAN_BATCH_6_2026-09-24.md; Provisional4mm normalization; switch-specific full travel not measured |
| M4G | MAG 68 HE | 3017 | Exact OEM magnetic record, loader and pinned factory map; wired USB; see RONGYUAN_BATCH_6_2026-09-24.md; Provisional4mm normalization; switch-specific full travel not measured |
| Fuego | GKB904 | 3439 | Exact OEM magnetic record, loader and pinned factory map; wired USB; see RONGYUAN_BATCH_6_2026-09-24.md; OEM travel setting max3.3mm |
| XINMENG | Beat65 | 2326 | Exact OEM magnetic record, loader and pinned factory map; wired USB; see RONGYUAN_BATCH_6_2026-09-24.md; Provisional4mm normalization; switch-specific full travel not measured |
| XINMENG | Beat65 | 2436 | Exact OEM magnetic record, loader and pinned factory map; wired USB; see RONGYUAN_BATCH_6_2026-09-24.md; Provisional4mm normalization; switch-specific full travel not measured |
| XINMENG | Beat65 | 2535 | Exact OEM magnetic record, loader and pinned factory map; wired USB; see RONGYUAN_BATCH_6_2026-09-24.md; Provisional4mm normalization; switch-specific full travel not measured |
| XINMENG | Beat68 | 2589 | Exact OEM magnetic record, loader and pinned factory map; wired USB; see RONGYUAN_BATCH_6_2026-09-24.md; Provisional4mm normalization; switch-specific full travel not measured |
| XINMENG | Beat68 | 2590 | Exact OEM magnetic record, loader and pinned factory map; wired USB; see RONGYUAN_BATCH_6_2026-09-24.md; Provisional4mm normalization; switch-specific full travel not measured |
| XINMENG | Beat68 | 2680 | Exact OEM magnetic record, loader and pinned factory map; wired USB; see RONGYUAN_BATCH_6_2026-09-24.md; Provisional4mm normalization; switch-specific full travel not measured |
| XINMENG | Beat75 | 2770 | Exact OEM magnetic record, loader and pinned factory map; wired USB; see RONGYUAN_BATCH_6_2026-09-24.md; Provisional4mm normalization; switch-specific full travel not measured |
| XINMENG | Beat75 | 2797 | Exact OEM magnetic record, loader and pinned factory map; wired USB; see RONGYUAN_BATCH_6_2026-09-24.md; Provisional4mm normalization; switch-specific full travel not measured |


## Local reviewed RongYuan batch

Wired USB; experimental, no hardware-test claim.

| Brand | Model | Board | Evidence and normalization |
|---|---|---|---|
| MechLands | M75 | 2496 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; Provisional4mm normalization; no physical measurement |
| Womier | SK61 HE | 3708 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; Official SK61 HE actuation maximum3.3mm |
| Nova Gaming | GK505 Eon | 3302 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; Provisional4mm normalization; no physical measurement |
| EPOMAKER | G84 HE JIS | 3703 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; Provisional4mm normalization; no physical measurement |
| EPOMAKER | HE60 Lite | 3727 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; OEM travel.max 3300um |
| EPOMAKER | HE60 Lite | 3759 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; OEM travel.max 3300um |
| EPOMAKER | HE60 Wired | 3746 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; OEM travel.max 3400um |
| MonsGeek | M2 V5 HE | 2601 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; Provisional4mm normalization; no physical measurement |
| MonsGeek | M3 V5 HE | 2585 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; Provisional4mm normalization; no physical measurement |
| CHERRY XTRFY | K5 Pro TMR Compact | 2626 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; OEM travel.max 3500um |
| EWEADN | V99 (magnetic version) | 2279 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; Provisional4mm normalization; no physical measurement |
| EWEADN | SMART 875 HE | 2637 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; Provisional4mm normalization; no physical measurement |
| EWEADN | ZAP87 HE | 2527 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; Provisional4mm normalization; no physical measurement |
| EWEADN | ZAP68 SE | 3225 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; Provisional4mm normalization; no physical measurement |
| FL ESPORTS | GP75 HE | 2869 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; Provisional4mm normalization; no physical measurement |
| FL ESPORTS | GP87 HE | 3007 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; Provisional4mm normalization; no physical measurement |
| FL ESPORTS | GP87 HE | 3539 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; Provisional4mm normalization; no physical measurement |
| FL ESPORTS | D75 HE | 3542 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; Provisional4mm normalization; no physical measurement |
| FL ESPORTS | D98 HE | 3556 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; Provisional4mm normalization; no physical measurement |
| FL ESPORTS | Flame65S | 3547 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; Provisional4mm normalization; no physical measurement |
| FL ESPORTS | FL750 (magnetic version) | 3003 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; Provisional4mm normalization; no physical measurement |
| FL ESPORTS | FL750 (magnetic version) | 3524 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; Provisional4mm normalization; no physical measurement |
| GAMEPOWER | Nexa HE60 1K | 2406 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; OEM travel.max 3300um |
| JEDEL | KL166 | 2729 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; OEM travel.max 3300um |
| SALPIDO | SHOT209 | 2932 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; OEM travel.max 3300um |
| MageGee | MK-BOX (magnetic version) | 2311 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; OEM travel.max 3300um |
| HAWK Gaming | HK550 | 3760 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; Provisional4mm normalization; no physical measurement |
| HAWK Gaming | HK610S | 3677 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; OEM travel.max 3300um |
| DARKFORCE | Fib(68) | 3055 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; Provisional4mm normalization; no physical measurement |
| IDJ | H60HE | 3078 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; Provisional4mm normalization; no physical measurement |
| IDJ | H60HE | 3079 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; Provisional4mm normalization; no physical measurement |
| ANGRYSHARK | Final 75 | 3089 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; Provisional4mm normalization; no physical measurement |
| Koda | A68 | 3244 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; Provisional4mm normalization; no physical measurement |
| Funbey | AST V68 | 3292 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; OEM travel.max 3300um |
| Funbey | Coke V68 | 3291 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; OEM travel.max 3300um |
| E7 | 68 PRO V2 | 3383 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; Provisional4mm normalization; no physical measurement |
| XINMENG | X87 TMR | 3486 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; Provisional4mm normalization; no physical measurement |
| XINMENG | X98 V3 (magnetic version) | 3277 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; Provisional4mm normalization; no physical measurement |
| JINGSU | KA67 | 3106 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; Provisional4mm normalization; no physical measurement |
| JINGSU | KB98 | 3520 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; Provisional4mm normalization; no physical measurement |
| JINGSU | KCC04A | 3193 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; Provisional4mm normalization; no physical measurement |
| JINGSU | KE87 | 3711 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; OEM travel.max 3300um |
| Ninjadog | Varna Atlas | 3076 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; Provisional4mm normalization; no physical measurement |
| PSYCommu | PSY P1 | 3425 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; Provisional4mm normalization; no physical measurement |
| NOS | C800 ALU (UK) | 3663 | Exact OEM magnetic identity, loader and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; Provisional4mm normalization; no physical measurement |
| Fury | Kanabo K6 | 2763 | Exact OEM magnetic record and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; Official full travel4mm |
| Titan Nation | TITAN60 PCB | 2220 | Exact OEM magnetic record and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; OEM travel.max3.4mm; factory map has60 keyboard positions |
| Titan Nation | Storm68 | 2816 | Exact OEM magnetic record and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; OEM travel.max3.4mm |
| Valkyrie | VK 99 Gaming (Naruto) | 2831 | Exact OEM magnetic record and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; Provisional4mm normalization; exact VK99 Gaming revision only |
| ASTROMEDA | AMGK80-001 | 3389 | Exact OEM magnetic record and factory map; wired USB; RONGYUAN_BATCH_7_2026-09-24.md; Provisional4mm; MiningBase company matches ASTROMEDA ownership |


## EWEADN SparkLink expansion (local, 2026-09-24)

Wired USB only; native SparkLink V2 live layout/travel queries, ordinary HallJoy bindings and virtual gamepad output. Experimental, not physically tested. Source: official E HUB 3.3.2; pinned catalog/SDK in `research/eweadn-sparklink/`. Device-info type1 is keyboard; the magnetic subtype is a separate byte. Factory configuration is not modified. Current base-layer key codes are read from the device.

| Model | PID (VID 1CA6) |
| --- | --- |
| EWEADN X87HE | 1C0A |
| EWEADN DEEP68 Pro HE | 1C14 |
| EWEADN DK68 HE | 1C12, 1C1F |
| EWEADN DK68 Star HE | 1C2B |
| EWEADN DK63 Star HE | 1C2B |
| EWEADN DK68 V2 HE | 1C3C, 1C1A |
| EWEADN DK80 HE | 1C3D |
| EWEADN DK68 Pro HE | 1C23, 1C2C |
| EWEADN ES68 | 1C24 |
| EWEADN ES68 EVO | 1C2F, 1C4C |
| EWEADN ES68 Lite | 1C4A |
| EWEADN DK63 HE | 5E01 |
| EWEADN DK75 Pro HE | 2709 |
| EWEADN DK75 E HE | 2708 |
| EWEADN DK75 HE | 270A |
| EWEADN Gamma75 HE (EXX collaboration) | 1C37, 1C45 |
| EWEADN DEEP80 Max HE (magnetic version) | 1C0C |

Travel is micrometres. The existing per-key 3.5mm initial / observed-upward-to-5mm normalization remains provisional for switch variants. Manual visual layout selection may be needed. DK63 Star and DK68 Star share a PID: runtime layout comes from the device, not a hardcoded model matrix. ES68 EVO includes the Full revision. Gamma75 covers only 1C37/1C45 revisions; Alpha87, PID1C2D X75/Gamma75 and shared ES68 boot identity remain outside this declaration. No blanket support for mechanical namesakes, other controller families or wireless transport.


## Local reviewed RongYuan batch

Wired USB; experimental, no hardware-test claim.

| Brand | Model | Board | Evidence and normalization |
|---|---|---|---|
| Game Arena | GKX68 MAGNUM | 2628 | Exact GKX68 MAGNUM magnetic OEM catalog, reviewed Common stream parent and complete factory matrix; Game Arena own-brand GKX68 MAGNUM product page. See NEXT_PROTOCOL_REVIEW_2026-09-24.md.; Provisional 4mm normalization; switch endpoint not physically measured. |
| Game Arena | GKX68 MAGNUM | 2790 | Exact GKX68 MAGNUM magnetic OEM catalog, reviewed Common stream parent and complete factory matrix; Game Arena own-brand GKX68 MAGNUM product page. See NEXT_PROTOCOL_REVIEW_2026-09-24.md.; Provisional 4mm normalization; switch endpoint not physically measured. |


## JingTai V1 expansion (local, 2026-09-24)

IROK NA87 Pro, ND63, Mercury68 / Mercury68 Pro (CAROTMAS Mer68 names), and IYX MU68 Pro use the enabled native V1 path. Exact VID/PID plus product strings, pinned per-key factory maps, base-layer assignment reads and independent half-matrix travel. Cyan/TTC names explicitly listed in the official client are included for ND63/MU68 Pro; Ultra, Polar75, MG75 and unrelated namesakes are excluded. Source audit rejects ambiguous maps.

Experimental wired USB; firmware-derived4mm normalization for ordinary NA87 Pro/MU68 Pro/ND63,3.6mm for identified Cyan/TTC variants; Mercury68/Pro provisionally3.5mm. Newer firmware and physical switch endpoints remain unverified. Exact automatic ANSI presets now cover these five models and the identified Cyan/TTC variants; see current/LAYOUT_EASY_BATCH_2026-09-24.md for the accompanying startup fix. No calibration or configuration writes. See current/JINGTAI_V1_EXPANSION_2026-09-24.md for evidence and validation.


### Local USB identity correction (2026-09-24)

Akko MOD007S V3 HE ANSI and ISO/UK additionally admit the alternate USB identity
found in the independent official MonsGeek client. Exact board proof, original
factory maps and yellow status retained. Existing USB variants remain supported.
See current/USB_IDENTITY_AUDIT_2026-09-24.md for source and held candidates.

Valkyrie VK Mag75 Max also admits an exact alternate USB identity, supported by
the matching official factory matrix and archived v306 analog-stream firmware.
Packet-writer component replay passed; physical validation remains outstanding.
Its experimental status and existing identity are retained.


## SteelSeries Apex Pro (local, 2026-09-25)

Supported input for original full-size Apex Pro, USB1038:1610, firmware4.16.8.
The native vendor collection reads actual filtered ADC samples and firmware
calibration extrema; HallJoy supplies curves, bindings and virtual gamepad output.
Only the OmniPoint sensor section exposes analog: ordinary switches outside it
are not converted into synthetic depth. Other Apex generations/PIDs/firmwares
are not admitted by this integration. Close GG/other HID configurators for the
exclusive vendor connection. Firmware settings and calibration are never written.

Wire format, factory HID map and sensor provenance were recovered from the
hash-pinned official firmware. Real ARM read handlers passed offline emulation;
the remote owner subsequently confirmed working input after the reset fix.
This is user confirmation, not an agent hardware test or a precision measurement.
Exact visual layout/autoselect
is not added; manual layout selection remains available. Details and verification:
[current/STEELSERIES_APEX_PRO_IMPLEMENTATION_2026-09-25.md](current/STEELSERIES_APEX_PRO_IMPLEMENTATION_2026-09-25.md).


## SteelSeries neighboring models (local, 2026-09-25)

Experimental native analog: original Apex Pro TKL (1038:1614) and full-size
Apex Pro Gen 3 (1038:1640), firmware 4.16.8 only. Same canonical OmniPoint sensor
map and read-only ADC/calibration path as the confirmed original Apex Pro.
Ordinary switches outside the analog section do not gain analog capability.
Both models are enabled through bindings and virtual gamepad output, with yellow
notices for remaining physical range/noise validation. Original1610 remains
Supported with no yellow notice. No automatic visual layout added.
Each supported Apex Pro revision has a separate admission path.
See current/STEELSERIES_FAMILY_REVIEW_2026-09-25.md for firmware evidence.

2026-11-06: **wired Apex Pro TKL Gen 3 (1038:1642), firmware1.19.7** now has a
separate Experimental implementation. F3/50 reads current scanner values,
F3/51 layer0 reads extrema, and B6 reads normal mappings. Command/status/count/
HID echoes are validated. FFC0:1 requires65-byte input/output and645-byte Feature
capability, revalidated after open. Wireless IDs and TKL2023 remain excluded.
No firmware flash, diagnostic enable, calibration-start, profile or setting write.

Exact GG SVG presets ANSI85 / ISO86 / JIS89 select automatically using factory
layout F2 and live-session proof. Fitted magnetic channels only (61/62/65,
including Fn) provide analog; mechanical keys stay digital. Automatic layout
follows current single-key assignments; chords/macros retain their physical
analog channel and explicit label. Manual layout keeps factory assignments.
Metadata refresh follows input publication, one extra transaction per frame.

Offline exact-firmware replay passes 104 scoped scenarios. The first wired
ANSI hardware log confirmed 61 calibrated channels, four successful starts,
and 97,533 complete matrices by the last snapshot. The bound-key trace shows
variable depth, simultaneous left-stick axis movement, and return to center.
The reported reverse stick response appears between raw and filtered
values in HallJoy's curve stage. The exact curve settings at that time are
unknown. Roblox stutter, game-side input, slow hold/release, ordinary
typing, and GG coexistence still need a functional check. Close GG/Engine/Prism for that check because HallJoy opens
the vendor collection exclusively.
See [current investigation](current/STEELSERIES_APEX_PRO_TKL_GEN3_REVERSE_2026-11-06.md).

### Apex Pro Mini Wireless (2022)

Experimental USB 1038:1626 and 2.4 GHz receiver 1038:1624 on stock 3.24.1.
The read-only STM tunnel supplies factory calibration and current ADC pages.
B4 factory ANSI proof selects the official 61-key GG layout after a complete
live sample. Both transports await physical validation of polling, typing
and travel range. The trial uses factory physical assignments and requires
exclusive access to the vendor HID collection.
See [issue #13 research and implementation](current/STEELSERIES_APEX_PRO_MINI_WIRELESS_ISSUE13_2026-11-25.md).



## Local reviewed RongYuan batch

Wired USB; experimental, no hardware-test claim.

| Brand | Model | Board | Evidence and normalization |
|---|---|---|---|
| GamaKay | TK75 HE V2 | 3138 | GamaKay official TK75HEV2 US 1.29 package is ID3167 RY5088_JK_TK75V5 split from ID3138 (UK) per vendor readme; ISO package history matches 3138 (gamakay.com/pages/downloads 2026-10-23); 4mm provisional full travel as the other GamaKay TK75 boards. Experimental with partial USB tester feedback and automatic UK ISO selection. Wired USB only |
| GamaKay | TK75 HE V2 | 3167 | GamaKay official TK75HEV2 US 1.29 package is ID3167 RY5088_JK_TK75V5 split from ID3138 (UK) per vendor readme; ISO package history matches 3138 (gamakay.com/pages/downloads 2026-10-23); 4mm provisional full travel as the other GamaKay TK75 boards. Supported with USB tester confirmation and automatic ANSI selection. Wired USB only |

TK75 HE V2: board 3167 (US) uses the automatic layout shared with TK75 HE ("GamaKay TK75 HE + TK75 HE V2 ANSI", same client geometry); board 3138 selects the separate 82-key `GamaKay TK75 HE V2 UK ISO` preset. [Details](current/GAMAKAY_2026-10-23.md)


## Local reviewed RongYuan batch

Wired USB; experimental, no hardware-test claim.

| Brand | Model | Board | Evidence and normalization |
|---|---|---|---|
| EPOMAKER | HE75 V2 TMR | 3613 | EPOMAKER gearhub registry (gearhub.top/v4/js/index.91333ef6.js, 2026-10-24) lists id 3613 ry5088_jc_8642_tmr_3m_8k_8k displayName HE75 V2 TMR, keyLayout Common82_GK8642_v2 (same as HE75 V2 3518); 3.5mm provisional full travel like HE75 V2 (same board family); user log shows units 100/mm; no range measurement. Wired USB only |


## Local reviewed RongYuan batch

Wired USB; experimental, no hardware-test claim.

| Brand | Model | Board | Evidence and normalization |
|---|---|---|---|
| EPOMAKER | HE65 V2 | 3417 | Official gearhub registry id 3417 ry5088_MLCY_EPOMAKERHE65Pro displayName HE65 V2 on 3151:5030 (exact catalog tuple); user log HallJoy (16).log 2026-10-23: product string HE65 V2 answers board 3417 on 3151:5030; TESTER_LOGS_HE65V2_X82HE_2026-10-24.md; Provisional 4mm like HE65 Mag (same keyLayout Common67_beat65); no travelSetting in the registry; no physical measurement; user log HallJoy1.log 2026-10-24 (1.6.12): board 3417 connected over USB, 66 keys, 0 failures (Supported) |

## CORSAIR K70 PRO TKL — Supported stock analog (2026-11-07)

Wired `1B1C:2B14` on stock firmware **1.12.54**. The native Bragi reader
uses per-key calibration and selects the built-in ANSI, ISO or JIS preset from
the keyboard's physical region. Only the magnetic switches provide depth.
The ISO tester report confirms proportional depth and release, three concurrent
magnetic keys, and full left-stick output in both directions on both axes.
The follow-up build keeps the live HID session open across unrelated Windows
device notifications.
[Research and tester build](current/CORSAIR_K70_PRO_TKL_2026-11-07.md).

## CORSAIR VANGUARD PRO 96 — experimental stock analog (2026-11-07)

Exact USB `1B1C:2B0E`, wired; firmware **2.8.171**, Bragi1.5 only. ANSI, ISO and
JIS have independent sensor maps. BR remains excluded because the reviewed map
aliases N/IntlBackslash. K70 MAX, GUMA and wireless products are not admitted.

The ordinary build includes a native C7 whole-sensor snapshot reader, per-key
factory/saved calibration and the reviewed firmware transfer tables. Nominal
0.1mm steps on a4mm scale; shallow motion below the first step is not reported.
Fn and StreamDeck use HallJoy's existing Fn/OEM1 extended identities. Bindings,
curves, SOCD and gamepad output use the common native pipeline.

Close CORSAIR WEB HUB and other keyboard configurators: control IF2 is opened
exclusively. Do not change switches/calibration/settings while sampling; pause
and resume afterwards. The initialization preflights files, never opens a missing
switch file, and closes its temporary session to avoid a settings-reload callback.
No calibration-start, firmware/configuration-write or mode-setting commands are sent.
A valid whole snapshot is required before connection; failed I/O clears input.

A 2026-11-04 tester log confirms admission on stock 2.8.171 ISO, saved calibration
for 97 keys, 5,026 valid snapshots and zero backend failures. It records positive
depth samples, releases and successful reinitialization after a device-change
notification. Sustained range, simultaneous keys, pad output, typing coexistence
and broader USB reliability still need a functional test.
HallJoy includes dedicated ANSI, ISO and JIS presets, with compound Enter
contours and separate arrow and numpad placement from CORSAIR WEB HUB.
Automatic selection uses the device-reported region after a valid live
snapshot. The status remains Experimental. The warning does not force
logging. Admission errors appear in the ordinary HallJoy.log.

Evidence, command contract and validation:
[CORSAIR review](current/CORSAIR_VANGUARD_PRO96_2026-11-02.md),
[native protocol](development/CORSAIR_VANGUARD_PROTOCOL.md).
Google Sheet synchronized 2026-11-03: Corsair / VANGUARD PRO 96, Main!C183 =
Implemented; awaiting hardware testing. Base/effective yellow and dropdown verified.
See [Sheet readback](current/SHEETS_RECONNECT_2026-11-03.md).



## IPI Flash 75 PRO / Gemini Seven-Star - tester confirmation (2026-11-03)

The owner relays that everything works. HallJoy (28).log identifies the wired
unit as FLASH75 Pro, 1CA6:1A10; native SparkLink protocol 4, FFB0:0001, connected,
353,121 updates and 0 failures in the latest complete snapshot. Generic-protocol
warning 0x20000000 is a classification notice, not failed analog. The log has
empty gamepad bindings; the tester's successful-use report is separate evidence.
No firmware revision, region, exact game or agent hardware test is claimed.

On 2026-11-24, added the 82-key ANSI layout using tables from two official
IPI firmware versions and the configurator's geometry encoding. USB
\`1CA6:1A10\`, device-info board \`001A0010\`, automatically selects this preset
after live SparkLink depth proof. Other IPI PIDs and transports keep their
existing classification. The compiled layout and the green Supported entry
in Main!C388 were verified after the ordinary build.

[Tester feedback and exact layout evidence](current/IPI_FLASH75PRO_TESTER_FEEDBACK_2026-11-03.md).

## ARDOR GAMING Viper wired trial

Local experimental support for exact M484 / GK8163HERGB, USB 0416:7372,
FF1B:0091, 64-byte reports. Built-in 82-key ANSI geometry is automatically
selected after live depth proof. Physical channels remain independent of
remapped, disabled, duplicated or unavailable assignment metadata.

The current local trial reads all 82 physical channels from full 0x23 raw ADC
rows. It unsubscribes stock events: their shared pending slot loses simultaneous
changes/releases in the reviewed 1.13.06 image. Rows update immediately; a later
row supplies current state even if an earlier report was lost. No release timer,
digital release substitution, added smoothing or manual calibration is used.

Range conversion remains provisional: firmware 1.13.06 initializes its lower
reference to150; HallJoy measures an upper reference as each channel's observed
maximum. These are not saved per-device calibration values. A key held on first
observation can initially have an incomplete range, and sensor drift/noise or a
different saved lower reference can affect accuracy. Ordinary Open log includes
aggregate row, motion, range, saturation and reference-return evidence. On
November 15 the owner reported that the tester said the trial works well.
Measured multikey coverage and depth accuracy remain open.
No calibration, persistent configuration or firmware writes are performed.
See [investigation](current/ARDOR_VIPER_2026-11-13.md).
