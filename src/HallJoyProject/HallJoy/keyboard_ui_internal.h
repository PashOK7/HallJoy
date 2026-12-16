#pragma once
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <cstdint>

#include "binding_actions.h"

// Internal helpers for splitting keyboard_ui.cpp into smaller modules.

uint16_t KeyboardUI_Internal_GetSelectedHid();
bool KeyboardPageMain_HasSharedPreview();
#if defined(HALLJOY_RUST_MAPPING)
bool KeyboardPageMain_SyncMousePreview(HWND page, float& progress);
void KeyboardSubpages_MousePreviewFrame(HWND page, bool visible, float progress, bool moving);
#endif
bool KeyboardPageMain_UsesHitModel(HWND page);
bool KeyboardPageMain_FindModelKey(HWND page, POINT screen, int snapPx, bool paletteDrop,
    uint16_t& hid, RECT& screenBounds);
bool KeyboardPageMain_GetModelKeyBounds(HWND page, uint16_t hid, RECT& screenBounds);

static constexpr UINT WM_APP_KEYBOARD_LAYOUT_CHANGED = WM_APP + 260;
static constexpr UINT WM_APP_CONFIG_TELEMETRY_REFRESH = WM_APP + 261;
static constexpr UINT WM_APP_TESTER_LIVE_REFRESH = WM_APP + 262;
static constexpr UINT WM_APP_KEYBOARD_GLOBAL_PROFILE_DIRTY = WM_APP + 122;
static constexpr WPARAM TESTER_REFRESH_DIAGNOSTICS = 1u << 8;

// Subpage window procedures (implemented in keyboard_subpages.cpp)
LRESULT CALLBACK KeyboardSubpages_ConfigPageProc(HWND hWnd, UINT msg, WPARAM wParam, LPARAM lParam);
LRESULT CALLBACK KeyboardSubpages_LayoutPageProc(HWND hWnd, UINT msg, WPARAM wParam, LPARAM lParam);
LRESULT CALLBACK KeyboardSubpages_TesterPageProc(HWND hWnd, UINT msg, WPARAM wParam, LPARAM lParam);
LRESULT CALLBACK KeyboardSubpages_GlobalSettingsPageProc(HWND hWnd, UINT msg, WPARAM wParam, LPARAM lParam);
LRESULT CALLBACK KeyboardSubpages_InputOverlayPageProc(HWND hWnd, UINT msg, WPARAM wParam, LPARAM lParam);
LRESULT CALLBACK KeyboardSubpages_MouseSettingsPageProc(HWND hWnd, UINT msg, WPARAM wParam, LPARAM lParam);

struct BindingDragTarget
{
    uint16_t hid = 0;
    RECT key{}, icon{};
    bool copy = false, append = false;

    bool Update(HWND page, uint16_t sourceHid, uint16_t targetHid,
        const RECT& keyBounds, int pad, BindAction action, bool copyHeld, bool appendHeld);
};

struct HallJoyRemapDragPose;
enum class BindingLandingOwner;

struct BindingLanding
{
    uint16_t hid = 0;
    int pad = 0;
    BindAction action{};
    std::uint64_t revision = 0;

    bool Start(BindingLandingOwner owner, HWND page, uint16_t target, int padIndex, BindAction binding,
        const HallJoyRemapDragPose& current, int surfaceSize);
    bool Advance(HWND page, int surfaceSize, float elapsed, HallJoyRemapDragPose& pose) const;
    void Finish(BindingLandingOwner owner);
};
