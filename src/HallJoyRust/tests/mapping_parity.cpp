#include "halljoy_mapping_cpp.h"

#include <array>
#include <cassert>
#include <chrono>
#include <cstdlib>
#include <iostream>
#include <limits>
#include <random>
#include <string_view>

namespace
{
using namespace halljoy::configured_xusb;

struct Replay
{
    PadConfiguration config{};
    InputValues input{};
    BuilderState cppState{};
    BuilderState rustState{};
    unsigned frames = 0;

    void Check()
    {
        const auto expected = BuildReport(config, input, cppState);
        halljoy::controller::VirtualControllerFrameV1 actual{};
        if (!halljoy::rust_mapping::TryBuild(config, input, rustState, actual) ||
            !halljoy::controller::FramesEqual(actual, expected) ||
            !halljoy::rust_mapping::StatesEqual(cppState, rustState))
        {
            std::cerr << "Rust/C++ controller report or state divergence at frame " << frames << '\n';
            std::abort();
        }
        ++frames;
    }
};

float AxisDepth(int code)
{
    return static_cast<float>(code) / (code < 0 ? 32768.0f : 32767.0f);
}

int Benchmark()
{
    PadConfiguration config{};
    config.axes[0] = AxisBinding::Single(4, 7);
    config.axes[1] = AxisBinding::Single(22, 26);
    config.triggers = {AxisKeys{8}, AxisKeys{9}};
    for (unsigned button = 0; button < 6; ++button)
        config.buttonMasks[button][0] = uint64_t{1} << (10 + button);
    config.snappyJoystick = true;
    config.lastKeyPriority = true;
    std::array<InputValues, 8> inputs{};
    for (std::size_t sample = 1; sample + 1 < inputs.size(); ++sample) {
        auto& input = inputs[sample];
        input.filtered[4] = 0.6f;
        input.filtered[7] = static_cast<float>(sample) / 8.0f;
        input.filtered[26] = 0.7f;
        input.filtered[8] = 0.35f;
        input.filtered[10 + sample % 6] = 0.8f;
        input.actionFiltered[8] = input.filtered.data();
    }

    const auto measure = [&](auto build) {
        constexpr unsigned iterations = 100000;
        BuilderState state{};
        uint64_t checksum = 0;
        const auto start = std::chrono::steady_clock::now();
        for (unsigned i = 0; i < iterations; ++i) {
            const auto frame = build(config, inputs[i % inputs.size()], state);
            checksum += frame.buttons + frame.leftTrigger + static_cast<uint16_t>(frame.leftStickX);
        }
        const auto elapsed = std::chrono::steady_clock::now() - start;
        return std::pair{std::chrono::duration<double, std::nano>(elapsed).count() / iterations, checksum};
    };
    const auto cpp = [](const auto& mapping, const auto& input, auto& state) {
        return BuildReport(mapping, input, state);
    };
    const auto rust = [](const auto& mapping, const auto& input, auto& state) {
        halljoy::controller::VirtualControllerFrameV1 frame{};
        if (!halljoy::rust_mapping::TryBuild(mapping, input, state, frame)) std::abort();
        return frame;
    };
    const auto cppWarmup = measure(cpp);
    const auto rustWarmup = measure(rust);
    if (cppWarmup.second != rustWarmup.second) return 1;

    std::array<double, 9> cppSamples{}, rustSamples{};
    for (std::size_t i = 0; i < cppSamples.size(); ++i) {
        const auto first = i % 2 == 0 ? measure(cpp) : measure(rust);
        const auto second = i % 2 == 0 ? measure(rust) : measure(cpp);
        if (first.second != second.second || first.second != cppWarmup.second) return 2;
        cppSamples[i] = i % 2 == 0 ? first.first : second.first;
        rustSamples[i] = i % 2 == 0 ? second.first : first.first;
    }
    std::ranges::sort(cppSamples);
    std::ranges::sort(rustSamples);
    std::cout << "RUST_MAPPING_BENCH cpp_median_ns=" << cppSamples[4]
        << " rust_median_ns=" << rustSamples[4]
        << " cpp_range_ns=" << cppSamples.front() << ',' << cppSamples.back()
        << " rust_range_ns=" << rustSamples.front() << ',' << rustSamples.back() << '\n';
    return 0;
}
}

int main(int argc, char** argv)
{
    if (argc == 2 && std::string_view(argv[1]) == "--benchmark") return Benchmark();
    if (argc != 1) return 3;
    Replay replay;
    for (auto& axis : replay.config.axes)
        axis = AxisBinding::Single(4, 7);
    for (int code = -32768; code <= 32767; ++code)
    {
        replay.input.filtered[4] = code < 0 ? -AxisDepth(code) : 0;
        replay.input.filtered[7] = code > 0 ? AxisDepth(code) : 0;
        replay.Check();
    }

    constexpr std::array<float, 18> depths{0.0f, -0.0f, -0.25f, 0.0001f, 0.001f,
        0.0999f, 0.1f, 0.1001f, 0.251f, 0.5f, 0.502f, 0.8f, 0.95f, 1.0f, 2.0f,
        std::numeric_limits<float>::quiet_NaN(), std::numeric_limits<float>::infinity(),
        -std::numeric_limits<float>::infinity()};
    constexpr std::array<uint16_t, 9> keys{4, 7, 63, 64, 255, 0x409, 0x483, 0x484, 0xffff};
    std::array<float, halljoy::keycode::kCount> alternate{};
    std::mt19937 rng(60719);
    for (unsigned mode = 0; mode < 4; ++mode)
    {
        replay.cppState = {};
        replay.rustState = {};
        replay.input = {};
        replay.config.snappyJoystick = (mode & 1) != 0;
        replay.config.lastKeyPriority = (mode & 2) != 0;
        for (auto& axis : replay.config.axes)
        {
            axis.minusHids = {4, 0x483, 0, 0x484};
            axis.plusHids = {7, 64, 0xffff, 63};
            axis.minusCompound = 0b0011;
            axis.plusCompound = 0b1010;
        }
        replay.config.triggers = {AxisKeys{63, 255, 7}, AxisKeys{64, 0x409, 4}};
        replay.config.triggerCompound = {0b011, 0b101};
        for (std::size_t button = 0; button < kButtonCount; ++button)
        {
            const auto key = keys[button % 8];
            replay.config.buttonMasks[button][key / 64] |= uint64_t{1} << (key % 64);
            replay.config.buttonMasks[button].back() |= uint64_t{1} << 63;
        }
        replay.Check();
        for (unsigned step = 0; step < 2048; ++step)
        {
            for (const auto key : keys)
            {
                if (key >= replay.input.filtered.size())
                    continue;
                replay.input.filtered[key] = depths[rng() % depths.size()];
                replay.input.buttonThresholds[key] = depths[rng() % depths.size()];
                alternate[key] = depths[rng() % depths.size()];
            }
            for (auto& row : replay.input.actionFiltered)
                row = (rng() & 1) ? alternate.data() : nullptr;
            replay.input.mouseEnabled = (rng() & 1) != 0;
            replay.input.mouseTarget = static_cast<uint8_t>(rng() % 3);
            replay.input.mouseX = depths[rng() % depths.size()];
            replay.input.mouseY = depths[rng() % depths.size()];
            replay.config.lastKeyPrioritySensitivity = depths[(step / 128) % depths.size()];
            replay.Check();
        }
        replay.input = {};
        replay.Check();
    }

    HallJoyMappingConfigV1 config{};
    HallJoyMappingInputV1 missingRows{};
    HallJoyMappingStateV1 state{};
    HallJoyMappingFrameV1 output{};
    state.last_direction[0] = -1;
    output.buttons = 1;
    assert(halljoy_rust_build_frame_v1(nullptr, nullptr, &state, &output) == 0);
    assert(halljoy_rust_build_frame_v1(&config, &missingRows, &state, &output) == 0);
    assert(state.last_direction[0] == -1 && output.buttons == 1);

    std::cout << "RUST_MAPPING_PARITY=PASS frames=" << replay.frames << '\n';
}
