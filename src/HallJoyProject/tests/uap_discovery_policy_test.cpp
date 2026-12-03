#include "halljoy_uap_discovery_policy.h"
#include "../HallJoy/uap_standby_policy.h"
#include <cassert>
using namespace halljoy::uap_discovery;
int main(){
 assert(!MayUsePath(L"hid#vid_1038&pid_1610&mi_01#instance"));
 assert(!MayUsePath(L"HID#VID_1038&PID_12B3&MI_03#instance"));
 assert(!MayUsePath(L"HID#VID_045E&PID_028E#virtual-gamepad"));
 for(auto p:{L"hid#vid_31E3&pid_1230",L"hid#vid_03EB&pid_FF01",L"hid#vid_1532&pid_0266",L"hid#vid_352D&pid_2382",L"hid#vid_3434&pid_0e40",L"hid#vid_362D&pid_0610",L"hid#vid_19F5&pid_6130",L"hid#vid_373B&pid_1055"})assert(MayUsePath(p));
 assert(MayUsePath(L"hid#unusual"));assert(MayUsePath(L"hid#vid_103G&pid_1610"));assert(MayUsePath(L"hid#vid_10380&pid_1610"));

 // Complete exact product lists from the deployed child's admission rules.
 const struct { unsigned vid, pid; } exact[] = {
    {0x3434, 0x0b10}, {0x3434, 0x0b11}, {0x3434, 0x0b12}, {0x3434, 0x0b20},
    {0x3434, 0x0b30}, {0x3434, 0x0b40}, {0x3434, 0x0b50}, {0x3434, 0x0e20},
    {0x3434, 0x0e21}, {0x3434, 0x0e22}, {0x3434, 0x0e40}, {0x3434, 0x0e60},
    {0x362d, 0x0610}, {0x362d, 0x0611},
    {0x373b, 0x1053}, {0x373b, 0x1054}, {0x373b, 0x1055}, {0x373b, 0x1056},
    {0x373b, 0x1058}, {0x373b, 0x1059}, {0x373b, 0x105a}, {0x373b, 0x105c},
    {0x373b, 0x105d}, {0x373b, 0x10a7},
 };
 for (const auto& [vid, pid] : exact) {
    assert(MayUseCollection(vid, pid, 0xff60, 0x61));
    assert(!MayUseCollection(vid, pid, 0xff60, 0x60));
    assert(!MayUseCollection(vid, pid, 1, 6));
 }
 assert(!MayUseCollection(0x3434, 0x0e41, 0xff60, 0x61));
 assert(!MayUseCollection(0x362d, 0x0612, 0xff60, 0x61));
 assert(!MayUseCollection(0x373b, 0x106d, 0xff60, 0x61));
 for (const auto pid : {0x0266u, 0x0282u, 0x02a6u, 0x02a7u, 0x02b0u})
    assert(MayUseCollection(0x1532, pid, 1, 6));
 assert(!MayUseCollection(0x1532, 0x0244, 1, 6));
 assert(MayUseCollection(0x31e3, 0x1340, 0xff53, 1));
 assert(MayUseCollection(0x31e3, 0xffff, 0xff54, 1));
 assert(!MayUseCollection(0x31e3, 0x1340, 1, 6));
 assert(MayUseCollection(0x03eb, 0xff01, 0xff54, 1));
 assert(MayUseCollection(0x03eb, 0xff02, 0xff54, 1));
 assert(!MayUseCollection(0x03eb, 0xff03, 0xff54, 1));
 assert(!MayUseCollection(0x03eb, 0xff01, 0xff53, 1));
 for (const auto pid : {0x6130u, 0xfc30u, 0xfc31u, 0xffffu})
    assert(MayUseCollection(0x19f5, pid, 1, 0));
 assert(!MayUseCollection(0x19f5, 0xfc30, 1, 6));
 assert(MayUseCollection(0x352d, 0xffff, 1, 6));
 assert(!MayUseCollection(0x046d, 0xffff, 1, 2));
}
