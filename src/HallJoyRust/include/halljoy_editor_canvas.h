#pragma once
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif
typedef struct HallJoyEditorGeometry { int32_t rect[4], row, notch[2]; } HallJoyEditorGeometry;
typedef struct HallJoyEditorGuide { size_t axis; int32_t coord; } HallJoyEditorGuide;
enum { HallJoyEditorExact = 1, HallJoyEditorSnap = 2, HallJoyEditorBypass = 4 };
HallJoyEditorGeometry halljoy_editor_drag_v1(HallJoyEditorGeometry key, int32_t x, int32_t y,
    uint32_t edges, uint32_t flags, float scale, const HallJoyEditorGuide* guides, size_t count);
HallJoyEditorGeometry halljoy_editor_nudge_v1(HallJoyEditorGeometry key, int32_t rows,
    int32_t dx, int32_t dw, uint8_t exact);
typedef struct HallJoyEditorView { float scale, x, y; } HallJoyEditorView;
typedef struct HallJoyEditorGrid { int32_t major; float minor; } HallJoyEditorGrid;
HallJoyEditorView halljoy_editor_fit(float width, float height, float areaW, float areaH);
HallJoyEditorView halljoy_editor_zoom(HallJoyEditorView view, float x, float y, float factor);
HallJoyEditorGrid halljoy_editor_grid_style(float scale);
uint32_t halljoy_editor_grid(uint32_t* pixels, size_t count, int32_t width, int32_t height,
    HallJoyEditorView view, HallJoyEditorGrid grid);
#ifdef __cplusplus
}
#endif
