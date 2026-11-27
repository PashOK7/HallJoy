#pragma once
#include <cstdint>
namespace halljoy::ry_receiver {
// IOCTL length conventions can include or exclude the zero report-ID byte.
// No payload shift or padding is inferred; the complete bounded buffer and
// report ID must still be valid. Parsers retain their command/identity checks.
inline unsigned FeatureReadShape(unsigned bytes,unsigned reportId) noexcept {
    if(bytes!=64 && bytes!=65)return 1;
    return reportId?2u:0u;
}
struct FeatureResult {
    bool write=false,completed=false;
    unsigned bytes=0,reportId=0,transportError=0,shape=0;
};
}
