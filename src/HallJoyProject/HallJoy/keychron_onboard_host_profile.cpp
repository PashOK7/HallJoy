#include "keychron_onboard_host_profile.h"
#include "backend_curve.h"
#include "profile_runtime_gate.h"
#include "settings.h"
#include <cmath>

namespace halljoy::k4_onboard {
static bool SameCurve(const hjo_curve& a,const hjo_curve& b) {
    uint8_t first[HJO_CURVE_BYTES],second[HJO_CURVE_BYTES];
    hjo_encode_curve(first,&a);hjo_encode_curve(second,&b);return memcmp(first,second,sizeof(first))==0;
}
ProfileResult CaptureProfile(hjo_profile& destination) {
    halljoy::profile_runtime::ReadLease lease;
    if (!lease) return ProfileResult::Busy;
    if (Settings_GetVirtualGamepadCount()!=1) return ProfileResult::MultiplePads;
    if (Settings_GetMouseToStickEnabled()) return ProfileResult::Mouse;
    BindingsSnapshot bindings;
    Bindings_Capture(bindings);
    hjo_profile next{};
    next.mapping.flags = (Settings_GetSnappyJoystick()?HJO_SNAP:0) |
        (Settings_GetLastKeyPriority()?HJO_LKP:0) |
        (Settings_GetBlockBoundKeys()?HJO_SUPPRESS:0) |
        // Honoured only by firmware advertising HJO_CAP_KEEP_ALT_TAB; the
        // session strips it for older firmware, which would reject the profile.
        (Settings_GetBlockBoundKeys() && Settings_GetBlockKeysAllowAltTab()?HJO_KEEP_ALT_TAB:0);
    next.mapping.sensitivity=Settings_GetLastKeyPrioritySensitivity();
    // Every key of a stick direction (up to HJO_AXIS_KEYS) maps to its firmware
    // slot. Empty entries are HJO_UNBOUND; the firmware combines them as the most
    // pressed key, exactly like the host builder.
    for (unsigned a=0;a<4;++a) {
        const auto& axis = bindings.axes[0][a];
        if (axis.HasCompoundGroup()) return ProfileResult::CompoundStickKeys;
        for (unsigned side=0;side<2;++side) {
            const auto& keys = side==0 ? axis.minusHids : axis.plusHids;
            for (unsigned k=0;k<HJO_AXIS_KEYS;++k) {
                const int slot=SlotForHid(keys[k]);
                if (slot<0) return ProfileResult::UnknownKey;
                next.mapping.axes[a][side][k]=static_cast<uint8_t>(slot);
            }
        }
    }
    for (unsigned t=0;t<2;++t) {
        const auto& keys = bindings.triggers[0][t];
        if (keys[1]) return ProfileResult::MultipleTriggerKeys;
        const int slot = SlotForHid(keys[0]);
        if (slot<0) return ProfileResult::UnknownKey;
        next.mapping.triggers[t]=static_cast<uint8_t>(slot);
    }
    for (unsigned b=0;b<15;++b) {
        for (unsigned hid=1;hid<halljoy::keycode::kCount;++hid) {
            if (!(bindings.buttons[0][b][hid/64] & (uint64_t{1}<<(hid%64)))) continue;
            const int slot=SlotForHid(static_cast<uint16_t>(hid));
            if (slot<0) return ProfileResult::UnknownKey;
            next.mapping.buttons[slot] |= static_cast<uint16_t>(1u<<b);
        }
    }
    for (unsigned i=0;i<HJO_SLOTS;++i) {
        BackendCurve_ExportPrepared(kSlotHid[i], next.curves[i]);
        next.mapping.button_threshold[i] = static_cast<uint16_t>(
            std::lround(BackendCurve_ButtonPressThresholdByHid(kSlotHid[i]) * 1000.0f));
        if (!hjo_curve_valid(&next.curves[i])) return ProfileResult::Invalid;
        for(unsigned action=0;action<25;++action) {
            bool bound=false;
            if(action<8)bound=hjo_axis_bound(next.mapping.axes[action/2][action%2],i)!=0;
            else if(action<10)bound=next.mapping.triggers[action-8]==i;
            else bound=(next.mapping.buttons[i]&(1u<<(action-10)))!=0;
            hjo_curve curve{};
            if(bound && BackendCurve_ExportBindingPrepared(kSlotHid[i],0,action,curve) &&
                !SameCurve(curve,next.curves[i]) &&
                !hjo_profile_add_binding_curve(&next,(uint8_t)i,(uint8_t)action,&curve))return ProfileResult::BindingCurveCapacity;
        }
    }
    if (!hjo_mapping_valid(&next.mapping)) return ProfileResult::Invalid;
    destination=next;
    return ProfileResult::Ready;
}
}
