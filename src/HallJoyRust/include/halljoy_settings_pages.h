#pragma once
#include <cstdint>
#include "halljoy_mouse_speed.h"

// All coordinates are relative to the content origin, in physical pixels.
struct HallJoySettingsRect { int left, top, right, bottom; };
struct HallJoyGlobalMetrics {
    int width;
    unsigned dpi;
    int variants, split, title, join, communityHeight, statusHeight;
    int editor, folder, licenses, pause, state, hint, clear, loggingError, reset, resetHint;
    unsigned flags;
    int autoText, splitText, startText;
};
struct HallJoyGlobalPlan {
    HallJoySettingsRect community, join, layout, automatic, status, brand, model, variant;
    HallJoySettingsRect editor, folder, licenses, pause, state, hint, split, keys[3], clear[3];
    HallJoySettingsRect minimize, start, close, logging, error, language, reset, resetHint;
    int height, textWidth;
};
struct HallJoyPauseSettings { unsigned keys[3], split; };
struct HallJoyWheelSettings { bool visible; unsigned pressMs, step, decay; };
struct HallJoySettingsSection { int height, slide; };
struct HallJoyStickPlot { float cx, cy, radius, x, y; };
struct HallJoyMouseTarget { HallJoySettingsRect label, combo; int next; };
struct HallJoyMouseLimits { int minimum, maximum; };
static_assert(sizeof(HallJoyGlobalMetrics) == 88 && sizeof(HallJoyGlobalPlan) == 472);
static_assert(sizeof(HallJoyWheelSettings) == 16 && sizeof(HallJoyPauseSettings) == 16);
struct HallJoyPauseEdit { int capture, clear; bool split; };
struct HallJoyMouseAction {
    bool value, resetMotion, relayout, reveal, saveWindow, saveProfile, cancelCapture;
};
struct HallJoyMouseHeader { HallJoySettingsRect info, speed; int next; };
struct HallJoyMouseShortcutLayout {
    HallJoySettingsRect keep, text, label, set, clear, error;
    int next, inlineLabel;
};
static_assert(sizeof(HallJoyMouseAction) == 7 && sizeof(HallJoyMouseShortcutLayout) == 104);
extern "C" {
HallJoyMouseAction halljoy_mouse_action_v1(int control, bool current);
HallJoyMouseHeader halljoy_mouse_header_v1(unsigned dpi, int width, int info, int speed, int wrapped);
HallJoyMouseShortcutLayout halljoy_mouse_shortcut_layout_v1(unsigned dpi, int width,
    int keep, int label, int wrap, int set, int clear, int error);
HallJoyMouseShortcutLayout halljoy_midi_shortcut_layout_v1(unsigned dpi, int width,
    int keep, int label, int set, int clear, int error);
HallJoyPauseEdit halljoy_pause_edit_v1(int previous, int request, bool split);
void halljoy_global_layout_v1(const HallJoyGlobalMetrics&, HallJoyGlobalPlan&);
HallJoyPauseSettings halljoy_pause_settings_v1(const int (&keys)[3], int split, unsigned legacy);
HallJoyWheelSettings halljoy_wheel_settings_v1(int visible, int press, int step, int decay);
HallJoyStickPlot halljoy_mouse_plot_v1(unsigned dpi, int width, int height, float x, float y);
HallJoyMouseTarget halljoy_mouse_target_v1(unsigned dpi, int width, int label, int option);
float halljoy_settings_reveal_v1(float from, bool target, unsigned elapsed);
HallJoySettingsSection halljoy_section_v1(unsigned dpi, int full, float open);
HallJoyMouseLimits halljoy_mouse_limits_v1(int id);
void halljoy_mouse_restore_curve_v1(HallJoyMouseCurveV1&, int mode);
unsigned halljoy_settings_language_v1(unsigned current, unsigned requested);
bool halljoy_capture_allowed_v1(bool focused, bool typing, bool popup, bool samePage);
}
