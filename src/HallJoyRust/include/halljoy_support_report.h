#pragma once
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

enum HallJoySupportPlanInputV1 {
    HALLJOY_SUPPORT_CONTINUOUS = 1u << 0, HALLJOY_SUPPORT_INCIDENT = 1u << 1,
    HALLJOY_SUPPORT_PREVIOUS_CONTINUOUS = 1u << 2, HALLJOY_SUPPORT_PREVIOUS_INCIDENT = 1u << 3,
    HALLJOY_SUPPORT_REQUESTED = 1u << 4, HALLJOY_SUPPORT_FAILURE = 1u << 5
};
enum HallJoySupportPlanV1 {
    HALLJOY_SUPPORT_TRIGGER = 1u << 0, HALLJOY_SUPPORT_WRITE = 1u << 1,
    HALLJOY_SUPPORT_MIRROR = 1u << 2, HALLJOY_SUPPORT_PERIODIC = 1u << 3
};
uint32_t halljoy_support_plan_v1(uint32_t flags, uint32_t ticks);

typedef struct HallJoySupportHistoryV1 HallJoySupportHistoryV1;
HallJoySupportHistoryV1* halljoy_support_history_new_v1(void);
void halljoy_support_history_free_v1(HallJoySupportHistoryV1* history);
uint32_t halljoy_support_history_push_v1(HallJoySupportHistoryV1* history, const char* line);
uint32_t halljoy_support_history_emit_v1(const HallJoySupportHistoryV1* history, void* context,
    uint32_t (*write_line)(void*, const char*, size_t));

void halljoy_support_sanitize_name_v1(const uint16_t* name, size_t length, char* output, size_t capacity);
void halljoy_support_event_v1(const char* category, uint64_t value, uint64_t detail,
    uint32_t kind, char* output, size_t capacity);

#ifdef __cplusplus
}
#endif
