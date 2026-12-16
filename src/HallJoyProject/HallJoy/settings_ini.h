#pragma once
#include <windows.h>
#include <string>

bool SettingsIni_Load(const wchar_t* path);
// Validate application preferences without changing any runtime state.
bool SettingsIni_CanLoad(const wchar_t* path);
bool SettingsIni_Save(const wchar_t* path);
// Startup only, after verified recovery backup; no redundant legacy backup.
bool SettingsIni_SaveRecovered(const wchar_t* path);
bool SettingsIni_LoadProfile(const wchar_t* path);
bool SettingsIni_SaveProfile(const wchar_t* path);
bool SettingsIni_SaveOverlay(const wchar_t* path);
// Atomic update of window geometry only, preserving Default and named profiles.
bool SettingsIni_SaveWindow(const wchar_t* path);
// Base file only: [KeyboardLayout] (global, not part of named profiles).
bool SettingsIni_SaveLayout(const wchar_t* path);

// Capture on the UI thread, then validate, flush and commit on the save worker.
inline constexpr UINT WM_APP_SETTINGS_AUTOSAVE_FAILED = WM_APP + 498;
bool SettingsIni_QueueAutosave(HWND notifyWindow, const wchar_t* basePath, const std::wstring& activeProfile);
void SettingsIni_ReportAutosaveFailure();
// Explicit transactions must finish older snapshots before writing the same files.
void SettingsIni_WaitForAutosave();
#if defined(HALLJOY_RUST_MAPPING)
bool SettingsIni_TestAutosave();
#endif

#include <functional>
// The prepared closure owns all profile data. Invoke once under CommitLease.
bool SettingsIni_PrepareProfile(const wchar_t* path, std::function<void()>& apply);
