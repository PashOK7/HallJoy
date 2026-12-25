# Windows parity work · 2026-12-25

Tracking [the 80 observations](WINDOWS_CPP_RUST_AUDIT_2026-12-25.md) against the original Windows application. The comparison is a historical snapshot. Changes here apply to the shared Rust app or the Windows OS adapter. No support scope or version changes.

## Before editing

The deployed 1.7.0.0 image SHA-256 was 383c3f36cf20468c499d7e5944770cdfad00679920faacd3a65bf18dc3230739.
Verified 1275 files in the local backup `.local/backups/parity-20261225/before.zip`, SHA-256 9d70c8e1665e0a6881c486081013f870d99ba127d4834466003215ca5da2e5fb.
The archive contains SHA256.json and ROLLBACK.txt. Compare the adjacent edits.jsonl with the current tree before restoring individual files. Records with a null previous digest identify new files. Preserve later edits. No profile or OBS settings are part of this source rollback.

## Input Overlay

Independent publication at the depth change, after controller submission. The HTTP consumer never re-enters the mixer. A bounded 16-report window and an opt-in sparse trailer preserve measured, completely missed taps for one draw within 40 ms. A release always remains current in the main payload. Pause, session loss and scene changes discard previous history. Existing clients retain the four-byte-per-key response. HTTP failure retry starts at 8 ms with bounded backoff. Aggregate browser reports now retain request, draw, wait and error information. No raw key identifiers are added to diagnostics.

The browser caches geometry and limits redraw to intersecting keys with enough halo margin. Node tests cover 30, 60, 144 and 240 Hz and sparse updates. Local numeric offscreen Canvas comparisons against full drawing at 1, 1.25 and 2 device pixels per CSS pixel, including ISO notch geometry, differed by at most 2/255 per channel. This is a pixel calculation, not an OBS live latency or a human visual test. Reload the Browser Source to pick up the JS change.

## Body text and file selection

The 14-point body, tab labels, fields and hints now share the proportional outline atlas with Segoe UI when available and bundled Selawik fallback. Physical control captions retain their fit-to-box renderer. A nonvisual text test checks mixed Cyrillic, accents, a wrapped game path, explicit blank lines, ellipses and 96/120/144/192 DPI. The first 23 focused Windows tests passed including the HTTP fixture and font handoff.

On Windows the common Open and Save dialogs have the real owner handle and run on their own STA. Game selection checks .exe and assigns immediately. Profile import includes All files. Save suggests the profile name, defaults to .hjprofile, and enables the OS overwrite prompt. The typed path API is still create-only. Imported data goes through the existing bounded reader and parser. Selection never launches programs. New game rules use the leaf name and retain a separate icon hint. Existing path-specific rules keep their scope when editing a title. Conflicts report the owning profile. Match priority is unchanged, with Unicode case conversion for non-ASCII names.

## Profile switching, tray and input service

Windows follows foreground/title events and lists visible named top-level windows with cached local application icons. The tray worker owns a click-through, nonactivating notification on the foreground monitor for 1.8 s, including when minimized. It keeps both normal and paused icons, re-adds after Explorer restarts and reports Online after NIM_ADD. Do not drop a pending tray on frame one.

The second local checkpoint before command integration is `.local/backups/parity-20261225/before_commands.zip`, SHA-256 4d006890b50b97f900f087c7742d025976fa84dcbae4c11b1c7d54c0d0d9ac46. The HID worker publishes changes to a bounded shared shortcut engine. The Windows filter uses the same physical keys, including separate modifier sides, as analog input. Only applicable commands and focused assignment consume keys. The UI receives slot numbers with a coalesced wake even when hidden. Assignment, editing and plan changes cannot replay commands from the previous plan. No command key history goes to the support report.

The supervisor acknowledges pause after retiring readers. Startup and resume are distinct from an idle or missing device. A fatal discovery/service error is recorded as an error kind and delay. The same owner retries after 1, 2, 4, 8, 15 and 30 s once the old readers have joined and outputs retired. Explicit Resume preempts this wait. The ordinary per-device and virtual pad retries remain independent. Global, the tray and the preview use the current phase. A very small keyboard keeps a single Resume target inside its housing. Fifteen focused Windows tests passed, including 84×23 logical-pixel housing, release order, mixed analog/digital edges and simulated monotonic retry deadlines. These checks do not claim a hardware or visual run.

## Profiles, recovery and system actions

The third checkpoint before shell integration is `.local/backups/parity-20261225/before_shell.zip`, SHA-256 4e6c9207fb4640c2858cc94b47fc22b4bb799096775b0b8f456526aae32df93f. Creation offers both starting points at the button. Duplicate picks an unused UTF-16-bounded name, including when a legacy file occupies the first candidate. Inline rename selects the current name and handles Enter, blur and Escape. Delete is confirmed separately.

The Windows adapter handles clipboard ownership, async URL opening, explicit driver decisions, the destructive reset prompt with No as default, and recovery notices. Restart after a successful reset runs only after dropping the instance lock. Language and startup errors are visible. Sixteen focused tests passed including an egui profile gesture and rename, temporary profiles, simulated driver decisions, invalid clipboard ownership and recovery. No real installer, factory reset of owner data or UI inspection was performed.

## Overlay fields, license viewer and layout editor

The two HEX fields and port accept bounded draft text and apply valid changes immediately. Menu and keyboard commands use one history, preserve the selection on invalid paste or failed Cut, and return focus to the edited field. The Windows host delivers clipboard requests to the right viewport. The read-only license modal receives Ctrl+A/C and Escape. Layout windows derive their title from the localized title, current preset and unsaved state, with Windows title updates only on change. Repeated close dismisses the active question. Cancel is the default, with wrapped choices in a narrow editor. The existing compact key exception remains local to compact geometry.

Fifteen focused Windows tests passed. They exercised actual egui input for popup selection, draft rejection and undo/redo, a long selectable license, normal and Overlay editors at 420×380, implicit cancellation, existing file protection, picker scope, palette drags and profile updates. These are isolated UI event tests without opening application windows.

## Proven connections and Gamepad Tester

Checkpoint `.local/backups/parity-20261225/before_diagnostics.zip`, SHA-256 63dd8de2200ebf7a9c775abe28275d4b6cf6a5a58986b073a404a55f4cc91b44. The existing supervisor watches each attachment for reader loss. A retained USB identity and 1500 ms of lost service after proof, two drops within 30 s, explicit invalid data after proof, or Windows sharing/lock violation can trigger a warning. A connected reader clears it after 15 healthy seconds. Replacement, pause, power epochs and explicit takeover retire the old link state. Idle time, EACCES, missing optional devices and unplug alone are not alarms.

The visible tester separates update rate/age from USB reads and full scans, using per-connection snapshots even with repeated VID/PID. It distinguishes counts from real maps versus catalog layout sizes, reports current active count/maximum and raw encoding only when known, including HJO1 handshakes versus K4 fallback. Counts are calculated outside the mixer. Hidden windows and unrelated tabs skip these extra copies. No extra report data is logged. Ten focused diagnostics checks passed, including idle, duplicated IDs, disconnect timing, per-session transport and disabled logging.

## Event order, inactive windows and drag cancellation

HJ-23–26, HJ-46–47. The Win32 adapter checks scale and client extent at both submission boundaries. Rapid Remap gestures retain the initial press and later edges across egui passes. Capture loss cancels without sending a destructive synthetic outside drop. A real release missing from egui after CursorLeft uses the current client coordinates. The shared UI resolves wheel, side buttons, release position and modifiers in event order, for both palettes. Hidden or minimized root scenes no longer build the keyboard/page tree. Occlusion signals from the host additionally suppress per-report UI wakeups and tester work. Background shortcuts, the tray, MIDI, the controller and the browser server remain active. A foreground game by itself does not establish full occlusion, especially with several monitors. Native reset and tray menus ignore keyboard activation like the old gameplay guard. No new global keyboard hook for the menus.

Five focused checks passed for the menu guard, navigation and drag path. After extending the test, the 400-to-850-width fixture briefly used the second pad's screen position. The corrected test waits for stable geometry and verifies the exact pad, action, saved data for both pads, both wheel directions, a simultaneous side button, touch cancel, hidden draw and restore. Eleven associated checks also passed including split input, accepted-frame clock, page cache, editor input, diagnostics and independent sources. Actual monitor presentation and physical capture loss still need owner observation. HID scale lookup now uses published interfaces once after acceptance, outside the mixer lock. Checkpoint before_curves.zip SHA-256 0d0ca826113f53384d4d9899e84a56fe283e719d6ef7afc6e2c4b44022646b31.

## Preset transactions and onboard input (HJ-48 to HJ-50)

Curve creation uses the original numbered suffix within the 80 UTF-16 unit limit. Renaming to a case-insensitive duplicate is refused and an unchanged name preserves the file. Rename checks for concurrent edits, creates the new entry, commits the selection, then retires the old file. A failed selection write keeps the session and original file intact. Thirteen targeted checks passed including Cyrillic, surrogate pairs, external edits and protected storage.

The onboard switch validates reader availability, shutdown and lifecycle state at apply time, before queuing the preference. A rejected request leaves stored preferences unchanged. Switching off an incompatible profile no longer tears down the virtual pad. The passive reader also observes cancellation during acquisition. Slow inventory enumeration during an onboard session moved off the reading thread and shutdown joins it after releasing the lease. Windows publishes complete identity snapshots under a short lock. HID identity conversion runs outside the mixer. Nine focused checks passed for switching, persistence and continued reads during a simulated inventory stall. These tests do not establish end-to-end hardware timing.

## Physical key aliases and input ownership (HJ-51 to HJ-53 and HJ-62)

Windows now evaluates ownership in the native callback, independently of the age of the last UI frame. Suppression starts only for a known other foreground process, with a live output and the current binding. Existing down/up routing is retained across focus loss. A held button is seeded as passed at installation, including the first raw batch. A pending suppressed release can drain through pause without reintroducing a virtual press. A swallowed edge signals the waiting input thread even if Windows produces no raw counterpart. Hook callbacks never access the mixer.

Split Space uses the same ordinary usage for blocking while preserving both analog channels. O3C now stages its verified geometry with the first travel sample. The physical switches have separate IDs, independent of duplicated or absent firmware labels. Configured digital aliases respect per-output Alt+Tab exclusions. Fallback analog factory positions do not authorize a digital alias. Conflicting identity no longer triggers automatic geometry. Manual layouts use factory coordinates. Eleven mapping and fourteen desktop checks passed, including a deterministic O3C dialogue, split Space, LMB, wheel, focus, pause and retained releases. No USB writes added or hardware status changed.

A sample during a game on the previous Windows build found its visible root completely inside the other foreground client's full-screen rectangle, eight positions below in z order. The root window thread used about 51% of one logical CPU in a 1.25 s sample. Logging was disabled and the old report predated this session. This is evidence of background cost only. No synchronized stick or OBS measurement was available. No game process was controlled and no personal setting was changed.

## Background window cost and interrupted animations

Verified checkpoint before_background.zip SHA-256 50e9279325c758abcebc110695300409e51170792663bdd63fa6ac0f212134e9. The root window adapter now checks the foreground monitor and complete client bounds, z order, region, extended styles, foreign PID and cloaking when unfocused. Full-screen coverage suppresses the root paint and per-sample UI notifications. It does not suppress input, the independent overlay transport, shell actions, foreground rules or shortcuts. Partial coverage, the editor, focus, capture and unsupported geometry retain the normal paint path. A focus or resize event bypasses the slow visibility recheck. The existing maintenance wake keeps restoration independent of WM_PAINT.

Mouse to bind keeps the same presentation clock as the mouse silhouette and tabs. Mouse to stick and the nested block sections now advance with the same 24 ms maximum step and reverse at the last sampled position after delayed frames. Configured ease durations remain 210 and 170 ms. Mouse displacement, sensitivity, motion estimation, keyboard curves and return math stay unchanged. These changes are under test.

## Physical MIDI controls, destination lifecycle and isolation (HJ-54 to HJ-56)

The prior Windows reference maps ordinary keyboard and USB pedal events to layer and sustain controls (app.cpp and midi_output.cpp). The new Windows adapter reuses the physical keyboard worker and a low-level hook, before application blocking. The bounded queue admits only current control usages, handles tick wrap, duplicate sources and overrun, and drains before an attack or on a separate control wake. An analog source is still required. Digital state cannot start a note or supply velocity or pressure. The common player combines the digital and analog gates and retains the layer that owned each attack. Disabled MIDI creates neither a MIDI task nor a control listener.

The original ApplyRemapPiano clears the complete MIDI map after confirmation. The new tests check this contract, the selected channel, all 88 distinct notes and preservation of non-MIDI sections. A profile activation releases notes and pedal even when both profiles use the same output and bindings. An edit that solely changes velocity retains ownership.

WinMM refresh checks the unambiguous exact UTF-16 destination. On removal or send failure, the old handle remains valid for bounded release attempts before closing. A failed driver write invalidates queued attacks, advertises a disconnected route and retries after one second. A replacement opens only after cleanup. The single owner accepts one pending unopened target so switching rapidly never queues an unbounded chain or waits on WinMM on the GUI thread. Other adapters drop old subscriptions without forwarding releases to new receivers. Pending verification uses fake destinations and in-memory input. No actual MIDI output or DAW.

## Bounded overlay transport and submission ordering (HJ-57 to HJ-71)

Checkpoint before_delivery.zip SHA-256 615de1ffd5b58e7e067b0536d73428256bce075b40000b57ba3daba371964199. The keyboard submits gamepad frames before any observer, MIDI, UI or diagnostic sampling. When an overlay is attached, a preallocated 16-report buffer replaces the mutex shared with HTTP consumers. One mixer writer publishes atomic words and a generation tag. A lapped reader retries the newest report and discards torn or stale history. Scene changes advance a separate generation. A single bounded wake token is enough for each waiting client. The buffer and waiter allocation happen outside the mixer.

Browser Source now negotiates a single close-delimited local HTTP request with the existing scene, cookie, origin and client limits. It uses the configured interval for active bursts on the server. An idle client receives a heartbeat. Older hosts and a failed stream use the compact long-poll or JSON route. The page consumes fragmented and concatenated messages with one bounded buffer, independent of display callbacks. The original source address and preferences remain valid. Refresh a loaded OBS page once after the update. A previous 16 ms listener retry interval affected a new connection only. The new path avoids the repeated browser fetch and timer for each changed report.

Windows checks passed in serial. Thirty core mouse and presentation tests, nine MIDI player tests, 42 application tests including output reconnect, a delayed port, queue boundaries, two concurrent readers and sixteen occupied receivers. The stream extension then passed four focused transport tests and the Node page cases for split packets, release, invalid sizes, renewal and fallback. The largest compiler job peak in these runs was 1615.5 MiB. No user game, OBS process or capture settings were manipulated.

## Exact-image checks and DPI changes (HJ-23 to HJ-25, HJ-79)

Restored the original resize and page-cache command names on the current renderer. The checks run in an isolated store with real App input and paint snapshots. They compare 28 native-DPI resize frames against preview, key and mouse bounds and exercise eviction, DPI, page width and atlas invalidation. An early harness failure at 120 DPI came from using the egui zoom path, which replaces the first screen rect with the previous frame. Matching the native scale in egui_winit passed all three targeted tests. This is a geometry and lifetime check. It cannot certify presentation timing on a particular monitor or with RTSS.

The Windows reference contained 70 distinct command names, including gated and obsolete tools. 61 now have shared or Windows handlers. The other nine are --legacy-ui, --halljoy-perf-legacy-canvas-pacer, --halljoy-perf-legacy-overlay-palette, --halljoy-perf-full-overlay-cache, --halljoy-perf-legacy-resize-visibility, the diagnostic-only --halljoy-test-drunkdeer-log-growth and --diagnostic-crash-test, and simulator-only --halljoy-test-layout-storage and --profile-storage-verify. No switch should return a spurious PASS. Preserve the single shared application and keep destructive crash or simulator-only actions outside the ordinary build.

## Pause for 1.7.1 on 2026-12-25

At the owner's request, further audit changes paused. The subsequent [local Windows build](RELEASE_1.7.1_PREP_2026-12-25.md) uses this shared Rust tree. The working estimate of 64 of 80 items included the four previously corrected items. It does not represent a complete visual or input latency qualification. The new hidden-surface numerical checks passed on hardware and software after the estimate. The original C++ comparison and earlier evidence remain a historical snapshot.

## Остаток аудита для локальной 1.7.1

Срез для EXE с SHA-256 `b7afaa8f72d945938b7b48f6aaaa95c7bf342facd59383cd077b99ba54bde017`. Ранее 64 из 80 были ориентировочной оценкой работы по коду. В журнале не было поимённой приёмки 64 пунктов. Ниже восстановлена группировка остальных 16 наблюдений. Ни один счётчик здесь не измеряет процент готовности приложения.

| HJ | Что осталось | Что известно |
| --- | --- | --- |
| 23 | Фокус окна, порядок всплывающих элементов, возврат из игры | Windows использует egui, winit и D3D11. Скрытые тестовые окна прошли проверку, реальный переход между игрой и рабочим столом не оценён. |
| 24 | Рывки, тёмная вспышка, растяжение при изменении размера и с RTSS | Геометрия при четырёх масштабах и численные тесты вывода прошли. Плавность при перетаскивании на мониторе не подтверждена. |
| 25 | Переходы между вкладками при развороте и смене размера | Наличие размытия измерено при 60, 144 и 240 Гц. Визуальное совпадение с C++ не оценено. |
| 38 | Лицензии открываются внутри приложения | Выделение, копирование и Escape проверены. Отдельное окно Windows не возвращали. |
| 39 | Список раскладок с поиском | Компонент общий, есть тест границ бренда и выбора варианта. Сохранение поиска и фокуса при повторном открытии требует сравнения. |
| 42 | Минимальный размер компактной клавиши | Сохранён минимум 8 для компактной геометрии, обычный минимум 18. Это позволяет сохранить узкие элементы. |
| 45 | Различия в цифрах Gamepad Tester | При отсутствии подтверждённой шкалы видны нормализованные 0…1. При неизвестной карте возможен размер раскладки вместо числа распознанных позиций. |
| 55 | MIDI Touch и монитор | Проверены части графика и подписей. Нет полной сверки подсказок, отображения усилия и активных голосов по кадрам. |
| 58 | Задержка виртуального геймпада под нагрузкой | При переполнении очереди на 256 сообщений вывод останавливается с ошибкой. У владельца переполнение не доказано. |
| 59 | Пропуск промежуточного движения при отставании | Сохранено сжатие однонаправленных участков при возрасте от 8 мс. Границы и нейтраль тестировались, нужна проверка в игре. |
| 60 | Ожидание общего состояния ввода | Уменьшена работа под блокировкой. Причина залипания K4 HE USB в игре не подтверждена синхронной записью. |
| 61 | Время от нажатия до игры и кадра OBS | Есть метрики отдельных этапов. Нужна единая временная шкала. |
| 62 | Физические устройства | Реальный сон, пробуждение, занятый HID, отключение и повторное подключение по USB и через приёмники проверены не для всех путей. |
| 69 | Появление нажатия в OBS | Влияют выбор исходной глубины или выхода после кривой, сглаживание и ожидание кадра. Задержка относительно меню игры не измерена. |
| 77 | Подпись журнала | Оставлено Enable logging. Ключ DiagnosticLogging сохранён. |
| 79 | Девять старых команд | Пять относятся к прежнему интерфейсу и рендереру, две к диагностической сборке и две к симулятору. Список выше. |

Дополнительные оговорки к уже изменённым сценариям

- HJ-68. История ограничена 16 отчётами. При отставании на 16 и более ревизий или возрасте первого пропущенного изменения свыше 40 мс сервер отбрасывает историю. На странице пик сохраняется менее 50 мс. Вспышка короткого нажатия при большой паузе не гарантирована.
- HJ-70. В `src/HallJoyApp/catalog/input_overlay.html` ошибка потока устанавливает `allowStream=false` до перезагрузки страницы. При полном обрыве повторные запросы не очищают `latest`. Возможен застывший индикатор до получения нового состояния. Это вывод по коду, без воспроизведения в OBS.
- HJ-41. Подтверждения перезаписи и выхода из редактора остались встроенными. Отмена и сохранение проверены программно.
- Проверки настоящего установщика, сброса личных профилей, пропадания физического MIDI-порта и поведения зажатых кнопок при переходах между игрой и HallJoy не проводились на оборудовании владельца.

В рамках этой сверки изменён только журнал работы. Разработка и публикация остаются на паузе.
