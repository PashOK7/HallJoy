#pragma once

#include "support_notice_catalog.h"

namespace halljoy::tester {

// Shared by the portable notice check and the exact-image TAC75 replay.
inline bool Tac75NoticeMatches(std::uint64_t token) noexcept
{
    using keyboard_support::NativeNotice;
    return NativeNotice(3, token, true, 0x0016) == 0 &&
           NativeNotice(3, token, true, 0x0015) == 65536 &&
           NativeNotice(3, token, false, 0x0016) == 0;
}

} // namespace halljoy::tester
