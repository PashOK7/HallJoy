#include "button_threshold.h"
#include "backend_curve.h"
#include "settings.h"
#include "key_settings.h"
#include "configured_xusb_builder.h"
#include "keychron_onboard_profile.h"
#include <array>
#include <cassert>
#include <cmath>
#include <cstring>
#include <limits>
#include <iostream>
using namespace halljoy;
int main() {
    using namespace configured_xusb;
    Settings_SetButtonPressThreshold(.6f);
    assert(BackendCurve_ButtonPressThresholdByHid(4)==.6f);
    KeyDeadzone ks{};
    ks.useUniqueButtonThreshold=true; ks.buttonPressThreshold=.8f;
    KeySettings_Set(4,ks);
    assert(!KeySettings_Get(4).useUnique);
    assert(BackendCurve_ButtonPressThresholdByHid(4)==.8f);
    Settings_SetButtonPressThreshold(.4f);
    assert(BackendCurve_ButtonPressThresholdByHid(4)==.8f);
    assert(BackendCurve_ButtonPressThresholdByHid(5)==.4f);
    std::vector<std::pair<uint16_t,KeyDeadzone>> entries;
    KeySettings_Enumerate(entries);
    bool found=false; for(auto& e:entries) if(e.first==4) found=true;
    assert(found); // threshold-only overrides must be saved even with global curve
    ks.useUniqueButtonThreshold=false;KeySettings_Set(4,ks);
    assert(BackendCurve_ButtonPressThresholdByHid(4)==.4f);
    Settings_SetButtonPressThreshold(std::numeric_limits<float>::quiet_NaN());
    assert(Settings_GetButtonPressThreshold()==.1f);
    Settings_SetButtonPressThreshold(0);assert(Settings_GetButtonPressThreshold()==.001f);
    Settings_SetButtonPressThreshold(9);assert(Settings_GetButtonPressThreshold()==1);
    assert(!buttons::Pressed(std::numeric_limits<float>::infinity(),.1f));

    PadConfiguration config{};
    config.axes[0]=AxisBinding::Single(0,4);config.triggers[0]={4};
    config.buttonMasks[0][0]=(uint64_t{1}<<4)|(uint64_t{1}<<5);
    config.buttonMasks[1][0]=uint64_t{1}<<4;
    InputValues input{};BuilderState state{};
    input.buttonThresholds[4]=.8f; input.buttonThresholds[5]=.3f;
    for(float value:{0.f,.099f,.1f,.5f,.799f,.8f,.801f,1.f}) {
        input.filtered[4]=value;
        auto out=BuildReport(config,input,state);
        assert((out.buttons!=0)==(value>=.8f));
        assert(out.leftStickX==(int16_t)std::lround(value*32767));
        assert(out.leftTrigger==(uint8_t)std::lround(value*255));
    }
    input.filtered[4]=.2f;input.filtered[5]=.3f;
    auto orOutput=BuildReport(config,input,state);
    assert((orOutput.buttons&1)!=0 && (orOutput.buttons&2)==0);
    input.filtered[5]=.299f;assert(BuildReport(config,input,state).buttons==0);
    input.buttonThresholds[4]=1;input.filtered[4]=1;
    assert((BuildReport(config,input,state).buttons&3)==3);
    // Use the production nonlinear curve before applying a threshold.
    ks=KeyDeadzone{};ks.useUnique=true;ks.curveMode=0;
    ks.cp1_x=.3f;ks.cp1_y=.05f;ks.cp2_x=.7f;ks.cp2_y=.2f;
    KeySettings_Set(4,ks);
    float post=BackendCurve_ApplyByHid(4,.5f);
    assert(post<.5f);input.filtered[4]=post;input.filtered[5]=0;input.buttonThresholds[4]=.5f;
    assert(BuildReport(config,input,state).buttons==0);

    // The firmware consumes identical filtered values and per-key thresholds.
    hjo_profile profile{};profile.mapping.sensitivity=.15f;
    memset(profile.mapping.axes,HJO_UNBOUND,sizeof(profile.mapping.axes));
    memset(profile.mapping.triggers,HJO_UNBOUND,sizeof(profile.mapping.triggers));
    profile.mapping.axes[0][1][0]=4;profile.mapping.axes[0][1][1]=5;
    config.axes[0].plusHids[1]=5;
    profile.mapping.triggers[0]=4;
    profile.mapping.buttons[4]=3;profile.mapping.buttons[5]=1;
    profile.mapping.button_threshold[4]=800;profile.mapping.button_threshold[5]=300;
    for(unsigned i=0;i<HJO_SLOTS;++i) BackendCurve_ExportPrepared(0,profile.curves[i]);
    std::array<uint8_t,HJO_PROFILE_BYTES_MAX> wire{};
    assert(hjo_profile_encode(wire.data(),wire.size(),&profile)==HJO_PROFILE_BYTES_V3);
    hjo_profile decoded{};
    assert(hjo_profile_decode(&decoded,wire.data(),HJO_PROFILE_BYTES_V3));
    assert(decoded.mapping.button_threshold[4]==800 && decoded.mapping.axes[0][1][1]==5);
    auto before=decoded;
    for(unsigned bad:{0u,1001u,65535u}) {
        auto corrupt=wire;hjk4_put16(corrupt.data()+HJO_BUTTON_THRESHOLD_OFFSET+8,(uint16_t)bad);
        hjk4_put32(corrupt.data()+HJO_PROFILE_BYTES_V3-4,hjk4_crc32(corrupt.data(),HJO_PROFILE_BYTES_V3-4));
        assert(!hjo_profile_decode(&decoded,corrupt.data(),HJO_PROFILE_BYTES_V3));
        assert(!memcmp(&decoded,&before,sizeof(decoded)));
    }
    input.buttonThresholds[4]=.8f;input.buttonThresholds[5]=.3f;
    for(unsigned i=0;i<=1000;++i) {
        float values[HJO_SLOTS]{};values[4]=i/1000.f;values[5]=(1000-i)/1000.f;
        input.filtered[4]=values[4];input.filtered[5]=values[5];
        hjo_mapper_state firmwareState{};hjo_pad pad{};
        hjo_map(&decoded.mapping,values,&firmwareState,&pad);
        auto out=BuildReport(config,input,state);
        assert(pad.buttons==out.buttons);
        assert(pad.axes[0]==out.leftStickX && pad.triggers[0]==out.leftTrigger);
    }
    profile.mapping.button_threshold[4]=profile.mapping.button_threshold[5]=100;
    assert(hjo_profile_encode(wire.data(),wire.size(),&profile)==HJO_PROFILE_BYTES_V2);
    assert(hjo_profile_decode(&decoded,wire.data(),HJO_PROFILE_BYTES_V2));
    assert(decoded.mapping.button_threshold[4]==0); // legacy means 10%
    profile.mapping.axes[0][1][1]=HJO_UNBOUND;
    assert(hjo_profile_encode(wire.data(),wire.size(),&profile)==HJO_PROFILE_BYTES);
    std::cout<<"Threshold inheritance, output curves, button OR, unchanged axes/triggers, HJP1/2/3 and host/firmware parity PASS\n";
}
