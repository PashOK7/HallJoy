# MageGee Captain72 investigation (2026-12-14)

## Evidence and scope

The 1.6.19.1 support report from 2026-12-13 18:11:05 UTC (SHA-256
`c58ad53c490ec2e80f909a93300d8702a898ac3a94c27d55a8e669d6d003fffa`)
lists a Gaming Keyboard with USB 3151:4015 on interfaces 00/01/02.
All 17 retained snapshots show source=none_reported. There is no board ID
or raw depth data. The ID is shared with other models including the
[AJAZZ AK820 MAX HE](AJAZZ_AK820MAX_REVIEW_2026-09-20.md) and
[YUNZII RT75](YUNZII_RT80_2026-10-15.md). This narrows the candidate,
but does not prove which keyboard or revision the tester has.

MageGee lists [Captain72 CNC & RT](https://www.magegee.com/magnetic_switch_keyboards.html)
among its magnetic keyboards. The [driver page](https://www.magegee.com/drivers.html)
links to [setup 2.1.97 WIN20250628](https://drive.google.com/file/d/1G6_xQrSJaJsI54WHbcmU5qjW9Zl7UNEK/view).
Static inspection only, without executing the installer. Both downloads
matched the publisher's Drive file metadata. Local research files stay out
of distribution.

- Installer SHA-256 `beb8a39d8bff04984f5e7dafc38e810370e613f1691946fe9d53dcd7880dbe1a`
- main_a691a2d9.js SHA-256 `7410c1f8296f23483b17cde83be87affc8147f6bcded2c38453e74fe9f82e694`
- [Driver guide](https://drive.google.com/file/d/1jbjRctlryUsFVCB2kc9s069XABvjf5NH/view) SHA-256
  `b2f8a596f60e990f70816b82f0a72d582ced934296d07d23a8ff4908759a276a`

## Driver findings

The three wired Captain72 entries share 3151:4015, usage FFFF:0002
and 65-byte feature reports. Only 1998 (`yc3121_mk620_hall_dm`) declares
magnetism. 1901 (`yc3121_cx_x68plus_soc`) and 1769 (`yc3121_cx_x68_soc`)
lack that flag. Do not select a handler on USB identity or display name alone.

- The factory selects HIr inheriting CHe for 1998. The demonstration uses
  0x1B. The keyboard branch of watchVender forwards one scalar to the
  progress indicator. No independent per-key positions are established.
  The consumer alone cannot determine what else the raw reports contain.
  The guide, page 5, section 4, warns that demonstration mode blocks normal typing.
- CHe uses 0xE5 for settings. The paged travel reader getKeyPressTravelValues
  and sensor reader using selectors 0xFE/0xFF are in Cka (keyboard3123).
  HIr does not inherit them. As a cross-check only, the separate RT80 board
  2068 ARM image reviewed above in the RT80 notes handles 0xE5 at file
  offset 0x18804 and checks selectors 0 through 10. Its behavior cannot
  prove the behavior of 1998. Calibration getters and gamepad assignments
  also do not establish live independent depth.
- No Captain72 image found in the installer. The driver's firmware lookup
  at api2.rongyuan.tech:3816/api/v2/get_fw_version for dev_id 1998 returned
  HTTP 500 (Record not found). The control request for 2068 returned HTTP
  200 and v104_rfv202. No matching image obtained from alternative hosts.
  This does not exclude other firmware sources.

## Second firmware search (2026-12-14)

The [US software page](https://magegee.us/pages/magegee-keyboard-software)
links to a different [MageGee setup 2.1.71](https://drive.google.com/file/d/1wZtUrQIg3k42lTRurTgY4sq99Xvk5rTE/view).
The downloaded file matched Drive metadata, 70,828,976 bytes, SHA-256
`8c3b6a4d0b8d685923b9dc970ba98e9d4ad00bd26218073b4e13dc66cae3376b`.
Inspected its NSIS payload without running it. The bundled main_453b70b8.js
(SHA-256 `b463f8cb473748c8dc48ad3d118fd75ead8d4a1dd9e0e262b051627f2a6a24bf`)
independently associates 1998 with yc3121_mk620_hall_dm and Captain72,
but no corresponding firmware package was found in the installer.

Both desktop versions and the [web configurator](https://qmk.top/)
(index.DoXsJPGr.js SHA-256 `8a886cb661ef7198abe91a096f3095e404757edddb8bf21256c43d84163fcf90`)
use the same api2.rongyuan.tech firmware lookup. A fresh request for
1998 again returned Record not found. The result is specific to this
lookup and does not establish that an image was never distributed.

The Chinese listing on page 3 of MageGee's driver catalog names the
magnetic model 星舰72. The listing dated 2024-10-10 describes a driver.
Browser policy blocked inspection of its Baidu download. Its contents
remain unknown. Searches by both names, board ID and internal name,
including GitHub repositories and Internet Archive software and URL
indexes, yielded no verified image. Vendor files remain local only.

## Next evidence

The owner deferred tester requests. If a Firmware Version line becomes
available, match its board number and revision before applying any findings
to the logged keyboard. No update or demonstration is required.
Seek the matching image or
evidence of indexed simultaneous travel, holds and releases, including typing
and cleanup behavior. No device commands, runtime admission, tester build or
support status change. The existing MageGee entries do not cover Captain72.
