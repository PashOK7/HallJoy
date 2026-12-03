"""Source integration guards for the retained Configuration child group.

These check production event/layout wiring, not visual appearance.
"""
from pathlib import Path

root = Path(__file__).resolve().parents[1]
source = (root / "src/HallJoyProject/HallJoy/keyboard_subpages.cpp").read_text(encoding="utf-8-sig")


def body(marker, text=source):
    start = text.index("{", text.index(marker))
    depth = 1
    end = start + 1
    while depth:
        depth += (text[end] == "{") - (text[end] == "}")
        end += 1
    return text[start:end]


assert "if (!Settings_GetBlockBoundKeys()) return 0;" in body("static int Config_BlockOptionsSpace")
# The label is now localized; anchor to the renderer instead of its spelling.
draw = body("static void Config_DrawCustomControls")
group = body("if (Settings_GetBlockBoundKeys())", draw)
for control in ("Config_BlockAllowRect", "Config_BlockShortcutRect", "Config_BlockShortcutClearRect"):
    assert control in group
    mouse = body("static bool Config_HandleCustomControlsMouse")
    line = next(line for line in mouse.splitlines() if "hit(" + control in line)
    assert "Settings_GetBlockBoundKeys() &&" in line
assert "kText" not in group  # The latched privilege warning remains independent.
page = body("LRESULT CALLBACK KeyboardSubpages_ConfigPageProc")
for message in ("WM_APP_BLOCK_KEYS_CHANGED", "WM_APP_CONFIG_PROFILE_APPLIED"):
    event = body("if (msg == " + message + ")", page)
    assert "Config_RecalcContentHeight" in event and "Config_MarkSurfaceDirty" in event
toggle = body("if (LOWORD(wParam) == (UINT)ID_BLOCK_BOUND_KEYS", page)
assert "Config_RecalcContentHeight" in toggle
assert "Config_EndBlockShortcutCapture" in toggle
assert "st->blockShortcutCapturing && !Settings_GetBlockBoundKeys()" in page
assert "Ignore queued clicks belonging to controls that have just collapsed" in page
assert "Settings_SetBlockKeysHotkey" not in toggle  # Hiding never clears the binding.
print("BLOCK_KEYS_GROUP_SOURCE_TEST=PASS")

# Runtime integration: persistence/painting must not own the keyboard hook pump.
app = (root / "src/HallJoyProject/HallJoy/app.cpp").read_text(encoding="utf-8-sig")
hook = body("static LRESULT CALLBACK KeyboardBlockHookProc(int nCode, WPARAM wParam, LPARAM lParam)\n", app)
# One shortcut engine (digital + analog) decides before Block Bound Keys routing.
assert "halljoy::shortcuts::Digital(hid, isDown," in hook
assert hook.index("halljoy::shortcuts::Digital") < hook.index("g_blockPressRoutes.Filter")
dispatch = body("static void ShortcutDispatch(halljoy::shortcuts::Action action)", app)
assert dispatch.index("Settings_SetBlockBoundKeys") < dispatch.index("WM_APP_BLOCK_TOGGLED")
assert "SaveSettings" not in hook and "RequestSettingsSave" not in hook
assert "SaveSettings" not in dispatch and "RequestSettingsSave" not in dispatch
assert "detector.Digital" not in hook  # UI-only detector consumes atomic timestamps.
assert "SetWindowsHookExW(WH_KEYBOARD_LL" not in app
assert "RegisterHotKey" not in app  # Analog-capable engine replaces WM_HOTKEY.
assert "halljoy::shortcuts::kCaptureMessage" in page and "App_BeginShortcutCapture" in page
print("BLOCK_KEYS_INPUT_INTEGRATION_TEST=PASS")

remap = (root / "src/HallJoyProject/HallJoy/remap_panel.cpp").read_text(encoding="utf-8-sig")
host = (root / "src/HallJoyProject/HallJoy/keyboard_page_main.cpp").read_text(encoding="utf-8-sig")
assert "REMAP_ID_BLOCK_KEYS_LINK" in body("static int Remap_HitTestContent", remap)
assert "WM_APP_REVEAL_BLOCK_KEYS" in body("if (id == REMAP_ID_BLOCK_KEYS_LINK)", remap)
jump = host[host.index("case WM_APP_REVEAL_BLOCK_KEYS:"):].split("return 0;", 1)[0]
assert jump.index("SendMessageW(g_hPageConfig, WM_APP_REVEAL_BLOCK_KEYS") < jump.index("ShowSubPage(1, true)")
reveal = body("if (msg == WM_APP_REVEAL_BLOCK_KEYS)", page)
assert "Config_SetScrollY" in reveal and "highlightBlockKeys" in reveal
print("BLOCK_KEYS_REMAP_LINK_SOURCE_TEST=PASS")
