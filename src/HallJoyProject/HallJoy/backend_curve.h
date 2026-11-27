#pragma once

#include <cstdint>

void BackendCurve_BeginTick();
void BackendCurve_Invalidate();
uint64_t BackendCurve_GetGeneration();
float BackendCurve_ApplyByHid(uint16_t hid, float x01Raw);
float BackendCurve_ButtonPressThresholdByHid(uint16_t hid);

// Builds one immutable curve definition and applies it to both values. This is
// the only supported way for a route shadow to evaluate a divergent raw value:
// two separate settings reads could otherwise compare different user edits.
void BackendCurve_ApplyPairByHid(uint16_t hid,
    float qualifiedRaw, float shadowRaw,
    float* qualifiedFiltered, float* shadowFiltered);

// Exports the same normalized cached curve used by ApplyByHid.
// The caller must hold the profile read lease across the complete profile.
struct hjo_curve;
void BackendCurve_ExportPrepared(uint16_t hid, hjo_curve& out);

// Action identity uses BindAction0..24 and pad0..3. Returns false when shared.
bool BackendCurve_ApplyBindingPair(uint16_t hid,unsigned pad,unsigned action,
    float qualifiedRaw,float shadowRaw,float* qualified,float* shadow);
float BackendCurve_ApplyForBinding(uint16_t hid,unsigned pad,unsigned action,float raw);
bool BackendCurve_ExportBindingPrepared(uint16_t hid,unsigned pad,unsigned action,hjo_curve& out);
