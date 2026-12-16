#pragma once
#include "halljoy_curve_graph.h"

#ifdef __cplusplus
extern "C" {
#endif

enum {
    HallJoyCurvePresetRowNone, HallJoyCurvePresetRowPreset, HallJoyCurvePresetRowCreate
};
enum {
    HallJoyCurvePresetReadMissing, HallJoyCurvePresetReadUnchanged, HallJoyCurvePresetReadLoaded
};

typedef struct HallJoyCurvePresetStamp {
    uint64_t modified, bytes;
} HallJoyCurvePresetStamp;

typedef struct HallJoyCurvePresetEntry {
    HallJoyCurvePresetStamp stamp;
    HallJoyCurveGraphDefinition curve;
} HallJoyCurvePresetEntry;

typedef struct HallJoyCurvePresetDecision {
    int32_t row;
    uint32_t dirty;
} HallJoyCurvePresetDecision;

typedef uint32_t (*HallJoyCurvePresetRead)(uint32_t row, const HallJoyCurvePresetStamp* previous,
    HallJoyCurvePresetEntry* output);

void halljoy_curve_preset_catalog_reset(void);
uint32_t halljoy_curve_preset_row_kind(int32_t row, uint32_t count);
// INT32_MIN auto-matches the first preset. Other values keep the selected row when editing.
HallJoyCurvePresetDecision halljoy_curve_preset_resolve(const HallJoyCurveGraphDefinition* current,
    int32_t row, uint32_t count, HallJoyCurvePresetRead read_entry);
uint32_t halljoy_curve_preset_delete_confirmed(uint32_t shift, uint32_t same_preset,
    uint32_t elapsed_ms, uint32_t timeout_ms);

#ifdef __cplusplus
}
#endif
