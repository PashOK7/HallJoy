#pragma once
#include <stdint.h>
#include <windows.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct HallJoyTesterLayout {
    RECT analog, pads[4], midi;
    int32_t content_height;
} HallJoyTesterLayout;

typedef struct HallJoyTesterCard {
    int32_t x, text_y[5];
    RECT bars[6];
} HallJoyTesterCard;

typedef struct HallJoyHeldNote {
    uint16_t address;
    uint8_t velocity, pressure, velocity_fill, pressure_fill, sent;
} HallJoyHeldNote;
typedef struct HallJoyHeldNotes {
    HallJoyHeldNote rows[8];
    uint32_t count;
} HallJoyHeldNotes;
typedef struct HallJoyNoteRow {
    RECT label, velocity, pressure, values;
} HallJoyNoteRow;
typedef struct HallJoyMidiCard {
    RECT lines[9];
    HallJoyNoteRow rows[8];
    RECT footer;
    int32_t height;
} HallJoyMidiCard;

void halljoy_tester_xusb_names_v1(uint16_t buttons, wchar_t* text64);
HallJoyHeldNotes halljoy_tester_notes_v1(const void* generated, const void* sent, uint32_t active);
HallJoyMidiCard halljoy_tester_midi_v1(const RECT* card, uint32_t dpi, uint32_t active);

HallJoyTesterLayout halljoy_tester_layout_v1(int32_t width, int32_t height,
    uint32_t dpi, int32_t pad_count, int32_t toolbar, int32_t analog_height, int32_t midi_height);
HallJoyTesterCard halljoy_tester_card_v1(const RECT* card, uint32_t dpi);
RECT halljoy_tester_axis_fill_v1(const RECT* bar, int16_t value);
RECT halljoy_tester_trigger_fill_v1(const RECT* bar, uint8_t value);

#ifdef __cplusplus
}
#endif
