#pragma once
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif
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
