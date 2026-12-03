#pragma once

#include "../../../third_party/UniversalAnalogPluginFixed/halljoy_native_hid_claim.h"

#include <algorithm>
#include <cstdint>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

namespace halljoy::native_hid
{
    inline void RemoveClaimedInterfaces(std::vector<std::string>& paths,
        std::string_view exclusions)
    {
        paths.erase(std::remove_if(paths.begin(), paths.end(), [&](const auto& token) {
            return TokenListContains(exclusions, token);
        }), paths.end());
    }

    template<typename Protocol>
    struct InterfaceClaim final
    {
        std::uint16_t vendor_id = 0;
        std::uint16_t product_id = 0;
        Protocol protocol{};
        std::string token;
    };

    template<typename Protocol>
    class InterfaceClaimRegistry final
    {
    public:
        bool Claim(std::uint16_t vendor_id, std::uint16_t product_id,
            std::wstring_view interface_path, Protocol protocol)
        {
            if (vendor_id == 0 || product_id == 0 || interface_path.empty())
                return false;
            const std::string token = MakeInterfaceClaimToken(interface_path);
            const auto existing = Find(token);
            if (existing != claims_.end())
                return existing->protocol == protocol;

            claims_.push_back({ vendor_id, product_id, protocol, token });
            Sort();
            return true;
        }

        bool Replace(std::uint16_t vendor_id, std::uint16_t product_id,
            std::wstring_view old_path, std::wstring_view new_path, Protocol protocol)
        {
            if (!vendor_id || !product_id || old_path.empty() || new_path.empty())
                return false;
            const auto previous = Find(MakeInterfaceClaimToken(old_path));
            auto replacement = MakeInterfaceClaimToken(new_path);
            if (previous == claims_.end() || previous->protocol != protocol ||
                Find(replacement) != claims_.end())
                return false;
            *previous = { vendor_id, product_id, protocol, std::move(replacement) };
            Sort();
            return true;
        }

        bool Release(std::wstring_view interface_path, Protocol protocol)
        {
            const auto existing = Find(MakeInterfaceClaimToken(interface_path));
            if (existing == claims_.end() || existing->protocol != protocol)
                return false;
            claims_.erase(existing);
            return true;
        }

        bool IsClaimed(std::wstring_view interface_path) const
        {
            const std::string token = MakeInterfaceClaimToken(interface_path);
            return !token.empty() && Find(token) != claims_.end();
        }

        bool IsClaimedBy(std::wstring_view interface_path, Protocol protocol) const
        {
            const std::string token = MakeInterfaceClaimToken(interface_path);
            const auto existing = token.empty() ? claims_.end() : Find(token);
            return existing != claims_.end() && existing->protocol == protocol;
        }

        bool ProtocolHasClaims(Protocol protocol) const
        {
            return std::any_of(claims_.begin(), claims_.end(), [=](const auto& claim) {
                return claim.protocol == protocol;
            });
        }

        void Reset() noexcept
        {
            claims_.clear();
        }

        const std::vector<InterfaceClaim<Protocol>>& Claims() const noexcept
        {
            return claims_;
        }

    private:
        void Sort()
        {
            std::sort(claims_.begin(), claims_.end(), [](const auto& left, const auto& right) {
                return left.token < right.token;
            });
        }

        auto Find(const std::string& token)
        {
            return std::find_if(claims_.begin(), claims_.end(), [&](const auto& claim) {
                return claim.token == token;
            });
        }

        auto Find(const std::string& token) const
        {
            return std::find_if(claims_.cbegin(), claims_.cend(), [&](const auto& claim) {
                return claim.token == token;
            });
        }

        std::vector<InterfaceClaim<Protocol>> claims_;
    };
}
