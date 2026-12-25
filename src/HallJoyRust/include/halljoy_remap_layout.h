#pragma once
#include <stdbool.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

enum {
    HallJoyRemapNone,
    HallJoyRemapHelp,
    HallJoyRemapAddPad,
    HallJoyRemapAddMidi,
    HallJoyRemapBlockKeys,
    HallJoyRemapPadCard,
    HallJoyRemapPadTitle,
    HallJoyRemapPadPower,
    HallJoyRemapPadIcon,
    HallJoyRemapMidiCard,
    HallJoyRemapMidiTitle,
    HallJoyRemapMidiPower,
    HallJoyRemapMidiPreset,
    HallJoyRemapMidiSettings,
    HallJoyRemapMidiChannel,
    HallJoyRemapMidiOctave,
    HallJoyRemapMidiPort,
    HallJoyRemapMidiRefresh,
    HallJoyRemapMidiStatus,
    HallJoyRemapMidiPortLabel,
    HallJoyRemapMidiChannelLabel,
    HallJoyRemapMidiOctaveLabel,
    HallJoyRemapMidiFooter,
    HallJoyRemapMidiIcon,
};

typedef struct HallJoyRemapRect { int32_t left, top, right, bottom; } HallJoyRemapRect;
typedef struct HallJoyRemapHeader {
    HallJoyRemapRect help, add_pad, add_midi, block_keys;
    int32_t midi_title, midi_preset, midi_settings, midi_refresh, output_label, notes_label, range_label, pad_title;
} HallJoyRemapHeader;
typedef struct HallJoyRemapHeaderMeasurements {
    int32_t help_height, gamepad_button, midi_button, block_keys;
    int32_t midi_title, midi_preset, midi_settings, midi_refresh, output_label, notes_label, range_label, pad_title;
} HallJoyRemapHeaderMeasurements;
typedef struct HallJoyRemapMidiRows {
    HallJoyRemapRect title, power, preset, settings, port_label, port, refresh, channel_label, channel, octave_label, octave;
    int32_t header_rise, label_rise;
} HallJoyRemapMidiRows;
typedef struct HallJoyRemapHit { uint32_t item; int32_t index; } HallJoyRemapHit;
typedef struct HallJoyRemapLayout {
    uint32_t dpi;
    int32_t width, content_height, icon_size, pads, gamepad_icons, icons_per_pad, midi_icons;
    uint32_t midi_state;
    int32_t grid_x, icon_stride, pad_top, pad_stride, header, midi_top, midi_grid_y, midi_bottom;
    HallJoyRemapHeader text_rows;
    HallJoyRemapMidiRows midi_rows;
} HallJoyRemapLayout;

HallJoyRemapHeader halljoy_remap_header(uint32_t dpi, int32_t width, bool midi_available,
    const HallJoyRemapHeaderMeasurements* text);

// midi_state: unavailable (0), available (1), enabled (2).
HallJoyRemapLayout halljoy_remap_layout(uint32_t dpi, int32_t width, int32_t height,
    int32_t icon_size, int32_t pads, int32_t icons_per_pad, int32_t gamepad_icons,
    int32_t midi_icons, uint32_t midi_state, const HallJoyRemapHeader* text_rows);
HallJoyRemapRect halljoy_remap_rect(const HallJoyRemapLayout* layout, uint32_t item, int32_t index);
HallJoyRemapHit halljoy_remap_hit(const HallJoyRemapLayout* layout, int32_t x, int32_t y);

#ifdef __cplusplus
}
#endif
