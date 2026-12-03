
from __future__ import annotations

import argparse
import ast
from collections import Counter
from html.parser import HTMLParser
import json
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[3]
HALL = ROOT / "src/HallJoyProject/HallJoy"
PENDING = ROOT / "docs/development/ui_localization_pending.json"
WIDE = r'L"((?:\\.|[^"\\])*)"'
TOKEN = re.compile(
    r'//[^\n]*|/\*.*?\*/|(?:u8|u|U|L)?R"(?P<tag>[^\s()\\]{0,16})\(.*?\)(?P=tag)"|'
    r'(?:u8|u|U|L)?"(?:\\.|[^"\\])*"|(?:u8|u|U|L)?\'(?:\\.|[^\'\\])*\'|'
    r'[A-Za-z_]\w*|[^\s]', re.S,
)
# OverlaySetLastError stores an English message key for on-demand translation.
TRANSLATED = {"UiText": (0,), "UiCompose": (0,), "UiMessage": (0,), "OverlaySetLastError": (0,), "UiLabel": (1,),
              "UiCreateWindow": (1,), "UiCreateWindowEx": (2,), "AddUiString": (1,),
              "makeLayoutCaption": (1,), "SetPlaceholderText": (1,), "OverlayCustom_AddItem": (4,),
              "OverlayCustom_AddStrengthRow": (5,)}
SINKS = {
    "CreateWindowW": (1,), "CreateWindowExW": (2,), "SetWindowTextW": (1,),
    "SetDlgItemTextW": (2,), "MessageBoxW": (1, 2), "DrawTextW": (1,), "DrawTextExW": (1,),
    "CustomPage_DrawText": (1,), "CustomPage_DrawButton": (3,), "CustomPage_DrawCheckbox": (4,),
    "OverlayCustom_DrawText": (1,), "CustomPage_DrawChip": (3,), "ShowError": (1,),
    "AppendMenuW": (3,), "InsertMenuW": (4,), "TextOutW": (3,),
    "Layout_SetWindowTextIfChanged": (1,), "SetProfileStatus": (1,),
    "AddString": (1,), "DrawString": (0,), "Layout_StopBindCapture": (2,),
    "Toast_ShowNearCursor": (2,), "GlobalToast_ShowNearCursor": (2,),
}
# Product identity is an application name, not prose. Symbols such as X never match
# the prose filter below. User values flowing as variables are deliberately retained.
PRODUCT_NAMES = {"HallJoy", "ViGEmBus", "Discord", "OBS"}
# The tester uses a dedicated formatted telemetry branch for these protocols,
# so the generic status payload is never rendered for them.
DEDICATED_TELEMETRY = {
    "addressed_analog_backend.cpp", "backend.cpp", "hex80_backend.cpp",
}
BRACE_FIELD = re.compile(r"\{[0-9]\}")
PRINTF_FIELD = re.compile(r"%%|%(?:[-+#0 ]|\d|\.)*(?:hh|ll|[hlzjtL])?[diuoxXfFeEgGaAcCsSpn]")


def format_signature(text):
    return Counter(BRACE_FIELD.findall(text)), PRINTF_FIELD.findall(text)


def string_value(token):
    if not re.fullmatch(WIDE, token):
        return None
    return ast.literal_eval(token[1:])


def tokens(source):
    return [m.group() for m in TOKEN.finditer(source)
            if not m.group().startswith(("//", "/*"))]


def arguments(code, begin):
    """Split a call at its top-level commas, ignoring nested calls and lists."""
    levels = []
    first = begin + 1
    for pos in range(first, len(code)):
        token = code[pos]
        if token == ")" and not levels:
            yield code[first:pos]
            return
        if token in ("(", "[", "{"):
            levels.append(token)
        elif token in (")", "]", "}") and levels:
            levels.pop()
        elif token == "," and not levels:
            yield code[first:pos]
            first = pos + 1
        elif token == ";" and not levels:
            return


def literals(code, *, skip_translated):
    pos = 0
    while pos < len(code):
        if skip_translated and code[pos] in TRANSLATED and code[pos + 1:pos + 2] == ["("]:
            depth = 1
            pos += 2
            while pos < len(code) and depth:
                depth += (code[pos] == "(") - (code[pos] == ")")
                pos += 1
            continue
        value = string_value(code[pos])
        if value is None:
            pos += 1
            continue
        pos += 1
        while pos < len(code) and (following := string_value(code[pos])) is not None:
            value += following
            pos += 1
        if value:
            yield value


def looks_like_text(value):
    plain = PRINTF_FIELD.sub("", BRACE_FIELD.sub("", value)).strip(" -")
    return plain not in PRODUCT_NAMES and len(re.findall(r"[A-Za-z]", plain)) >= 2


class BrowserCopy(HTMLParser):
    def __init__(self):
        super().__init__()
        self.skip = 0
        self.copy = set()

    def handle_starttag(self, tag, attrs):
        if tag in ("script", "style"):
            self.skip += 1
        self.copy.update(v for k, v in attrs if k in ("aria-label", "title", "placeholder", "alt")
                         and v and looks_like_text(v))

    def handle_endtag(self, tag):
        if tag in ("script", "style"):
            self.skip -= 1

    def handle_data(self, text):
        if not self.skip and looks_like_text(text.strip()):
            self.copy.add(text.strip())


def production_source(source):
    """Ignore blocks built only into the Analog Simulator test executable."""
    include = True
    stack = []
    result = []
    for line in source.splitlines(keepends=True):
        directive = re.match(r"\s*#\s*(if|ifdef|ifndef|else|elif|endif)\b(.*)", line)
        if directive:
            command, condition = directive[1], directive[2].strip()
            if command in ("if", "ifdef", "ifndef"):
                simulator_only = (
                    command == "ifdef" and condition == "HALLJOY_ANALOG_SIMULATOR"
                    or command == "if" and condition == "defined(HALLJOY_ANALOG_SIMULATOR)"
                )
                stack.append((include, simulator_only))
                include = include and not simulator_only
            elif command in ("else", "elif") and stack:
                include = stack[-1][0]
            elif command == "endif" and stack:
                include = stack.pop()[0]
        if include:
            result.append(line)
    return "".join(result)


def return_text(source):
    code = tokens(source)
    for index, token in enumerate(code):
        if token == "return":
            end = code.index(";", index + 1)
            yield from literals(code[index + 1:end], skip_translated=True)


def native_status_text(file, src, code):
    if file in DEDICATED_TELEMETRY:
        return
    for i, token in enumerate(code):
        if not (token.startswith(("wcs", "swprintf_s", "_snwprintf_s"))
                and code[i + 1:i + 6] == ["(", "out", "-", ">", "status"]):
            continue
        for arg in arguments(code, i + 1):
            for value in literals(arg, skip_translated=True):
                if value not in ("%ls: %ls", "K70 PRO TKL: %ls", "RongYuan"):
                    yield value
    if file == "keychron_onboard_backend.cpp" or file == "mchose_jet75_backend.cpp":
        # These status producers choose a string before formatting the status field.
        if file == "keychron_onboard_backend.cpp":
            start = src.index("const wchar_t* text=s==6?")
            stop = src.index("wcsncpy_s(out->status,text", start)
        else:
            start = src.index("const auto* active=nanoShared?")
            stop = src.index("swprintf_s(out->status", start)
        yield from literals(tokens(src[start:stop]), skip_translated=True)


def dynamic_text(file, src):
    """Check producers whose messages reach controls through variables."""
    if file == "game_profiles.h" or file == "game_profile_service.h":
        for expr in re.findall(r"\b(?:error|lastNotice)\s*=\s*([^;\n]+)", src):
            yield from literals(tokens(expr), skip_translated=True)
    if file == "game_profile_service.h":
        start = src.index("inline UiMessage OnboardNotice(")
        stop = src.index("// --- Public API", start)
        yield from return_text(src[start:stop])
    if file == "keyboard_page_main.cpp":
        start = src.index("static std::wstring UnsupportedTitle(")
        stop = src.index("static const wchar_t* SupportPrompt(", start)
        # A literal outside a translation call in a return expression can reach the banner.
        yield from return_text(src[start:stop])
    if file == "keyboard_subpages.cpp":
        start = src.index("static std::vector<std::wstring> BuildAnalogDiagnosticsLines(\n")
        stop = src.index("static RECT Config_CustomStatusRect(", start)
        for text in literals(tokens(src[start:stop]), skip_translated=True):
            if text not in ("USB", "Bluetooth"):
                yield text
        start = src.index("static void Config_StartSelfTest(HWND hWnd, ConfigPageState* st)\n")
        stop = src.index("static void LayoutConfigControls(", start)
        yield from literals(tokens(src[start:stop]), skip_translated=True)


def midi_enabled_branches(source):
    """Select the MIDI-enabled arms in shared UI modules, including nested code."""
    stack = []
    active = []
    for line in source.splitlines():
        directive = re.match(r"\s*#\s*(if|ifdef|ifndef|else|elif|endif)\b(.*)", line)
        if directive:
            command, condition = directive[1], directive[2].strip()
            if command in ("if", "ifdef", "ifndef"):
                if condition == "HALLJOY_DISABLE_MIDI":
                    stack.append(command == "ifndef")
                elif condition in ("!defined(HALLJOY_DISABLE_MIDI)", "defined(HALLJOY_DISABLE_MIDI)"):
                    stack.append(condition.startswith("!"))
                else:
                    stack.append(None)
            elif command == "else" and stack[-1] is not None:
                stack[-1] = not stack[-1]
            elif command == "endif":
                stack.pop()
            continue
        if True in stack and False not in stack:
            active.append(line)
    return "\n".join(active)


def raw_ui_literals(source, exceptions=(), technical_calls=()):
    # Ignore only translation keys. UiCompose values can themselves contain
    # raw prose and must still be inspected, including inside nested calls.
    code = tokens(source)
    raw = code.copy()
    for i, token in enumerate(code[:-1]):
        if (token not in TRANSLATED and token not in technical_calls) or code[i + 1] != "(":
            continue
        offset = i + 2
        for index, arg in enumerate(arguments(code, i + 1)):
            if token in technical_calls or index in TRANSLATED[token]:
                for pos in range(offset, offset + len(arg)):
                    if string_value(code[pos]) is not None:
                        raw[pos] = "0"
            offset += len(arg) + 1
    return {value for value in literals(raw, skip_translated=False)
            if value not in exceptions and looks_like_text(value)}


def midi_raw_text(source, exceptions=()):
    return {f"Raw MIDI UI text: {value}" for value in raw_ui_literals(source, exceptions)}


def indirect_ui_gaps(file, src):
    if file == "layout_picker.h":
        return raw_ui_literals(src, ("All", "Other", "Custom", "ANSI", "ISO", "JIS", "ABNT2"))
    if file == "app_deps.cpp":
        return raw_ui_literals(src, ("open", "--halljoy-verify-embedded-vigem-installer"), ("DebugLog_Write",))
    if file == "keyboard_keysettings_panel.cpp":
        start = src.index("static void DrawButtonThreshold(")
        end = src.index("static bool HandleButtonThresholdMouse(", start)
        return raw_ui_literals(src[start:end])
    if file in ("keyboard_keysettings_panel_graph.cpp", "keyboard_keysettings_panel_logic.cpp"):
        # Numeric formatting is a presentation path even when a label receives only a buffer.
        code = tokens(src)
        return {value
                for i, t in enumerate(code[:-1])
                if t == "swprintf_s" and code[i + 1] == "("
                for arg in arguments(code, i + 1)
                for value in raw_ui_literals(" ".join(arg))}
    if file == "keyboard_subpages.cpp":
        labels = set()
        for expr in re.findall(r"->(?:editFeedback|blockShortcutError)\s*=\s*([^;]+);", src):
            labels.update(raw_ui_literals(expr))
        start = src.index("static INT_PTR CALLBACK Layout_SaveDialogProc(")
        end = src.index("case WM_CTLCOLORDLG:", start)
        labels.update(raw_ui_literals(src[start:end], ("STATIC", "BUTTON")))
        return labels
    return set()


def midi_ui_gaps(file, src):
    if file == "midi_settings_page.cpp":
        return midi_raw_text(production_source(src), ("EDIT", "HallJoyMidiSettingsPage"))
    if file == "midi_tester.h":
        return midi_raw_text(src)
    if file == "midi_output.cpp":
        start = src.index("std::wstring MidiOutput_Status()")
        return midi_raw_text(src[start:])
    if file in ("remap_panel.cpp", "keyboard_page_main.cpp"):
        return midi_raw_text(midi_enabled_branches(src), ("BUTTON",))
    return set()


def check_midi_guard():
    fixtures = {
        "midi_settings_page.cpp": 'auto feedback = L"Enter a value"; Text(dc, r, feedback);',
        "midi_tester.h": 'line(UiCompose(L"Note: {0}", {sent ? L"Playing" : L"Pending"}));',
        "midi_output.cpp": 'std::wstring MidiOutput_Status() { return L"Port missing"; }',
        "keyboard_page_main.cpp": '#ifndef HALLJOY_DISABLE_MIDI\ncaption = L"MIDI settings";\n#endif',
        "remap_panel.cpp": '#ifdef HALLJOY_DISABLE_MIDI\n#else\nlabel = L"No output port";\n#endif',
    }
    for file, code in fixtures.items():
        if not midi_ui_gaps(file, code):
            raise ValueError(f"MIDI localization regression not detected in {file}")
    if midi_ui_gaps("midi_tester.h", 'line(UiCompose(L"Note: {0}", {UiText(L"Pending")}));'):
        raise ValueError("MIDI localization guard rejected a translated dynamic value")


def check_indirect_ui_guard():
    cases = (
        ("layout_picker.h", 'groups.push_back({L"Create a layout", {Create}});', "Create a layout"),
        ("app_deps.cpp", 'dialog.pszContent = L"Install the driver";', "Install the driver"),
    )
    for file, src, expected in cases:
        if expected not in indirect_ui_gaps(file, src):
            raise ValueError(f"Untranslated display text went undetected in {file}")
    if raw_ui_literals('UiCompose(L"Note {0}", {deviceName})'):
        raise ValueError("A technical name passed as data was treated as translatable prose")


def scan():
    keys = {}
    for line in (HALL / "ui_translations.inc").read_text(encoding="utf-8-sig").splitlines():
        row = [ast.literal_eval('"' + s + '"') for s in re.findall(WIDE, line)]
        if not row:
            continue
        if len(row) != 9 or not all(s.strip() for s in row) or row[0] in keys:
            raise ValueError(f"Missing locale or duplicate key: {row[0]!r}")
        expected = format_signature(row[0])
        if any(format_signature(s) != expected for s in row[1:]):
            raise ValueError(f"Placeholder mismatch: {row[0]!r}")
        keys[row[0]] = row
    unresolved = {}
    for file in sorted(HALL.glob("*")):
        if file.suffix not in (".cpp", ".h", ".rc"):
            continue
        data = file.read_bytes()
        encoding = "utf-16" if data.startswith((b"\xff\xfe", b"\xfe\xff")) else "utf-8-sig"
        src = data.decode(encoding)
        gaps = set()
        # Explicit message calls and recognizable direct UI output arguments.
        if file.suffix != ".rc":
            gaps.update(midi_ui_gaps(file.name, src))
            src = production_source(src)
            gaps.update(f"Raw indirect UI text: {v}" for v in indirect_ui_gaps(file.name, src))
            code = tokens(src)
            for i, token in enumerate(code[:-1]):
                if code[i + 1] != "(" or token not in TRANSLATED | SINKS:
                    continue
                for index, arg in enumerate(arguments(code, i + 1)):
                    if index in TRANSLATED.get(token, ()):
                        for value in literals(arg, skip_translated=False):
                            if value not in keys:
                                gaps.add(f"Missing catalog entry: {value}")
                    elif index in SINKS.get(token, ()):
                        gaps.update(f"Raw UI text: {v}" for v in literals(arg, skip_translated=True)
                                    if looks_like_text(v))
            gaps.update(f"Raw dynamic UI text: {v}" for v in dynamic_text(file.name, src)
                        if looks_like_text(v))
            gaps.update(f"Raw native status text: {v}" for v in native_status_text(file.name, src, code)
                        if looks_like_text(v))
            if file.name == "keyboard_subpages.cpp":
                labels = re.search(r"kSparkRowLimitLabels\[\]\{([^}]+)\}", src)[1]
                gaps.update(f"Missing catalog entry: {v}" for v in literals(tokens(labels), skip_translated=False)
                            if v not in keys)
            if file.name == "profiles_page.cpp":
                # Strings built into the card or popup menu via a local variable.
                for value in re.findall(r'(?:\bdetail\b|\.text|\.lpstrTitle)\s*=\s*' + WIDE, src):
                    value = ast.literal_eval('"' + value + '"')
                    if looks_like_text(value):
                        gaps.add(f"Raw UI text: {value}")
            if file.name == "overlay_server.cpp":
                html = re.search(r"<html\b.*?</html>", src, re.S | re.I)
                if html:
                    copy = BrowserCopy()
                    copy.feed(html[0])
                    gaps.update(f"Browser UI text: {text}" for text in copy.copy)
        else:
            for line in src.splitlines():
                if re.search(r"\b(CAPTION|POPUP|MENUITEM|LTEXT|CTEXT|RTEXT|DEFPUSHBUTTON|PUSHBUTTON)\b", line):
                    if match := re.search(r'"([^"]+)"', line):
                        gaps.add(f"Resource UI text: {match[1]}")
        if gaps:
            unresolved[file.name] = sorted(gaps)
    return keys, unresolved


def main():
    parser = argparse.ArgumentParser(description="Check catalog coverage and review outstanding UI text.")
    parser.add_argument("--inventory", action="store_true", help="print the current inventory for review")
    parser.add_argument("--require-complete", action="store_true", help="fail if inventoried text remains")
    args = parser.parse_args()
    check_midi_guard()
    check_indirect_ui_guard()
    keys, current = scan()
    if args.inventory:
        print(json.dumps(current, indent=2, ensure_ascii=False))
        return 0
    pending = json.loads(PENDING.read_text(encoding="utf-8"))
    for file in sorted(current.keys() | pending.keys()):
        before, now = set(pending.get(file, [])), set(current.get(file, []))
        for added in sorted(now - before):
            print(f"{file}: new localization gap: {added}")
        for resolved in sorted(before - now):
            print(f"{file}: remove resolved item from inventory: {resolved}")
    total = sum(map(len, current.values()))
    ok = current == pending and (not args.require_complete or not total)
    print(f"UI_LOCALIZATION_INVENTORY={'PASS' if ok else 'FAIL'} catalog={len(keys)} pending={total} files={len(current)}")
    return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
