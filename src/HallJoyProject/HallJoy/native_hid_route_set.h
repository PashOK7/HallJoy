#pragma once

#include <windows.h>
#include "halljoy_native_hid_claim.h"
#include "native_analog_backend.h"
#include "native_analog_routing.h"

#include <algorithm>
#include <atomic>
#include <cwchar>
#include <memory>
#include <mutex>
#include <optional>
#include <utility>
#include <vector>

namespace halljoy::rust_hid_stream {
// The catalog owns one service per protocol. Each proven HID path owns its
// handle and publication, including when two devices report the same key.
template<typename Policy, typename Session>
class HidRouteSet {
    struct Source {
        std::wstring path;
        std::string token;
        Session session;
        bool claimed = false;
        bool retiring = false;
    };
    using Sources = std::vector<std::shared_ptr<Source>>;
    using Generation = halljoy::lifecycle::GenerationId;

public:
    bool Prepare() {
        const std::lock_guard lock(service_);
        auto sources = std::make_shared<Sources>(*sources_.load());
        AddCandidates(*sources);
        const bool found = !sources->empty();
        sources_.store(std::move(sources));
        return found;
    }

    bool Start() {
        const std::lock_guard lock(service_);
        const auto sources = sources_.load();
        for (auto& source : *sources)
            StartSource(*source);
        started_ = true;
        return true;
    }

    void ReprobeBeforeUapRestart(std::span<const std::string> presentHidPaths) {
        const std::lock_guard lock(service_);
        if (!started_) return;
        auto sources = std::make_shared<Sources>(*sources_.load());
        for (auto& source : *sources) {
            if (!std::binary_search(presentHidPaths.begin(), presentHidPaths.end(), source->token))
                source->retiring = true;
            if (source->retiring) source->session.RequestStop();
        }
        const auto until = GetTickCount64() + 100;
        std::erase_if(*sources, [&](const auto& source) {
            return source->retiring && StopSource(*source, Generation{}, Remaining(until)).Completed();
        });
        const auto firstNew = sources->size();
        AddCandidates(*sources, presentHidPaths);
        for (auto i = firstNew; i < sources->size(); ++i)
            StartSource(*(*sources)[i]);
        sources_.store(std::move(sources));
    }

    halljoy::lifecycle::StopResult Stop(Generation generation) {
        const std::lock_guard lock(service_);
        started_ = false;
        auto sources = std::make_shared<Sources>(*sources_.load());
        for (auto& source : *sources) source->session.RequestStop();
        auto result = NativeAnalogBackendStopJoined(generation);
        const auto until = GetTickCount64() + 5000;
        std::erase_if(*sources, [&](const auto& source) {
            const auto stopped = StopSource(*source, generation, Remaining(until));
            if (!stopped.Completed()) result = stopped;
            return stopped.Completed();
        });
        sources_.store(std::move(sources));
        return result;
    }

    bool Tracks(const wchar_t* path) const noexcept {
        const auto sources = sources_.load();
        return std::any_of(sources->begin(), sources->end(), [&](const auto& source) {
            return _wcsicmp(source->path.c_str(), path) == 0;
        });
    }

    bool Present() const {
        const auto sources = sources_.load();
        return std::any_of(sources->begin(), sources->end(), [](const auto& source) { return source->session.Present(); });
    }

    bool Connected() const {
        const auto sources = sources_.load();
        return std::any_of(sources->begin(), sources->end(), [](const auto& source) { return source->session.Connected(); });
    }

    bool Owns(std::uint16_t code) const {
        const auto sources = sources_.load();
        return std::any_of(sources->begin(), sources->end(),
            [code](const auto& source) { return source->session.Owns(code); });
    }

    std::uint16_t Get(std::uint16_t code) const {
        std::uint16_t value = 0;
        const auto sources = sources_.load();
        for (const auto& source : *sources) value = std::max(value, source->session.Get(code));
        return value;
    }

    float GetDepth(std::uint16_t code) const {
        float value = 0.0f;
        const auto sources = sources_.load();
        for (const auto& source : *sources) value = std::max(value, source->session.GetDepth(code));
        return value;
    }

    void Observe(halljoy::observation::Sink sink) const {
        const auto sources = sources_.load();
        for (const auto& source : *sources) source->session.Observe(sink);
    }

    template<typename Visitor>
    void VisitProductsWithTravel(Visitor visit) const {
        const auto sources = sources_.load();
        for (const auto& source : *sources)
            if (const auto pid = source->session.ProductWithTravel()) visit(pid);
    }

    void Telemetry(NativeAnalogBackendTelemetry* out) const {
        if (!out) return;
        const auto sources = sources_.load();
        *out = {};
        bool distinctLayouts = false;
        for (const auto& source : *sources) {
            NativeAnalogBackendTelemetry current;
            source->session.Telemetry(&current);
            if (out->connected && current.connected &&
                (out->vendorId != current.vendorId || out->productId != current.productId ||
                 out->verifiedLayoutToken != current.verifiedLayoutToken))
                distinctLayouts = true;
            if ((!out->present && current.present) || (!out->connected && current.connected))
                *out = current;
        }
        if (distinctLayouts) out->verifiedLayoutToken = 0;
    }

private:
    static DWORD Remaining(ULONGLONG until) {
        const auto now = GetTickCount64();
        return now < until ? static_cast<DWORD>(until - now) : 0;
    }

    static void AddCandidates(Sources& sources,
        std::optional<std::span<const std::string>> inventory = std::nullopt) {
        for (auto& candidate : Policy::Discover()) {
            auto token = native_hid::MakeInterfaceClaimToken(candidate.path);
            if (token.empty() || (inventory && !std::binary_search(inventory->begin(), inventory->end(), token)) ||
                NativeAnalogRouting_IsClaimed(candidate.path.c_str()) ||
                std::any_of(sources.begin(), sources.end(), [&](const auto& source) { return source->token == token; }))
                continue;
            auto source = std::make_shared<Source>();
            source->path = candidate.path;
            source->token = std::move(token);
            if (source->session.Prepare(std::move(candidate))) sources.push_back(std::move(source));
        }
    }

    static void StartSource(Source& source) {
        if (!source.claimed && !source.retiring) {
            source.claimed = source.session.Start();
            source.retiring = !source.claimed;
        }
    }

    static halljoy::lifecycle::StopResult StopSource(Source& source, Generation generation, DWORD timeout) {
        const auto stopped = source.session.Stop(generation, timeout);
        if (stopped.Completed() && source.claimed)
            NativeAnalogRouting_ReleaseClaim(source.path.c_str(), Policy::protocol);
        return stopped;
    }

    std::mutex service_;
    bool started_ = false;
    std::atomic<std::shared_ptr<const Sources>> sources_{std::make_shared<const Sources>()};
};

}
