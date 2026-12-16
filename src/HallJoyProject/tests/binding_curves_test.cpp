#include "key_settings.h"
#include "settings.h"
#include "backend_curve.h"
#include "profile_runtime_gate.h"
#include "keychron_onboard_session.h"
#include "keychron_onboard_host_profile.h"
#include "configured_xusb_builder.h"
#include <cassert>
#include <cstring>
#include <iostream>
using namespace halljoy;
KeyDeadzone Linear(float cap=1) {
    KeyDeadzone k{};k.useUnique=true;k.low=0;k.high=1;k.antiDeadzone=0;k.outputCap=cap;
    k.cp1_x=.3f;k.cp2_x=.7f;k.cp1_y=.3f*cap;k.cp2_y=.7f*cap;k.curveMode=1;return k;
}
int main() {
    hjo_session progress{};assert(hjo_open(&progress,0));
    const auto token=progress.generation;
    assert(!hjo_prepare_progress(&progress,token+1,100));
    for(unsigned now=1000;now<=9000;now+=1000)assert(hjo_prepare_progress(&progress,token,now));
    hjo_tick(&progress,9000+HJO_ARM_LEASE_MS);assert(progress.phase==HJO_OFF);
    assert(!hjo_prepare_progress(&progress,token,15000));

    Settings_SetVirtualGamepadCount(1);Settings_SetMouseToStickEnabled(false);
    Settings_SetSnappyJoystick(false);Settings_SetLastKeyPriority(false);Settings_SetButtonPressThreshold(.5f);
    KeySettings_ClearAll();
    Settings_SetInputDeadzoneLow(0.0f);
    Settings_SetInputDeadzoneHigh(1.0f);
    Settings_SetInputInvert(false);
    Settings_SetInputEndpoints(.012f, 1.0f);
    for (unsigned mode : {0u, 1u}) {
        Settings_SetInputCurveMode(mode);
        assert(BackendCurve_ApplyByHid(4, 0.0f) == 0.0f);
        assert(BackendCurve_ApplyByHid(4, .005f) > 0.0f);
    }
    Settings_SetInputEndpoints(0.0f, 1.0f);
    auto shared=Linear();shared.separateBindingCurves=true;KeySettings_Set(4,shared);
    auto anti=Linear();anti.antiDeadzone=.012f;anti.cp1_x=0.0f;anti.cp1_y=.012f;
    KeySettings_SetBindingCurve(4,0,8,anti);
    float neutral=1.0f, active=0.0f;
    assert(BackendCurve_ApplyBindingPair(4,0,8,0.0f,.008f,&neutral,&active));
    assert(neutral==0.0f && active>.012f);
    hjo_curve antiPrepared{};
    assert(BackendCurve_ExportBindingPrepared(4,0,8,antiPrepared));
    assert(hjo_curve_apply(&antiPrepared,0.0f)==0.0f);
    anti.invert=true;
    KeySettings_SetBindingCurve(4,0,8,anti);
    assert(BackendCurve_ApplyForBinding(4,0,8,0.0f)==1.0f);
    assert(BackendCurve_ApplyForBinding(4,0,8,1.0f)==0.0f);
    auto axis=Linear(.5f),trigger=Linear(.8f),button=Linear();button.low=.8f;button.cp1_x=.86f;button.cp2_x=.94f;
    KeySettings_SetBindingCurve(4,0,1,axis);KeySettings_SetBindingCurve(4,0,8,trigger);
    KeySettings_SetBindingCurve(4,0,10,button);KeySettings_SetBindingCurve(4,1,10,Linear(.2f));
    assert(BackendCurve_ApplyForBinding(4,0,1,.5f)==.25f);
    assert(BackendCurve_ApplyForBinding(4,0,10,.5f)==0);
    assert(BackendCurve_ApplyForBinding(4,1,10,.5f)==.1f);
    assert(BackendCurve_ApplyForBinding(4,0,11,.5f)==.5f); // absent record inherits key curve
    KeyDeadzone untouched=Linear(.7f);
    assert(!KeySettings_GetBindingCurve(4,4,10,untouched) && untouched.outputCap==.7f);
    // Cache-slot collisions are eviction, never an output or configuration limit.
    auto colliding=shared;KeySettings_Set(9,colliding);KeySettings_SetBindingCurve(9,0,12,Linear(.2f));
    assert(KeySettings_BindingCurveId(4,0,0)%512==KeySettings_BindingCurveId(9,0,12)%512);
    KeySettings_SetBindingCurve(4,0,0,Linear(.4f));
    for(unsigned repeat=0;repeat<4;++repeat) {
        assert(BackendCurve_ApplyForBinding(4,0,0,.5f)==.2f);
        assert(BackendCurve_ApplyForBinding(9,0,12,.5f)==.1f);
    }
    KeySettings_Set(9,KeyDeadzone{});
    auto snapshot=KeySettings_CaptureBindingCurves();
    KeySettings_SetBindingCurve(4,1,10,Linear(.4f));
    KeyDeadzone previous{};assert(KeySettings_FindBindingCurve(*snapshot,4,1,10,previous) && previous.outputCap==.2f);
    std::vector<std::pair<uint16_t,KeyDeadzone>> keyValues;KeySettings_Enumerate(keyValues);
    auto preparedKeys=KeySettings_Prepare(keyValues);preparedKeys.bindings=KeySettings_CaptureBindingCurves();
    for(float changed:{.6f,.8f}) {
        KeySettings_SetBindingCurve(4,1,10,Linear(changed));
        {profile_runtime::CommitLease commit;assert(commit);KeySettings_ApplyPrepared(preparedKeys);}
        assert(KeySettings_GetBindingCurve(4,1,10,previous) && previous.outputCap==.4f);
    }
    KeySettings_CompactBindingPads(0);
    assert(KeySettings_GetBindingCurve(4,0,10,previous) && previous.outputCap==.4f);
    KeySettings_SetBindingCurve(4,0,1,axis);KeySettings_SetBindingCurve(4,0,8,trigger);KeySettings_SetBindingCurve(4,0,10,button);
    BindingsSnapshot binds{};binds.axes[0][0]=AxisBinding::Single(0,4);binds.triggers[0][0]={4};binds.buttons[0][0][0]=uint64_t{1}<<4;Bindings_Apply(binds);
    k4_onboard::ProfileResult result;
    hjo_profile firmware{};result=k4_onboard::CaptureProfile(firmware);assert(result==k4_onboard::ProfileResult::Ready);
    assert(hjo_profile_has_binding_curves(&firmware));
    uint8_t wire[HJO_PROFILE_BYTES_MAX]{};
    const auto size=hjo_profile_encode(wire,sizeof(wire),&firmware);assert(size==HJO_PROFILE_BYTES_V4);
    hjo_profile decoded{};assert(hjo_profile_decode(&decoded,wire,size));
    configured_xusb::PadConfiguration config{};config.axes[0]=binds.axes[0][0];config.triggers[0]={4};config.buttonMasks[0][0]=binds.buttons[0][0][0];
    configured_xusb::InputValues input{};input.buttonThresholds[4]=.5f;
    std::array<std::array<float,keycode::kCount>,25> rows{};
    for(unsigned action:{1u,8u,10u})input.actionFiltered[action]=rows[action].data();
    const auto slot=k4_onboard::SlotForHid(4);
    for(unsigned step=0;step<=1000;++step) {
        float raw[HJO_SLOTS]{},filtered[HJO_SLOTS]{};raw[slot]=step/1000.f;
        filtered[slot]=hjo_curve_apply(&decoded.curves[slot],raw[slot]);
        input.filtered[4]=filtered[slot];
        for(unsigned action:{1u,8u,10u})rows[action][4]=BackendCurve_ApplyForBinding(4,0,action,raw[slot]);
        configured_xusb::BuilderState hostState{};auto host=configured_xusb::BuildReport(config,input,hostState);
        hjo_mapper_state fwState{};hjo_pad pad{};hjo_profile_action_input ctx{&decoded,raw,filtered};
        hjo_map_actions(&decoded.mapping,filtered,&fwState,&pad,hjo_profile_read_action,&ctx);
        assert(pad.axes[0]==host.leftStickX && pad.triggers[0]==host.leftTrigger && pad.buttons==host.buttons);
        if(step==500){assert(host.leftStickX>8000 && host.leftStickX<8300 && !host.buttons && host.leftTrigger==102);}
        if(step==950)assert(host.buttons==1);
    }
    // Rational weights/inversion must match the production curve export, too.
    for(unsigned trial=0;trial<80;++trial) {
        auto smooth=Linear();smooth.curveMode=0;smooth.invert=(trial&1)!=0;
        smooth.cp1_y=(trial%11)/10.f;smooth.cp2_y=(trial%7)/6.f;
        smooth.cp1_w=(trial%5)/4.f;smooth.cp2_w=(trial%3)/2.f;
        KeySettings_SetBindingCurve(4,0,1,smooth);
        hjo_curve exported{};assert(BackendCurve_ExportBindingPrepared(4,0,1,exported) && hjo_curve_valid(&exported));
        for(unsigned x=0;x<=100;++x)assert(std::fabs(hjo_curve_apply(&exported,x/100.f)-BackendCurve_ApplyForBinding(4,0,1,x/100.f))<=1e-6f);
    }
    const auto before=decoded;
    for(unsigned kind=0;kind<5;++kind) {
        auto corrupt=std::array<uint8_t,HJO_PROFILE_BYTES_MAX>{};memcpy(corrupt.data(),wire,size);
        auto* ext=corrupt.data()+HJO_BINDING_CURVE_OFFSET;auto* records=ext+4+hjk4_u16(ext)*HJO_CURVE_BYTES;
        if(kind==0)records[2]=255;
        if(kind==1)records[0]=HJO_SLOTS;
        if(kind==2)records[1]=25;
        if(kind==3)hjk4_put16(ext,65535);
        if(kind==4)memcpy(records+3,records,3); // duplicate identity
        hjk4_put32(corrupt.data()+size-4,hjk4_crc32(corrupt.data(),size-4));
        assert(!hjo_profile_decode(&decoded,corrupt.data(),size));assert(!memcmp(&before,&decoded,sizeof(decoded)));
    }
    // Exact-float dedup gives many assignments one dictionary entry; exhaustion is atomic.
    hjo_profile compact=firmware;memset(compact.binding_curves,0,sizeof(compact.binding_curves));
    auto c=firmware.curves[slot];
    unsigned added=0;
    for(unsigned key=0;key<HJO_SLOTS;++key)for(unsigned action=0;action<25;++action) {
        auto saved=compact;
        if(!hjo_profile_add_binding_curve(&compact,(uint8_t)key,(uint8_t)action,&c)) {
            assert(!memcmp(&saved,&compact,sizeof(compact)));goto full;
        }
        ++added;
    }
full:
    assert(added>900 && hjk4_u16(compact.binding_curves)==1);
    shared.separateBindingCurves=false;KeySettings_Set(4,shared);
    assert(BackendCurve_ApplyForBinding(4,0,1,.5f)==.5f);
    Settings_SetButtonPressThreshold(.1f);
    assert(k4_onboard::CaptureProfile(firmware)==k4_onboard::ProfileResult::Ready && !hjo_profile_has_binding_curves(&firmware));
    assert(hjo_profile_encode(wire,sizeof(wire),&firmware)==HJO_PROFILE_BYTES);
    assert(hjo_profile_decode(&decoded,wire,HJO_PROFILE_BYTES) && !hjo_profile_has_binding_curves(&decoded));
    shared.separateBindingCurves=true;shared.useUnique=false;KeySettings_Set(4,shared);
    assert(BackendCurve_ApplyForBinding(4,0,1,.5f)==BackendCurve_ApplyByHid(4,.5f));
    std::cout<<"Binding curves PASS: stable identities, inheritance, snapshots, pad compaction,1001 host/firmware frames,8080 smooth/invert samples, HJP4 corruption/legacy/dedup/capacity atomicity\n";
}
