#pragma once

#include "halljoy_uap_discovery_policy.h"

namespace halljoy::uap_discovery {

// Keep this a superset of Soup's AnalogueKeyboard::checkDeviceName. The
// parent only has metadata here; the child still checks Report IDs, access
// and analog behavior. Use exact products where the child requires them.
constexpr bool MayUseCollection(unsigned vendor, unsigned product,
    unsigned page, unsigned usage) noexcept
{
    switch (vendor)
    {
    case 0x31e3: return page == 0xff54 || page == 0xff53;
    case 0x03eb: return page == 0xff54 && (product == 0xff01 || product == 0xff02);
    case 0x1532: return product == 0x0266 || product == 0x0282 ||
        product == 0x02a6 || product == 0x02a7 || product == 0x02b0;
    case 0x352d: return true;
    case 0x3434: return page == 0xff60 && usage == 0x61 &&
        (product == 0x0b10 || product == 0x0b11 || product == 0x0b12 ||
         product == 0x0b20 || product == 0x0b30 || product == 0x0b40 ||
         product == 0x0b50 || product == 0x0e20 || product == 0x0e21 ||
         product == 0x0e22 || product == 0x0e40 || product == 0x0e60);
    case 0x362d: return page == 0xff60 && usage == 0x61 &&
        (product == 0x0610 || product == 0x0611);
    case 0x19f5: return page == 1 && usage == 0;
    case 0x373b: return page == 0xff60 && usage == 0x61 &&
        (product == 0x1053 || product == 0x1054 || product == 0x1055 ||
         product == 0x1056 || product == 0x1058 || product == 0x1059 ||
         product == 0x105a || product == 0x105c || product == 0x105d ||
         product == 0x10a7);
    default: return false;
    }
}

}
