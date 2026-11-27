// SPDX-License-Identifier: AGPL-3.0-only OR GPL-2.0-or-later
// Copyright (c) 2026 PashOK7
// Shared firmware interface; see firmware/keychron_k4_he/LICENSING.md.
// Explicit little-endian wire profile; no compiler structure packing on USB.
//
// HJP1 (5044 bytes, firmware r1..r8): one key per stick direction, CRC at 5040.
// HJP2 (5100 bytes, firmware r9+): up to HJO_AXIS_KEYS keys per direction.
//   Identical to HJP1 up to 5039 (curves unchanged). Entry 0 of each direction
//   stays at 12..19, as in HJP1. Extra keys 1..7 of the 8 directions occupy
//   5040..5095 (56 bytes), and the CRC32 moves to 5096..5099.
// HJP3 (5328 bytes): HJP2 payload + 114 LE uint16 post-curve thresholds
//   in thousandths at 5096..5323; CRC32 at 5324..5327. Legacy profiles mean10%.
#pragma once
#include "keychron_hj_protocol.h"
#include "keychron_onboard_curve.h"

#define HJO_PROFILE_BYTES 5044u          // HJP1
#define HJO_PROFILE_BYTES_V2 5100u       // HJP2
#define HJO_PROFILE_BYTES_V3 5328u       // HJP3: 114 uint16 thresholds at 5096, CRC at 5324
#define HJO_BUTTON_THRESHOLD_OFFSET 5096u
// A bounded byte budget, not a limit on UI action count. Full floats retained.
#define HJO_BINDING_CURVE_BYTES 3072u
#define HJO_BINDING_CURVE_OFFSET 5324u
#define HJO_PROFILE_BYTES_V4 (HJO_PROFILE_BYTES_V3 + HJO_BINDING_CURVE_BYTES)
#define HJO_PROFILE_BYTES_MAX HJO_PROFILE_BYTES_V4
#define HJO_CURVE_OFFSET 252u
#define HJO_CURVE_BYTES 42u
#define HJO_AXIS_EXTRA_OFFSET 5040u      // HJP2 extra keys, 7 bytes per direction
#define HJO_AXIS_EXTRA_PER_SIDE 7u       // keys 1..7 of an 8-key direction

typedef struct hjo_profile {
    hjo_mapping mapping;
    hjo_curve curves[HJO_SLOTS];
    uint8_t binding_curves[HJO_BINDING_CURVE_BYTES];
} hjo_profile;

static inline float hjo_get_float(const uint8_t *p) {
    const uint32_t bits = hjk4_u32(p);
    float value;
    memcpy(&value, &bits, sizeof(value));
    return value;
}
static inline void hjo_put_float(uint8_t *p, float value) {
    uint32_t bits;
    memcpy(&bits, &value, sizeof(bits));
    hjk4_put32(p, bits);
}
static inline void hjo_decode_curve(hjo_curve *c, const uint8_t *p) {
    for (unsigned i = 0; i < 4; ++i) {
        c->x[i] = hjo_get_float(p + 4*i);
        c->y[i] = hjo_get_float(p + 16 + 4*i);
    }
    c->weight[0] = hjo_get_float(p + 32);
    c->weight[1] = hjo_get_float(p + 36);
    c->linear = p[40]; c->invert = p[41];
}

// HJP4 extension: uint16 dictionary count, uint16 assignment count; dictionary
// of42-byte curves, then sorted(slot:uint8,BindAction:uint8,index:uint8) records.
// Deduplication preserves exact floats. No allocation or stored-settings writes.
static inline void hjo_encode_curve(uint8_t *out,const hjo_curve *c) {
    for(unsigned j=0;j<4;++j){hjo_put_float(out+4*j,c->x[j]);hjo_put_float(out+16+4*j,c->y[j]);}
    hjo_put_float(out+32,c->weight[0]);hjo_put_float(out+36,c->weight[1]);
    out[40]=c->linear;out[41]=c->invert;
}
static inline int hjo_binding_curves_valid(const uint8_t *data) {
    const unsigned curves=hjk4_u16(data),entries=hjk4_u16(data+2);
    if(curves>255 || 4u+curves*HJO_CURVE_BYTES+entries*3u>HJO_BINDING_CURVE_BYTES)return 0;
    for(unsigned i=0;i<curves;++i){hjo_curve c;hjo_decode_curve(&c,data+4+i*HJO_CURVE_BYTES);if(!hjo_curve_valid(&c))return 0;}
    const uint8_t *records=data+4+curves*HJO_CURVE_BYTES;
    unsigned previous=0;
    for(unsigned i=0;i<entries;++i) {
        const uint8_t *r=records+3*i;const unsigned key=r[0]*25u+r[1];
        if(r[0]>=HJO_SLOTS || r[1]>=25 || r[2]>=curves || (i && key<=previous))return 0;
        previous=key;
    }
    return 1;
}
static inline int hjo_profile_has_binding_curves(const hjo_profile *p) {return hjk4_u16(p->binding_curves+2)!=0;}
static inline int hjo_profile_add_binding_curve(hjo_profile *p,uint8_t slot,uint8_t action,const hjo_curve *curve) {
    uint8_t *data=p->binding_curves;unsigned curves=hjk4_u16(data),entries=hjk4_u16(data+2);
    if(slot>=HJO_SLOTS || action>=25 || !hjo_curve_valid(curve) || !hjo_binding_curves_valid(data))return 0;
    uint8_t encoded[HJO_CURVE_BYTES];hjo_encode_curve(encoded,curve);
    unsigned index=0;for(;index<curves;++index)if(!memcmp(data+4+index*HJO_CURVE_BYTES,encoded,HJO_CURVE_BYTES))break;
    const unsigned added=index==curves?HJO_CURVE_BYTES:0;
    if(curves+(added?1u:0u)>255 || 4u+curves*HJO_CURVE_BYTES+entries*3u+added+3u>HJO_BINDING_CURVE_BYTES)return 0;
    uint8_t *records=data+4+curves*HJO_CURVE_BYTES;
    unsigned position=0,key=slot*25u+action;
    for(;position<entries;++position) {
        const unsigned other=records[3*position]*25u+records[3*position+1];
        if(other==key)return 0;
        if(other>key)break;
    }
    if(added) {
        memmove(records+HJO_CURVE_BYTES,records,entries*3u);memcpy(records,encoded,HJO_CURVE_BYTES);
        ++curves;records+=HJO_CURVE_BYTES;
    }
    memmove(records+3*(position+1),records+3*position,(entries-position)*3u);
    records[3*position]=slot;records[3*position+1]=action;records[3*position+2]=(uint8_t)index;
    hjk4_put16(data,(uint16_t)curves);hjk4_put16(data+2,(uint16_t)(entries+1));return 1;
}
static inline int hjo_profile_binding_curve(const hjo_profile *p,unsigned slot,unsigned action,hjo_curve *out) {
    if(!p || !out || slot>=HJO_SLOTS || action>=25)return 0;
    const uint8_t *data=p->binding_curves;const unsigned curves=hjk4_u16(data),entries=hjk4_u16(data+2);
    const uint8_t *records=data+4+curves*HJO_CURVE_BYTES;unsigned lo=0,hi=entries,key=slot*25u+action;
    while(lo<hi){unsigned mid=(lo+hi)/2,other=records[mid*3]*25u+records[mid*3+1];if(other<key)lo=mid+1;else hi=mid;}
    if(lo==entries || records[3*lo]*25u+records[3*lo+1]!=key)return 0;
    hjo_decode_curve(out,data+4+records[3*lo+2]*HJO_CURVE_BYTES);return 1;
}
typedef struct hjo_profile_action_input {
    const hjo_profile *profile;const float *raw,*filtered;
} hjo_profile_action_input;
static inline float hjo_profile_read_action(const void *context,unsigned slot,unsigned action) {
    const hjo_profile_action_input *input=(const hjo_profile_action_input*)context;hjo_curve curve;
    if(slot>=HJO_SLOTS)return 0;
    return hjo_profile_binding_curve(input->profile,slot,action,&curve)?hjo_curve_apply(&curve,input->raw[slot]):input->filtered[slot];
}

// Direction index: 4 axes x 2 sides, minus side first (matches mapping.axes).
static inline unsigned hjo_direction(unsigned axis, unsigned side) { return axis * 2u + side; }
// Entry 0 of every direction: the HJP1 location, unchanged in HJP2.
static inline unsigned hjo_axis_first_offset(unsigned axis, unsigned side) {
    return 12u + hjo_direction(axis, side);
}
// Extra key k (1..7) of a direction: HJP2 extension block.
static inline unsigned hjo_axis_extra_offset(unsigned axis, unsigned side, unsigned k) {
    return HJO_AXIS_EXTRA_OFFSET + hjo_direction(axis, side) * HJO_AXIS_EXTRA_PER_SIDE + (k - 1u);
}

// Profile size announced by the magic at p[0..3], or 0 when neither format matches.
static inline unsigned hjo_profile_size_from_magic(const uint8_t *p) {
    if (!memcmp(p, "HJP1", 4)) return HJO_PROFILE_BYTES;
    if (!memcmp(p, "HJP2", 4)) return HJO_PROFILE_BYTES_V2;
    if (!memcmp(p, "HJP3", 4)) return HJO_PROFILE_BYTES_V3;
    if (!memcmp(p, "HJP4", 4)) return HJO_PROFILE_BYTES_V4;
    return 0;
}

// First wire entry that names a key position the keyboard does not have, from
// the bound entries only (unused entries are HJO_UNBOUND, and the CRC bytes
// after the profile are never read). kind: 0 stick direction, 1 trigger, 2 extra
// stick key, 3 button key. Returns 0 when every bound entry is physical.
static inline int hjo_profile_first_unphysical(const uint8_t *p, size_t size,
        int (*physical)(unsigned slot), uint8_t *slot, uint8_t *kind) {
    for (unsigned i = 12; i < 22; ++i)
        if (p[i] != HJO_UNBOUND && !physical(p[i])) { *slot = p[i]; *kind = i < 20 ? 0 : 1; return 1; }
    if (size >= HJO_PROFILE_BYTES_V2) {
        for (unsigned i = 0; i < 4u * 2u * HJO_AXIS_EXTRA_PER_SIDE; ++i) {
            const uint8_t key = p[HJO_AXIS_EXTRA_OFFSET + i];
            if (key != HJO_UNBOUND && !physical(key)) { *slot = key; *kind = 2; return 1; }
        }
    }
    for (unsigned i = 0; i < HJO_SLOTS; ++i)
        if (hjk4_u16(p + 24 + 2*i) && !physical(i)) { *slot = (uint8_t)i; *kind = 3; return 1; }
    return 0;
}

// Whether a mapping needs the HJP2 format (any direction with a second key).
static inline int hjo_mapping_needs_v2(const hjo_mapping *p) {
    for (unsigned i = 0; i < 4; ++i)
        for (unsigned j = 0; j < 2; ++j)
            for (unsigned k = 1; k < HJO_AXIS_KEYS; ++k)
                if (p->axes[i][j][k] != HJO_UNBOUND) return 1;
    return 0;
}

// Only bound digital actions require HJP3; unused thresholds do not require a firmware update.
static inline int hjo_mapping_needs_v3(const hjo_mapping *p) {
    for (unsigned i=0;i<HJO_SLOTS;++i)
        if (p->buttons[i] && p->button_threshold[i] && p->button_threshold[i] != 100u) return 1;
    return 0;
}

// Full validation precedes any publication into destination. Caller owns its
// task/lock and can decode into the active object after validation completes.
static inline int hjo_profile_decode(hjo_profile *dst, const uint8_t *p, size_t size) {
    if (!dst || !p || size<6) return 0;
    const unsigned expected = hjo_profile_size_from_magic(p);
    if (!expected || size != expected || hjk4_u16(p+4) != expected || p[7] || p[22] || p[23]) return 0;
    const unsigned crc_at = expected - 4u;
    if (hjk4_u32(p+crc_at) != hjk4_crc32(p, crc_at)) return 0;
    hjo_mapping mapping;
    memset(&mapping, 0, sizeof(mapping));
    mapping.flags = p[6]; mapping.sensitivity = hjo_get_float(p+8);
    for (unsigned i = 0; i < 4; ++i)
        for (unsigned j = 0; j < 2; ++j)
            for (unsigned k = 0; k < HJO_AXIS_KEYS; ++k)
                mapping.axes[i][j][k] = HJO_UNBOUND;
    for (unsigned i = 0; i < 4; ++i)
        for (unsigned j = 0; j < 2; ++j) {
            mapping.axes[i][j][0] = p[hjo_axis_first_offset(i, j)];
            if (expected >= HJO_PROFILE_BYTES_V2)
                for (unsigned k = 1; k < HJO_AXIS_KEYS; ++k)
                    mapping.axes[i][j][k] = p[hjo_axis_extra_offset(i, j, k)];
        }
    memcpy(mapping.triggers, p+20, 2);
    for (unsigned i=0;i<HJO_SLOTS;++i) mapping.buttons[i]=hjk4_u16(p+24+2*i);
    if (expected >= HJO_PROFILE_BYTES_V3)
        for (unsigned i=0;i<HJO_SLOTS;++i) {
            mapping.button_threshold[i]=hjk4_u16(p+HJO_BUTTON_THRESHOLD_OFFSET+2*i);
            if (!mapping.button_threshold[i]) return 0;
        }
    if (!hjo_mapping_valid(&mapping)) return 0;
    for (unsigned i=0;i<HJO_SLOTS;++i) {
        hjo_curve c;
        hjo_decode_curve(&c,p+HJO_CURVE_OFFSET+i*HJO_CURVE_BYTES);
        if (!hjo_curve_valid(&c)) return 0;
    }
    if(expected==HJO_PROFILE_BYTES_V4 && !hjo_binding_curves_valid(p+HJO_BINDING_CURVE_OFFSET))return 0;
    dst->mapping=mapping;
    memset(dst->binding_curves,0,HJO_BINDING_CURVE_BYTES);
    if(expected==HJO_PROFILE_BYTES_V4)memcpy(dst->binding_curves,p+HJO_BINDING_CURVE_OFFSET,HJO_BINDING_CURVE_BYTES);
    for (unsigned i=0;i<HJO_SLOTS;++i)
        hjo_decode_curve(&dst->curves[i],p+HJO_CURVE_OFFSET+i*HJO_CURVE_BYTES);
    return 1;
}

// Encodes HJP2 when a direction holds more than one key, HJP1 otherwise, so a
// single-key profile stays acceptable to firmware that predates r9.
// dst must hold HJO_PROFILE_BYTES_MAX bytes. Returns the written size or 0.
static inline unsigned hjo_profile_encode(uint8_t *dst, size_t size, const hjo_profile *p) {
    if (!dst || !p || !hjo_mapping_valid(&p->mapping)) return 0;
    for (unsigned i=0;i<HJO_SLOTS;++i) if (!hjo_curve_valid(&p->curves[i])) return 0;
    if(!hjo_binding_curves_valid(p->binding_curves))return 0;
    const unsigned out_size = hjo_profile_has_binding_curves(p)?HJO_PROFILE_BYTES_V4:
        (hjo_mapping_needs_v3(&p->mapping) ? HJO_PROFILE_BYTES_V3 :
        (hjo_mapping_needs_v2(&p->mapping) ? HJO_PROFILE_BYTES_V2 : HJO_PROFILE_BYTES));
    if (size < out_size) return 0;
    memset(dst,0,out_size);
    memcpy(dst,out_size == HJO_PROFILE_BYTES_V4 ? "HJP4" : (out_size == HJO_PROFILE_BYTES_V3 ? "HJP3" : (out_size == HJO_PROFILE_BYTES_V2 ? "HJP2" : "HJP1")),4);
    hjk4_put16(dst+4,(uint16_t)out_size);
    dst[6]=p->mapping.flags; hjo_put_float(dst+8,p->mapping.sensitivity);
    for (unsigned i = 0; i < 4; ++i)
        for (unsigned j = 0; j < 2; ++j) {
            dst[hjo_axis_first_offset(i, j)] = p->mapping.axes[i][j][0];
            if (out_size >= HJO_PROFILE_BYTES_V2)
                for (unsigned k = 1; k < HJO_AXIS_KEYS; ++k)
                    dst[hjo_axis_extra_offset(i, j, k)] = p->mapping.axes[i][j][k];
        }
    memcpy(dst+20,p->mapping.triggers,2);
    for (unsigned i=0;i<HJO_SLOTS;++i) {
        hjk4_put16(dst+24+2*i,p->mapping.buttons[i]);
        uint8_t *out=dst+HJO_CURVE_OFFSET+i*HJO_CURVE_BYTES;
        const hjo_curve *c=&p->curves[i];
        for (unsigned j=0;j<4;++j) {
            hjo_put_float(out+4*j,c->x[j]); hjo_put_float(out+16+4*j,c->y[j]);
        }
        hjo_put_float(out+32,c->weight[0]); hjo_put_float(out+36,c->weight[1]);
        out[40]=c->linear; out[41]=c->invert;
    }
    if (out_size >= HJO_PROFILE_BYTES_V3)
        for (unsigned i=0;i<HJO_SLOTS;++i)
            hjk4_put16(dst+HJO_BUTTON_THRESHOLD_OFFSET+2*i,
                p->mapping.button_threshold[i] ? p->mapping.button_threshold[i] : 100u);
    if(out_size==HJO_PROFILE_BYTES_V4)memcpy(dst+HJO_BINDING_CURVE_OFFSET,p->binding_curves,HJO_BINDING_CURVE_BYTES);
    hjk4_put32(dst+out_size-4,hjk4_crc32(dst,out_size-4));
    return out_size;
}
