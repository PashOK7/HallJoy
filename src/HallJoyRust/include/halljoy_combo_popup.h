#pragma once
#include <windows.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

enum HallJoyComboRowFlags {
    HallJoyComboDelete = 1,
    HallJoyComboRename = 2,
    HallJoyComboConfirming = 4,
    HallJoyComboHasActions = 8
};

typedef struct HallJoyComboPopup {
    RECT client;
    int32_t count, rows, top, item_height;
    uint32_t control_dpi, popup_dpi;
} HallJoyComboPopup;

typedef struct HallJoyComboPopupRow {
    RECT bounds, text, edit, primary, secondary;
} HallJoyComboPopupRow;

typedef struct HallJoyComboScrollbar {
    RECT lane, track, thumb;
    int32_t travel;
} HallJoyComboScrollbar;

typedef struct HallJoyComboFaceGeometry {
    RECT arrow, arrow_inner, text, save, revert, save_draw, revert_draw;
    int32_t radius, chevron;
} HallJoyComboFaceGeometry;

typedef struct HallJoyComboScalarFrame {
    float value;
    uint32_t finished;
} HallJoyComboScalarFrame;

typedef struct HallJoyComboPopupFrame {
    int32_t y;
    uint32_t alpha;
    float position;
    uint32_t finished;
} HallJoyComboPopupFrame;

typedef struct HallJoyComboSelectionFrame {
    float old_y, new_y;
    uint32_t old_alpha, new_alpha, finished;
} HallJoyComboSelectionFrame;

void halljoy_combo_face_geometry_v1(const RECT* bounds, uint32_t dpi, uint32_t icon,
    float progress, HallJoyComboFaceGeometry* geometry);
void halljoy_combo_scalar_frame_v1(uint32_t start, uint32_t now, uint32_t duration,
    float from, float to, HallJoyComboScalarFrame* frame);
void halljoy_combo_selection_frame_v1(uint32_t start, uint32_t now, uint32_t duration,
    float distance, int32_t direction, HallJoyComboSelectionFrame* frame);

int32_t halljoy_combo_item_height_v1(int32_t anchor, int32_t configured, int32_t fallback);
int32_t halljoy_combo_visible_rows_v1(int32_t count, int32_t limit);
int32_t halljoy_combo_reveal_v1(int32_t top, int32_t index, int32_t rows, int32_t max_top);
int32_t halljoy_combo_move_hot_v1(int32_t hot, int32_t selected, int32_t count, int32_t delta);
int32_t halljoy_combo_wheel_v1(int32_t top, int32_t rows, int32_t max_top,
    int32_t delta, uint32_t lines, int32_t* remainder);
int32_t halljoy_combo_drag_v1(int32_t current, int32_t max_top,
    int32_t cursor_y, int32_t grab, int32_t track_top, int32_t travel);
int32_t halljoy_combo_row_at_v1(int32_t count, int32_t top, int32_t rows, int32_t item_height, int32_t y);

#ifdef __cplusplus
uint32_t halljoy_combo_row_colors_v1(uint32_t accent, uint32_t text, bool hot,
    bool selected, bool confirming, uint32_t* text_color);
enum class HallJoyComboIcon : uint32_t { Save = 1, Revert, Rename, Delete };
bool halljoy_combo_icon_draw_v1(HDC dc, const RECT* bounds, HallJoyComboIcon kind, uint32_t color);
bool halljoy_combo_face_draw_v1(HDC dc, const RECT* bounds, uint32_t dpi,
    const uint32_t* colors, bool hovered, bool arrow_hot, float progress);
uint32_t halljoy_combo_face_click_v1(int32_t* pending, int32_t hit, bool down, bool dropped);
void halljoy_combo_popup_frame_v1(uint32_t start, uint32_t now, uint32_t duration,
    int32_t start_y, int32_t target_y, float from_position, uint32_t from_alpha,
    bool closing, HallJoyComboPopupFrame* frame);
// primary is Delete or Confirm, secondary is Rename or Cancel.
bool halljoy_combo_popup_row_v1(const HallJoyComboPopup* popup,
    int32_t index, uint32_t flags, HallJoyComboPopupRow* row);
bool halljoy_combo_scrollbar_v1(const RECT* client, uint32_t dpi, int32_t count,
    int32_t rows, int32_t top, HallJoyComboScrollbar* scrollbar);
}
#endif
