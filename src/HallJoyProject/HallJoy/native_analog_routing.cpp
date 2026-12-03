#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>

#include "native_analog_routing.h"

#if defined(HALLJOY_RUST_MAPPING)
#include "halljoy_hid_claims.h"
#include <cwchar>

namespace
{
using namespace halljoy::hid_claims;
static_assert(sizeof(wchar_t) == sizeof(std::uint16_t));

std::size_t PathLength(const wchar_t* path) noexcept
{
    return path ? std::wcslen(path) : 0;
}

bool Update(Operation operation, NativeAnalogProtocol protocol, const wchar_t* path,
    const wchar_t* replacement = nullptr) noexcept
{
    return halljoy_hid_claims_update_v1(static_cast<std::uint32_t>(operation),
        static_cast<std::uint8_t>(protocol), path, PathLength(path),
        replacement, PathLength(replacement));
}
}

void NativeAnalogRouting_Reset()
{
    halljoy_hid_claims_reset_v1();
}

bool NativeAnalogRouting_Claim(std::uint16_t vendorId, std::uint16_t productId,
    const wchar_t* interfacePath, NativeAnalogProtocol protocol)
{
    return vendorId && productId && Update(Operation::Claim, protocol, interfacePath);
}

bool NativeAnalogRouting_IsClaimed(const wchar_t* interfacePath)
{
    return halljoy_hid_claims_owner_v1(interfacePath, PathLength(interfacePath)) != 0;
}

bool NativeAnalogRouting_ReplaceClaim(std::uint16_t vendorId, std::uint16_t productId,
    const wchar_t* oldPath, const wchar_t* newPath, NativeAnalogProtocol protocol)
{
    return vendorId && productId && Update(Operation::Replace, protocol, oldPath, newPath);
}

bool NativeAnalogRouting_ReleaseClaim(const wchar_t* interfacePath, NativeAnalogProtocol protocol)
{
    return Update(Operation::Release, protocol, interfacePath);
}

bool NativeAnalogRouting_IsClaimedBy(const wchar_t* interfacePath, NativeAnalogProtocol protocol)
{
    const auto owner = halljoy_hid_claims_owner_v1(interfacePath, PathLength(interfacePath));
    return owner != 0 && owner == static_cast<std::uint8_t>(protocol);
}

bool NativeAnalogRouting_ProtocolHasClaims(NativeAnalogProtocol protocol)
{
    return halljoy_hid_claims_has_v1(static_cast<std::uint8_t>(protocol));
}

#else
#include "native_hid_interface_claim_registry.h"

#include <mutex>
#include <string>
#include <utility>

namespace
{
std::mutex g_mutex;
halljoy::native_hid::InterfaceClaimRegistry<NativeAnalogProtocol> g_claims;

bool PublishLocked(std::string* exclusions = nullptr)
{
    // Tokens are compact fingerprints of complete normalized HID interface
    // paths. A sibling interface with the same VID/PID receives a different
    // token and remains available to UAP unless it is independently claimed.
    std::string tokens;
    for (const auto& claim : g_claims.Claims())
    {
        if (!tokens.empty()) tokens.push_back(';');
        tokens.append(claim.token);
    }

    const std::wstring wideTokens(tokens.begin(), tokens.end());
    if (!SetEnvironmentVariableW(L"HALLJOY_UAP_NATIVE_HID_PATHS",
            wideTokens.empty() ? nullptr : wideTokens.c_str()) &&
        !(wideTokens.empty() && GetLastError() == ERROR_ENVVAR_NOT_FOUND))
        return false;
    if (exclusions) *exclusions = std::move(tokens);
    return true;
}
}

void NativeAnalogRouting_Reset()
{
    std::lock_guard<std::mutex> lock(g_mutex);
    g_claims.Reset();
    PublishLocked();
}

bool NativeAnalogRouting_Claim(
    std::uint16_t vendorId,
    std::uint16_t productId,
    const wchar_t* interfacePath,
    NativeAnalogProtocol protocol)
{
    if (interfacePath == nullptr) return false;
    std::lock_guard<std::mutex> lock(g_mutex);
    if (!g_claims.Claim(vendorId, productId, interfacePath, protocol))
        return false;
    PublishLocked();
    return true;
}

bool NativeAnalogRouting_IsClaimed(const wchar_t* interfacePath)
{
    if (interfacePath == nullptr) return false;
    std::lock_guard<std::mutex> lock(g_mutex);
    return g_claims.IsClaimed(interfacePath);
}

bool NativeAnalogRouting_ReplaceClaim(std::uint16_t vendorId, std::uint16_t productId,
    const wchar_t* oldPath, const wchar_t* newPath, NativeAnalogProtocol protocol)
{
    if (!oldPath || !newPath) return false;
    std::lock_guard<std::mutex> lock(g_mutex);
    // The supervisor rebuilds the exclusion environment under this same lock
    // before creating the next child.
    return g_claims.Replace(vendorId, productId, oldPath, newPath, protocol);
}

bool NativeAnalogRouting_ReleaseClaim(const wchar_t* interfacePath, NativeAnalogProtocol protocol)
{
    if (!interfacePath) return false;
    const std::lock_guard lock(g_mutex);
    return g_claims.Release(interfacePath, protocol);
}

bool NativeAnalogRouting_IsClaimedBy(
    const wchar_t* interfacePath,
    NativeAnalogProtocol protocol)
{
    if (interfacePath == nullptr) return false;
    std::lock_guard<std::mutex> lock(g_mutex);
    return g_claims.IsClaimedBy(interfacePath, protocol);
}

bool NativeAnalogRouting_ProtocolHasClaims(NativeAnalogProtocol protocol)
{
    std::lock_guard<std::mutex> lock(g_mutex);
    return g_claims.ProtocolHasClaims(protocol);
}

bool NativeAnalogRouting_CreateUapChild(std::string& exclusions,
    const std::function<bool()>& createChild)
{
    DWORD error = ERROR_SUCCESS;
    {
        std::lock_guard<std::mutex> lock(g_mutex);
        if (PublishLocked(&exclusions) && createChild())
            return true;
        error = GetLastError();
    }
    SetLastError(error);
    return false;
}
#endif
