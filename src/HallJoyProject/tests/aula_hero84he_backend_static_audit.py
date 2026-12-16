#!/usr/bin/env python3
"""Regression guard for enabled, unverified AULA HERO84 HE support."""

from pathlib import Path
import re

PROJECT = Path(__file__).resolve().parents[1]
HALL = PROJECT / "HallJoy"

source = (HALL / "aula_hero84he_backend.cpp").read_text(encoding="utf-8")
header = (HALL / "aula_hero84he_backend.h").read_text(encoding="utf-8")
protocol = (HALL / "aula_hero84he_diagnostic_protocol.cpp").read_text(encoding="utf-8")
routing = (HALL / "native_analog_routing.h").read_text(encoding="utf-8")
catalog = (HALL / "native_analog_backends.def").read_text(encoding="utf-8")
project = (HALL / "HallJoy.vcxproj").read_text(encoding="utf-8")


def has(pattern: str, text: str = source) -> bool:
    return re.search(pattern, text) is not None

checks = {
    "separate production descriptor": "AulaHero84He_GetNativeBackendDescriptor" in header and "aula-hero84he-9402-experimental" in source,
    "independent routing identity": "AulaHero84He = 12" in routing and "NativeAnalogProtocol::AulaHero84He" in source,
    "ordinary catalog includes exact HERO84 before generic Addressed": (
        "HALLJOY_NATIVE_BACKEND(AulaHero84He_GetNativeBackendDescriptor)" in catalog and
        "#if defined(HALLJOY_AULA_HERO84HE_EXPERIMENTAL)" not in catalog and
        catalog.index("HALLJOY_NATIVE_BACKEND(AulaHero84He_GetNativeBackendDescriptor)") <
        catalog.index("HALLJOY_NATIVE_BACKEND(AddressedAnalog_GetNativeBackendDescriptor)")),
    "MSVC compiles backend and shared parser": all(marker in project for marker in (
        '<ClCompile Include="aula_hero84he_backend.cpp" />',
        '<ClCompile Include="aula_hero84he_diagnostic_protocol.cpp" />')),
    "isolated experimental target enables the route": all(marker in project for marker in (
        "HallJoyAulaHero84HeExperimental", "HallJoy-AULA-HERO84HE-Experimental",
        "HALLJOY_AULA_HERO84HE_EXPERIMENTAL;HALLJOY_PRODUCTION;HALLJOY_STABILITY_TRACE")),
    "exact interface fingerprint": all(marker in source for marker in (
        "hero::kVendorId", "hero::kProductId", "hero::kUsagePage", "hero::kUsage",
        "hero::kReportId", "hero::kReportBytes", "HasId")),
    "identity before routing claim": source.index("Identity(s)") < source.index("NativeAnalogRouting_Claim"),
    "exact UUID admission": (
        {int(x,16) for x in re.findall(r"\{0x([0-9A-F]+)ull,", (HALL / "aula_hero_family.h").read_text())}
        == {0x110000000005,0x110000000003,0x110000000014,0x11000000000F,0x110000000015,0x110000000012,0x11000000003F}
        and "hero_family::Find(id)" in source and has(r"if\(!model\)\s*\{\s*LogStage\(HeroStage::UnknownModel,\s*id\);\s*return false;\s*\}")
        and "if(m.uuid==uuid)return &m; return nullptr;" in (HALL / "aula_hero_family.h").read_text()),
    "live map is read-only 83": "BuildAssignmentRead(0" in source and "ParseAssignmentResponse" in source,
    "typed assignments and complete remaps": "hero84::DecodeAssignment" in source and "native_layout::Publish" in source and "g_factory.Bind" in source,
    "only approved transmit builders": all(marker in source for marker in (
        "BuildIdentityRead", "BuildAssignmentRead", "BuildDirectRead", "BuildSavedRangeRead")),
    "forbidden builders absent": all(marker not in source + protocol for marker in (
        "Build(0x94, 0x00", "Build(0x94, 0x03", "Build(0x94, 0x04",
        "Build(0x98", "HidD_SetFeature", "HidD_SetOutputReport")),
    "selected-key one-request loop": has(r"schedule\.Plan\(positions,\s*nowMs,\s*remapped\)") and has(r"s\.Exchange\(q,\s*&r,\s*&us,") and has(r"next\s*\+=\s*std::chrono::milliseconds\(1\)"),
    "reply matched, foreign reports skipped": "HidD_FlushQueue(handle.v)" in source and has(r"accept\(\*response\)") and "++g_foreign" in source
        and "ParseDirectResponse(x, positions.data(), count, &samples)" in source,
    "identity retried": has(r"attempt\s*<\s*3\s*&&\s*!read") and "ParseIdentityResponse(x, &uuid)" in source,
    "not-ready stages reach HallJoy.log": all(m in source for m in (
        '"hero84.not_ready"', '"hero84.session_ready"', '"hero84.no_exact_interface"', "HeroStage::SessionLost")),
    "freshness fails neutral": "kFreshMs = 750" in source and ".Read(hid, GetTickCount64(), kFreshMs)" in source and ".Owns(hid)" in source,
    "HERO84 saved-range reads follow identity and physical map": (
        "0x110000000005ull" in source
        and has(r"if \(!Map\(s\)\)\s*\{[^{}]*return false;\s*\}[^{}]*if \(UsesSavedRange\(\)\)\s*\{\s*ReadSavedRanges\(s\);")),
    "fixed scale uses shared Rust conversion": (
        "halljoy_hero84_set_range" in source and "halljoy_hero84_travel_depth(&travel, x.current, UsesSavedRange())" in source),
    "bounded stop cancels active I/O": has(r"CancelIoEx\(g_active,\s*nullptr\)") and "kStopTimeoutMs = 3000" in source,
    "read-only descriptor flags": has(r"NativeAnalogBackendFlag_PolledTransport\s*\|\s*NativeAnalogBackendFlag_ReadOnlyProbe"),
}

failed = [name for name, ok in checks.items() if not ok]
if failed:
    raise SystemExit("AULA HERO84 HE PRODUCTION STATIC AUDIT FAILED\n" + "\n".join(f" - {name}" for name in failed))
print("AULA HERO84 HE UNVERIFIED-SUPPORT STATIC AUDIT PASSED")
print("ordinary builds include it with exact admission: exact 372E:103E/FF60:0061/report-09/UUID")
