#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <winioctl.h>
#include <hidclass.h>

#include "backend.h"
#include "configured_xusb_builder.h"
#include "support_notice_catalog.h"
#include "generated/layout_pipeline/identities.h"
#include "halljoy_driveall.h"
#include "keyboard_layout.h"
#include "polled_hid_route.h"
#include "realtime_loop.h"
#include "rust_hid_stream.h"
#include "support_log.h"

#include <initializer_list>

namespace {
using namespace halljoy::rust_hid_stream;
// Shared Sonix HID adapter. Each model retains independent path claims,
// telemetry, stream lifetime, physical map and automatic-layout identity.
template<bool Fire>
struct Sonix {
    static constexpr auto kProtocol = Fire ? NativeAnalogProtocol::FirePhoenixBkX68 : NativeAnalogProtocol::EpomakerHe80;
    static constexpr std::uint16_t kPid = Fire ? 0x80cc : 0x8092;
    static constexpr auto kToken = halljoy::layout_identity::Token("sonix-driveall",
        Fire ? "BK-X68-0C45-80CC" : "HE80-0C45-8092");
    static constexpr auto kName = Fire ? L"Fire Phoenix BK-X68" : L"EPOMAKER HE80";
    static constexpr unsigned kSlots = 126, kKeys = Fire ? 68 : 82;
    // HE80 has repeated held reports. BK-X68 does not promise a refresh interval.
    static constexpr unsigned kHe80FreshMs = 50;
    static constexpr unsigned kReadWindowMs = Fire ? 0 : kHe80FreshMs;
    static constexpr unsigned kReportBytes = 65;
    static constexpr unsigned kIoMs = 120;
    static_assert(kToken != 0);

    using Packet = std::array<std::uint8_t, kReportBytes>;

    static bool Collection(unsigned vid, unsigned pid, const HIDP_CAPS& caps) noexcept {
        return vid == 0x0c45 && pid == kPid && caps.UsagePage == 0xff68 && caps.Usage == 0x61 &&
            caps.InputReportByteLength == kReportBytes && caps.OutputReportByteLength == kReportBytes;
    }

    static bool NamedProduct(const wchar_t* name) noexcept {
        return _wcsicmp(name, Fire ? L"BK-X68" : kName) == 0;
    }

    static bool Stopped(HANDLE cancel) noexcept {
        return cancel && WaitForSingleObject(cancel, 0) != WAIT_TIMEOUT;
    }

    static void Status(const char* stage, DWORD error) noexcept {
        SupportLog_Event(stage, kPid, SupportLog_Win32(error));
    }

    class Channel {
    public:
        explicit Channel(const Target& source)
            : device_(Open(source, GENERIC_READ | GENERIC_WRITE)),
              error_(device_.Valid() ? ERROR_SUCCESS : GetLastError()),
              event_(device_.Valid() ? CreateEventW(nullptr, TRUE, FALSE, nullptr) : nullptr) {
            if (!event_.Valid() && !error_) error_ = GetLastError();
            if (error_) return;
            // Re-check the opened handle. A shared VID/PID is not a model identity.
            wchar_t name[96]{};
            if (!HidD_GetProductString(device_.value, name, sizeof(name)) || !NamedProduct(name))
                error_ = ERROR_INVALID_DATA;
        }

        DWORD OpenError() const noexcept { return error_; }
        void UseControl() noexcept { control_ = true; }
        std::uint64_t Now() const noexcept { return GetTickCount64(); }

        DWORD Write(std::uint8_t command, HANDLE cancel) noexcept {
            if (Stopped(cancel)) return ERROR_OPERATION_ABORTED;
            Packet packet{};
            if (!halljoy_sonix_request_v1(kPid, command, packet.data())) return ERROR_INVALID_PARAMETER;
            if (!control_) {
                DWORD written = 0;
                const auto error = TransferPacket(device_.value, event_.value, cancel, packet.data(),
                    kReportBytes, kIoMs, written, true);
                return error ? error : written == kReportBytes ? ERROR_SUCCESS : ERROR_BAD_LENGTH;
            }
            HidIoOperation io(device_.value, event_.value);
            DWORD error = ERROR_SUCCESS;
            const auto started = io.StartControl(IOCTL_HID_SET_OUTPUT_REPORT, packet.data(),
                kReportBytes, nullptr, 0, &error);
            if (started == HidIoOperation::StartResult::Failed) return error;
            if (started == HidIoOperation::StartResult::Pending) {
                const auto wait = io.Wait(kIoMs, cancel);
                if (wait == WAIT_TIMEOUT) return ERROR_TIMEOUT;
                if (wait == WAIT_OBJECT_0 + 1) return ERROR_OPERATION_ABORTED;
                if (wait != WAIT_OBJECT_0) return GetLastError();
            }
            return io.Finish(nullptr, &error, false) ? ERROR_SUCCESS : error;
        }

        DWORD Read(Packet& packet, DWORD& size, DWORD wait, HANDLE cancel) noexcept {
            return TransferPacket(device_.value, event_.value, cancel, packet.data(), kReportBytes,
                wait, size, false);
        }

    private:
        Handle device_;
        DWORD error_;
        Handle event_;
        bool control_ = false;
    };

    template<typename Io>
    static DWORD ReadIdentity(Io& io, HANDLE cancel) {
        if (const auto error = io.OpenError()) {
            Status((Fire ? "bkx68.open_or_name" : "he80.open_or_name"), error);
            return error;
        }
        for (unsigned outputMode = 0; outputMode < 2; ++outputMode) {
            if (outputMode) io.UseControl();
            const auto sent = io.Write(0x10, cancel);
            if (sent) {
                Status((Fire ? "bkx68.info_write" : "he80.info_write"), sent);
                if (sent == ERROR_OPERATION_ABORTED || sent == ERROR_DEVICE_NOT_CONNECTED) return sent;
                continue;
            }
            const auto until = io.Now() + 300;
            Packet packet{};
            while (!Stopped(cancel) && io.Now() < until) {
                DWORD size = 0;
                const auto error = io.Read(packet, size, 100, cancel);
                if (error == ERROR_TIMEOUT) continue;
                if (error) {
                    Status((Fire ? "bkx68.info_read" : "he80.info_read"), error);
                    return error;
                }
                const auto proof = halljoy_sonix_identity_v1(kPid, packet.data(), size);
                if (proof == HALLJOY_HE80_UNRELATED) continue;
                if (proof == HALLJOY_HE80_MATCH) {
                    SupportLog_Event((Fire ? "bkx68.identified" : "he80.identified"), kPid);
                    return ERROR_SUCCESS;
                }
                SupportLog_Event(proof == HALLJOY_HE80_WRONG_DEVICE ? (Fire ? "bkx68.info_wrong_identity" : "he80.info_wrong_identity")
                    : (Fire ? "bkx68.info_wrong_envelope" : "he80.info_wrong_envelope"), size);
                return ERROR_INVALID_DATA;
            }
        }
        const auto error = Stopped(cancel) ? ERROR_OPERATION_ABORTED : ERROR_TIMEOUT;
        Status((Fire ? "bkx68.info_unavailable" : "he80.info_unavailable"), error);
        return error;
    }

    struct Samples {
        halljoy::physical_analog::Publication& publication;
        std::array<std::uint64_t, kSlots> deadlines{};
        std::array<float, kSlots> positions{};
        std::array<std::uint64_t, kSlots> lastEvent{};
        unsigned rejectedKinds = 0, restarts = 0;
        std::uint64_t loggedGap = 0;
        unsigned active = 0, maximum = 0, releases = 0;
        bool first = true;

        explicit Samples(halljoy::physical_analog::Publication& state) : publication(state) {
            for (unsigned slot = 0; slot < kSlots; ++slot)
                publication.Bind(static_cast<std::uint8_t>(slot + 1), halljoy_sonix_hid_v1(kPid, static_cast<std::uint8_t>(slot)));
        }

        static bool Milestone(unsigned count) {
            return count && !(count & (count - 1));
        }

        bool ApplyFire(const Packet& packet, DWORD size, std::uint64_t now, bool& changed) {
            using Event = HallJoyBkX68Event;
            std::uint8_t slot = 0;
            const auto event = halljoy_bkx68_apply_v1(packet.data(), size, positions.data(), &slot);
            if (event == Event::Acknowledged) return false;
            if (event < Event::Unchanged) {
                // One event per rejection kind, without recording a key or a depth.
                const unsigned bit = 1u << static_cast<unsigned>(event);
                if (!(rejectedKinds & bit)) {
                    rejectedKinds |= bit;
                    SupportLog_Event("bkx68.rejected_kind", static_cast<unsigned>(event), SupportLog_Data(size));
                }
                return false;
            }

            const auto previous = lastEvent[slot];
            const auto gap = now >= previous ? now - previous : 0;
            // Keep the time of the real release across repeated idle zeros.
            if (event != Event::Unchanged || positions[slot] > 0) lastEvent[slot] = now;
            if (event == Event::Press) {
                if (++active > maximum) {
                    maximum = active;
                    SupportLog_Event("bkx68.maximum_held", maximum);
                }
                if (previous && Milestone(++restarts))
                    SupportLog_Event("bkx68.zero_then_press_ms", gap, SupportLog_Data(restarts));
            } else if (event == Event::Release) {
                --active;
                if (++releases == 1) SupportLog_Event("bkx68.first_release", active);
                if (Milestone(releases))
                    SupportLog_Event("bkx68.device_releases", releases, SupportLog_Data(gap));
            } else if (previous && positions[slot] > 0 && gap >= 50 && gap >= loggedGap * 2) {
                // Report increasing gap bands, never use them to change input.
                SupportLog_Event("bkx68.held_gap_ms", gap);
                loggedGap = gap;
            }
            if (event != Event::Unchanged || first)
                changed = publication.PublishDepth(static_cast<std::uint8_t>(slot + 1), positions[slot], now, true);
            return true;
        }

        bool ApplyHe80(unsigned slot, float depth, std::uint64_t now) {
            const bool held = deadlines[slot] != 0;
            active = active - unsigned(held) + unsigned(depth != 0);
            deadlines[slot] = depth ? now + kHe80FreshMs : 0;
            if (active > maximum) {
                maximum = active;
                SupportLog_Event("he80.maximum_held", maximum);
            }
            if (held && !depth && ++releases == 1) SupportLog_Event("he80.first_release", active);
            return publication.PublishDepth(static_cast<std::uint8_t>(slot + 1), depth, now);
        }

        bool Expire(std::uint64_t now) {
            bool changed = false;
            for (unsigned slot = 0; slot < kSlots; ++slot) {
                if (!deadlines[slot] || now < deadlines[slot]) continue;
                deadlines[slot] = 0;
                --active;
                changed |= publication.PublishDepth(static_cast<std::uint8_t>(slot + 1), 0, now);
            }
            return changed;
        }
    };

    template<typename Io, typename Clear>
    struct Subscription {
        Io& io;
        Clear& clear;
        ~Subscription() {
            if constexpr (Fire) clear(); // Neutral before any slow stop I/O.
            // A timed-out start may have reached the device. Stop only our stream.
            Status((Fire ? "bkx68.stream_stop" : "he80.stream_stop"), io.Write(0x67, nullptr));
        }
    };

    template<typename Io, typename Publish, typename Clear>
    static DWORD ReadStream(Io& io, Samples& samples, HANDLE cancel, Publish publish, Clear clear) {
        if (Stopped(cancel)) return ERROR_OPERATION_ABORTED;
        const Subscription<Io, Clear> cleanup{io, clear};
        const auto started = io.Write(0x66, cancel);
        Status((Fire ? "bkx68.stream_start" : "he80.stream_start"), started);
        if (started) return started;

        Packet report{};
        auto nextExpiry = io.Now() + 10;
        auto firstDeadline = io.Now() + 1500;
        unsigned rejected = 0;
        while (!Stopped(cancel)) {
            DWORD size = 0;
            const DWORD wait = !Fire && samples.active ? 10 : firstDeadline ? 100 : INFINITE;
            const auto error = io.Read(report, size, wait, cancel);
            const auto now = io.Now();
            if (Stopped(cancel)) return ERROR_OPERATION_ABORTED;
            if (error && error != ERROR_TIMEOUT) {
                Status((Fire ? "bkx68.stream_read" : "he80.stream_read"), error);
                return error;
            }
            bool changed = false;
            bool valid = false;
            if constexpr (Fire) {
                if (!error) valid = samples.ApplyFire(report, size, now, changed);
            } else {
                std::uint8_t position = 0;
                float depth = 0.0f;
                valid = !error && halljoy_sonix_sample_v1(kPid, report.data(), size, &position, &depth);
                if (valid) {
                    changed = samples.ApplyHe80(position, depth, now);
                } else if (!error && rejected < 4 && !(size == kReportBytes && report[0] == 0 &&
                               report[1] == 0x55 && report[2] == 0x66)) {
                    ++rejected;
                    SupportLog_Event("he80.non_travel_or_invalid_report", size);
                }
                if (samples.active && now >= nextExpiry) {
                    changed |= samples.Expire(now);
                    nextExpiry = now + 10;
                }
            }
            if (valid && samples.first) {
                samples.first = false;
                firstDeadline = 0;
                SupportLog_Event((Fire ? "bkx68.first_sample" : "he80.first_sample"), kKeys);
            }
            if (firstDeadline && now >= firstDeadline) {
                firstDeadline = 0;
                SupportLog_Event((Fire ? "bkx68.awaiting_travel" : "he80.awaiting_travel"), kPid);
            }
            if (valid || changed) publish(valid, changed, samples.active, now);
        }
        return ERROR_OPERATION_ABORTED;
    }

    struct SessionProof {
        std::shared_ptr<const Target> source;
        std::unique_ptr<Channel> channel;
    };

    struct Driver {
        using Target = halljoy::rust_hid_stream::Target;
        using Proof = SessionProof;
        static constexpr auto protocol = kProtocol;
        static constexpr auto routeLog = (Fire ? "bkx68.route" : "he80.route");

        static std::vector<Target> Discover() {
            return halljoy::rust_hid_stream::Discover([](const std::wstring& path) {
                return path.find(Fire ? L"vid_0c45&pid_80cc" : L"vid_0c45&pid_8092") != std::wstring::npos;
            }, [](const HIDD_ATTRIBUTES& attrs, PHIDP_PREPARSED_DATA, const HIDP_CAPS& caps) {
                if (Collection(attrs.VendorID, attrs.ProductID, caps)) return true;
                if (caps.UsagePage == 0xff68 || (Fire && caps.UsagePage >= 0xff00))
                    SupportLog_Event((Fire ? "bkx68.incompatible_hid_collection" : "he80.incompatible_hid_collection"), caps.Usage,
                        SupportLog_Data((unsigned(caps.InputReportByteLength) << 16) | caps.OutputReportByteLength));
                return false;
            });
        }

        static std::unique_ptr<Proof> Probe(Target candidate) {
            if (!NamedProduct(candidate.productName.c_str())) {
                SupportLog_Event((Fire ? "bkx68.shared_id_wrong_product_name" : "he80.shared_id_wrong_product_name"), candidate.pid);
                return {};
            }
            auto proof = std::make_unique<Proof>();
            proof->source = std::make_shared<Target>(std::move(candidate));
            proof->channel = std::make_unique<Channel>(*proof->source);
            return ReadIdentity(*proof->channel, nullptr) ? nullptr : std::move(proof);
        }

        DWORD ReadSession(const Target& source, std::unique_ptr<Proof> proof, HANDLE cancel) {
            auto channel = proof ? std::move(proof->channel) : std::make_unique<Channel>(source);
            if (!proof) {
                const auto error = ReadIdentity(*channel, cancel);
                if (error) {
                    const bool busy = NativeAnalog_IsAccessBusyError(error);
                    SetPresence(busy || error == ERROR_ACCESS_DENIED, busy);
                    // An identity rejection is final for this attached device.
                    if (error == ERROR_INVALID_DATA) WaitForSingleObject(cancel, INFINITE);
                    return error;
                }
            }
            SetPresence(true, false);
            return RunStream(*channel, cancel);
        }

        template<typename Io>
        DWORD RunStream(Io& channel, HANDLE cancel) {
            Samples samples(values_);
            return ReadStream(channel, samples, cancel, [&](bool valid, bool changed, unsigned active, std::uint64_t now) {
                active_.store(active);
                if (valid) {
                    updates_.fetch_add(1);
                    last_.store(now);
                    changed |= !connected_.exchange(true);
                }
                if (changed) RealtimeLoop_NotifyInputChanged();
            }, [&] {
                SupportLog_Event("bkx68.session_clear_held", samples.active, SupportLog_Data(samples.releases));
                Clear();
            });
        }

        void Clear() noexcept {
            const bool connected = connected_.exchange(false);
            active_.store(0);
            last_.store(0);
            if (values_.Clear() || connected) RealtimeLoop_NotifyInputChanged();
        }

        void Recovering(const Target&, DWORD error, bool changed) {
            failures_.fetch_add(1);
            if (changed) Status((Fire ? "bkx68.reconnecting" : "he80.reconnecting"), error);
        }
        void WorkerFault() noexcept { SupportLog_Event((Fire ? "bkx68.worker_fault" : "he80.worker_fault"), 1); }
        void SetPresence(bool present, bool busy) { present_.store(present); busy_.store(busy); }
        bool Present() const { return present_.load(); }
        bool Connected() const { return connected_.load(); }
        bool Owns(std::uint16_t code) const { return values_.Owns(code); }
        std::uint16_t Get(std::uint16_t code) const { return values_.Read(code, GetTickCount64(), kReadWindowMs, Fire).milli; }
        float GetDepth(std::uint16_t code) const { return values_.ReadDepth(code, GetTickCount64(), kReadWindowMs, Fire).value; }
        void Observe(halljoy::observation::Sink sink) const { values_.Observations(sink); }

        void Telemetry(const Target& source, NativeAnalogBackendTelemetry& out) const {
            out.present = Present();
            out.connected = Connected();
            out.accessBusy = busy_.load();
            out.vendorId = source.vid;
            out.productId = source.pid;
            out.usagePage = source.page;
            out.usage = source.usage;
            out.inputReportBytes = out.outputReportBytes = kReportBytes;
            out.mappedKeys = out.connected ? kKeys : 0;
            out.verifiedLayoutToken = out.connected ? kToken : 0;
            out.activeKeys = active_.load();
            out.successfulUpdates = updates_.load();
            out.failedUpdates = failures_.load();
            const auto last = last_.load(), now = GetTickCount64();
            if (last && last <= now) out.lastUpdateAgeMs = static_cast<std::uint32_t>(now - last);
            wcscpy_s(out.deviceName, kName);
        }

    private:
        halljoy::physical_analog::Publication values_;
        std::atomic<bool> present_{false}, connected_{false}, busy_{false};
        std::atomic<unsigned> active_{0};
        std::atomic<std::uint64_t> last_{0}, updates_{0}, failures_{0};
    };

    static const NativeAnalogBackendDescriptor& Descriptor() {
        static PolledHidRoutes<Driver> route;
        static const NativeAnalogBackendDescriptor descriptor{
            kNativeAnalogBackendAbiVersion, sizeof(NativeAnalogBackendDescriptor),
            Fire ? "fire-phoenix-bk-x68" : "epomaker-he80", kName, kProtocol, NativeAnalogStartPhase::BeforeUap,
            NativeAnalogBackendFlag_StreamTransport | NativeAnalogBackendFlag_ReadOnlyProbe,
            +[] { return route.Prepare(); },
            +[] { return route.Start(); },
            +[](halljoy::lifecycle::GenerationId generation) { return route.Stop(generation); },
            nullptr,
            +[] { return route.Present(); },
            +[] { return route.Connected(); },
            +[](std::uint16_t hid) { return route.Owns(hid); },
            +[](std::uint16_t hid) { return route.Get(hid); },
            +[](NativeAnalogBackendTelemetry* out) { route.Telemetry(out); },
            nullptr,
            +[](halljoy::observation::Sink sink) { route.Observe(sink); },
            +[](std::span<const std::string> paths) { route.ReprobeBeforeUapRestart(paths); },
            +[](std::uint16_t hid) { return route.GetDepth(hid); }
        };
        return descriptor;
    }

    // Synthetic frames follow the vendor SDK for Fire Phoenix and the published
    // hardware probe for HE80. No device is opened by either replay.
    struct Replay {
        explicit Replay(std::initializer_list<Packet> script) : packets(script) {}
        std::vector<Packet> packets;
        std::size_t next = 0;
        std::vector<unsigned> writes;
        std::uint64_t clock = 1000;
        DWORD openError = 0, startError = 0;
        bool control = false, requireControl = false;

        DWORD OpenError() const { return openError; }
        void UseControl() { control = true; }
        std::uint64_t Now() const { return clock; }
        DWORD Write(std::uint8_t command, HANDLE) {
            Packet bytes{};
            if (!halljoy_sonix_request_v1(kPid, command, bytes.data()) ||
                bytes[1] != 0xaa || bytes[2] != command || bytes[7] != static_cast<std::uint8_t>(!Fire || command == 0x10))
                return ERROR_INVALID_DATA;
            writes.push_back(command);
            if (command == 0x10 && requireControl && !control) return ERROR_NOT_SUPPORTED;
            return command == 0x66 ? startError : ERROR_SUCCESS;
        }
        DWORD Read(Packet& packet, DWORD& size, DWORD wait, HANDLE) {
            if (next == packets.size()) {
                clock += wait == INFINITE ? 1 : wait;
                return writes.back() == 0x66 ? ERROR_DEVICE_NOT_CONNECTED : ERROR_TIMEOUT;
            }
            packet = packets[next++];
            if (!packet[1]) {
                clock += 51; // Lost reports, without advancing another key's freshness.
                return ERROR_TIMEOUT;
            }
            clock += 2;
            size = static_cast<DWORD>(packet.size());
            return ERROR_SUCCESS;
        }
    };

    static Packet Info() {
        Packet info{};
        info[1] = 0x55; info[2] = 0x10; info[3] = 48;
        info[13] = 0x45; info[14] = 0x0c; info[15] = static_cast<std::uint8_t>(kPid); info[16] = 0x80;
        info[17] = 17; info[18] = 1;
        return info;
    }

    static Packet Travel(std::uint8_t slot, std::uint16_t depth, std::uint8_t status = 0) {
        Packet packet{};
        packet[1] = 0x55; packet[2] = 0xfb; packet[3] = slot; packet[4] = status;
        packet[11] = static_cast<std::uint8_t>(depth);
        packet[12] = static_cast<std::uint8_t>(depth >> 8);
        packet[13] = Fire ? 34 : 38;
        return packet;
    }

    static bool ReplayStream(bool alternate) {
        auto info = Info();
        if (Fire) {
            Packet inactive{};
            std::uint8_t slot = 0;
            float depth = 1;
            if (halljoy_sonix_request_v1(kPid, 0x64, inactive.data()) ||
                halljoy_sonix_request_v1(kPid, 0x69, inactive.data()) ||
                halljoy_sonix_sample_v1(kPid, Travel(16, 300).data(), kReportBytes, &slot, &depth) ||
                halljoy_sonix_sample_v1(kPid, Travel(34, 300).data(), 8, &slot, &depth)) return false;
        }
        if (alternate) info[17] = 31; // Firmware revision is not a gate.
        Replay replay{info, Travel(34, 0), Travel(34, Fire ? 170 : 190, 2), Travel(49, 400),
            Travel(103, Fire ? 85 : 95), Travel(34, Fire ? 170 : 190, 2), Travel(49, 0), Travel(103, 0),
            alternate ? Packet{} : Travel(34, 0)};
        if (Fire && alternate) {
            replay.packets.push_back(Travel(49, 0));
            replay.packets.push_back(Travel(34, 0));
        }
        replay.requireControl = alternate;
        if (ReadIdentity(replay, nullptr)) return false;
        halljoy::physical_analog::Publication publication;
        Samples samples(publication);
        unsigned validCount = 0;
        bool zeroFirst = false, independent = false, padMoves = false, thumbReleased = false;
        halljoy::configured_xusb::PadConfiguration config{};
        config.axes[0] = AxisBinding::Single(4, 7);
        config.axes[1] = AxisBinding::Single(22, 26);
        halljoy::configured_xusb::BuilderState padState{};
        const auto error = ReadStream(replay, samples, nullptr, [&](bool valid, bool, unsigned, std::uint64_t now) {
            validCount += valid;
            const auto w = publication.Read(26, now, kReadWindowMs, Fire).milli;
            const auto a = publication.Read(4, now, kReadWindowMs, Fire).milli;
            if (validCount == 1) zeroFirst = !w && !a;
            if (validCount == 6) independent = w == 500 && a == 0 && publication.Read(73, now, kReadWindowMs, Fire).milli == 250;
            halljoy::configured_xusb::InputValues input{};
            input.filtered[26] = w / 1000.0f;
            input.filtered[4] = a / 1000.0f;
            const auto pad = halljoy::configured_xusb::BuildReport(config, input, padState);
            padMoves |= pad.leftStickX == -32768 && pad.leftStickY == 16384;
            if (Fire && alternate && validCount == 8)
                independent &= w == 500 && pad.leftStickY == 16384;
            thumbReleased = !pad.leftStickX && !pad.leftStickY;
        }, [&] { publication.Clear(); });
        const auto commands = alternate ? std::vector<unsigned>{0x10,0x10,0x66,0x67}
                                        : std::vector<unsigned>{0x10,0x66,0x67};
        return error == ERROR_DEVICE_NOT_CONNECTED && replay.writes == commands &&
            zeroFirst && independent && padMoves && thumbReleased && samples.maximum == 3 &&
            samples.active == 0 && samples.releases == (alternate && !Fire ? 2u : 3u);
    }

    static bool TestQuietHold() {
        // Read through the production adapter, including its legacy and native
        // accessors. Simulate old samples without sleeping or opening a device.
        struct HoldReplay : Replay {
            Driver& driver;
            bool retained = true, cleared = false;
            explicit HoldReplay(Driver& source)
                : Replay({Info(), Travel(34, 127), Travel(49, 170), Packet{},
                          Travel(16, 0), Travel(49, 0), Packet{}, Travel(34, 127)}),
                  driver(source) {}

            DWORD Read(Packet& packet, DWORD& size, DWORD wait, HANDLE cancel) {
                if (this->next >= 3) {
                    const bool second = this->next < 6;
                    retained &= driver.Connected() && driver.GetDepth(26) == 127.0f / 340.0f &&
                        driver.Get(26) == 374 && driver.GetDepth(4) == (second ? 0.5f : 0.0f);
                }
                if (this->next == 3) this->clock += 168; // 219 ms including the scripted timeout.
                if (this->next == 6) this->clock += 10000;
                return Replay::Read(packet, size, wait, cancel);
            }
            DWORD Write(std::uint8_t command, HANDLE cancel) {
                if (command == 0x67)
                    cleared = !driver.Connected() && !driver.Owns(26) && !driver.GetDepth(26);
                return Replay::Write(command, cancel);
            }
        };
        Driver driver;
        HoldReplay io(driver);
        if (ReadIdentity(io, nullptr) || driver.RunStream(io, nullptr) != ERROR_DEVICE_NOT_CONNECTED ||
            !io.retained || !io.cleared || io.writes != std::vector<unsigned>{0x10,0x66,0x67})
            return false;
        Replay reconnect{Info(), Travel(49, 0)};
        return !ReadIdentity(reconnect, nullptr) &&
            driver.RunStream(reconnect, nullptr) == ERROR_DEVICE_NOT_CONNECTED &&
            !driver.GetDepth(26) && !driver.Connected();
    }

    static bool TestLayout() {
        if (!KeyboardLayout_InitOverlayTestPresets()) return false;
        KeyboardLayout_SetAutomatic(true);
        BackendAnalogTelemetry t{};
        t.deviceCount = t.nativeProtocolCount = t.nativeIdentityDeviceCount = 1;
        auto& native = t.nativeProtocols[0];
        native.protocol = static_cast<std::uint16_t>(kProtocol);
        native.connected = true;
        native.vendorId = 0x0c45;
        native.productId = kPid;
        KeyboardLayout_UpdateAutomatic(true, t);
        if (KeyboardLayout_IsAutomaticLocked()) return false;
        native.verifiedLayoutToken = kToken;
        KeyboardLayout_UpdateAutomatic(true, t);
        if (!KeyboardLayout_IsAutomaticLocked() || KeyboardLayout_Count() != kKeys ||
            wcscmp(KeyboardLayout_GetPresetName(KeyboardLayout_GetCurrentPresetIndex()), Fire ? L"Fire Phoenix BK-X68 ANSI" : L"EPOMAKER HE80 ANSI"))
            return false;
        std::array<bool, halljoy::keycode::kCount> hids{};
        for (unsigned slot = 0; slot < kSlots; ++slot)
            hids[halljoy_sonix_hid_v1(kPid, static_cast<std::uint8_t>(slot))] = true;
        for (int i = 0; i < KeyboardLayout_Count(); ++i)
            if (!hids[KeyboardLayout_Data()[i].hid]) return false;
        using namespace halljoy::keyboard_support;
        return NativeNotice(native.protocol, kToken, true, native.productId) != 0 &&
            NativeNotice(native.protocol, 0, true, native.productId) == 0;
    }

    static bool NegativeCases() {
        HIDP_CAPS caps{};
        caps.UsagePage = 0xff68; caps.Usage = 0x61;
        caps.InputReportByteLength = caps.OutputReportByteLength = kReportBytes;
        if (!Collection(0x0c45, kPid, caps) || Collection(0x0c45, Fire ? 0x8092 : 0x80cc, caps) ||
            !NamedProduct(Fire ? L"BK-X68" : L"Epomaker HE80")) return false;
        caps.Usage = 0x62;
        if (Collection(0x0c45, kPid, caps)) return false;
        caps.Usage = 0x61;
        caps.OutputReportByteLength = 4097;
        if (Collection(0x0c45, kPid, caps)) return false;
        Target sharedId{};
        sharedId.productName = Fire ? L"Alumix 104 Arita WL" : L"CIDOO C60";
        if (Driver::Probe(sharedId)) return false;
        sharedId.productName = Fire ? L"BK-X68 ULTRA" : L"VARO VM87HE";
        if (Driver::Probe(sharedId)) return false;

        Replay busy{};
        busy.openError = ERROR_SHARING_VIOLATION;
        if (ReadIdentity(busy, nullptr) != ERROR_SHARING_VIOLATION || !busy.writes.empty()) return false;
        auto wrong = Info();
        wrong[15] ^= 1;
        Replay wrongId{wrong};
        auto malformed = Info();
        malformed[4] = 1;
        Replay wrongEnvelope{malformed};
        Replay unanswered{};
        if (ReadIdentity(wrongId, nullptr) != ERROR_INVALID_DATA || wrongId.writes != std::vector<unsigned>{0x10} ||
            ReadIdentity(wrongEnvelope, nullptr) != ERROR_INVALID_DATA || wrongEnvelope.writes != std::vector<unsigned>{0x10} ||
            ReadIdentity(unanswered, nullptr) != ERROR_TIMEOUT || unanswered.writes != std::vector<unsigned>{0x10,0x10})
            return false;

        halljoy::physical_analog::Publication publication;
        Samples samples(publication);
        const auto ignore = [](bool, bool, unsigned, std::uint64_t) {};
        Replay startFailure{};
        startFailure.startError = ERROR_WRITE_FAULT;
        if (ReadStream(startFailure, samples, nullptr, ignore, [] {}) != ERROR_WRITE_FAULT ||
            startFailure.writes != std::vector<unsigned>{0x66,0x67}) return false;
        Handle stop(CreateEventW(nullptr, TRUE, TRUE, nullptr));
        Replay cancelled{};
        return stop.Valid() && ReadStream(cancelled, samples, stop.value, ignore, [] {}) == ERROR_OPERATION_ABORTED &&
            cancelled.writes.empty();
    }
    static int Test() {
        if (!ReplayStream(false)) return 61;
        if (!ReplayStream(true)) return 62;
        if (!NegativeCases()) return 63;
        if (!TestLayout()) return 64;
        if constexpr (Fire) {
            if (!TestQuietHold()) return 65;
        }
        constexpr auto result = Fire
            ? "BKX68_SELF_TEST=PASS scenarios=3 quiet_hold=1 clear_before_stop=1 negatives=8 proof_to_subscribe=1 first_sample=1 multikey=1 release=1 cleanup=1 automatic_layout=1 hardware_opened=0\n"
            : "HE80_SELF_TEST=PASS scenarios=2 negatives=8 proof_to_subscribe=1 first_sample=1 multikey=1 release=1 cleanup=1 automatic_layout=1 hardware_opened=0\n";
        DWORD bytes = 0;
        WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), result, static_cast<DWORD>(lstrlenA(result)), &bytes, nullptr);
        return 0;
    }
};
} // namespace

const NativeAnalogBackendDescriptor& EpomakerHe80_GetNativeBackendDescriptor() {
    return Sonix<false>::Descriptor();
}

const NativeAnalogBackendDescriptor& FirePhoenixBkX68_GetNativeBackendDescriptor() {
    return Sonix<true>::Descriptor();
}

int EpomakerHe80_Test() { return Sonix<false>::Test(); }
int FirePhoenixBkX68_Test() { return Sonix<true>::Test(); }
