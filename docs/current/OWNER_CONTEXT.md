# HallJoy — действующий контекст владельца

[Аудит исправлений](LOST_FIXES_AUDIT_2026-11-17.md).
[Решения](../archive/OWNER_CONTEXT_BEFORE_CODEX_2026-10-31.md) важнее старых аудитов. Уточнять лишь новые противоречия.

## Работа с файлами

- Корень `HallJoy-main/` без `.git`. Читать оба AGENTS.md. Публикация через отдельный очищенный клон. Не делать `git init`.
- [Windows и Linux](SHARED_APP_2026-12-20.md) на общих HallJoyApp и HallJoyRust. HID без UAP. C++ — эталон. [План](../development/RUST_MIGRATION_PLAN.md).
- Подписи как в Windows. Segoe UI, при отсутствии — Selawik.
- Общение с владельцем на русском. Обычный UI, логи, сообщения, комментарии кода,
  пользовательский README и патчноуты на английском. Исторические scoped исключения
  диагностических заголовков не расширять на обычное приложение.
- Всегда вести документацию. Перед каждой записью перечитать байты/проверить хеш
  цели, не затирать чужие изменения. Перед широкими правками — проверенный бекап
  с путями, SHA-256 и способом отката. Не удалять рабочие сборки, уникальные captures
  и бекапы по возрасту. Соблюдать [структуру проекта](PROJECT_LAYOUT.md).
- Разрешено визуальное сравнение Windows и Linux. PASS не заменяет тест железа и замер FPS.
- Главное окно не управляется игровыми нажатиями, кроме назначенных биндов,
  захвата и ввода в открытые мышью поля. Редактор имеет отдельную политику:
  [MAIN_WINDOW_KEYBOARD_POLICY](MAIN_WINDOW_KEYBOARD_POLICY.md).

## Аналог, идентификация и раскладки

- G512 X 75 wired Experimental (PR #27).

- Для аналога важен живой ход каждой клавиши по USB. Тип датчика любой.
- Синтетика хода (цифровые события, время удержания, fallback-кривые) допустима
  только в изолированных автотестах.
- Для рассматриваемых Keychron HE согласован путь кастомной прошивки по исходникам
  Keychron и FAR AnalogSense, а не универсальный бинарный патчер. Аналог считается
  обеспеченным этим путём; добавление геометрии не блокировать повторным поиском
  протокола или железа каждой модели. Проверять модель, ANSI/ISO/JIS, USB/матрицу и
  геометрию. Стоковую прошивку и образ соседней модели не считать подходящими.
- Supported: встроенная раскладка → `supported_layouts.json` → проверка собранного
  каталога и свежей Sheet → статус. Аппаратный тест каждой модели не обязателен при
  установленном протоколе/реализации; конкретные технические ограничения сохранять.
  При выполнении критериев агент сам синхронизирует статус, доверяя названию модели
  от тестировщика, без лишнего повторного запроса подтверждения.
- Yellow — идентификация, независимый аналог всех клавиш, бинды и геймпад.
  C35B исключён (2026-11-07). Исследование или выключенный backend не являются yellow. Generic admission
  требует безопасной идентификации до команд, доказательства протокола, живого
  чтения и отсутствия межпротокольной коллизии. Bare vendor usage page недостаточен.
  Отказанную идентичность не опрашивать бесконечно:
  [правило](SPARKLINK_GENERIC_ADMISSION_2026-10-12.md).
- При наличии тестировщика первый тестовый EXE включает точный пресет его
  модели и региона и проверенный автовыбор, даже для Experimental.
- Automatic layout включён по умолчанию и учитывает live remaps. Неоднозначность
  возвращает ручной выбор. Manual использует factory assignments. Автовыбор
  применяется и при повторных подключениях.
- Новые раскладки начинать с `layout_pipeline.py summary <Brand>` и сохранённых
  источников. Точный импорт не подгонять под старую ручную картинку. Не объединять
  разные бренды; сохранять изменённые пользователем legacy-пресеты. Трудную геометрию
  явно откладывать; приближение требует обоснования, как согласованная
  [RT75 Pro](YUNZII_RT75PRO_2026-10-28.md).
- Для hot-swap сохранять согласованную 4 mm шкалу там, где действует это правило;
  короткий ход — настройка end deadzone. У K4 сохранять индивидуальную калибровку,
  не хардкодить механику/ход клавиш владельца.

## Поддержка, таблица и диагностика

- Изменение поддержки, ограничений или вывода тестировщика проходит в одной задаче
  [SUPPORT_STATUS_SYNC](../development/SUPPORT_STATUS_SYNC.md): runtime/notices,
  README, SUPPORTED_HARDWARE, текущий документ и живая Google Sheet с readback.
  Соответствующие правки статусов уже разрешены. Недоступность — явный pending sync.
- [Таблица](https://docs.google.com/spreadsheets/d/1ueQ4labXpuBOmGjCkUcJllNJ68Jzx4py2MuQm-p-R7c/edit):
  Main / sheetId 0; A бренд, B модель, C статус. Читать живые границы, находить строки
  по бренду + модели. Сохранять validation, соседей, base/effective цвета. После
  вставки — полный структурный аудит. Notes/comments запрещены; источники в docs.
  Каталог охватывает все аналоговые технологии, включая inductive, независимо от
  поддержки HallJoy. [Обязательные правила](../development/KEYBOARD_SHEET_RULES.md).
- Тестировщик получает один обычный HallJoy.exe, возвращает HallJoy.log / Open log.
  Без обязательных ZIP, скриптов, CLI-флагов и отдельных экспортов. Агенту разрешены
  местные исследовательские инструменты.
- Enable logging — необязательный непрерывный лог. Предусмотренные автоотчёты о
  crash/missing-source/инцидентах сохраняются и при OFF. Instability/limited-support
  сами по себе не разрешают forced logging. Логи должны содержать данные для поиска
  ошибки; raw/trace исключения scoped:
  [контракт](../development/SUPPORT_DIAGNOSTICS_CONTRACT.md).
- Не выдавать догадку о драйвере/кабеле за причину. Тишина change-driven потока и
  нулевые счётчики сами по себе не доказывают неисправность.
- Firmware execution PASS отделять от пригодности. Проверять typing, multikey,
  releases, диапазон, режимы и cleanup, раскрывать неизвестное. Сохранять лучший
  обоснованный limited path при отсутствии unrestricted:
  [обязательное ревью](../development/FIRMWARE_BEHAVIOR_REVIEW.md).

## Сборка, lifecycle и публикация

- HallJoy остаётся портативным: один EXE без установки. Установщик строго опционален;
  отдельная команда без NSIS в обычной сборке. [Правило](../development/WINDOWS_INSTALLER.md), [PR11](PR11_OPTIONAL_INSTALLER_2026-11-15.md).
- Одна обычная выдача: `build/bin/Release/x64/HallJoy.exe`, все одобренные функции,
  включая limited MAD68 V2 Dual с red warning без forced logging. Полный каталог
  проверяется независимо в самом кандидате, не ожиданием из того же manifest.
- Для сборки, замены, диагностики и тестов разрешено закрыть HallJoy по AGENTS.md.
  Кандидат проверяется при открытом приложении. Скрипт заменяет точный EXE
  и возвращает открытое окно. Не создавать дубль и не скрывать обычный UI.
- 2026-12-30. Linux и macOS, включая кросс-сборки, только по явной просьбе
  или для релиза. В обычной работе только Windows.
- Обычное изменение: `build_release.ps1 -RunNativeChecks`. Кеш включён.
  Не повторять PASS без относящегося изменения.
  `research_reference_checks.py --record` только при изменении pinned source.
  Не запускать беспричинные длительные soak; проверки короткие и по гипотезе.
- Pause освобождает клавиатуру/providers, без скрытого удержания аналога ради Resume.
  Согласованный K4 PARK — отдельная реализация по актуальному контракту.
- Публикация требует соответствующего запроса владельца. Английский патчноут в
  `docs/releases/RELEASE_NOTES_v<version>.md`, затем `tools/release.py ... --publish`.
  Очищенный main и publication Git index до push; не возвращать старые mirrors,
  теги и force-push. Сохранять исторические asset ID и download counters.
- Vendor firmware/configurator/art/manual/copied source без установленного права
  распространения остаются local. Public URL и root license HallJoy не дают таких
  прав. Сохранять attribution и scoped dual-license; сканер не даёт полного legal
  clearance. Переписка Pwnage local-only.
- README краткий: **Brand:** модели, алфавит брендов, Supported / Experimental,
  один автор (singular). Без HTML-таблиц, длинного support checklist, приписки текущей
  версии сверху и несогласованных обещаний. Discord — простой вход. Заголовок релиза
  `v<version>: ...`. Для запуска достаточно EXE; LICENSE/THIRD_PARTY_NOTICES разрешены
  отдельными assets, не обязательны рядом с EXE.

## Текущий baseline и отложенные направления

Публикация по локальной записи: [1.7.3](RELEASE_1.7.3_PUBLICATION_2026-12-30.md); latest проверять live. EXE/хеш: `project_context.py --hash-exe`; версия: `version.h`.
[CritHit C-LAVA 81 PRO](CRITHIT_C_LAVA_81_PRO_2026-12-16.md) USB 19F5:9054 Supported, подтверждена в игре.
[Версии](../releases/README.md#versioning-and-roadmap) 1.7.x — клавиатуры и исправления. 1.8 — Linux. 1.9 — скорость и размер без потери функций.
2026-12-25 [1.7.1](RELEASE_1.7.1_PUBLICATION_2026-12-25.md): published; EXE b7afaa8f.
PR #15, #17, #18 closed. [Ctrl groups](AXIS_MULTIKEY_2026-10-09.md) adapted from #18.

K4 HJO — нативный Rust и onboard. [История маршрутов](K4_UAP_MODE_2026-12-02.md).
Встроенный pad исчезает вне HallJoy. Постоянный pad не согласован.
[Радиопроба](K4_WIRELESS_GAMEPAD_2026-10-24.md) откатана к проводной рабочей прошивке;
wireless Route A ещё не реализован. Аппаратные действия связывать с конкретной
задачей и имеющимся разрешением. [Profiles v2](GAME_PROFILES_V2_2026-10-03.md)
реализованы; старое «скрыть Profiles» не актуально. Backend limits дают advisory
после активации, не запрещают профиль. [Единый UI](../development/CUSTOM_UI_ARCHITECTURE.md),
[переходы](TAB_TRANSITIONS_2026-10-03.md): 0.2 s, quintic, motion blur on;
не возвращать снятые polling/UI controls и раздельные scrolling/timer реализации.

Не возобновлять отложенные работы по старому handoff автоматически. MG75 V2 ждёт
тестировщика; Alumix 68 выключен из-за коллизии MINI60; AK820 Sonix 80B1 / AK680 V2
не поддерживаются. RT75/RT80 и Apex Pro TKL 2023 отличать от соседних ревизий.
[Apex TKL Gen3](STEELSERIES_APEX_PRO_TKL_GEN3_REVERSE_2026-11-06.md): Experimental.
Wired ANSI 1.19.7. Обратный отклик после кривой; Roblox ждёт A/B-теста.
[HZ-94](KEYBOARD_FEEDBACK_LOG39_41_2026-11-08.md): USB ANSI подтверждён в игре; Supported sync.
[K70 PRO TKL](CORSAIR_K70_PRO_TKL_2026-11-07.md): Supported USB 1.12.54; ISO log34 confirmed.

Рабочий порядок: [AGENT_WORKFLOW](../development/AGENT_WORKFLOW.md).

[R98 HE](ATTACK_SHARK_R98HE_2026-12-05.md): 3743 USB ANSI Supported.
[ATK RS8 Air](ATK_RS8_AIR_2026-12-26.md) USB 373B:12A0 ANSI Supported.

[R82 HE](ATTACK_SHARK_R82HE_LOG27_2026-10-31.md): Experimental, discovery rev2, ретест pending. [Redragon](REDRAGON_TESTER_FEEDBACK_2026-10-31.md): K552-M ISO/K686BG-RGB Supported, Sheet/build PASS.

[CORSAIR VANGUARD PRO 96](CORSAIR_VANGUARD_PRO96_2026-11-02.md): limited stock
2.8.171 USB 1B1C:2B0E, C6/C7, ANSI/ISO/JIS. BR исключён. Закрывать SESSION
после чтения. 004B, calibration-start и запись конфигурации исключены.
Log23 подтвердил ISO и сохранённую калибровку. Функциональный ретест pending, yellow.

[ZENITH PRO](RAMPAGE_ZENITH_PRO_2026-11-05.md): USB board 2310 Supported,
board 2466 ждёт проверки.

2026-11-05 [AK680 MAX HE](AJAZZ_AK680MAX_SUPPORTED_2026-11-05.md): Supported per tester/owner; Sheet/build PASS.

[F68](FREEWOLF_F68_2026-11-07.md): Supported USB ANSI (2026-11-07).

[SU75 revision identities](EVERGLIDE_SU75_REVISIONS_2026-11-14.md): XS117/V1=1CA6:3002; seller V2/Ultra XS125=1CA6:3007.
[SU75 implementation](EVERGLIDE_SU75_IMPLEMENTATION_2026-11-15.md): V1/V2 ANSI
автовыбор после board+live proof, общий пункт меню и legacy names сохранены.
Физические каналы сохраняются при remap. V1 Supported, V2 Experimental.

2026-12-26 [NJ98 RF](KEYDOUS_NJ98_V4S_COMMAND_HANDOFF_2026-11-16.md) USB подтверждён, RF Experimental. Rust повторяет E5 после 8F, нужен тест.

[IPI Flash 75 PRO / Gemini Seven-Star](IPI_FLASH75PRO_TESTER_FEEDBACK_2026-11-03.md):
Supported USB 1CA6:1A10, board 001A0010, 82-key ANSI auto-layout.

2026-11-13 [ARDOR Viper](ARDOR_VIPER_2026-11-13.md): raw82-channel0x23
trial replaces lossy events. Tester confirmed operation 11-15. ANSI auto-layout
and no manual calibration. Depth scale remains provisional; Main!C61 yellow.

[Akko 5087 V3 HE](AKKO_5087_V3_HE_2026-11-13.md): Experimental, exact 3131/3151:5029, read-only E5/FE, ANSI auto. Image replay PASS, hardware pending. C35 yellow.
[5075 V5](AKKO_5075_V5_HE_2026-11-24.md) USB HE-B 3951, TMR 3800 Supported. HE 3779/3964/4060 Experimental.
2026-11-16 [F75 HE](AULA_F75_HE_2026-11-13.md): red; stock trials off, research retained.
[Akko MOD007 V5 HE](AKKO_MOD007_V5_HE_2026-11-16.md): log63 analog confirmed; E5 fix/retest pending; yellow.
2026-11-14 [BOOM68-USB](BOOM68_USB_2026-11-14.md): Supported USB stock1.10 ANSI.
Tester confirmed. Log shows67 channels,9 exercised/9 released,3 simultaneous.
Trial notice retained for the alternate status getter.
2026-11-14 [MCHOSE GT75](MCHOSE_GT75_2026-11-14.md): USB 3837:302D V108,
81 depths and ANSI auto-layout. LIMITED_ONLY, preserve pre-enabled debug
mode and restore only owned changes. Yellow, tester log pending.
[UI](GAMEPAD_BINDING_CURVES_2026-11-16.md):HJP4 flashed.
[HE108](HE108_RESTART_LOG62_2026-11-17.md):19 PASS; green11-17.

[MG75S HE](MONSGEEK_MG75S_HE_2026-11-17.md): log30: 1674/5009 RF2.00 Supported; 4035 Experimental.

[M68 HE Pro](WOMIER_M68_HE_PRO_2026-11-17.md): 3719/9016: idle depth confirmed, sticking reported.

[ROG Falcata](ROG_FALCATA_M703_2026-11-24.md): stock M703 8.00.24 closed. Wired 0B05:1C2F named red notice. Main!C66 No usable analog found (verified).

[Ace 68 III and KL166](ACE68III_KL166_TESTER_LOGS_2026-11-24.md): Experimental, EXE 094891bd verified. Physical retest pending.

[FUN68 / AK980](FUN68_HE_AK980_MAX_TESTER_LOGS_2026-11-24.md): 3091 Supported; 2811 yellow; 8043 incomplete.

2026-12-05 [AULA WIN68 Standard](../protocols/AULA_WIN60HE_STANDARD_PROTOCOL.md):
`2E3C:C365` USB SI2828 ANSI Supported.

[Akko MOD68](AKKO_MOD68_3163_2026-12-02.md): 3163 USB ANSI Supported

[K3 HE и Q HE 8K](KEYCHRON_COMPOUND_LAYOUTS.md): Experimental, low quality expected.

2026-12-02 [1.6.19](RELEASE_1.6.19_PUBLICATION_2026-12-02.md) 4224267b, [1.6.19.1](RELEASE_1.6.19.1_PUBLICATION_2026-12-02.md) 623d1586.

[Magcore 87](EPOMAKER_MAGCORE_87_2026-12-09.md): USB ANSI Supported.

[5075 V3 HE](AKKO_5075_V3_HE_2026-12-05.md) 2807 USB ANSI Supported, RF trial.
[FUN60 Pro RF, Bloody MS98 Plus](USB_RADIO_2026-12-28.md) trial. FUN60 Pro, CHERRY MX8.2 TMR USB Supported.
ALU87B Gamma + HATOR Skyfall 80 MAG Ultra 8K ANSI USB Supported.
[Otiim](REDRAGON_OTIIM_K729_2026-12-14.md) USB Supported, ANSI tested. Auto, byte 7 mask 08 only. [HS65](EVOFOX_RONIN_HS65_3934_2026-12-16.md) USB Experimental.
2026-12-14 Fire Phoenix BK-X68 USB No firmware, [ATK RS6 V2](ATK_RS6_V2_2026-12-12.md) USB ANSI Supported, [TK75 TMR](GAMAKAY_2026-10-23.md) 4226 ANSI USB + 2.4 GHz Supported.

[IPI Cloud98](IPI_CLOUD98_2026-12-17.md) USB ANSI Supported.

Redragon USB [K556RGB-M](REDRAGON_K556RGB_M_2026-12-22.md) ABNT2 Supported, [K617 HE](REDRAGON_K617_HE_2026-12-22.md) ANSI/ISO/ABNT2 Supported.
[Frame 83 Grim/Fable](DARK_PROJECT_FRAME83_2026-12-22.md) USB 1.19/1.21 red.
2026-12-28 [1.7.2](RELEASE_1.7.2_PUBLICATION_2026-12-28.md): published; EXE d85518c8.
2026-12-30 [1.7.3](RELEASE_1.7.3_PUBLICATION_2026-12-30.md): published; EXE e130ad55.
