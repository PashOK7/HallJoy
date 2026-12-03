#pragma once
#include <cstdint>

namespace halljoy::keychron_far {
const wchar_t* MatchLayout(std::uint64_t token) noexcept;
int SelfTest();
}
