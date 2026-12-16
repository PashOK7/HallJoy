#include "bindings.h"

#include <array>
#include <atomic>
#include <cstdint>
#include <algorithm>

#include "analog_key_codes.h"
#include "mouse_bind_codes.h"
#if defined(HALLJOY_RUST_MAPPING)
#include "halljoy_mouse_wheel.h"
#include "halljoy_mapping.h"
extern "C" void halljoy_remap_index_v1(const HallJoyMappingConfigV1& config,
    std::uint32_t (&index)[HALLJOY_MAPPING_KEY_COUNT]);
#endif

#if defined(_MSC_VER)
#include <intrin.h>
#endif

static int AxisIdx(Axis a) { return (int)a; }
static int TrigIdx(Trigger t) { return (int)t; }
static int BtnIdx(GameButton b) { return (int)b; }

static bool IsValidPadIndex(int padIndex)
{
    return padIndex >= 0 && padIndex < BINDINGS_MAX_GAMEPADS;
}

// Thread-safe storage (backend thread reads, UI thread writes).
// Axis keys: one slot per key, per pad, per axis, per side (0 = minus, 1 = plus).
// Store the membership with its HID so a reader cannot pair the group flag
// with a different key when the UI changes the slot.
constexpr std::uint16_t kCompoundSlot = 0x8000;
static_assert(halljoy::keycode::kCount <= kCompoundSlot);
using AnalogKeySlots = std::array<std::atomic<std::uint16_t>, BINDINGS_MAX_AXIS_KEYS>;
static std::array<std::array<std::array<AnalogKeySlots, 2>, 4>, BINDINGS_MAX_GAMEPADS> g_axisKeys{};
static std::array<std::array<AnalogKeySlots, 2>, BINDINGS_MAX_GAMEPADS> g_triggers{}; // LT,RT

// Buttons: 15 buttons * complete HallJoy key-code bitset.
static std::array<std::array<std::array<std::atomic<uint64_t>,
    halljoy::keycode::kMaskChunkCount>, 15>, BINDINGS_MAX_GAMEPADS> g_btnMask{};
// Pad accent/color identity (1..4), kept separate from pad index so removing a middle pad
// does not force remaining pads to change visual identity.
static std::array<int, BINDINGS_MAX_GAMEPADS> g_padStyle{ 1, 2, 3, 4 };

static int ClampStyleVariant(int v) { return std::clamp(v, 1, BINDINGS_MAX_GAMEPADS); }

// Each reader rebuilds lazily after publication. A profile can write many
// slots without rebuilding an index between any two stores.
#if defined(HALLJOY_RUST_MAPPING)
static std::atomic<std::uint64_t> g_bindingRevision{1};
#endif
static void InvalidateActionIndex() noexcept
{
#if defined(HALLJOY_RUST_MAPPING)
    g_bindingRevision.fetch_add(1, std::memory_order_release);
#endif
}

// ---- Axis keys (ordered, compact, unique per side) ----
static AxisKeys LoadSide(const AnalogKeySlots& slots, std::uint8_t* compound = nullptr)
{
    AxisKeys keys{};
    std::uint8_t mask = 0;
    for (std::size_t i = 0; i < slots.size(); ++i) {
        const auto value = slots[i].load(std::memory_order_acquire);
        keys[i] = value & ~kCompoundSlot;
        if (value & kCompoundSlot) mask |= static_cast<std::uint8_t>(1u << i);
    }
    if (compound) *compound = mask;
    return keys;
}

#if defined(HALLJOY_RUST_MAPPING)
static std::atomic<uint32_t> g_analogWheelPads{0};

// Up/down availability occupies one bit per pad. The remaining bits store
// one paired-wheel flag per stick axis, in pad order.
static constexpr unsigned kWheelPairShift = 2 * BINDINGS_MAX_GAMEPADS;
static constexpr unsigned kStickAxisCount = 4;
static_assert(kWheelPairShift + kStickAxisCount * BINDINGS_MAX_GAMEPADS <= 32);

static unsigned WheelDirections(const AnalogKeySlots& slots)
{
    unsigned directions = 0;
    for (const auto& slot : slots) {
        const auto hid = slot.load(std::memory_order_relaxed) & ~kCompoundSlot;
        if (hid == kMouseBindHidWheelUp) directions |= 1u;
        else if (hid == kMouseBindHidWheelDown) directions |= 2u;
    }
    return directions;
}

static void PublishAnalogWheelPads()
{
    uint32_t mask = 0;
    for (unsigned pad = 0; pad < BINDINGS_MAX_GAMEPADS; ++pad) {
        unsigned directions = 0;
        for (unsigned i = 0; i < kStickAxisCount; ++i) {
            const auto& axis = g_axisKeys[pad][i];
            const unsigned minus = WheelDirections(axis[0]);
            const unsigned plus = WheelDirections(axis[1]);
            directions |= minus | plus;
            const bool upOnPlus = (plus & 1u) && (minus & 2u);
            const bool upOnMinus = (minus & 1u) && (plus & 2u);
            if (upOnPlus != upOnMinus)
                mask |= 1u << (kWheelPairShift + pad * kStickAxisCount + i);
        }
        for (const auto& trigger : g_triggers[pad]) directions |= WheelDirections(trigger);
        if (directions & 1u) mask |= 1u << pad;
        if (directions & 2u) mask |= 1u << (pad + BINDINGS_MAX_GAMEPADS);
    }
    g_analogWheelPads.store(mask, std::memory_order_release);
}

unsigned Bindings_GetAnalogWheelDirections(int padCount) noexcept
{
    const unsigned count = std::clamp(padCount, 0, BINDINGS_MAX_GAMEPADS);
    const auto activePads = (1u << count) - 1u;
    const auto pads = g_analogWheelPads.load(std::memory_order_acquire);
    const bool up = (pads & activePads) != 0;
    const bool down = (pads & (activePads << BINDINGS_MAX_GAMEPADS)) != 0;
    const bool paired = ((pads >> kWheelPairShift) & ((1u << (kStickAxisCount * count)) - 1u)) != 0;
    return (up ? 1u : 0u) | (down ? 2u : 0u) | (paired ? kAnalogWheelPaired : 0u);
}

unsigned Bindings_GetPairedWheelAxes(int padIndex) noexcept
{
    if (!IsValidPadIndex(padIndex)) return 0;
    const auto pads = g_analogWheelPads.load(std::memory_order_acquire);
    return (pads >> (kWheelPairShift + padIndex * kStickAxisCount)) & ((1u << kStickAxisCount) - 1u);
}
#endif

static void StoreSide(AnalogKeySlots& slots, const AxisKeys& keys, std::uint8_t compound = 0)
{
#if defined(HALLJOY_RUST_MAPPING)
    std::uint8_t oldMask = 0;
    const auto previous = LoadSide(slots, &oldMask);
    if (previous == keys && oldMask == compound) return;
    const auto has = [](const AxisKeys& side, uint16_t key) {
        return std::find(side.begin(), side.end(), key) != side.end();
    };
#endif
    for (std::size_t i = 0; i < keys.size(); ++i)
        slots[i].store(keys[i] && (compound & (1u << i)) ? keys[i] | kCompoundSlot : keys[i],
            std::memory_order_release);
    InvalidateActionIndex();
#if defined(HALLJOY_RUST_MAPPING)
    if (has(previous, kMouseBindHidWheelUp) != has(keys, kMouseBindHidWheelUp) ||
        has(previous, kMouseBindHidWheelDown) != has(keys, kMouseBindHidWheelDown)) {
        halljoy_mouse_wheel_reset_v1();
        PublishAnalogWheelPads();
    }
#endif
}

static bool Contains(const AxisKeys& keys, std::uint16_t hid)
{
    return std::find(keys.begin(), keys.end(), hid) != keys.end();
}

static bool AddKey(AnalogKeySlots& slots, std::uint16_t hid, bool compound = false)
{
    if (!halljoy::keycode::IsSupported(hid)) return false;
    std::uint8_t mask = 0;
    auto keys = LoadSide(slots, &mask);
    auto slot = std::find(keys.begin(), keys.end(), hid);
    if (slot == keys.end()) slot = std::find(keys.begin(), keys.end(), 0);
    if (slot == keys.end()) return false;
    *slot = hid;
    if (compound) mask |= static_cast<std::uint8_t>(1u << (slot - keys.begin()));
    StoreSide(slots, keys, mask);
    return true;
}

static void RemoveSide(AnalogKeySlots& slots, std::uint16_t hid)
{
    if (!hid) return;
    std::uint8_t mask = 0;
    auto keys = LoadSide(slots, &mask);
    const auto found = std::find(keys.begin(), keys.end(), hid);
    if (found == keys.end()) return;
    const unsigned below = (1u << (found - keys.begin())) - 1;
    std::move(found + 1, keys.end(), found);
    keys.back() = 0;
    StoreSide(slots, keys, static_cast<std::uint8_t>((mask & below) | ((mask >> 1) & ~below)));
}

// ---- Axes ----
void Bindings_SetAxisMinusForPad(int padIndex, Axis a, uint16_t hid)
{
    if (!IsValidPadIndex(padIndex)) return;
    StoreSide(g_axisKeys[(size_t)padIndex][AxisIdx(a)][0], AxisKeys{hid}, 1);
}

void Bindings_SetAxisPlusForPad(int padIndex, Axis a, uint16_t hid)
{
    if (!IsValidPadIndex(padIndex)) return;
    StoreSide(g_axisKeys[(size_t)padIndex][AxisIdx(a)][1], AxisKeys{hid}, 1);
}

bool Bindings_AddAxisMinusForPad(int padIndex, Axis a, uint16_t hid, bool compound)
{
    return IsValidPadIndex(padIndex) && AddKey(g_axisKeys[(size_t)padIndex][AxisIdx(a)][0], hid, compound);
}

bool Bindings_AddAxisPlusForPad(int padIndex, Axis a, uint16_t hid, bool compound)
{
    return IsValidPadIndex(padIndex) && AddKey(g_axisKeys[(size_t)padIndex][AxisIdx(a)][1], hid, compound);
}

static bool MoveKey(AnalogKeySlots& slots, std::uint16_t source, std::uint16_t destination)
{
    if (!source || !halljoy::keycode::IsSupported(destination)) return false;
    std::uint8_t mask = 0;
    auto keys = LoadSide(slots, &mask);
    const auto found = std::find(keys.begin(), keys.end(), source);
    if (found == keys.end()) return false;
    if (source == destination) return true;
    if (Contains(keys, destination))
        RemoveSide(slots, source);
    else
    {
        *found = destination;
        StoreSide(slots, keys, mask);
    }
    return true;
}

bool Bindings_MoveAxisKeyForPad(int padIndex, Axis a, bool minusSide,
    std::uint16_t source, std::uint16_t destination)
{
    return IsValidPadIndex(padIndex) &&
        MoveKey(g_axisKeys[padIndex][AxisIdx(a)][minusSide ? 0 : 1], source, destination);
}

void Bindings_RemoveAxisMinusForPad(int padIndex, Axis a, uint16_t hid)
{
    if (!IsValidPadIndex(padIndex)) return;
    RemoveSide(g_axisKeys[(size_t)padIndex][AxisIdx(a)][0], hid);
}

void Bindings_RemoveAxisPlusForPad(int padIndex, Axis a, uint16_t hid)
{
    if (!IsValidPadIndex(padIndex)) return;
    RemoveSide(g_axisKeys[(size_t)padIndex][AxisIdx(a)][1], hid);
}

void Bindings_RemoveAxisKeyForPad(int padIndex, Axis a, uint16_t hid)
{
    Bindings_RemoveAxisMinusForPad(padIndex, a, hid);
    Bindings_RemoveAxisPlusForPad(padIndex, a, hid);
}

AxisBinding Bindings_GetAxisForPad(int padIndex, Axis a)
{
    if (!IsValidPadIndex(padIndex)) return AxisBinding{};
    AxisBinding binding{};
    binding.minusHids = LoadSide(g_axisKeys[(size_t)padIndex][AxisIdx(a)][0], &binding.minusCompound);
    binding.plusHids = LoadSide(g_axisKeys[(size_t)padIndex][AxisIdx(a)][1], &binding.plusCompound);
    return binding;
}

void Bindings_SetAxisMinus(Axis a, uint16_t hid) { Bindings_SetAxisMinusForPad(0, a, hid); }
void Bindings_SetAxisPlus(Axis a, uint16_t hid) { Bindings_SetAxisPlusForPad(0, a, hid); }
AxisBinding Bindings_GetAxis(Axis a) { return Bindings_GetAxisForPad(0, a); }

// ---- Triggers ----
void Bindings_SetTriggerForPad(int padIndex, Trigger t, uint16_t hid)
{
    if (!IsValidPadIndex(padIndex)) return;
    StoreSide(g_triggers[(size_t)padIndex][TrigIdx(t)], AxisKeys{hid}, 1);
}

bool Bindings_AddTriggerForPad(int padIndex, Trigger t, uint16_t hid, bool compound)
{
    return IsValidPadIndex(padIndex) && AddKey(g_triggers[(size_t)padIndex][TrigIdx(t)], hid, compound);
}

bool Bindings_MoveTriggerKeyForPad(int padIndex, Trigger t, uint16_t source, uint16_t destination)
{
    return IsValidPadIndex(padIndex) && MoveKey(g_triggers[(size_t)padIndex][TrigIdx(t)], source, destination);
}

void Bindings_RemoveTriggerKeyForPad(int padIndex, Trigger t, uint16_t hid)
{
    if (!IsValidPadIndex(padIndex)) return;
    RemoveSide(g_triggers[(size_t)padIndex][TrigIdx(t)], hid);
}

bool Bindings_TriggerHasHidForPad(int padIndex, Trigger t, uint16_t hid)
{
    return hid && Contains(Bindings_GetTriggerKeysForPad(padIndex, t), hid);
}

AxisKeys Bindings_GetTriggerKeysForPad(int padIndex, Trigger t, std::uint8_t* compound)
{
    if (IsValidPadIndex(padIndex)) return LoadSide(g_triggers[(size_t)padIndex][TrigIdx(t)], compound);
    if (compound) *compound = 0;
    return {};
}

uint16_t Bindings_GetTriggerForPad(int padIndex, Trigger t)
{
    if (!IsValidPadIndex(padIndex)) return 0;
    return g_triggers[(size_t)padIndex][TrigIdx(t)][0].load(std::memory_order_acquire) & ~kCompoundSlot;
}

void Bindings_SetTrigger(Trigger t, uint16_t hid) { Bindings_SetTriggerForPad(0, t, hid); }
uint16_t Bindings_GetTrigger(Trigger t) { return Bindings_GetTriggerForPad(0, t); }

// ---- Buttons (bitmask HID<256) ----
static bool HidToChunkBit(uint16_t hid, int& outChunk, int& outBit)
{
    if (!halljoy::keycode::IsSupported(hid)) return false;
    outChunk = (int)(hid / 64);
    outBit = (int)(hid % 64);
    return true;
}

void Bindings_AddButtonHidForPad(int padIndex, GameButton b, uint16_t hid)
{
    if (!IsValidPadIndex(padIndex)) return;
    int chunk = 0, bit = 0;
    if (!HidToChunkBit(hid, chunk, bit)) return;

    const auto bitMask = 1ULL << bit;
    const auto old = g_btnMask[(size_t)padIndex][BtnIdx(b)][chunk].fetch_or(bitMask, std::memory_order_release);
    if (!(old & bitMask)) InvalidateActionIndex();
}

void Bindings_RemoveButtonHidForPad(int padIndex, GameButton b, uint16_t hid)
{
    if (!IsValidPadIndex(padIndex)) return;
    int chunk = 0, bit = 0;
    if (!HidToChunkBit(hid, chunk, bit)) return;

    const auto bitMask = 1ULL << bit;
    const auto old = g_btnMask[(size_t)padIndex][BtnIdx(b)][chunk].fetch_and(~bitMask, std::memory_order_release);
    if (old & bitMask) InvalidateActionIndex();
}

bool Bindings_ButtonHasHidForPad(int padIndex, GameButton b, uint16_t hid)
{
    if (!IsValidPadIndex(padIndex)) return false;
    int chunk = 0, bit = 0;
    if (!HidToChunkBit(hid, chunk, bit)) return false;

    uint64_t m = g_btnMask[(size_t)padIndex][BtnIdx(b)][chunk].load(std::memory_order_acquire);
    return (m & (1ULL << bit)) != 0;
}

uint64_t Bindings_GetButtonMaskChunkForPad(int padIndex, GameButton b, int chunk)
{
    if (!IsValidPadIndex(padIndex)) return 0;
    if (chunk < 0 || static_cast<std::size_t>(chunk) >=
        halljoy::keycode::kMaskChunkCount) return 0;
    return g_btnMask[(size_t)padIndex][BtnIdx(b)][chunk].load(std::memory_order_acquire);
}

void Bindings_AddButtonHid(GameButton b, uint16_t hid) { Bindings_AddButtonHidForPad(0, b, hid); }
void Bindings_RemoveButtonHid(GameButton b, uint16_t hid) { Bindings_RemoveButtonHidForPad(0, b, hid); }
bool Bindings_ButtonHasHid(GameButton b, uint16_t hid) { return Bindings_ButtonHasHidForPad(0, b, hid); }
uint64_t Bindings_GetButtonMaskChunk(GameButton b, int chunk) { return Bindings_GetButtonMaskChunkForPad(0, b, chunk); }

// Legacy: return lowest HID set, or 0
static uint16_t FindLowestHidInMask(const std::array<std::atomic<uint64_t>,
    halljoy::keycode::kMaskChunkCount>& m)
{
    for (int chunk = 0; chunk < Bindings_GetButtonMaskChunkCount(); ++chunk)
    {
        uint64_t v = m[chunk].load(std::memory_order_acquire);
        if (!v) continue;

#if defined(_MSC_VER) && (defined(_M_X64) || defined(_M_ARM64))
        unsigned long idx = 0;
        _BitScanForward64(&idx, v);
        return (uint16_t)(chunk * 64 + (int)idx);
#else
        for (int bit = 0; bit < 64; ++bit)
            if (v & (1ULL << bit))
                return (uint16_t)(chunk * 64 + bit);
#endif
    }
    return 0;
}

uint16_t Bindings_GetButtonForPad(int padIndex, GameButton b)
{
    if (!IsValidPadIndex(padIndex)) return 0;
    return FindLowestHidInMask(g_btnMask[(size_t)padIndex][BtnIdx(b)]);
}

uint16_t Bindings_GetButton(GameButton b) { return Bindings_GetButtonForPad(0, b); }

int Bindings_GetButtonMaskChunkCount()
{
    return static_cast<int>(halljoy::keycode::kMaskChunkCount);
}

// ---- Clear HID from everywhere ----
void Bindings_ClearHidForPad(int padIndex, uint16_t hid)
{
    if (!IsValidPadIndex(padIndex)) return;
    if (!hid) return;

    // axes (every key of every direction)
    for (auto& axis : g_axisKeys[(size_t)padIndex])
        for (auto& side : axis)
            RemoveSide(side, hid);

    // triggers
    for (auto& t : g_triggers[(size_t)padIndex])
        RemoveSide(t, hid);

    // buttons (mask)
    if (halljoy::keycode::IsSupported(hid))
    {
        int chunk = (int)(hid / 64);
        int bit = (int)(hid % 64);
        uint64_t mask = ~(1ULL << bit);

        uint64_t previous = 0;
        for (auto& btn : g_btnMask[(size_t)padIndex])
            previous |= btn[chunk].fetch_and(mask, std::memory_order_release);
        if (previous & ~mask) InvalidateActionIndex();
    }
}

#if defined(HALLJOY_RUST_MAPPING)
static void ReadRemapConfig(int pad, HallJoyMappingConfigV1& config) noexcept
{
    for (int i = 0; i < HALLJOY_MAPPING_SIDES; ++i) {
        const auto& keys = i < 8 ? g_axisKeys[pad][i / 2][i % 2] : g_triggers[pad][i - 8];
        for (int k = 0; k < HALLJOY_MAPPING_SIDE_CAPACITY; ++k)
            config.sides[i][k] = keys[k].load(std::memory_order_acquire);
    }
    for (int b = 0; b < HALLJOY_MAPPING_BUTTONS; ++b)
        for (int c = 0; c < HALLJOY_MAPPING_MASK_CHUNKS; ++c)
            config.button_masks[b][c] = g_btnMask[pad][b][c].load(std::memory_order_acquire);
}

extern "C" unsigned halljoy_remap_edit_v1(HallJoyMappingConfigV1& config, unsigned action,
    std::uint16_t source, std::uint16_t target, bool copy, bool append);

bool Bindings_EditPad(int pad, unsigned action, std::uint16_t source, std::uint16_t target,
    bool copy, bool append) noexcept
{
    if (!IsValidPadIndex(pad) || (source && !halljoy::keycode::IsSupported(source))
        || (target && !halljoy::keycode::IsSupported(target))) return false;
    HallJoyMappingConfigV1 config{};
    ReadRemapConfig(pad, config);
    const auto previous = config;
    if (halljoy_remap_edit_v1(config, action, source, target, copy, append) != 1) return false;

    // Only the two endpoints can change button masks. Preserve the existing
    // wheel invalidation and compact side publication for axes and triggers.
    for (int i = 0; i < HALLJOY_MAPPING_SIDES; ++i) {
        if (std::equal(std::begin(config.sides[i]), std::end(config.sides[i]), previous.sides[i])) continue;
        AxisKeys keys{};
        std::uint8_t mask = 0;
        for (std::size_t j = 0; j < keys.size(); ++j) {
            keys[j] = config.sides[i][j] & ~kCompoundSlot;
            if (config.sides[i][j] & kCompoundSlot) mask |= static_cast<std::uint8_t>(1u << j);
        }
        StoreSide(i < 8 ? g_axisKeys[pad][i / 2][i % 2] : g_triggers[pad][i - 8], keys, mask);
    }
    bool changed = false;
    const auto publish = [&](unsigned chunk) {
        for (int b = 0; b < HALLJOY_MAPPING_BUTTONS; ++b) {
            const auto next = config.button_masks[b][chunk];
            if (previous.button_masks[b][chunk] == next) continue;
            g_btnMask[pad][b][chunk].store(next, std::memory_order_release);
            changed = true;
        }
    };
    publish(source / 64u);
    if (target / 64u != source / 64u) publish(target / 64u);
    if (changed) InvalidateActionIndex();
    return true;
}

std::uint32_t Bindings_ActionMaskForPad(int pad, std::uint16_t hid) noexcept
{
    static_assert(HALLJOY_MAPPING_SIDE_CAPACITY == BINDINGS_MAX_AXIS_KEYS);
    static_assert(HALLJOY_MAPPING_KEY_COUNT == halljoy::keycode::kCount);
    static_assert(HALLJOY_MAPPING_MASK_CHUNKS == halljoy::keycode::kMaskChunkCount);
    if (!IsValidPadIndex(pad) || !halljoy::keycode::IsSupported(hid)) return 0;
    struct Index {
        std::uint64_t revision;
        std::uint32_t masks[HALLJOY_MAPPING_KEY_COUNT];
    };
    static thread_local Index cache[BINDINGS_MAX_GAMEPADS]{};
    auto& entry = cache[pad];
    const auto revision = g_bindingRevision.load(std::memory_order_acquire);
    if (entry.revision != revision) {
        HallJoyMappingConfigV1 config{};
        ReadRemapConfig(pad, config);
        halljoy_remap_index_v1(config, entry.masks);
        // Keep the version read before copying. A racing edit forces
        // another refresh on the next query.
        entry.revision = revision;
    }
    return entry.masks[hid];
}
#endif

bool Bindings_IsHidBoundForPad(int padIndex, uint16_t hid)
{
    if (!IsValidPadIndex(padIndex)) return false;
    if (!hid) return false;

    for (int i = 0; i < 4; ++i)
    {
        for (int side = 0; side < 2; ++side)
        {
            if (Contains(LoadSide(g_axisKeys[(size_t)padIndex][(size_t)i][(size_t)side]), hid))
                return true;
        }
    }

    for (int i = 0; i < 2; ++i)
    {
        if (Bindings_TriggerHasHidForPad(padIndex, static_cast<Trigger>(i), hid))
            return true;
    }

    if (halljoy::keycode::IsSupported(hid))
    {
        const int chunk = (int)(hid / 64);
        const int bit = (int)(hid % 64);
        const uint64_t mask = (1ULL << bit);
        for (size_t b = 0; b < g_btnMask[(size_t)padIndex].size(); ++b)
        {
            if (g_btnMask[(size_t)padIndex][b][(size_t)chunk].load(std::memory_order_acquire) & mask)
                return true;
        }
    }

    return false;
}

void Bindings_SetPadStyleVariant(int padIndex, int styleVariant)
{
    if (!IsValidPadIndex(padIndex)) return;
    g_padStyle[(size_t)padIndex] = ClampStyleVariant(styleVariant);
}

int Bindings_GetPadStyleVariant(int padIndex)
{
    if (!IsValidPadIndex(padIndex)) return 1;
    int v = g_padStyle[(size_t)padIndex];
    if (v < 1 || v > BINDINGS_MAX_GAMEPADS)
    {
        v = padIndex + 1;
        g_padStyle[(size_t)padIndex] = v;
    }
    return v;
}

static void CopyPadBindingsAtomic(int dstPad, int srcPad)
{
    if (!IsValidPadIndex(dstPad) || !IsValidPadIndex(srcPad)) return;

    for (int a = 0; a < 4; ++a)
        for (int side = 0; side < 2; ++side)
        {
            std::uint8_t compound = 0;
            const auto keys = LoadSide(g_axisKeys[srcPad][a][side], &compound);
            StoreSide(g_axisKeys[dstPad][a][side], keys, compound);
        }

    for (int t = 0; t < 2; ++t)
    {
        std::uint8_t compound = 0;
        const auto keys = LoadSide(g_triggers[srcPad][t], &compound);
        StoreSide(g_triggers[dstPad][t], keys, compound);
    }

    for (int b = 0; b < 15; ++b)
    {
        for (int c = 0; c < Bindings_GetButtonMaskChunkCount(); ++c)
        {
            uint64_t v = g_btnMask[(size_t)srcPad][(size_t)b][(size_t)c].load(std::memory_order_acquire);
            g_btnMask[(size_t)dstPad][(size_t)b][(size_t)c].store(v, std::memory_order_release);
        }
    }
}

static void ClearPadBindingsAtomic(int padIndex)
{
    if (!IsValidPadIndex(padIndex)) return;

    for (int a = 0; a < 4; ++a)
        for (int side = 0; side < 2; ++side)
            StoreSide(g_axisKeys[(size_t)padIndex][(size_t)a][(size_t)side], AxisKeys{});

    for (int t = 0; t < 2; ++t)
        StoreSide(g_triggers[(size_t)padIndex][(size_t)t], AxisKeys{});

    for (int b = 0; b < 15; ++b)
        for (int c = 0; c < Bindings_GetButtonMaskChunkCount(); ++c)
            g_btnMask[(size_t)padIndex][(size_t)b][(size_t)c].store(0ull, std::memory_order_release);
}

void Bindings_RemovePadAndCompact(int removePadIndex, int activePadCount)
{
    activePadCount = std::clamp(activePadCount, 1, BINDINGS_MAX_GAMEPADS);
    if (!IsValidPadIndex(removePadIndex)) return;
    if (removePadIndex >= activePadCount) return;

    for (int p = removePadIndex; p < activePadCount - 1; ++p)
    {
        CopyPadBindingsAtomic(p, p + 1);
        g_padStyle[(size_t)p] = g_padStyle[(size_t)(p + 1)];
    }

    ClearPadBindingsAtomic(activePadCount - 1);
    InvalidateActionIndex();

    // Keep a stable pool of unique style ids among active pads.
    bool used[BINDINGS_MAX_GAMEPADS + 1]{};
    for (int p = 0; p < activePadCount - 1; ++p)
    {
        int sv = ClampStyleVariant(g_padStyle[(size_t)p]);
        used[sv] = true;
    }
    int freeSv = 1;
    for (int sv = 1; sv <= BINDINGS_MAX_GAMEPADS; ++sv)
    {
        if (!used[sv]) { freeSv = sv; break; }
    }
    g_padStyle[(size_t)(activePadCount - 1)] = freeSv;
}

void Bindings_ClearHid(uint16_t hid)
{
#ifndef HALLJOY_DISABLE_MIDI
    if (halljoy::midi::Binding(hid)) halljoy::midi::Bind(hid, 0);
#endif
    for (int pad = 0; pad < BINDINGS_MAX_GAMEPADS; ++pad)
        Bindings_ClearHidForPad(pad, hid);
}

bool Bindings_IsGamepadHidBound(uint16_t hid)
{
    for (int pad = 0; pad < BINDINGS_MAX_GAMEPADS; ++pad)
    {
        if (Bindings_IsHidBoundForPad(pad, hid))
            return true;
    }
    return false;
}

bool Bindings_HasMouseBindings()
{
    const auto mouseIn = [](const AnalogKeySlots& slots) {
        return std::any_of(slots.begin(), slots.end(), [](const auto& slot) {
            return MouseBind_IsPseudoHid(slot.load(std::memory_order_acquire) & ~kCompoundSlot);
        });
    };
    constexpr unsigned maskChunk = kMouseBindHidLButton / 64;
    static_assert(maskChunk == kMouseBindHidWheelDown / 64);
    constexpr uint64_t mouseMask =
        ((uint64_t{1} << (kMouseBindHidWheelDown - kMouseBindHidLButton + 1)) - 1) << (kMouseBindHidLButton % 64);

    for (size_t pad = 0; pad < BINDINGS_MAX_GAMEPADS; ++pad) {
        for (const auto& axis : g_axisKeys[pad])
            if (mouseIn(axis[0]) || mouseIn(axis[1])) return true;
        for (const auto& trigger : g_triggers[pad])
            if (mouseIn(trigger)) return true;
        for (const auto& button : g_btnMask[pad])
            if (button[maskChunk].load(std::memory_order_acquire) & mouseMask) return true;
    }
    return false;
}

bool Bindings_IsHidBound(uint16_t hid)
{
#ifndef HALLJOY_DISABLE_MIDI
    if (halljoy::midi::IsBound(hid)) return true;
#endif
    return Bindings_IsGamepadHidBound(hid);
}

void Bindings_Capture(BindingsSnapshot& out) noexcept {
    out.midi = halljoy::midi::Get();
    for (int p=0; p<BINDINGS_MAX_GAMEPADS; ++p) {
        for (int a=0; a<4; ++a) out.axes[p][a] = Bindings_GetAxisForPad(p, static_cast<Axis>(a));
        for (int t=0; t<2; ++t)
            out.triggers[p][t] = Bindings_GetTriggerKeysForPad(p, static_cast<Trigger>(t), &out.triggerCompound[p][t]);
        for (int b=0; b<15; ++b)
            for (std::size_t c=0; c<halljoy::keycode::kMaskChunkCount; ++c)
                out.buttons[p][b][c] = g_btnMask[p][b][c].load(std::memory_order_acquire);
    }
}
void Bindings_Apply(const BindingsSnapshot& snapshot) noexcept {
#if defined(HALLJOY_RUST_MAPPING)
    halljoy_mouse_wheel_reset_v1();
#endif
    halljoy::midi::Publish(snapshot.midi);
    for (int p=0; p<BINDINGS_MAX_GAMEPADS; ++p) {
        for (int a=0; a<4; ++a) {
            StoreSide(g_axisKeys[p][a][0], snapshot.axes[p][a].minusHids, snapshot.axes[p][a].minusCompound);
            StoreSide(g_axisKeys[p][a][1], snapshot.axes[p][a].plusHids, snapshot.axes[p][a].plusCompound);
        }
        for (int t=0; t<2; ++t) StoreSide(g_triggers[p][t], snapshot.triggers[p][t], snapshot.triggerCompound[p][t]);
        for (int b=0; b<15; ++b)
            for (std::size_t c=0; c<halljoy::keycode::kMaskChunkCount; ++c)
                g_btnMask[p][b][c].store(snapshot.buttons[p][b][c], std::memory_order_release);
    }
    InvalidateActionIndex();
}
