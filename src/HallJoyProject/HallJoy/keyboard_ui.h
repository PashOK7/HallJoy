#pragma once
#define WIN32_LEAN_AND_MEAN
#include <windows.h>

static constexpr UINT WM_APP_PROFILES_RESUME_VISUAL = WM_APP + 482;
static constexpr UINT WM_APP_PROFILE_RUNTIME_APPLIED = WM_APP + 483;
static constexpr UINT WM_APP_MOUSE_SETTINGS_CHANGED = WM_APP + 486;

#include <cstdint>

HWND KeyboardUI_CreatePage(HWND hParent, HINSTANCE hInst);
void KeyboardUI_OnTimerTick(HWND hPage);
bool KeyboardUI_TestNativeSupportNotices() noexcept;
void KeyboardUI_OnEngineStateChanged();
// Cancel or failed save vetoes editor destruction and application shutdown.
bool KeyboardUI_CloseLayoutEditor(bool saveWithoutPrompt = false);

bool KeyboardUI_HasHid(uint16_t hid);
// Binding edits become visible immediately and share the profile autosave.
void KeyboardUI_QueueBindingSave(HWND sourceWindow);

// NEW: Remap panel tells keyboard UI which key is currently hovered as drop target
void KeyboardUI_SetDragHoverHid(uint16_t hid); // 0 = none

// UI thread only: consume latest changed keys without general timer housekeeping.
void KeyboardUI_OnAnalogPreview();
// UI thread only. Also called after the display-paced keyboard canvas draws.
void KeyboardUI_OnGamepadTesterFrame();
