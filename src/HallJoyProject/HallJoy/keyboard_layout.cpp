#include "perf_trace.h"
#include "keychron_onboard_identity.h"
#if defined(HALLJOY_RUST_MAPPING)
#include "drunkdeer_rust_backend.h"
struct HallJoyPackedKey { int hid, row, x, width, height; };
extern "C" bool halljoy_layout_unpack_v1(const wchar_t (&input)[1024], HallJoyPackedKey& key,
    wchar_t (&label)[1024]);
extern "C" int halljoy_layout_choice_v1(bool automatic, int live, int cached, int manual, int defaultIndex);
#include "keychron_far_backend.h"
#include "nuphy_rust_backend.h"
#endif
#include "keyboard_layout.h"

#define WIN32_LEAN_AND_MEAN
#include <windows.h>

#include <algorithm>
#include <atomic>
#include <array>
#include <string>
#include <vector>
#include <unordered_map>
#include <filesystem>
#include <cwctype>
#include <memory>
#include <mutex>
#include <exception>
#include <thread>
#if defined(HALLJOY_ANALOG_SIMULATOR)
#include <fstream>
#include <sstream>
#include <stdexcept>
#endif

#include "app_paths.h"
#include "analog_key_codes.h"
#include "file_name_policy.h"
#include "ini_util.h"
#include "ini_write_batch.h"
#include "bounded_ini.h"
#include "layout_ini_section.h"
#include "stability_trace.h"
#include "backend.h"
#include "first_run_layout.h"
#include "native_layout_state.h"
#if defined(HALLJOY_ANALOG_SIMULATOR)
#include "generated/ipi_models.h"
#include "sayo_o3c_protocol.h"
#endif
#include "imported_layouts.h"
#include "keychron_catalog_layouts.h"
#include "keychron_catalog_presets.h"
#include "lemokey_catalog_layouts.h"
#include "drunkdeer_catalog_layouts.h"
#include "irok_na87_layout.h"
#include "irok_na87_identity.h"
#include "aula_mini60_native_model.h"
#include "aula_mini60_layout.h"
#include "aula_hero_family.h"
#include "aula_hero_family_layout.h"
#include "aula_rm_family.h"
#include "aula_rm_family_layout.h"
#include "attackshark_pro_layouts.h"
#include "attackshark_pro_layout_identity.h"
#include "generated/layout_pipeline/layouts.h"
#include "generated/layout_pipeline/identities.h"

namespace fs = std::filesystem;

namespace
{
    // FileNamePolicy_CanonicalKey is pure (NFC + trimming + invariant lower case)
    // but costly, and catalog lookups compare against every preset name. Keys
    // are memoized (the catalog's name set is small and stable); semantics stay
    // exactly those of FileNamePolicy_Equivalent: an empty key never matches.
    bool NamesEquivalent(const std::wstring& left, const std::wstring& right)
    {
        static std::mutex lock;
        static std::unordered_map<std::wstring, std::wstring> keys;
        constexpr std::size_t kMaxCachedKeys = 8192;
        std::lock_guard<std::mutex> guard(lock);
        const auto key = [&](const std::wstring& name, std::wstring& scratch) -> const std::wstring& {
            const auto found = keys.find(name);
            if (found != keys.end()) return found->second;
            if (keys.size() >= kMaxCachedKeys) return scratch = FileNamePolicy_CanonicalKey(name);
            return keys.emplace(name, FileNamePolicy_CanonicalKey(name)).first->second;
        };
        std::wstring leftScratch, rightScratch;
        const std::wstring& leftKey = key(left, leftScratch);
        const std::wstring& rightKey = key(right, rightScratch);
        return !leftKey.empty() && leftKey == rightKey;
    }

    struct PresetDef
    {
        const wchar_t* name;
        const KeyDef* keys;
        int count;
        const wchar_t* brand;
    };

    struct PresetStore
    {
        std::wstring name;
        std::wstring filePath;
        std::wstring brand;
        std::vector<KeyDef> keys;
        std::vector<std::wstring> labels;
        bool uniformSpacing = false;
        int uniformGap = 8;
        int builtinGeometryRevision = 0;
    };

    // Revision 1 was an unreleased, visually incorrect 87 -> 88 migration.
    // Revision 2 establishes the visually validated 87 px tall-key contract.
    static constexpr int kBuiltinGeometryRevision = 2;

    static bool ReadOptionalLayoutInteger(const halljoy::layout_storage::Section& section, const wchar_t* key,
        int minimum, int maximum, int defaultValue, int& out)
    {
        return section.Integer(key, minimum, maximum, defaultValue, out);
    }

    static const KeyDef g_a75Keys[] =
    {
        {L"Esc", 41, 0,   0, 42},
        {L"F1",  58, 0,  48, 46},
        {L"F2",  59, 0, 100, 46},
        {L"F3",  60, 0, 152, 46},
        {L"F4",  61, 0, 204, 46},
        {L"F5",  62, 0, 256, 46},
        {L"F6",  63, 0, 308, 46},
        {L"F7",  64, 0, 360, 46},
        {L"F8",  65, 0, 412, 46},
        {L"F9",  66, 0, 464, 46},
        {L"F10", 67, 0, 516, 46},
        {L"F11", 68, 0, 568, 46},
        {L"F12", 69, 0, 620, 46},
        {L"Del", 76, 0, 672, 42},

        {L"`",   53, 1,   0, 42},
        {L"1",   30, 1,  48, 42},
        {L"2",   31, 1,  96, 42},
        {L"3",   32, 1, 144, 42},
        {L"4",   33, 1, 192, 42},
        {L"5",   34, 1, 240, 42},
        {L"6",   35, 1, 288, 42},
        {L"7",   36, 1, 336, 42},
        {L"8",   37, 1, 384, 42},
        {L"9",   38, 1, 432, 42},
        {L"0",   39, 1, 480, 42},
        {L"-",   45, 1, 528, 42},
        {L"=",   46, 1, 576, 42},
        {L"Back",42, 1, 624, 90},
        {L"Home",74, 1, 720, 50},

        {L"Tab", 43, 2,   0, 74},
        {L"Q",   20, 2,  80, 42},
        {L"W",   26, 2, 128, 42},
        {L"E",    8, 2, 176, 42},
        {L"R",   21, 2, 224, 42},
        {L"T",   23, 2, 272, 42},
        {L"Y",   28, 2, 320, 42},
        {L"U",   24, 2, 368, 42},
        {L"I",   12, 2, 416, 42},
        {L"O",   18, 2, 464, 42},
        {L"P",   19, 2, 512, 42},
        {L"[",   47, 2, 560, 42},
        {L"]",   48, 2, 608, 42},
        {L"\\",  49, 2, 656, 58},
        {L"PgUp",75, 2, 720, 50},

        {L"Caps",57, 3,   0, 84},
        {L"A",    4, 3,  90, 42},
        {L"S",   22, 3, 138, 42},
        {L"D",    7, 3, 186, 42},
        {L"F",    9, 3, 234, 42},
        {L"G",   10, 3, 282, 42},
        {L"H",   11, 3, 330, 42},
        {L"J",   13, 3, 378, 42},
        {L"K",   14, 3, 426, 42},
        {L"L",   15, 3, 474, 42},
        {L";",   51, 3, 522, 42},
        {L"'",   52, 3, 570, 42},
        {L"Enter",40,3, 618, 94},
        {L"PgDn",78, 3, 720, 50},

        {L"Shift",225,4,   0,106},
        {L"Z",     29,4, 112,42},
        {L"X",     27,4, 160,42},
        {L"C",      6,4, 208,42},
        {L"V",     25,4, 256,42},
        {L"B",      5,4, 304,42},
        {L"N",     17,4, 352,42},
        {L"M",     16,4, 400,42},
        {L",",     54,4, 448,42},
        {L".",     55,4, 496,42},
        {L"/",     56,4, 544,42},
        {L"Shift",229,4, 592,74},
        {L"Up",    82,4, 672,42},
        {L"End",   77,4, 720,50},

        {L"Ctrl", 224,5,   0,54},
        {L"Win",  227,5,  60,54},
        {L"Alt",  226,5, 120,54},
        {L"Space", 44,5, 180,294},
        {L"Alt",  230,5, 480,42},
        {L"FN",     halljoy::keycode::kFn,5, 528,42},
        {L"FN2",    halljoy::keycode::kOem1,5, 576,42},
        {L"Left",  80,5, 624,42},
        {L"Down",  81,5, 672,42},
        {L"Right", 79,5, 720,42},
    };

    // Exact DrunkDeer G65 ANSI geometry. Fn and Menu/Fn2 use Soup/UAP's
    // established extended codes so they remain independently bindable without
    // colliding with an unrelated USB HID usage.
    static const KeyDef g_g65Keys[] =
    {
        {L"Esc", 41,0,   0,42}, {L"1",30,0,  48,42},
        {L"2",31,0,  96,42}, {L"3",32,0, 144,42},
        {L"4",33,0, 192,42}, {L"5",34,0, 240,42},
        {L"6",35,0, 288,42}, {L"7",36,0, 336,42},
        {L"8",37,0, 384,42}, {L"9",38,0, 432,42},
        {L"0",39,0, 480,42}, {L"-",45,0, 528,42},
        {L"=",46,0, 576,42}, {L"Back",42,0,624,90},
        {L"Del",76,0, 720,42},

        {L"Tab",43,1,   0,74}, {L"Q",20,1,  80,42},
        {L"W",26,1, 128,42}, {L"E",8,1, 176,42},
        {L"R",21,1, 224,42}, {L"T",23,1, 272,42},
        {L"Y",28,1, 320,42}, {L"U",24,1, 368,42},
        {L"I",12,1, 416,42}, {L"O",18,1, 464,42},
        {L"P",19,1, 512,42}, {L"[",47,1, 560,42},
        {L"]",48,1, 608,42}, {L"\\",49,1,656,58},
        {L"End",77,1, 720,42},

        {L"Caps",57,2,   0,84}, {L"A",4,2,  90,42},
        {L"S",22,2, 138,42}, {L"D",7,2, 186,42},
        {L"F",9,2, 234,42}, {L"G",10,2, 282,42},
        {L"H",11,2, 330,42}, {L"J",13,2, 378,42},
        {L"K",14,2, 426,42}, {L"L",15,2, 474,42},
        {L";",51,2, 522,42}, {L"'",52,2, 570,42},
        {L"Enter",40,2,618,94}, {L"PgUp",75,2,720,42},

        {L"Shift",225,3,  0,106}, {L"Z",29,3,112,42},
        {L"X",27,3,160,42}, {L"C",6,3,208,42},
        {L"V",25,3,256,42}, {L"B",5,3,304,42},
        {L"N",17,3,352,42}, {L"M",16,3,400,42},
        {L",",54,3,448,42}, {L".",55,3,496,42},
        {L"/",56,3,544,42}, {L"Shift",229,3,592,74},
        {L"Up",82,3,672,42}, {L"PgDn",78,3,720,42},

        {L"Ctrl",224,4,  0,54}, {L"Win",227,4, 60,54},
        {L"Alt",226,4,120,54}, {L"Space",44,4,180,294},
        {L"Alt",230,4,480,42},
        {L"Fn",halljoy::keycode::kFn,4,528,42},
        {L"Menu",halljoy::keycode::kOem1,4,576,42},
        {L"Left",80,4,624,42}, {L"Down",81,4,672,42},
        {L"Right",79,4,720,42},
    };

    // Compact optional view for users who only need the four analogue movement
    // keys. This changes presentation only; the native backend continues to
    // publish every physical G65 key.
    static const KeyDef g_wasdOnlyKeys[] =
    {
        {L"W", 26, 0, 48, 42},
        {L"A",  4, 1,  0, 42},
        {L"S", 22, 1, 48, 42},
        {L"D",  7, 1, 96, 42},
    };

    static const KeyDef g_generic100Keys[] =
    {
        {L"Esc",   41, 0,    0, 42},
        {L"F1",    58, 0,   64, 46},
        {L"F2",    59, 0,  116, 46},
        {L"F3",    60, 0,  168, 46},
        {L"F4",    61, 0,  220, 46},
        {L"F5",    62, 0,  290, 46},
        {L"F6",    63, 0,  342, 46},
        {L"F7",    64, 0,  394, 46},
        {L"F8",    65, 0,  446, 46},
        {L"F9",    66, 0,  512, 46},
        {L"F10",   67, 0,  564, 46},
        {L"F11",   68, 0,  616, 46},
        {L"F12",   69, 0,  668, 46},
        {L"PrtSc", 70, 0,  732, 42},
        {L"ScrLk", 71, 0,  780, 42},
        {L"Pause", 72, 0,  828, 42},

        {L"`",     53, 1,    0, 42},
        {L"1",     30, 1,   48, 42},
        {L"2",     31, 1,   96, 42},
        {L"3",     32, 1,  144, 42},
        {L"4",     33, 1,  192, 42},
        {L"5",     34, 1,  240, 42},
        {L"6",     35, 1,  288, 42},
        {L"7",     36, 1,  336, 42},
        {L"8",     37, 1,  384, 42},
        {L"9",     38, 1,  432, 42},
        {L"0",     39, 1,  480, 42},
        {L"-",     45, 1,  528, 42},
        {L"=",     46, 1,  576, 42},
        {L"Back",  42, 1,  624, 90},
        {L"Ins",   73, 1,  732, 42},
        {L"Home",  74, 1,  780, 42},
        {L"PgUp",  75, 1,  828, 42},
        {L"Num",   83, 1,  900, 42},
        {L"/",     84, 1,  948, 42},
        {L"*",     85, 1,  996, 42},
        {L"-",     86, 1, 1044, 42},

        {L"Tab",   43, 2,    0, 74},
        {L"Q",     20, 2,   80, 42},
        {L"W",     26, 2,  128, 42},
        {L"E",      8, 2,  176, 42},
        {L"R",     21, 2,  224, 42},
        {L"T",     23, 2,  272, 42},
        {L"Y",     28, 2,  320, 42},
        {L"U",     24, 2,  368, 42},
        {L"I",     12, 2,  416, 42},
        {L"O",     18, 2,  464, 42},
        {L"P",     19, 2,  512, 42},
        {L"[",     47, 2,  560, 42},
        {L"]",     48, 2,  608, 42},
        {L"\\",    49, 2,  656, 58},
        {L"Del",   76, 2,  732, 42},
        {L"End",   77, 2,  780, 42},
        {L"PgDn",  78, 2,  828, 42},
        {L"7",     95, 2,  900, 42},
        {L"8",     96, 2,  948, 42},
        {L"9",     97, 2,  996, 42},
        {L"Num+",  87, 2, 1044, 42, 87},

        {L"Caps",  57, 3,    0, 84},
        {L"A",      4, 3,   90, 42},
        {L"S",     22, 3,  138, 42},
        {L"D",      7, 3,  186, 42},
        {L"F",      9, 3,  234, 42},
        {L"G",     10, 3,  282, 42},
        {L"H",     11, 3,  330, 42},
        {L"J",     13, 3,  378, 42},
        {L"K",     14, 3,  426, 42},
        {L"L",     15, 3,  474, 42},
        {L";",     51, 3,  522, 42},
        {L"'",     52, 3,  570, 42},
        {L"Enter", 40, 3,  618, 96},
        {L"4",     92, 3,  900, 42},
        {L"5",     93, 3,  948, 42},
        {L"6",     94, 3,  996, 42},

        {L"Shift",225, 4,    0,106},
        {L"Z",     29, 4,  112, 42},
        {L"X",     27, 4,  160, 42},
        {L"C",      6, 4,  208, 42},
        {L"V",     25, 4,  256, 42},
        {L"B",      5, 4,  304, 42},
        {L"N",     17, 4,  352, 42},
        {L"M",     16, 4,  400, 42},
        {L",",     54, 4,  448, 42},
        {L".",     55, 4,  496, 42},
        {L"/",     56, 4,  544, 42},
        {L"Shift",229, 4,  592,122},
        {L"Up",    82, 4,  780, 42},
        {L"1",     89, 4,  900, 42},
        {L"2",     90, 4,  948, 42},
        {L"3",     91, 4,  996, 42},
        {L"NEnt",  88, 4, 1044, 42, 87},

        {L"Ctrl", 224, 5,    0, 54},
        {L"Win",  227, 5,   60, 54},
        {L"Alt",  226, 5,  120, 54},
        {L"Space", 44, 5,  180,354},
        {L"Alt",  230, 5,  540, 54},
        {L"Menu", 101, 5,  601, 54},
        {L"Ctrl", 228, 5,  661, 54},
        {L"Left",  80, 5,  732, 42},
        {L"Down",  81, 5,  780, 42},
        {L"Right", 79, 5,  828, 42},
        {L"0",     98, 5,  900, 90},
        {L".",     99, 5,  996, 42},
    };


    static const PresetDef g_builtinPresets[] =
    {
        { L"DrunkDeer A75 Pro", g_drunkdeer_A75Pro, (int)std::size(g_drunkdeer_A75Pro), L"DrunkDeer" },
        { L"DrunkDeer G65 ANSI", g_drunkdeer_G65, (int)std::size(g_drunkdeer_G65), L"DrunkDeer" },
        { L"WASD Only", g_wasdOnlyKeys, (int)(sizeof(g_wasdOnlyKeys) / sizeof(g_wasdOnlyKeys[0])), L"Other" },
        { L"Generic 100% ANSI", g_generic100Keys, (int)(sizeof(g_generic100Keys) / sizeof(g_generic100Keys[0])), L"Other" },
        { L"Keychron K4 HE ANSI - Imported", g_imported_k4, (int)std::size(g_imported_k4), L"Keychron" },
        { L"Keychron Q1 HE ANSI - Imported", g_imported_q1, (int)std::size(g_imported_q1), L"Keychron" },
        HALLJOY_KEYCHRON_CATALOG_PRESETS
        { L"Lemokey P1 HE ANSI", g_lemokey_p1_ansi, (int)std::size(g_lemokey_p1_ansi), L"Lemokey" },
        { L"Lemokey P1 HE ISO", g_lemokey_p1_iso, (int)std::size(g_lemokey_p1_iso), L"Lemokey" },
        { L"DrunkDeer A75 ANSI", g_drunkdeer_A75Ansi, (int)std::size(g_drunkdeer_A75Ansi), L"DrunkDeer" },
        { L"DrunkDeer A75 ISO", g_drunkdeer_A75Iso, (int)std::size(g_drunkdeer_A75Iso), L"DrunkDeer" },
        { L"DrunkDeer G60 ANSI", g_drunkdeer_G60, (int)std::size(g_drunkdeer_G60), L"DrunkDeer" },
        { L"DrunkDeer G75 ANSI", g_drunkdeer_G75Ansi, (int)std::size(g_drunkdeer_G75Ansi), L"DrunkDeer" },
        { L"DrunkDeer G75 JIS", g_drunkdeer_G75Jis, (int)std::size(g_drunkdeer_G75Jis), L"DrunkDeer" },
#include "generated/layout_pipeline/presets.inc"
        { L"Aula WIN 60 HE PRO ANSI", g_aula_win60_max_ansi, (int)std::size(g_aula_win60_max_ansi), L"Aula" },
        { L"Aula WIN 68 HE PRO / MAX ANSI", g_aula_rm68_ansi, (int)std::size(g_aula_rm68_ansi), L"Aula" },
        { L"Aula HERO 68 HE PRO ANSI", g_aula_rm68_ansi, (int)std::size(g_aula_rm68_ansi), L"Aula" },
        { L"Aula HERO 68 HE ANSI", g_aula_hero68_ansi, (int)std::size(g_aula_hero68_ansi), L"Aula" },
        { L"Aula HERO 68 Air ANSI", g_aula_hero68_ansi, (int)std::size(g_aula_hero68_ansi), L"Aula" },
        { L"Aula HERO 68 MINI ANSI", g_aula_hero68_ansi, (int)std::size(g_aula_hero68_ansi), L"Aula" },
        { L"Aula WIN 68 HE Ultra ANSI", g_aula_hero68_ansi, (int)std::size(g_aula_hero68_ansi), L"Aula" },
        { L"Aula HERO 99 HE ANSI", g_aula_hero99_ansi, (int)std::size(g_aula_hero99_ansi), L"Aula" },
        { halljoy::sharklayout::X65, g_shark_x65_ansi, (int)std::size(g_shark_x65_ansi), L"ATTACK SHARK" },
        { halljoy::sharklayout::X68, g_shark_x68_ansi, (int)std::size(g_shark_x68_ansi), L"ATTACK SHARK" },
        { halljoy::sharklayout::X82, g_shark_x82_ansi, (int)std::size(g_shark_x82_ansi), L"ATTACK SHARK" },
#if defined(HALLJOY_AULA_MINI60_NATIVE)
        { halljoy::mini60::Preset, g_aula_mini60_ansi, (int)std::size(g_aula_mini60_ansi), L"Aula" },
        { halljoy::mini60::BasePreset, g_aula_mini60_ansi, (int)std::size(g_aula_mini60_ansi), L"Aula" },
        { halljoy::mini60::MaxPreset, g_aula_mini60_ansi, (int)std::size(g_aula_mini60_ansi), L"Aula" },
#endif
#if defined(HALLJOY_IROK_NA87_NATIVE)
        { irok_na87::kAnsiPreset, g_irok_na87_ansi, (int)std::size(g_irok_na87_ansi), L"IROK" },
#endif
    };

    // Reviewed geometry aliases, not protocol aliases. Keep original definitions
    // to recognize unedited legacy files; customized old models remain independent.
    struct LayoutMerge {
        const wchar_t* first; const wchar_t* second; const wchar_t* name;
        const wchar_t* third = nullptr; const wchar_t* displayName = nullptr;
        const wchar_t* fourth = nullptr;
    };
    static constexpr LayoutMerge g_layoutMerges[] = {
        {L"Akko 5075 V3 HE ANSI", L"Akko 5075 V5 HE ANSI",
            L"Akko 5075 V3 HE + 5075 V5 HE ANSI", nullptr, L"Akko 5075 V3 HE / 5075 V5 HE ANSI"},
        {L"HATOR Skyfall 80 MAG Ultima 8K Wireless ANSI", L"HATOR Skyfall 80 MAG Ultra 8K ANSI",
            L"HATOR Skyfall 80 MAG Ultima 8K Wireless + Ultra 8K ANSI", nullptr,
            L"HATOR Skyfall 80 MAG Ultima 8K Wireless / Skyfall 80 MAG Ultra 8K ANSI"},
        {L"MonsGeek FUN60 Pro ANSI", L"MonsGeek FUN60 Ultra TMR ANSI",
            L"MonsGeek FUN60 Pro + FUN60 Ultra TMR ANSI", L"MonsGeek FUN60 Max ANSI",
            L"MonsGeek FUN60 Pro / Max / Ultra HE / Ultra TMR ANSI", L"MonsGeek FUN60 Ultra HE ANSI"},
        {L"Everglide SU75 Pro ANSI",L"Everglide SU75 Pro V2 (SU75 Ultra) ANSI",
            L"Everglide SU75 Pro + SU75 Pro V2 (SU75 Ultra) ANSI",nullptr,L"Everglide SU75 Pro / SU75 Pro V2 (SU75 Ultra) ANSI"},
        {L"EPOMAKER HE60 Wired ANSI", L"EPOMAKER HE60 Wireless ANSI", L"EPOMAKER HE60 Wired + Wireless ANSI",
            nullptr, L"EPOMAKER HE60 Wired / Wireless ANSI"},
        {L"EPOMAKER HE75 V2 ANSI", L"EPOMAKER HE75 V2 TMR ANSI", L"EPOMAKER HE75 V2 + HE75 V2 TMR ANSI",
            nullptr, L"EPOMAKER HE75 V2 / HE75 V2 TMR ANSI"},
        {L"IROK Mercury68 ANSI", L"IROK Mercury68 Pro ANSI", L"IROK Mercury68 + Mercury68 Pro ANSI", nullptr, L"IROK Mercury68 / Mercury68 Pro ANSI"},
        {L"MonsGeek M1 V5 HE ANSI", L"MonsGeek M1 V5 TMR ANSI", L"MonsGeek M1 V5 HE + TMR ANSI", nullptr, L"MonsGeek M1 V5 HE / TMR ANSI"},
        {L"Aula WIN 60 HE MAX ANSI", L"Aula WIN 60 HE PRO ANSI", L"Aula WIN 60 HE MAX + PRO ANSI", nullptr, L"Aula WIN 60 HE MAX / PRO ANSI"},
        {L"Aula HERO 68 HE PRO ANSI", L"Aula WIN 68 HE PRO / MAX ANSI", L"Aula WIN 68 HE PRO + MAX + HERO 68 HE PRO ANSI", nullptr, L"Aula WIN 68 HE PRO / MAX / HERO 68 HE PRO ANSI"},
        {L"Aula HERO 68 HE ANSI", L"Aula HERO 68 Air ANSI", L"Aula HERO 68 HE + Air + MINI + WIN 68 HE Ultra ANSI",
            L"Aula HERO 68 MINI ANSI", L"Aula HERO 68 HE / Air / MINI / WIN 68 HE Ultra ANSI", L"Aula WIN 68 HE Ultra ANSI"},
        {L"Aula MINI60 HE Pro ANSI", L"Aula MINI60 HE ANSI", L"Aula MINI60 HE + Pro + MAX ANSI",
            L"Aula MINI60 HE MAX ANSI", L"Aula MINI60 HE / Pro / MAX ANSI"},
        {L"ATTACK SHARK X68 Pro HE ANSI", L"ATTACK SHARK R68 HE + X68 HE ANSI",
            L"ATTACK SHARK R68 HE + X68 HE + X68 Pro HE ANSI"},
        {L"ATTACK SHARK X82 Pro HE ANSI", L"ATTACK SHARK X82 HE ANSI",
            L"ATTACK SHARK X82 HE + X82 Pro HE ANSI"},
        {L"GravaStar Mercury V75 ANSI", L"GravaStar Mercury V75 Pro ANSI",
            L"GravaStar Mercury V75 + Mercury V75 Pro + Mercury V75 Lite ANSI",
            L"GravaStar Mercury V75 Lite ANSI", L"GravaStar Mercury V75 / V75 Pro / V75 Lite ANSI"},
        {L"Keychron K2 HE ANSI", L"Keychron K3 HE ANSI", L"Keychron K2 HE + K3 HE ANSI"},
        {L"Keychron K2 HE ISO", L"Keychron K3 HE ISO", L"Keychron K2 HE + K3 HE ISO"},
        {L"Keychron Q1 HE ANSI - Imported", L"Keychron Q1 HE 8K ANSI", L"Keychron Q1 HE + Q1 HE 8K ANSI"},
        {L"Keychron Q1 HE ISO", L"Keychron Q1 HE 8K ISO", L"Keychron Q1 HE + Q1 HE 8K ISO"},
        {L"Keychron Q3 HE ANSI", L"Keychron Q3 HE 8K ANSI", L"Keychron Q3 HE + Q3 HE 8K ANSI"},
        {L"Keychron Q3 HE ISO", L"Keychron Q3 HE 8K ISO", L"Keychron Q3 HE + Q3 HE 8K ISO"},
        {L"Keychron Q3 HE JIS", L"Keychron Q3 HE 8K JIS", L"Keychron Q3 HE + Q3 HE 8K JIS"},
        {L"Keychron Q5 HE ANSI", L"Keychron Q5 HE 8K ANSI", L"Keychron Q5 HE + Q5 HE 8K ANSI"},
        {L"Keychron Q6 HE ANSI", L"Keychron Q6 HE 8K ANSI", L"Keychron Q6 HE + Q6 HE 8K ANSI"},
        {L"Wooting 60HE ANSI", L"Wooting 60HE+ ANSI", L"Wooting 60HE + 60HE+ ANSI",
            L"Wooting 60HE v2 ANSI", L"Wooting 60HE / 60HE+ / 60HE v2 ANSI"},
        {L"Wooting 60HE ISO", L"Wooting 60HE+ ISO", L"Wooting 60HE + 60HE+ ISO",
            L"Wooting 60HE v2 ISO", L"Wooting 60HE / 60HE+ / 60HE v2 ISO"},
        {L"Wooting Two ANSI", L"Wooting Two HE ANSI", L"Wooting Two + Two HE ANSI"},
        {L"Wooting Two ISO", L"Wooting Two HE ISO", L"Wooting Two + Two HE ISO"},
        {L"Razer Huntsman V2 Analog ANSI", L"Razer Huntsman V3 Pro ANSI", L"Razer Huntsman V2 Analog + Huntsman V3 Pro ANSI"},
        {L"Razer Huntsman V2 Analog JIS", L"Razer Huntsman V3 Pro JIS", L"Razer Huntsman V2 Analog + Huntsman V3 Pro JIS"},
        // MAD68 HE V2 Flagship uses the MAD68HE geometry (exact identity selects it).
        {L"MADLIONS MAD68HE ANSI", L"MADLIONS MAD68R ANSI", L"MADLIONS MAD68HE + MAD68R ANSI",
            nullptr, L"MADLIONS MAD68HE / MAD68R / MAD68 HE V2 Flagship ANSI"},
        {L"IPI QBZ75 + Aurora 75 ANSI", L"IPI Aurora75 PRO ANSI", L"IPI QBZ75 + Aurora 75 + Aurora75 PRO ANSI",
            nullptr, L"IPI QBZ75 / Aurora 75 / Aurora75 PRO ANSI"},
    };
    // Additional retail names for an existing preset. Keep saved names and
    // identity tokens stable. Linux consumes this list in build_layouts.rs.
    struct LayoutLabel { const wchar_t* name; const wchar_t* label; };
    static constexpr LayoutLabel g_layoutLabels[] = {
        {L"ATK RS6 + RS6 Ultra + RS6 Air ANSI", L"ATK RS6 / RS6 Ultra / RS6 Air / RS6 V2 ANSI"},
    };
    static const LayoutMerge* MergeFor(const std::wstring& name) {
        for (const auto& merge : g_layoutMerges)
            if (NamesEquivalent(name, merge.first) || NamesEquivalent(name, merge.second) ||
                (merge.third && NamesEquivalent(name, merge.third)) ||
                (merge.fourth && NamesEquivalent(name, merge.fourth))) return &merge;
        return nullptr;
    }
    static bool IsUneditedMergedLegacy(const PresetStore& p) {
        if (!MergeFor(p.name) || p.uniformSpacing || p.uniformGap != 8) return false;
        for (const auto& b : g_builtinPresets) {
            if (!NamesEquivalent(p.name, b.name)) continue;
            if (p.brand != b.brand || p.keys.size() != (size_t)b.count || p.labels.size() != p.keys.size()) return false;
            for (size_t i = 0; i < p.keys.size(); ++i) {
                const auto& k = p.keys[i]; const auto& old = b.keys[i];
                if (k.hid != old.hid || k.row != old.row || k.y != old.y || k.x != old.x ||
                    k.w != old.w || k.h != old.h || k.notchW != old.notchW || k.notchY != old.notchY ||
                    p.labels[i] != (old.label ? old.label : L"")) return false;
            }
            return true;
        }
        return false;
    }

    static std::vector<PresetStore> g_presets;
    static uint64_t g_catalogRevision = 0;
    static std::vector<KeyDef> g_activeKeys;
    static std::vector<KeyDef> g_activeRenderKeys;
    static std::vector<std::wstring> g_ownedLabels;
    static std::atomic<std::shared_ptr<const KeyboardLayoutSnapshot>> g_renderSnapshot{ nullptr };
    static std::atomic<std::shared_ptr<const KeyboardLayoutSnapshot>> g_overlaySnapshot{ nullptr };
    static std::wstring g_overlayPresetName;
    static int FindPresetByName(const std::wstring& name);
    static std::once_flag g_initOnce;
    static bool g_activeUniformSpacing = false;
    static int g_activeUniformGap = 8;
    static int g_currentPresetIdx = 0;
    static bool g_customEdited = false;
    static bool g_automaticLocked = false;
    static bool g_automaticPreview = false;
    static std::wstring g_lastAutomaticPreset;
    static std::wstring g_manualPreset;
    static std::uint64_t g_automaticToken = 0, g_automaticRevision = 0;
    enum class AutomaticStatus { Disabled, Searching, Missing, Multiple, Matched, Remapped, MapFailed, WaitingAnalog };
    static AutomaticStatus g_automaticStatus = AutomaticStatus::Searching;
    static halljoy::layout_selection::FirstRun g_firstRunLayout;

    static int ClampUniformGap(int v);
    static int ClampKeyDim(int v)
    {
        return std::clamp(v, KEYBOARD_KEY_MIN_DIM, KEYBOARD_KEY_MAX_DIM);
    }

    static std::wstring GetLayoutsDir()
    {
        return AppPaths_LayoutsDir();
    }

    static std::wstring BuildPresetPath(const std::wstring& name)
    {
        std::wstring path;
        if (!FileNamePolicy_BuildChildPath(GetLayoutsDir(), name, L".ini", path))
            return {};
        return path;
    }

    static int ClampPreset(int idx)
    {
        int n = (int)g_presets.size();
        if (n <= 0) return 0;
        if (idx < 0) return 0;
        if (idx >= n) return n - 1;
        return idx;
    }

    static bool ParseIntClamped(const std::wstring& text, int minV, int maxV, int& out)
    {
        if (text.empty()) return false;
        wchar_t* end = nullptr;
        long v = wcstol(text.c_str(), &end, 10);
        if (!end || *end != 0) return false;
        out = (int)std::clamp(v, (long)minV, (long)maxV);
        return true;
    }

    static std::wstring EscapePackedField(const wchar_t* s)
    {
        std::wstring out;
        if (!s) return out;
        for (const wchar_t* p = s; *p; ++p)
        {
            const wchar_t c = *p;
            if (c == L'|' || c == L'\\')
            {
                out.push_back(L'\\');
                out.push_back(c);
            }
            else if (c == L'\n')
            {
                out.append(L"\\n");
            }
            else if (c == L'\r')
            {
                out.append(L"\\r");
            }
            else
            {
                out.push_back(c);
            }
        }
        return out;
    }

    static bool ParsePackedKeyEntry(const wchar_t* packed, KeyDef& outKey, std::wstring& outLabel)
    {
        if (!packed || !packed[0]) return false;
#if defined(HALLJOY_RUST_MAPPING)
        wchar_t input[1024]{}, text[1024]{};
        const auto length = wcsnlen_s(packed, 1024);
        if (length >= 1023) return false;
        std::copy_n(packed, length, input);
        HallJoyPackedKey key{};
        if (!halljoy_layout_unpack_v1(input, key, text)) return false;
        outKey = {nullptr, static_cast<uint16_t>(key.hid), key.row, key.x, key.width, key.height};
        outLabel = text;
        return true;
#else

        std::vector<std::wstring> f;
        f.emplace_back();
        bool esc = false;
        for (const wchar_t* p = packed; *p; ++p)
        {
            const wchar_t c = *p;
            if (esc)
            {
                if (c == L'n') f.back().push_back(L'\n');
                else if (c == L'r') f.back().push_back(L'\r');
                else f.back().push_back(c);
                esc = false;
                continue;
            }
            if (c == L'\\')
            {
                esc = true;
                continue;
            }
            if (c == L'|')
            {
                f.emplace_back();
                continue;
            }
            f.back().push_back(c);
        }
        if (esc) f.back().push_back(L'\\');

        if (f.size() < 5) return false;

        int hid = -1;
        int row = 0;
        int x = 0;
        int w = 42;
        int h = KEYBOARD_KEY_H;
        if (!ParseIntClamped(f[0], 0, 65535, hid)) return false;
        if (!ParseIntClamped(f[1], 0, 20, row)) return false;
        if (!ParseIntClamped(f[2], 0, 4000, x)) return false;
        if (!ParseIntClamped(f[3], KEYBOARD_KEY_MIN_DIM, KEYBOARD_KEY_MAX_DIM, w)) return false;
        if (f.size() >= 6)
        {
            if (!ParseIntClamped(f[4], KEYBOARD_KEY_MIN_DIM, KEYBOARD_KEY_MAX_DIM, h)) return false;
        }

        outKey = {};
        outKey.hid = (uint16_t)hid;
        outKey.row = row;
        outKey.x = x;
        outKey.w = ClampKeyDim(w);
        outKey.h = ClampKeyDim(h);
        outKey.label = nullptr;
        if (f.size() <= 5)
        {
            outLabel = f[4];
        }
        else
        {
            outLabel = f[5];
            for (size_t i = 6; i < f.size(); ++i)
            {
                outLabel.push_back(L'|');
                outLabel += f[i];
            }
        }
        return true;
#endif
    }

    static std::wstring BuildPackedKeyEntry(const KeyDef& k)
    {
        wchar_t head[96]{};
        swprintf_s(head, L"%u|%d|%d|%d|%d|", (unsigned)k.hid, k.row, k.x, k.w, ClampKeyDim(k.h));
        std::wstring out = head;
        out += EscapePackedField(k.label ? k.label : L"");
        return out;
    }

    static bool LoadPresetFile(const wchar_t* path, PresetStore& out, bool requireSchema = false)
    {
        if (!path || !path[0]) return false;
        halljoy::ini::ReadFile inputFile(path);
        if (!inputFile) return false;
        halljoy::layout_storage::Section section;
        if (!section.Load(path, L"LayoutPreset")) return false;
        if (requireSchema) {
            halljoy::layout_storage::Section schema;
            if (!schema.Load(path, L"HallJoyPersistence") || schema.Get(L"SchemaVersion") != L"1" ||
                schema.Get(L"Kind") != L"LayoutPreset") return false;
        }
        std::uint32_t parsedCount = 0;
        if (!halljoy::ini::Unsigned(section.Get(L"Count"),
            static_cast<std::uint32_t>(halljoy::ini::kMaxLayoutKeys), parsedCount) || parsedCount == 0) return false;
        const int count = static_cast<int>(parsedCount);

        std::vector<KeyDef> keys;
        std::vector<std::wstring> labels;
        keys.reserve((size_t)count);
        labels.reserve((size_t)count);

        for (int i = 0; i < count; ++i)
        {
            wchar_t k[64]{};
            swprintf_s(k, L"K%d", i);
            const auto& packed = section.Get(k);
            if (packed.size() >= 1023) return false;

            KeyDef kd{};
            std::wstring label;
            if (ParsePackedKeyEntry(packed.c_str(), kd, label))
            {
                swprintf_s(k, L"Y%d", i);
                if (!ReadOptionalLayoutInteger(section, k, -1, 4000, -1, kd.y)) return false;
                swprintf_s(k, L"NotchW%d", i);
                if (!ReadOptionalLayoutInteger(section, k, 0, 600, 0, kd.notchW)) return false;
                swprintf_s(k, L"NotchY%d", i);
                if (!ReadOptionalLayoutInteger(section, k, 0, 600, 0, kd.notchY) || !KeyboardLayout_ValidShape(kd)) return false;
                keys.push_back(kd);
                labels.push_back(std::move(label));
            }
            else return false;
        }

        if (keys.empty()) return false;

        out.name = fs::path(path).stem().wstring();
        out.filePath = path;
        out.brand = section.Get(L"Brand");
        if (out.brand.size() >= 127) return false;
        // Only exact built-in identities have a legacy category. Never guess a
        // user's manufacturer from an arbitrary filename.
        if (out.brand.empty() && !requireSchema) {
            out.brand = L"Custom";
            for (const auto& builtin : g_builtinPresets)
                if (NamesEquivalent(out.name, builtin.name)) out.brand = builtin.brand;
        }
        out.keys = std::move(keys);
        out.labels = std::move(labels);
        int uniformSpacing = 0;
        int uniformGap = 8;
        int geometryRevision = 0;
        if (!ReadOptionalLayoutInteger(section, L"UniformSpacing", 0, 1, 0, uniformSpacing) ||
            !ReadOptionalLayoutInteger(section, L"UniformGap", 0, 4096, 8, uniformGap) ||
            !ReadOptionalLayoutInteger(section, L"BuiltinGeometryRevision", 0, INT_MAX, 0, geometryRevision))
            return false;
        out.uniformSpacing = uniformSpacing != 0;
        out.uniformGap = ClampUniformGap(uniformGap);
        out.builtinGeometryRevision = geometryRevision;
        for (size_t i = 0; i < out.keys.size() && i < out.labels.size(); ++i)
            out.keys[i].label = out.labels[i].c_str();
        return true;
    }

    struct LayoutPresetSaveContext
    {
        const PresetStore* preset = nullptr;
    };

    static bool LayoutPresetTransactionWrite(const wchar_t* temporaryPath, void* rawContext, DWORD* errorOut)
    {
        const auto& p = *static_cast<LayoutPresetSaveContext*>(rawContext)->preset;
        std::wstring document;
        document.reserve(256 + p.keys.size() * 96);
        document = L"[HallJoyPersistence]\r\nSchemaVersion=1\r\nKind=LayoutPreset\r\n\r\n[LayoutPreset]\r\n";
        const auto number = [&](const wchar_t* name, int value) {
            document += name; document += L"="; document += std::to_wstring(value); document += L"\r\n";
        };
        // Outer quotes preserve leading/trailing spaces and literal quote labels.
        document += L"Brand=\"" + p.brand + L"\"\r\n";
        number(L"Count", static_cast<int>(p.keys.size()));
        number(L"UniformSpacing", p.uniformSpacing ? 1 : 0);
        number(L"UniformGap", ClampUniformGap(p.uniformGap));
        number(L"BuiltinGeometryRevision", (std::max)(p.builtinGeometryRevision, 0));
        for (size_t i = 0; i < p.keys.size(); ++i) {
            const auto& k = p.keys[i];
            const auto index = std::to_wstring(i);
            document += L"K" + index + L"=\"" + BuildPackedKeyEntry(k) + L"\"\r\n";
            number((L"Y" + index).c_str(), k.y);
            if (k.notchW) {
                number((L"NotchW" + index).c_str(), k.notchW);
                number((L"NotchY" + index).c_str(), k.notchY);
            }
        }
        return halljoy::layout_storage::WriteUtf16(temporaryPath, document, errorOut);
    }

    static bool LayoutPresetTransactionValidate(const wchar_t* temporaryPath, void* rawContext, DWORD* errorOut)
    {
        const auto& expected = *static_cast<LayoutPresetSaveContext*>(rawContext)->preset;
        PresetStore actual;
        bool ok = LoadPresetFile(temporaryPath, actual, true) &&
            actual.brand == expected.brand && actual.keys.size() == expected.keys.size() &&
            actual.uniformSpacing == expected.uniformSpacing && actual.uniformGap == ClampUniformGap(expected.uniformGap) &&
            actual.builtinGeometryRevision == (std::max)(expected.builtinGeometryRevision, 0);
        for (size_t i = 0; ok && i < actual.keys.size(); ++i) {
            const auto& a = actual.keys[i]; const auto& e = expected.keys[i];
            ok = BuildPackedKeyEntry(a) == BuildPackedKeyEntry(e) && a.y == e.y &&
                a.notchW == e.notchW && a.notchY == e.notchY;
        }
        if (!ok && errorOut) *errorOut = ERROR_INVALID_DATA;
        return ok;
    }

    static bool SavePresetFile(const PresetStore& p)
    {
        if (p.filePath.empty()) return false;
        for (const auto& key : p.keys)
            if (!KeyboardLayout_ValidShape(key)) return false;
        fs::path dir = fs::path(p.filePath).parent_path();
        std::error_code ec;
        fs::create_directories(dir, ec);

        LayoutPresetSaveContext context{ &p };
        const auto result = IniUtil_SaveAtomic(
            p.filePath.c_str(),
            LayoutPresetTransactionWrite,
            LayoutPresetTransactionValidate,
            &context);
        if (!result.Succeeded())
        {
            IniUtil_ReportSaveFailure(L"layout preset", p.filePath.c_str(), result);
            return false;
        }
        return true;
    }

    static bool UpgradeUneditedDrunkDeer(PresetStore& p)
    {
        static_assert(std::size(g_a75Keys)==std::size(g_drunkdeer_A75Pro));
        static_assert(std::size(g_g65Keys)==std::size(g_drunkdeer_G65));
        const KeyDef* old = nullptr;
        const KeyDef* updated = nullptr;
        size_t count = 0;
        if (NamesEquivalent(p.name,L"DrunkDeer A75 Pro")) {
            old=g_a75Keys; updated=g_drunkdeer_A75Pro; count=std::size(g_a75Keys);
        } else if (NamesEquivalent(p.name,L"DrunkDeer G65 ANSI")) {
            old=g_g65Keys; updated=g_drunkdeer_G65; count=std::size(g_g65Keys);
        }
        if (!old || p.uniformSpacing || p.keys.size()!=count || p.labels.size()!=count) return false;
        for (size_t i=0;i<count;++i) {
            const auto& a=p.keys[i]; const auto& b=old[i];
            if (a.hid!=b.hid || a.x!=b.x || a.w!=b.w || a.h!=b.h ||
                (a.y>=0?a.y:a.row*KEYBOARD_ROW_PITCH_Y)!=(b.y>=0?b.y:b.row*KEYBOARD_ROW_PITCH_Y) ||
                a.notchW!=b.notchW || a.notchY!=b.notchY || p.labels[i]!=b.label) return false;
        }
        // Only byte-for-byte-equivalent effective legacy geometry is upgraded.
        // Any user edit keeps its layout authoritative; no new backup files.
        p.keys.assign(updated,updated+count);
        for (size_t i=0;i<count;++i) p.labels[i]=updated[i].label;
        for (size_t i=0;i<count;++i) p.keys[i].label=p.labels[i].c_str();
        return true;
    }

    static bool ApplyBuiltinGeometryMigrations(PresetStore& preset)
    {
        const bool drunkdeerA75 = NamesEquivalent(
            preset.name, L"DrunkDeer A75 Pro");
        const bool generic100 = NamesEquivalent(preset.name, L"Generic 100% ANSI");
        if (!drunkdeerA75 && !generic100)
            return false;

        bool changed = false;
        if (drunkdeerA75)
        {
            for (std::size_t index = 0; index < preset.keys.size() &&
                index < preset.labels.size(); ++index)
            {
                if (preset.keys[index].hid != 0) continue;
                if (_wcsicmp(preset.labels[index].c_str(), L"FN") == 0)
                {
                    preset.keys[index].hid = halljoy::keycode::kFn;
                    changed = true;
                }
                else if (_wcsicmp(preset.labels[index].c_str(), L"FN2") == 0)
                {
                    preset.keys[index].hid = halljoy::keycode::kOem1;
                    changed = true;
                }
            }
        }

        if (preset.builtinGeometryRevision >= kBuiltinGeometryRevision)
            return changed;

        // Reset reloads the persisted preset. Repair only the two known tall
        // numpad usages and only their old 88 px value; preserve every other
        // user edit and never expand an already-correct 87 px key.
        for (auto& key : preset.keys)
        {
            if ((key.hid == 87 || key.hid == 88) && key.h == 88)
            {
                key.h = 87;
                changed = true;
            }
        }
        preset.builtinGeometryRevision = kBuiltinGeometryRevision;
        return true;
    }

    static void EnsureActiveLabelsBound(std::vector<KeyDef>& keys, std::vector<std::wstring>& labels)
    {
        for (size_t i = 0; i < keys.size() && i < labels.size(); ++i)
            keys[i].label = labels[i].c_str();
    }

    static int ClampUniformGap(int v)
    {
        return std::clamp(v, 0, 120);
    }

    static void BuildUniformDisplayX(const std::vector<KeyDef>& keys, int gap, std::vector<int>& outX)
    {
#if defined(HALLJOY_RUST_MAPPING)
        KeyboardLayout_DisplayX(keys, gap, outX);
#else
        outX.resize(keys.size());
        for (size_t i = 0; i < keys.size(); ++i)
            outX[i] = keys[i].x;

        for (int row = 0; row <= 20; ++row)
        {
            std::vector<int> ids;
            ids.reserve(keys.size());
            for (int i = 0; i < (int)keys.size(); ++i)
            {
                if (keys[(size_t)i].row == row)
                    ids.push_back(i);
            }
            if (ids.empty()) continue;

            std::sort(ids.begin(), ids.end(), [&](int a, int b)
            {
                if (keys[(size_t)a].x != keys[(size_t)b].x) return keys[(size_t)a].x < keys[(size_t)b].x;
                return a < b;
            });

            int x = keys[(size_t)ids[0]].x;
            for (int id : ids)
            {
                outX[(size_t)id] = x;
                x += keys[(size_t)id].w + gap;
            }
        }
#endif
    }

    static void RefreshOverlaySnapshot()
    {
        const int idx = FindPresetByName(g_overlayPresetName);
        if (idx < 0)
        {
            g_overlayPresetName.clear();
            g_overlaySnapshot.store(nullptr, std::memory_order_release);
            BackendUI_SetOverlayTrackedHids(nullptr, 0);
            return;
        }
        const auto& preset = g_presets[idx];
        auto snapshot = std::make_shared<KeyboardLayoutSnapshot>();
        snapshot->keys = preset.keys;
        snapshot->labels = preset.labels;
        EnsureActiveLabelsBound(snapshot->keys, snapshot->labels);
        if (preset.uniformSpacing)
        {
            std::vector<int> displayX;
            BuildUniformDisplayX(snapshot->keys, ClampUniformGap(preset.uniformGap), displayX);
            for (size_t i = 0; i < snapshot->keys.size(); ++i)
                snapshot->keys[i].x = displayX[i];
        }
        std::vector<uint16_t> tracked;
        tracked.reserve(snapshot->keys.size());
        for (const auto& key : snapshot->keys) tracked.push_back(key.hid);
        BackendUI_SetOverlayTrackedHids(tracked.data(), (int)tracked.size());
        g_overlaySnapshot.store(std::move(snapshot), std::memory_order_release);
    }

    static void RefreshActiveRenderKeys()
    {
        g_activeRenderKeys = g_activeKeys;
        if (g_activeUniformSpacing && !g_activeRenderKeys.empty())
        {
            std::vector<int> displayX;
            BuildUniformDisplayX(g_activeRenderKeys, ClampUniformGap(g_activeUniformGap), displayX);
            for (size_t i = 0; i < g_activeRenderKeys.size() && i < displayX.size(); ++i)
                g_activeRenderKeys[i].x = displayX[i];
        }

        auto snapshot = std::make_shared<KeyboardLayoutSnapshot>();
        snapshot->keys = g_activeRenderKeys;
        snapshot->labels.resize(snapshot->keys.size());
        for (size_t i = 0; i < snapshot->keys.size(); ++i)
            snapshot->labels[i] = snapshot->keys[i].label ? snapshot->keys[i].label : L"";
        for (size_t i = 0; i < snapshot->keys.size(); ++i)
            snapshot->keys[i].label = snapshot->labels[i].c_str();

        std::shared_ptr<const KeyboardLayoutSnapshot> published = std::move(snapshot);
        g_renderSnapshot.store(std::move(published), std::memory_order_release);
    }

    static void BindPresetLabels(PresetStore& p)
    {
        if (p.labels.size() < p.keys.size())
        {
            p.labels.resize(p.keys.size());
            for (size_t i = 0; i < p.keys.size(); ++i)
            {
                if (p.labels[i].empty() && p.keys[i].label)
                    p.labels[i] = p.keys[i].label;
            }
        }
        for (size_t i = 0; i < p.keys.size() && i < p.labels.size(); ++i)
            p.keys[i].label = p.labels[i].c_str();
    }

    static void ActivatePreset(int idx)
    {
        idx = ClampPreset(idx);
        g_currentPresetIdx = idx;

        const PresetStore& p = g_presets[idx];
        g_ownedLabels = p.labels;
        g_activeKeys = p.keys;
        g_activeUniformSpacing = p.uniformSpacing;
        g_activeUniformGap = ClampUniformGap(p.uniformGap);
        EnsureActiveLabelsBound(g_activeKeys, g_ownedLabels);
        RefreshActiveRenderKeys();
        g_customEdited = false;
    }

    static int FindExactPresetByName(const std::wstring& name)
    {
        for (int i = 0; i < (int)g_presets.size(); ++i)
        {
            if (NamesEquivalent(g_presets[i].name, name))
                return i;
        }
        return -1;
    }

    static int FindPresetByName(const std::wstring& name)
    {
        const int exact = FindExactPresetByName(name);
        if (exact >= 0) return exact; // Never redirect a user's edited legacy model.
        const auto* merge = MergeFor(name);
        return merge ? FindExactPresetByName(merge->name) : -1;
    }

    // Owner decision 2026-10-07: without saved settings (and whenever no manual
    // preset can be resolved) show the anonymous full-size keyboard, not the
    // first catalog entry (a specific vendor model).
    static int DefaultPresetIndex()
    {
        const int generic = FindExactPresetByName(L"Generic 100% ANSI");
        return generic >= 0 ? generic : 0;
    }

    static const wchar_t* ResolveSavedPresetName(const wchar_t* name)
    {
        return name && NamesEquivalent(name, L"Keychron K4 HE")
            ? L"Keychron K4 HE ANSI - Imported" : (name ? name : L"");
    }

    static void AddOrReplacePreset(const PresetStore& p)
    {
        ++g_catalogRevision;
        int idx = FindExactPresetByName(p.name);
        if (idx >= 0)
        {
            g_presets[idx] = p;
            BindPresetLabels(g_presets[idx]);
        }
        else
        {
            g_presets.push_back(p);
            BindPresetLabels(g_presets.back());
        }
    }

    static void AddBuiltinDefaults()
    {
        for (const auto& b : g_builtinPresets)
        {
            const auto* merge = MergeFor(b.name);
            if (merge && FindExactPresetByName(merge->name) >= 0) continue;
            PresetStore p{};
            p.name = merge ? merge->name : b.name;
            p.brand = b.brand;
            p.filePath = BuildPresetPath(p.name);
            p.keys.assign(b.keys, b.keys + b.count);
            p.builtinGeometryRevision = kBuiltinGeometryRevision;
            p.labels.clear();
            p.labels.reserve((size_t)b.count);
            for (const auto& k : p.keys) p.labels.emplace_back(k.label ? k.label : L"");
            if (merge) for (size_t i = 0; i < p.keys.size(); ++i)
                if (p.keys[i].hid == 1027 && (p.labels[i] == L"Cortana" || p.labels[i] == L"Assistant"))
                    p.labels[i] = L"Assistant";
            EnsureActiveLabelsBound(p.keys, p.labels);
            AddOrReplacePreset(p);
        }
    }

    static void LoadPresetsFromDir()
    {
        std::error_code ec;
        fs::path dir = GetLayoutsDir();
        if (!fs::exists(dir, ec)) return;

        std::vector<fs::path> paths;
        for (const auto& e : fs::directory_iterator(dir, ec))
        {
            if (ec) break;
            if (!e.is_regular_file()) continue;
            if (_wcsicmp(e.path().extension().c_str(), L".ini") != 0) continue;
            // Retired preset: keep any historical file recoverable on disk,
            // but never let it re-enter the catalogue or overwrite the replacement.
            if (NamesEquivalent(e.path().stem().wstring(), L"Keychron K4 HE")) continue;
            paths.push_back(e.path());
        }

        // Parsing a file is independent work (Win32 section read + key
        // decoding into a local PresetStore), so it runs on a few workers.
        // Registration below stays sequential in directory order, exactly as
        // before: same migrations, same duplicate resolution, same result.
        std::vector<PresetStore> parsed(paths.size());
        std::vector<char> loaded(paths.size(), 0);
        std::atomic<std::size_t> next{0};
        std::exception_ptr failure;
        std::mutex failureLock;
        const auto work = [&]() noexcept {
            try {
                for (std::size_t i; (i = next.fetch_add(1)) < paths.size();)
                    loaded[i] = LoadPresetFile(paths[i].c_str(), parsed[i]) ? 1 : 0;
            } catch (...) {
                std::lock_guard<std::mutex> guard(failureLock);
                if (!failure) failure = std::current_exception();
                next.store(paths.size());
            }
        };
        const unsigned hardware = (std::max)(1u, std::thread::hardware_concurrency());
        const std::size_t helpers = paths.size() < 16 ? 0 : (std::min<std::size_t>)(3, hardware - 1);
        std::vector<std::thread> pool;
        for (std::size_t i = 0; i < helpers; ++i)
        {
            try { pool.emplace_back(work); }
            catch (...) { break; } // fewer helpers; the caller thread still parses everything left
        }
        work();
        for (auto& worker : pool) worker.join();
        if (failure) std::rethrow_exception(failure);

        for (std::size_t i = 0; i < paths.size(); ++i)
        {
            if (!loaded[i]) continue;
            PresetStore& p = parsed[i];
            // Leave legacy files recoverable on disk, but do not re-register
            // untouched duplicates or overwrite an edited combined preset.
            if (IsUneditedMergedLegacy(p)) continue;
            // Migrations affect memory; explicit saves persist them later.
            ApplyBuiltinGeometryMigrations(p);
            UpgradeUneditedDrunkDeer(p);
            AddOrReplacePreset(p);
        }
    }

    static void EnsureInit(bool includeUserPresets = true)
    {
        std::call_once(g_initOnce, [includeUserPresets]()
        {
            const ULONGLONG started = GetTickCount64();
            // Built-ins live in memory. Existing files are optional overrides.
            // Register every shipped preset for both fresh and existing users.
            // Files loaded afterwards intentionally override same-name built-ins,
            // preserving user edits while newly shipped presets remain discoverable.
            {
                halljoy::perf::Scope builtins("layout.catalog.builtins");
                AddBuiltinDefaults();
            }
            if (includeUserPresets)
            {
                halljoy::perf::Scope files("layout.catalog.user_files");
                LoadPresetsFromDir();
            }
            halljoy::perf::Scope activate("layout.catalog.activate");
            ActivatePreset(DefaultPresetIndex());
            StabilityTrace_Write(L"INFO", L"layout-catalog", L"init.complete",
                L"presets=%zu duration_ms=%llu builtin_files_created=0", g_presets.size(), GetTickCount64() - started);
        });
    }
}

std::shared_ptr<const KeyboardLayoutSnapshot> KeyboardLayout_GetSnapshot()
{
    EnsureInit();
    return g_renderSnapshot.load(std::memory_order_acquire);
}

int KeyboardLayout_Count()
{
    EnsureInit();
    return (int)g_activeKeys.size();
}

#if defined(HALLJOY_RUST_MAPPING)
bool KeyboardLayout_InitOverlayTestPresets()
{
    EnsureInit(false);
    return g_renderSnapshot.load(std::memory_order_acquire) != nullptr;
}
#endif

std::shared_ptr<const KeyboardLayoutSnapshot> KeyboardLayout_GetOverlaySnapshot()
{
    EnsureInit();
    auto selected = g_overlaySnapshot.load(std::memory_order_acquire);
    return selected ? selected : g_renderSnapshot.load(std::memory_order_acquire);
}

int KeyboardLayout_GetOverlayPresetIndex()
{
    EnsureInit();
    return FindPresetByName(g_overlayPresetName);
}

const wchar_t* KeyboardLayout_GetOverlayPresetName()
{
    EnsureInit();
    return g_overlayPresetName.c_str();
}

void KeyboardLayout_SetOverlayPresetIndex(int idx)
{
    EnsureInit();
    g_overlayPresetName = idx >= 0 && idx < (int)g_presets.size() ? g_presets[idx].name : L"";
    RefreshOverlaySnapshot();
}

void KeyboardLayout_SetOverlayPresetName(const wchar_t* name)
{
    EnsureInit();
    KeyboardLayout_SetOverlayPresetIndex(FindPresetByName(ResolveSavedPresetName(name)));
}

const KeyDef* KeyboardLayout_Data()
{
    EnsureInit();
    return g_activeRenderKeys.empty() ? nullptr : g_activeRenderKeys.data();
}

int KeyboardLayout_GetPresetCount()
{
    EnsureInit();
    return (int)g_presets.size();
}

const wchar_t* KeyboardLayout_GetPresetName(int idx)
{
    EnsureInit();
    idx = ClampPreset(idx);
    return g_presets[idx].name.c_str();
}

std::wstring KeyboardLayout_GetPresetBrand(int idx)
{
    EnsureInit();
    if (idx < 0 || idx >= (int)g_presets.size()) return L"Custom";
    return g_presets[idx].brand.empty() ? L"Custom" : g_presets[idx].brand;
}

uint64_t KeyboardLayout_GetCatalogRevision()
{
    EnsureInit();
    return g_catalogRevision;
}

std::wstring KeyboardLayout_GetPresetDisplayName(int idx)
{
    std::wstring name = KeyboardLayout_GetPresetName(idx);
    for (const auto& merge : g_layoutMerges) if (name == merge.name) {
        if (merge.displayName) { name = merge.displayName; break; }
        break;
    }
    for (const auto& entry : g_layoutLabels)
        if (name == entry.name) return entry.label;
    // Use one separator for model groups, including source-defined groups that
    // do not pass through g_layoutMerges. Attached model suffixes (60HE+) stay.
    for (size_t separator = 0; (separator = name.find(L" + ", separator)) != std::wstring::npos; separator += 3)
        name.replace(separator, 3, L" / ");
    const std::wstring suffix = L" - Imported";
    if (KeyboardLayout_GetPresetBrand(idx) == L"Keychron" && name.size() > suffix.size() && name.compare(name.size() - suffix.size(), suffix.size(), suffix) == 0)
        name.resize(name.size() - suffix.size());
    return name;
}

std::wstring KeyboardLayout_GetPresetModel(int idx)
{
    auto name = KeyboardLayout_GetPresetDisplayName(idx);
    const auto prefix = KeyboardLayout_GetPresetBrand(idx) + L" ";
    if (name.compare(0, prefix.size(), prefix) == 0) name.erase(0, prefix.size());
    return name;
}

int KeyboardLayout_GetCurrentPresetIndex()
{
    EnsureInit();
    return g_currentPresetIdx;
}

void KeyboardLayout_SetPresetIndex(int idx)
{
    if (g_automaticLocked) return;
    g_automaticPreview=false;
    g_firstRunLayout.Cancel();
    EnsureInit();
    ActivatePreset(idx);
    g_manualPreset = g_presets[g_currentPresetIdx].name;
}

void KeyboardLayout_ResetActiveToPreset()
{
    if (g_automaticLocked) return;
    EnsureInit();
    ActivatePreset(g_currentPresetIdx);
}

bool KeyboardLayout_SetKeyGeometry(int idx, int row, int x, int w)
{
    if (g_automaticLocked) return false;
    EnsureInit();
    if (idx < 0 || idx >= (int)g_activeKeys.size()) return false;

    KeyDef& k = g_activeKeys[idx];
    if (ClampKeyDim(w) <= k.notchW) return false;
    k.row = std::clamp(row, 0, 20);
    k.x = std::clamp(x, 0, 4000);
    k.w = ClampKeyDim(w);
    RefreshActiveRenderKeys();
    g_customEdited = true;
    return true;
}

#if defined(HALLJOY_ANALOG_SIMULATOR)
bool KeyboardLayout_TestCatalogInventory()
{
    if (AppPaths_Mode() != AppDataMode::SimulatorOverride) return false;
    EnsureInit();
    const auto root = fs::path(AppPaths_DataRoot());
    const auto original = (root / L"catalog-original-selection.ini").wstring();
    const auto fixture = (root / L"catalog-selection.ini").wstring();
    if (!KeyboardLayout_SaveToIni(original.c_str())) return false;
    bool ok = true;
    std::wostringstream inventory;
    for (const auto& b : g_builtinPresets) {
        const int resolved = FindPresetByName(b.name);
        if (resolved < 0) return false;
        // Exercise real persistence for every old model name, not only lookup.
        ok &= WritePrivateProfileStringW(L"KeyboardLayout", L"Automatic", L"0", fixture.c_str()) != FALSE;
        ok &= WritePrivateProfileStringW(L"KeyboardLayout", L"PresetName", b.name, fixture.c_str()) != FALSE;
        ok &= KeyboardLayout_LoadFromIni(fixture.c_str()) && g_currentPresetIdx == resolved;
        ok &= KeyboardLayout_SaveToIni(fixture.c_str());
        wchar_t savedName[256]{};
        GetPrivateProfileStringW(L"KeyboardLayout", L"PresetName", L"", savedName, 256, fixture.c_str());
        ok &= g_presets[resolved].name == savedName;
        ok &= KeyboardLayout_LoadFromIni(fixture.c_str()) && g_currentPresetIdx == resolved;
        // An edited old model must override its shared built-in, never disappear.
        if (MergeFor(b.name)) {
            const int previousExact = FindExactPresetByName(b.name);
            PresetStore previous;
            if (previousExact >= 0) previous = g_presets[previousExact];
            PresetStore edited{};
            edited.name = b.name; edited.brand = b.brand;
            edited.keys.assign(b.keys, b.keys + b.count);
            for (int i = 0; i < b.count; ++i) edited.labels.emplace_back(b.keys[i].label);
            ok &= IsUneditedMergedLegacy(edited);
            edited.keys[0].x += 1;
            ok &= !IsUneditedMergedLegacy(edited);
            const auto count = g_presets.size();
            AddOrReplacePreset(edited);
            ok &= FindPresetByName(b.name) == FindExactPresetByName(b.name);
            if (previousExact >= 0) AddOrReplacePreset(previous);
            else { g_presets.pop_back(); ++g_catalogRevision; }
            ok &= g_presets.size() == count && FindPresetByName(b.name) == resolved;
        }
        for (int i = 0; i < b.count; ++i) {
            const auto& k = b.keys[i];
            inventory << b.brand << L'\t' << b.name << L'\t'
                << KeyboardLayout_GetPresetDisplayName(resolved) << L'\t'
                << k.hid << L'\t' << k.x << L'\t' << KeyboardLayout_KeyY(k) << L'\t'
                << k.w << L'\t' << k.h << L'\t' << k.notchW << L'\t' << k.notchY
                << L'\t' << k.label << L'\n';
        }
    }
    const auto listing = inventory.str();
    const auto length = static_cast<int>(listing.size());
    const auto bytes = WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, listing.data(), length,
        nullptr, 0, nullptr, nullptr);
    std::string utf8(bytes, '\0');
    const bool encoded = bytes > 0 && WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS,
        listing.data(), length, utf8.data(), bytes, nullptr, nullptr) == bytes;
    std::ofstream file(root / L"layout-catalog.tsv", std::ios::binary);
    if (encoded) file.write(utf8.data(), bytes);
    file.close();
    ok &= KeyboardLayout_LoadFromIni(original.c_str());
    return ok && encoded && !file.fail();
}

bool KeyboardLayout_TestFirstRunSelection()
{
    EnsureInit();
    const auto previousPolicy = g_firstRunLayout;
    const int previousIndex = g_currentPresetIdx;
    const int previousOverlayIndex = KeyboardLayout_GetOverlayPresetIndex();
    const int replacement = FindPresetByName(ResolveSavedPresetName(L"Keychron K4 HE"));
    if (replacement < 0 || FindPresetByName(L"Keychron K4 HE") >= 0) return false;
    KeyboardLayout_SetOverlayPresetName(L"Keychron K4 HE");
    const bool retiredOverlayResolved = KeyboardLayout_GetOverlayPresetIndex() == replacement;
    KeyboardLayout_SetOverlayPresetIndex(previousOverlayIndex);
    BackendAnalogTelemetry t{};
    t.pluginHostReady = true; t.pluginHostSnapshotGeneration = 1;
    t.deviceCount = t.pluginDeviceCount = t.pluginHostDenseDeviceCount = 1;
    auto& d = t.pluginDevices[0];
    d.present = true; d.flags = BackendAnalogDeviceFlag_Connected;
    d.vendorId = 0x3434; d.productId = 0x0E40; d.usagePage = 0xFF60; d.usage = 0x61;
    d.rows = 6; d.columns = 19;
    bool ok = retiredOverlayResolved;
    // Exercise production alias resolution, not a duplicated test-only mapper.
    for (const auto& merge : g_layoutMerges) {
        const int combined = FindExactPresetByName(merge.name);
        const int oldFirst = FindExactPresetByName(merge.first);
        const int oldSecond = FindExactPresetByName(merge.second);
        const int expectedSecond = oldSecond >= 0 ? oldSecond : combined;
        PresetStore savedLegacy;
        if (oldFirst >= 0) savedLegacy = g_presets[oldFirst];
        ok &= combined >= 0 && FindPresetByName(merge.first) == (oldFirst >= 0 ? oldFirst : combined) &&
            FindPresetByName(merge.second) == expectedSecond;
        if (combined < 0) return false;
        KeyboardLayout_SetOverlayPresetName(merge.second);
        ok &= KeyboardLayout_GetOverlayPresetIndex() == expectedSecond;
        const PresetDef* first = nullptr; const PresetDef* second = nullptr;
        for (const auto& b : g_builtinPresets) {
            if (std::wstring(b.name) == merge.first) first = &b;
            if (std::wstring(b.name) == merge.second) second = &b;
        }
        if (!first || !second || first->count != second->count) return false;
        for (const auto extra : {merge.third, merge.fourth}) {
            if (!extra) continue;
            ok &= FindPresetByName(extra) == combined;
            const PresetDef* third = nullptr;
            for (const auto& b : g_builtinPresets)
                if (std::wstring(b.name) == extra) third = &b;
            if (!third || third->count != first->count) return false;
            for (int i = 0; i < first->count; ++i) {
                const auto& a = first->keys[i]; const auto& b = third->keys[i];
                ok &= a.hid == b.hid && a.x == b.x && KeyboardLayout_KeyY(a) == KeyboardLayout_KeyY(b) &&
                    a.w == b.w && a.h == b.h && a.notchW == b.notchW && a.notchY == b.notchY &&
                    std::wstring(a.label) == b.label;
            }
            KeyboardLayout_SetOverlayPresetName(extra);
            ok &= KeyboardLayout_GetOverlayPresetIndex() == combined &&
                KeyboardLayout_GetPresetDisplayName(combined) == merge.displayName;
        }
        for (int i = 0; i < first->count; ++i) {
            const auto& a = first->keys[i];
            const auto end = second->keys + second->count;
            const auto* b = std::find_if(second->keys, end, [&](const KeyDef& k) { return k.hid == a.hid; });
            ok &= b != end && a.x == b->x && KeyboardLayout_KeyY(a) == KeyboardLayout_KeyY(*b) &&
                a.w == b->w && a.h == b->h && a.notchW == b->notchW && a.notchY == b->notchY;
        }
        PresetStore legacy{};
        legacy.name = first->name; legacy.brand = first->brand;
        legacy.keys.assign(first->keys, first->keys + first->count);
        for (const auto& key : legacy.keys) legacy.labels.emplace_back(key.label);
        ok &= IsUneditedMergedLegacy(legacy);
        if (AppPaths_Mode() != AppDataMode::SimulatorOverride) return false;
        legacy.filePath = (fs::path(AppPaths_SettingsIni()).parent_path() / (legacy.name + L".ini")).wstring();
        PresetStore roundtrip;
        ok &= SavePresetFile(legacy) && LoadPresetFile(legacy.filePath.c_str(), roundtrip) &&
            IsUneditedMergedLegacy(roundtrip);
        legacy.keys[0].x += 1;
        ok &= !IsUneditedMergedLegacy(legacy);
        ok &= SavePresetFile(legacy) && LoadPresetFile(legacy.filePath.c_str(), roundtrip) &&
            !IsUneditedMergedLegacy(roundtrip) && roundtrip.keys[0].x == legacy.keys[0].x;
        const auto count = g_presets.size();
        AddOrReplacePreset(legacy);
        const int edited = oldFirst >= 0 ? oldFirst : (int)count;
        ok &= g_presets.size() == count + (oldFirst < 0 ? 1 : 0) && FindPresetByName(merge.first) == edited &&
            FindPresetByName(merge.second) == expectedSecond && g_presets[edited].keys[0].x == legacy.keys[0].x;
        if (oldFirst >= 0) AddOrReplacePreset(savedLegacy);
        else { g_presets.pop_back(); ++g_catalogRevision; }
        legacy.keys[0].x -= 1; legacy.labels[0] = L"User label";
        ok &= !IsUneditedMergedLegacy(legacy);
        legacy.labels[0] = first->keys[0].label; legacy.uniformSpacing = true;
        ok &= !IsUneditedMergedLegacy(legacy);
        if (!ok) {
            const auto utf8Name = fs::path(merge.name).u8string();
            throw std::runtime_error("Merged layout regression: " +
                std::string(reinterpret_cast<const char*>(utf8Name.data()), utf8Name.size()));
        }
    }
    KeyboardLayout_SetOverlayPresetIndex(previousOverlayIndex);
    KeyboardLayout_ArmFirstRunSelection();
    ok &= !KeyboardLayout_TryFirstRunSelection(false, t) && g_firstRunLayout.Pending();
    t.deviceCount = 0;
    ok &= !KeyboardLayout_TryFirstRunSelection(true, t) && g_firstRunLayout.Pending();
    t.deviceCount = 1;
    ok &= KeyboardLayout_TryFirstRunSelection(true, t);
    ok &= g_currentPresetIdx == FindPresetByName(L"Keychron K4 HE ANSI - Imported");
    ok &= KeyboardLayout_Count() == 100;
    ok &= !KeyboardLayout_TryFirstRunSelection(true, t);
    KeyboardLayout_ArmFirstRunSelection();
    KeyboardLayout_SetPresetIndex(previousIndex);
    ok &= !KeyboardLayout_TryFirstRunSelection(true, t);
    KeyboardLayout_ArmFirstRunSelection();
    d.productId = 0x0B11; d.columns = 15; // ISO selects its own compound outline.
    ok &= KeyboardLayout_TryFirstRunSelection(true, t) && !g_firstRunLayout.Pending();
    ok &= g_currentPresetIdx == FindPresetByName(L"Keychron Q1 HE ISO");
    KeyboardLayout_ArmFirstRunSelection();
    d.productId = 0x0B10;
    t.deviceCount = t.pluginDeviceCount = t.pluginHostDenseDeviceCount = 2;
    ok &= !KeyboardLayout_TryFirstRunSelection(true, t) && !g_firstRunLayout.Pending();
    t.deviceCount = t.pluginDeviceCount = t.pluginHostDenseDeviceCount = 1;
    ok &= !KeyboardLayout_TryFirstRunSelection(true, t); // hotplug after ambiguity
    KeyboardLayout_ArmFirstRunSelection();
    ok &= KeyboardLayout_TryFirstRunSelection(true, t);
    ok &= g_currentPresetIdx == FindPresetByName(L"Keychron Q1 HE ANSI - Imported");
    ok &= KeyboardLayout_Count() == 81;
    KeyboardLayout_ArmFirstRunSelection();
    t.deviceCount = t.pluginDeviceCount = t.pluginHostDenseDeviceCount = 0;
    ok &= !KeyboardLayout_TryFirstRunSelection(true, t) && !g_firstRunLayout.Pending();
    t.deviceCount = t.pluginDeviceCount = t.pluginHostDenseDeviceCount = 1;
    ok &= !KeyboardLayout_TryFirstRunSelection(true, t);
    KeyboardLayout_ArmFirstRunSelection();
    d.usagePage = 1;
    ok &= !KeyboardLayout_TryFirstRunSelection(true, t);
    d.usagePage = 0xFF60;
    KeyboardLayout_ArmFirstRunSelection();
    KeyboardLayout_LoadFromIni(AppPaths_SettingsIni().c_str());
    ok &= !KeyboardLayout_TryFirstRunSelection(true, t); // Saved settings win.
    d.vendorId=0x352d; d.rows=6; d.columns=21;
    d.usagePage=0xff00; d.usage=1;
    constexpr int ddCounts[]={82,82,83,61,68,84,86};
    for (unsigned i=1;i<=7;++i) {
        const auto model=static_cast<halljoy::drunkdeer_identity::Model>(i);
        d.productId=halljoy::drunkdeer_identity::Product(model);
        strcpy_s(d.name,halljoy::drunkdeer_identity::Name(model));
        d.flags=BackendAnalogDeviceFlag_Connected;
        KeyboardLayout_ArmFirstRunSelection();
        ok &= !KeyboardLayout_TryFirstRunSelection(true,t); // plausible name alone is insufficient
        d.flags|=BackendAnalogDeviceFlag_VerifiedModel;
        KeyboardLayout_ArmFirstRunSelection();
        ok &= KeyboardLayout_TryFirstRunSelection(true,t);
        ok &= KeyboardLayout_Count()==ddCounts[i-1];
        ok &= KeyboardLayout_GetPresetBrand(g_currentPresetIdx)==L"DrunkDeer";
        ok &= !KeyboardLayout_TryFirstRunSelection(true,t); // no repeated hotplug switch
    }
    t.pluginDeviceCount=0; t.pluginHostDenseDeviceCount=0;
    t.deviceCount=1; t.nativeProtocolCount=1;
    auto& native=t.nativeProtocols[0]; native.connected=true;
    for (const auto& entry : halljoy::layout_identity::entries) {
        native.verifiedLayoutToken=0;
        KeyboardLayout_ArmFirstRunSelection();
        ok &= !KeyboardLayout_TryFirstRunSelection(true,t); // PID/caption alone cannot select.
        native.verifiedLayoutToken=entry.token;
        KeyboardLayout_ArmFirstRunSelection();
        ok &= KeyboardLayout_TryFirstRunSelection(true,t);
        ok &= g_currentPresetIdx == FindPresetByName(entry.preset);
        ok &= !KeyboardLayout_TryFirstRunSelection(true,t);
        t.deviceCount=2; t.nativeProtocolCount=2; t.nativeProtocols[1].connected=true;
        KeyboardLayout_ArmFirstRunSelection();
        ok &= !KeyboardLayout_TryFirstRunSelection(true,t);
        t.deviceCount=1; t.nativeProtocolCount=1; t.nativeProtocols[1].connected=false;
    }
    native.verifiedLayoutToken=~std::uint64_t{0};
    KeyboardLayout_ArmFirstRunSelection();
    ok &= !KeyboardLayout_TryFirstRunSelection(true,t);
    for (int variant=0;variant<2;++variant) {
        PresetStore legacy;
        const auto* old=variant?g_g65Keys:g_a75Keys;
        const size_t count=variant?std::size(g_g65Keys):std::size(g_a75Keys);
        legacy.name=variant?L"DrunkDeer G65 ANSI":L"DrunkDeer A75 Pro";
        legacy.keys.assign(old,old+count);
        for (const auto& key:legacy.keys) legacy.labels.emplace_back(key.label);
        auto edited=legacy;
        edited.keys[0].x+=1;
        ok &= !UpgradeUneditedDrunkDeer(edited) && edited.keys[0].x==1;
        edited=legacy; edited.labels[0]=L"Custom Esc";
        ok &= !UpgradeUneditedDrunkDeer(edited);
        ok &= UpgradeUneditedDrunkDeer(legacy);
        ok &= legacy.keys[0].h==42 && legacy.keys[0].y==0;
        ok &= !UpgradeUneditedDrunkDeer(legacy); // idempotent
    }
    ActivatePreset(previousIndex);
    g_firstRunLayout = previousPolicy;
    if (AppPaths_Mode() != AppDataMode::SimulatorOverride) return false;
    PresetStore metadata = g_presets[0];
    metadata.name = L"Brand Roundtrip";
    metadata.filePath = (fs::path(AppPaths_SettingsIni()).parent_path() / L"brand-roundtrip.ini").wstring();
    metadata.brand = L"Redragon";
    ok &= SavePresetFile(metadata);
    PresetStore loaded;
    ok &= LoadPresetFile(metadata.filePath.c_str(), loaded) && loaded.brand == L"Redragon";
    metadata.keys[0].w = 66; metadata.keys[0].h = 86;
    metadata.keys[0].notchW = 12; metadata.keys[0].notchY = 40;
    ok &= SavePresetFile(metadata);
    ok &= LoadPresetFile(metadata.filePath.c_str(), loaded);
    ok &= loaded.keys[0].notchW == 12 && loaded.keys[0].notchY == 40;
    metadata.keys[0].notchW = 66;
    ok &= !SavePresetFile(metadata); // Invalid edit cannot replace a valid file.
    ok &= LoadPresetFile(metadata.filePath.c_str(), loaded) && loaded.keys[0].notchW == 12;
    metadata.keys[0].notchW = 12;
    metadata.brand.clear();
    ok &= SavePresetFile(metadata);
    ok &= LoadPresetFile(metadata.filePath.c_str(), loaded) && loaded.brand == L"Custom";
    ok &= KeyboardLayout_GetPresetBrand(2) == L"Other";
    ok &= KeyboardLayout_GetPresetBrand(replacement) == L"Keychron";
    ok &= KeyboardLayout_GetPresetModel(replacement) == L"K4 HE ANSI";
    return ok;
}
#endif

bool KeyboardLayout_GetKey(int idx, KeyDef& out)
{
    EnsureInit();
    if (idx < 0 || idx >= (int)g_activeKeys.size()) return false;
    out = g_activeKeys[idx];
    return true;
}

bool KeyboardLayout_AddKey(uint16_t hid, const wchar_t* label, int row, int x, int w)
{
    if (g_automaticLocked) return false;
    EnsureInit();

    KeyDef kd{};
    kd.hid = hid;
    kd.row = std::clamp(row, 0, 20);
    kd.x = std::clamp(x, 0, 4000);
    kd.w = ClampKeyDim(w);
    kd.h = KEYBOARD_KEY_H;

    if (g_activeKeys.size() >= halljoy::ini::kMaxLayoutKeys) return false;
    g_ownedLabels.emplace_back((label && label[0]) ? label : L"Key");
    kd.label = g_ownedLabels.back().c_str();
    g_activeKeys.push_back(kd);

    // Rebind label pointers in case vector reallocated.
    for (size_t i = 0; i < g_activeKeys.size() && i < g_ownedLabels.size(); ++i)
        g_activeKeys[i].label = g_ownedLabels[i].c_str();

    RefreshActiveRenderKeys();
    g_customEdited = true;
    return true;
}

bool KeyboardLayout_RemoveKey(int idx)
{
    if (g_automaticLocked) return false;
    EnsureInit();
    if (idx < 0 || idx >= (int)g_activeKeys.size()) return false;

    g_activeKeys.erase(g_activeKeys.begin() + idx);
    if (idx < (int)g_ownedLabels.size())
        g_ownedLabels.erase(g_ownedLabels.begin() + idx);

    for (size_t i = 0; i < g_activeKeys.size() && i < g_ownedLabels.size(); ++i)
        g_activeKeys[i].label = g_ownedLabels[i].c_str();

    RefreshActiveRenderKeys();
    g_customEdited = true;
    return true;
}

bool KeyboardLayout_SetKeyLabel(int idx, const wchar_t* label)
{
    if (g_automaticLocked) return false;
    EnsureInit();
    if (idx < 0 || idx >= (int)g_activeKeys.size()) return false;
    if (idx >= (int)g_ownedLabels.size()) return false;

    g_ownedLabels[idx] = (label && label[0]) ? label : L"Key";
    g_activeKeys[idx].label = g_ownedLabels[idx].c_str();
    RefreshActiveRenderKeys();
    g_customEdited = true;
    return true;
}

bool KeyboardLayout_SetKeyHid(int idx, uint16_t hid)
{
    if (g_automaticLocked) return false;
    EnsureInit();
    if (idx < 0 || idx >= (int)g_activeKeys.size()) return false;
    g_activeKeys[idx].hid = hid;
    RefreshActiveRenderKeys();
    g_customEdited = true;
    return true;
}

bool KeyboardLayout_SaveActivePreset()
{
    if (g_automaticLocked) return false;
    EnsureInit();
    int idx = ClampPreset(g_currentPresetIdx);
    if (idx < 0 || idx >= (int)g_presets.size()) return false;

    PresetStore candidate = g_presets[idx];
    candidate.keys = g_activeKeys;
    candidate.labels = g_ownedLabels;
    candidate.uniformSpacing = g_activeUniformSpacing;
    candidate.uniformGap = ClampUniformGap(g_activeUniformGap);
    EnsureActiveLabelsBound(candidate.keys, candidate.labels);
    if (candidate.filePath.empty())
        candidate.filePath = BuildPresetPath(candidate.name);

    if (!SavePresetFile(candidate))
        return false;

    g_presets[idx] = std::move(candidate);
    BindPresetLabels(g_presets[idx]);
    RefreshOverlaySnapshot();
    g_customEdited = false;
    return true;
}

bool KeyboardLayout_CreatePreset(const wchar_t* name, int* outIndex, int sourcePreset, bool activate, const wchar_t* brand)
{
    EnsureInit();
    if (!name || !name[0]) return false;

    std::wstring n = name;
    while (!n.empty() && iswspace(n.front())) n.erase(n.begin());
    while (!n.empty() && iswspace(n.back())) n.pop_back();
    if (n.empty()) return false;

    n = FileNamePolicy_NormalizeStem(n);
    if (n.empty()) return false;
    if (FindPresetByName(n) >= 0) return false;

    PresetStore p{};
    p.name = n;
    p.brand = brand && *brand ? brand : L"Custom";
    if (p.brand.size() > 126 || p.brand.find_first_of(L"\r\n\t") != std::wstring::npos) return false;
    p.filePath = BuildPresetPath(p.name);
    p.keys = g_activeKeys;
    p.labels = g_ownedLabels;
    p.uniformSpacing = g_activeUniformSpacing;
    p.uniformGap = ClampUniformGap(g_activeUniformGap);
    if (sourcePreset >= 0) {
        if (sourcePreset >= (int)g_presets.size()) return false;
        const auto& source = g_presets[sourcePreset];
        p.keys = source.keys; p.labels = source.labels;
        p.uniformSpacing = source.uniformSpacing; p.uniformGap = source.uniformGap;
    }
    EnsureActiveLabelsBound(p.keys, p.labels);

    if (!SavePresetFile(p))
        return false;

    g_presets.push_back(p);
    ++g_catalogRevision;
    BindPresetLabels(g_presets.back());
    int idx = (int)g_presets.size() - 1;
    if (activate && !g_automaticLocked) { ActivatePreset(idx);g_manualPreset=g_presets[idx].name; }
    if (outIndex) *outIndex = idx;
    return true;
}

bool KeyboardLayout_DeletePreset(int idx)
{
    if (g_automaticLocked && idx==g_currentPresetIdx) return false;
    EnsureInit();
    if (idx < 0 || idx >= (int)g_presets.size()) return false;
    if ((int)g_presets.size() <= 1) return false;

    const std::wstring path = g_presets[idx].filePath;
    if (!path.empty())
    {
        std::error_code ec;
        bool existed = fs::exists(path, ec);
        if (ec) return false;
        if (existed && !fs::remove(path, ec))
            return false;
        if (ec) return false;
    }

    const bool deletingCurrent = (idx == g_currentPresetIdx);
    g_presets.erase(g_presets.begin() + idx);
    ++g_catalogRevision;
    RefreshOverlaySnapshot();

    if (deletingCurrent)
    {
        int next = std::clamp(idx, 0, (int)g_presets.size() - 1);
        ActivatePreset(next);
    }
    else if (idx < g_currentPresetIdx)
    {
        g_currentPresetIdx--;
    }

    return true;
}

bool KeyboardLayout_GetPresetSnapshot(int presetIdx, std::vector<KeyDef>& outKeys, std::vector<std::wstring>& outLabels, bool* outUniformSpacing, int* outUniformGap)
{
    EnsureInit();
    if (presetIdx < 0 || presetIdx >= (int)g_presets.size())
        return false;

    const PresetStore& p = g_presets[presetIdx];
    outKeys = p.keys;
    outLabels = p.labels;
    if (outUniformSpacing) *outUniformSpacing = p.uniformSpacing;
    if (outUniformGap) *outUniformGap = ClampUniformGap(p.uniformGap);

    if (outLabels.size() < outKeys.size())
    {
        outLabels.resize(outKeys.size());
        for (size_t i = 0; i < outKeys.size(); ++i)
            outLabels[i] = outKeys[i].label ? outKeys[i].label : L"";
    }

    EnsureActiveLabelsBound(outKeys, outLabels);
    return true;
}

bool KeyboardLayout_StorePresetSnapshot(int presetIdx, const std::vector<KeyDef>& keys, const std::vector<std::wstring>& labels, bool applyIfActive, bool uniformSpacing, int uniformGap)
{
    EnsureInit();
    if (presetIdx < 0 || presetIdx >= (int)g_presets.size())
        return false;
    if (keys.empty())
        return false;

    PresetStore candidate = g_presets[presetIdx];
    if (keys.size() > halljoy::ini::kMaxLayoutKeys) return false;
    candidate.keys = keys;
    candidate.labels.resize(keys.size());
    candidate.uniformSpacing = uniformSpacing;
    candidate.uniformGap = ClampUniformGap(uniformGap);

    for (size_t i = 0; i < candidate.keys.size(); ++i)
    {
        const KeyDef& in = keys[i];
        candidate.keys[i].hid = (uint16_t)std::clamp((int)in.hid, 0, 65535);
        candidate.keys[i].row = std::clamp(in.row, 0, 20);
        candidate.keys[i].y = std::clamp(in.y, -1, 4000);
        candidate.keys[i].x = std::clamp(in.x, 0, 4000);
        candidate.keys[i].w = ClampKeyDim(in.w);
        candidate.keys[i].h = ClampKeyDim(in.h);
        if (!KeyboardLayout_ValidShape(candidate.keys[i])) return false;

        if (i < labels.size() && !labels[i].empty())
            candidate.labels[i] = labels[i];
        else if (in.label && in.label[0])
            candidate.labels[i] = in.label;
        else
            candidate.labels[i] = L"Key";
    }

    EnsureActiveLabelsBound(candidate.keys, candidate.labels);
    if (candidate.filePath.empty())
        candidate.filePath = BuildPresetPath(candidate.name);

    if (!SavePresetFile(candidate))
        return false;

    g_presets[presetIdx] = std::move(candidate);
    BindPresetLabels(g_presets[presetIdx]);
    RefreshOverlaySnapshot();
    if (g_automaticLocked && presetIdx==g_currentPresetIdx) g_automaticRevision=~std::uint64_t{0};
    const PresetStore& p = g_presets[presetIdx];
    if (applyIfActive && presetIdx == g_currentPresetIdx && !g_automaticLocked)
    {
        g_activeKeys = p.keys;
        g_ownedLabels = p.labels;
        g_activeUniformSpacing = p.uniformSpacing;
        g_activeUniformGap = ClampUniformGap(p.uniformGap);
        EnsureActiveLabelsBound(g_activeKeys, g_ownedLabels);
        RefreshActiveRenderKeys();
        g_customEdited = false;
    }

    return true;
}

#if defined(HALLJOY_ANALOG_SIMULATOR)
bool KeyboardLayout_TestReadPresetY(const wchar_t* path, int index, int* y)
{
    PresetStore loaded;
    if (!y || !LoadPresetFile(path, loaded) || index < 0 || index >= (int)loaded.keys.size()) return false;
    *y = KeyboardLayout_KeyY(loaded.keys[index]);
    return true;
}

bool KeyboardLayout_TestSaveActivePresetToPath(const wchar_t* path)
{
    if (!path || !path[0]) return false;
    EnsureInit();

    const int idx = ClampPreset(g_currentPresetIdx);
    if (idx < 0 || idx >= (int)g_presets.size()) return false;

    PresetStore candidate = g_presets[idx];
    candidate.filePath = path;
    candidate.keys = g_activeKeys;
    candidate.labels = g_ownedLabels;
    candidate.uniformSpacing = g_activeUniformSpacing;
    candidate.uniformGap = ClampUniformGap(g_activeUniformGap);
    EnsureActiveLabelsBound(candidate.keys, candidate.labels);
    return SavePresetFile(candidate);
}
#endif

bool KeyboardLayout_LoadFromIni(const wchar_t* path)
{
    if (!path) return false;
    std::uint32_t automatic=1;
    if (!halljoy::ini::ReadUnsigned(path,L"KeyboardLayout",L"Automatic",1,1,automatic)) return false;
    g_firstRunLayout.Cancel(); // A saved configuration is never a first run.
    EnsureInit();
    g_automaticLocked = false;
    g_automaticPreview = false;
    g_lastAutomaticPreset.clear();
    g_automaticToken = g_automaticRevision = 0;
    halljoy::native_layout::activeToken.store(0);
    halljoy::native_layout::enabled.store(automatic!=0);
    g_automaticStatus = KeyboardLayout_GetAutomatic() ? AutomaticStatus::Searching : AutomaticStatus::Disabled;

    wchar_t cached[256]{};
    GetPrivateProfileStringW(L"KeyboardLayout",L"LastAutomaticPreset",L"",cached,_countof(cached),path);
    const int cachedIndex=FindPresetByName(ResolveSavedPresetName(cached));
    if(cachedIndex>=0)g_lastAutomaticPreset=g_presets[cachedIndex].name;
#if defined(HALLJOY_RUST_MAPPING)
    wchar_t manual[128]{};
    GetPrivateProfileStringW(L"KeyboardLayout", L"PresetName", L"", manual, _countof(manual), path);
    const int requested = manual[0] ? FindPresetByName(ResolveSavedPresetName(manual)) : -1;
    const int fallback = requested >= 0 ? requested : DefaultPresetIndex();
    g_manualPreset = g_presets[fallback].name;
    g_automaticPreview = automatic && cachedIndex >= 0;
    ActivatePreset(halljoy_layout_choice_v1(automatic != 0, -1, cachedIndex, requested, fallback));
    return true;
#else
    auto restorePreview=[&](){
        if(KeyboardLayout_GetAutomatic() && cachedIndex>=0){
            ActivatePreset(cachedIndex);g_automaticPreview=true;
        }
    };
    wchar_t nameBuf[128]{};
    GetPrivateProfileStringW(L"KeyboardLayout", L"PresetName", L"", nameBuf, 128, path);
    if (nameBuf[0])
    {
        int idx = FindPresetByName(ResolveSavedPresetName(nameBuf));
        if (idx >= 0)
        {
            ActivatePreset(idx);
            g_manualPreset = g_presets[g_currentPresetIdx].name;
            restorePreview();
            return true;
        }
    }

    ActivatePreset(DefaultPresetIndex());
    g_manualPreset = g_presets[g_currentPresetIdx].name;
    restorePreview();
    return true;
#endif
}

bool KeyboardLayout_SaveToIni(const wchar_t* path)
{
    if (!path) return false;
    EnsureInit();

    bool ok = halljoy::ini::WriteBatch::Put(L"KeyboardLayout", nullptr, nullptr, path) != FALSE;
    ok &= halljoy::ini::WriteBatch::Put(
        L"KeyboardLayout",
        L"PresetName",
        ((g_automaticLocked || g_automaticPreview) && !g_manualPreset.empty() ? g_manualPreset : g_presets[ClampPreset(g_currentPresetIdx)].name).c_str(),
        path) != FALSE;
    ok &= halljoy::ini::WriteBatch::Put(L"KeyboardLayout", L"Automatic", KeyboardLayout_GetAutomatic() ? L"1" : L"0", path) != FALSE;
    ok &= halljoy::ini::WriteBatch::Put(L"KeyboardLayout",L"LastAutomaticPreset",g_lastAutomaticPreset.c_str(),path) != FALSE;
    return ok;
}

bool KeyboardLayout_GetAutomatic() { return halljoy::native_layout::enabled.load(); }
bool KeyboardLayout_IsAutomaticLocked() { return g_automaticLocked; }
const wchar_t* KeyboardLayout_GetAutomaticStatus()
{
    switch (g_automaticStatus) {
    case AutomaticStatus::Disabled: return L"Manual layout; device remapping is ignored.";
    case AutomaticStatus::Searching: return L"Searching for a supported keyboard...";
    case AutomaticStatus::Multiple: return L"Multiple HallJoy-supported devices connected. Choose a layout manually.";
    case AutomaticStatus::WaitingAnalog: return L"Keyboard identified; waiting for analog data.";
    case AutomaticStatus::Matched: return L"Automatic layout selected. Device remapping is unavailable.";
    case AutomaticStatus::Remapped: return L"Automatic layout selected; device key assignments applied.";
    case AutomaticStatus::MapFailed: return L"Device assignments could not be matched. Choose a layout manually.";
    default: return L"No matching layout found. Choose a layout manually.";
    }
}
void KeyboardLayout_SetAutomatic(bool enabled)
{
    EnsureInit();
    halljoy::native_layout::enabled.store(enabled);
    halljoy::native_layout::activeToken.store(0);
    if (g_automaticLocked || g_automaticPreview) {
        const auto index=FindPresetByName(g_manualPreset);
        ActivatePreset(index>=0 ? index : DefaultPresetIndex());
    }
    g_automaticLocked=false;g_automaticPreview=false;g_automaticToken=g_automaticRevision=0;
    g_automaticStatus=enabled ? AutomaticStatus::Searching : AutomaticStatus::Disabled;
    g_firstRunLayout.Cancel();
}
bool KeyboardLayout_UpdateAutomatic(bool searchCompleted, const BackendAnalogTelemetry& t)
{
    EnsureInit();
    const auto oldStatus=g_automaticStatus;
    const auto oldPreset=g_currentPresetIdx;
    const bool oldLocked=g_automaticLocked;
    const auto oldRevision=g_automaticRevision, oldToken=g_automaticToken;
    const wchar_t* name=nullptr;
    std::uint64_t token=0;
    bool identityPreview=false;
    int nativeCount=0;
    for (int i=0;i<t.nativeProtocolCount && i<kBackendMaxNativeProtocols;++i)
        if (t.nativeProtocols[i].connected) ++nativeCount;
    const int count=(std::max)(int(t.deviceCount),int(t.pluginDeviceCount)+nativeCount);
    // Neither read contention nor adjacent telemetry generations prove a disconnect.
    if (KeyboardLayout_GetAutomatic() && searchCompleted && t.pluginHostReady &&
        t.pluginHostLastPublishAgeMs<=1000 &&
        (!t.pluginDeviceSnapshotValid || t.pluginDeviceCount!=t.pluginHostDenseDeviceCount ||
         t.deviceCount!=t.pluginDeviceCount+nativeCount)) return false;
    if (!KeyboardLayout_GetAutomatic()) g_automaticStatus=AutomaticStatus::Disabled;
    else if (!searchCompleted) g_automaticStatus=AutomaticStatus::Searching;
    else if (count>1 || (nativeCount && t.nativeIdentityDeviceCount>1)) g_automaticStatus=AutomaticStatus::Multiple;
    else if (nativeCount && t.nativeIdentityDeviceCount==-1) g_automaticStatus=AutomaticStatus::Searching;
    else if (nativeCount && t.nativeIdentityDeviceCount<=0) g_automaticStatus=AutomaticStatus::Missing;
    else {
        g_automaticStatus=AutomaticStatus::Missing;
        if (count==1 && t.pluginDeviceCount==1 && nativeCount==0) {
            const auto& d=t.pluginDevices[0];
            if (d.present && (d.flags & BackendAnalogDeviceFlag_Connected) &&
                t.pluginHostReady && t.pluginHostLastPublishAgeMs<=1000) {
                name=halljoy::layout_selection::Match(d.vendorId,d.productId,d.usagePage,d.usage,d.rows,d.columns);
                if (!name) name=halljoy::layout_selection::MatchDrunkDeer(d.vendorId,d.productId,d.rows,d.columns,
                    (d.flags & BackendAnalogDeviceFlag_VerifiedModel)!=0,std::string_view(d.name,strnlen_s(d.name,sizeof(d.name))));
            }
        }
        if (count==1 && nativeCount==1 && t.pluginDeviceCount==0)
            for (int i=0;i<t.nativeProtocolCount && i<kBackendMaxNativeProtocols;++i) if (t.nativeProtocols[i].connected) {
                token=t.nativeProtocols[i].verifiedLayoutToken;
                name=halljoy::layout_identity::Match(token);
                if(const auto* hero=halljoy::hero_family::Match(token))name=hero;
                if(const auto* rm=halljoy::aula_rm_family::Match(token))name=rm;
                if(token==halljoy::k4_onboard::kLayoutToken) name=halljoy::k4_onboard::kPreset;
#if defined(HALLJOY_RUST_MAPPING)
                if(const auto* farPreset=halljoy::keychron_far::MatchLayout(token)) name=farPreset;
                if(const auto* drunkDeerPreset=halljoy::drunkdeer_rust::MatchLayout(token)) name=drunkDeerPreset;
                if(const auto* nuphyPreset=halljoy::nuphy_rust::MatchLayout(token)) name=nuphyPreset;
#endif
                if(const auto* shark=halljoy::sharklayout::Match(token))name=shark;
#if defined(HALLJOY_AULA_MINI60_NATIVE)
                if(token==halljoy::mini60::LayoutToken)name=halljoy::mini60::Preset;
                if(token==halljoy::mini60::BaseLayoutToken)name=halljoy::mini60::BasePreset;
                if(token==halljoy::mini60::MaxLayoutToken)name=halljoy::mini60::MaxPreset;
#endif
#if defined(HALLJOY_IROK_NA87_NATIVE)
                if (token==irok_na87::kAnsiLayoutToken) name=irok_na87::kAnsiPreset;
#endif
            }
    }
    if(KeyboardLayout_GetAutomatic() && searchCompleted && count==0 && t.pluginDeviceCount==0) {
        unsigned pending=0;
        for(int i=0;i<t.nativeProtocolCount && i<kBackendMaxNativeProtocols;++i) {
            const auto& n=t.nativeProtocols[i];
            if(n.present && !n.connected && n.verifiedLayoutToken && (strcmp(n.id,"aula-f75")==0 || strcmp(n.id,"mchose-gt75")==0 ||
               (strcmp(n.id,"aula-mini60-he-pro")==0 && n.vendorId==0x0c45 && n.productId==0x8043))) {
                ++pending;token=n.verifiedLayoutToken;name=halljoy::layout_identity::Match(token);
            }
        }
        if(pending==1 && name)identityPreview=true;
        else if(pending>1){name=nullptr;token=0;g_automaticStatus=AutomaticStatus::Multiple;}
    }
    int target=name ? FindPresetByName(name) : -1;
    const auto remaps=target>=0 && token && !identityPreview ? halljoy::native_layout::Read(token) : halljoy::native_layout::Snapshot{};
    if (target>=0 && remaps.complete && (!g_automaticLocked || target!=g_currentPresetIdx ||
        token!=g_automaticToken || remaps.revision!=g_automaticRevision)) {
        // Validate the complete geometry association before changing any key.
        for (const auto& key:g_presets[target].keys) {
            // Display-only controls have no analog/HID association to validate.
            if (!key.hid) continue;
            bool found=false;
            for (std::size_t i=0;i<remaps.count;++i) if (remaps.keys[i].factory==key.hid) {found=true;break;}
            if (!found) {target=-1;g_automaticStatus=AutomaticStatus::MapFailed;break;}
        }
    }
    if (target<0) {
        halljoy::native_layout::activeToken.store(0);
        const bool pending=g_automaticStatus==AutomaticStatus::Searching ||
            g_automaticStatus==AutomaticStatus::Missing;
        if (pending && g_automaticLocked) {
            // USB reenumeration is expected when K4 enables its onboard pad.
            // Retain geometry, but revoke live remaps/ownership immediately.
            if (g_automaticRevision) ActivatePreset(g_currentPresetIdx);
            g_automaticPreview=true;
        } else if (!pending && (g_automaticLocked || g_automaticPreview)) {
            const auto manual=FindPresetByName(g_manualPreset);
            ActivatePreset(manual>=0 ? manual : DefaultPresetIndex());
            g_automaticPreview=false;
        }
        g_automaticLocked=false;g_automaticToken=g_automaticRevision=0;
    } else if(identityPreview) {
        if(!g_automaticLocked && !g_automaticPreview)g_manualPreset=g_presets[g_currentPresetIdx].name;
        if(target!=g_currentPresetIdx || (!g_automaticPreview && !g_automaticLocked) || g_automaticRevision)ActivatePreset(target);
        g_lastAutomaticPreset=g_presets[target].name;g_automaticPreview=true;
        g_automaticLocked=false;g_automaticToken=token;g_automaticRevision=0;
        halljoy::native_layout::activeToken.store(0);g_automaticStatus=AutomaticStatus::WaitingAnalog;
    } else {
        const bool matchingPreview=g_automaticPreview && target==g_currentPresetIdx;
        if (!g_automaticLocked && !g_automaticPreview) g_manualPreset=g_presets[g_currentPresetIdx].name;
        g_automaticPreview=false;g_lastAutomaticPreset=g_presets[target].name;
        const auto revision=remaps.complete ? remaps.revision : 0;
        if (!g_automaticLocked || target!=g_currentPresetIdx || token!=g_automaticToken || revision!=g_automaticRevision) {
            halljoy::native_layout::activeToken.store(0);
            // A confirmed factory preview already has the correct render snapshot.
            if (!matchingPreview || remaps.complete) ActivatePreset(target);
            if (remaps.complete) {
                for (std::size_t k=0;k<g_activeKeys.size();++k) {
                    const auto factory=g_activeKeys[k].hid;
                    for (std::size_t i=0;i<remaps.count;++i) if (remaps.keys[i].factory==factory) {
                        const auto assigned=remaps.keys[i].assigned;
                        if (factory!=assigned || remaps.keys[i].labelHid || remaps.keys[i].label[0]) {
                            const auto display=remaps.keys[i].labelHid ? remaps.keys[i].labelHid : assigned;
                            g_activeKeys[k].generatedUnassignedLabel = !assigned && !remaps.keys[i].label[0];
                            std::wstring label=remaps.keys[i].label[0] ? remaps.keys[i].label.data() : assigned ? L"" : L"Unassigned";
                            if (label.empty() && display) for (const auto& preset:g_presets) {
                                for (std::size_t j=0;j<preset.keys.size();++j)
                                    if (preset.keys[j].hid==display) {label=preset.labels[j];break;}
                                if (!label.empty()) break;
                            }
                            if (label.empty()) {wchar_t text[32]{};swprintf_s(text,L"HID %03X",unsigned(display));label=text;}
                            g_ownedLabels[k]=label;g_activeKeys[k].hid=assigned;
                        }
                        break;
                    }
                }
                EnsureActiveLabelsBound(g_activeKeys,g_ownedLabels);
                RefreshActiveRenderKeys();
            }
        }
        g_automaticLocked=true;g_automaticToken=token;g_automaticRevision=revision;
        halljoy::native_layout::activeToken.store(remaps.complete ? token : 0);
        g_automaticStatus=remaps.complete ? AutomaticStatus::Remapped : AutomaticStatus::Matched;
    }
    const bool changed=oldStatus!=g_automaticStatus || oldPreset!=g_currentPresetIdx || oldLocked!=g_automaticLocked ||
        oldRevision!=g_automaticRevision || oldToken!=g_automaticToken;
    if (changed) {
        const auto& device=t.pluginDevices[0];
        StabilityTrace_Write(L"INFO",L"layout",L"automatic.selection",
            L"enabled=%u status=%u locked=%u sources=%d plugin=%d native=%d vid=%04X pid=%04X page=%04X usage=%04X rows=%u columns=%u flags=%08X",
            unsigned(KeyboardLayout_GetAutomatic()),unsigned(g_automaticStatus),unsigned(g_automaticLocked),
            count,t.pluginDeviceCount,nativeCount,unsigned(device.vendorId),unsigned(device.productId),
            unsigned(device.usagePage),unsigned(device.usage),unsigned(device.rows),unsigned(device.columns),unsigned(device.flags));
    }
    return changed;
}

#if defined(HALLJOY_ANALOG_SIMULATOR)
bool KeyboardLayout_TestAutomatic()
{
    EnsureInit();
    const bool savedEnabled=KeyboardLayout_GetAutomatic();
    const int savedPreset=g_currentPresetIdx;
    const auto savedManual=g_manualPreset;
    KeyboardLayout_SetAutomatic(false);
    KeyboardLayout_SetPresetIndex(0);
    KeyboardLayout_SetAutomatic(true);
    BackendAnalogTelemetry t{};
    bool ok=KeyboardLayout_GetAutomatic() && !g_automaticLocked;
    KeyboardLayout_UpdateAutomatic(false,t);
    ok &= g_automaticStatus==AutomaticStatus::Searching;
    KeyboardLayout_UpdateAutomatic(true,t);
    ok &= !g_automaticLocked && g_automaticStatus==AutomaticStatus::Missing;
    t.deviceCount=t.pluginDeviceCount=t.pluginHostDenseDeviceCount=1;
    t.pluginHostReady=true;t.pluginDeviceSnapshotValid=true;t.pluginHostSnapshotGeneration=1;
    auto& d=t.pluginDevices[0];
    d.present=true;d.flags=BackendAnalogDeviceFlag_Connected | BackendAnalogDeviceFlag_DuplicateSafeId;
    d.vendorId=0x3434;d.productId=0x0E40;d.usagePage=0xFF60;d.usage=0x61;d.rows=6;d.columns=19;
    KeyboardLayout_UpdateAutomatic(true,t);
    ok &= g_automaticLocked && g_currentPresetIdx!=0;
    // Real UAP devices with a HID path carry DuplicateSafeId; it is not ambiguity.
    for (const auto& identity:halljoy::layout_selection::kKeychronLayouts) {
        d.productId=static_cast<std::uint16_t>(identity.pid);
        d.rows=identity.rows;d.columns=identity.columns;
        KeyboardLayout_UpdateAutomatic(true,t);
        ok &= g_automaticLocked && g_currentPresetIdx==FindPresetByName(identity.name);
    }
    d.vendorId=0x362d;d.productId=0x0611;d.rows=6;d.columns=15;
    KeyboardLayout_UpdateAutomatic(true,t);
    ok &= g_automaticLocked && g_currentPresetIdx==FindPresetByName(L"Lemokey P1 HE ISO");
    for(unsigned i=1;i<=7;++i) {
        const auto model=static_cast<halljoy::drunkdeer_identity::Model>(i);
        d.vendorId=0x352d;d.productId=halljoy::drunkdeer_identity::Product(model);
        d.rows=6;d.columns=21;
        strcpy_s(d.name,halljoy::drunkdeer_identity::Name(model));
        d.flags=BackendAnalogDeviceFlag_Connected | BackendAnalogDeviceFlag_DuplicateSafeId | BackendAnalogDeviceFlag_VerifiedModel;
        KeyboardLayout_UpdateAutomatic(true,t);
        ok &= g_automaticLocked && KeyboardLayout_GetPresetBrand(g_currentPresetIdx)==L"DrunkDeer";
    }
    d.flags=BackendAnalogDeviceFlag_Connected | BackendAnalogDeviceFlag_DuplicateSafeId;
    d.vendorId=0x3434;d.productId=0x0e40;d.rows=6;d.columns=19;
    KeyboardLayout_UpdateAutomatic(true,t);
    const int automatic=g_currentPresetIdx;
    const auto stableSnapshot=KeyboardLayout_GetSnapshot();
    const auto stableTelemetry=t;
    // Reproduce the real log: SDK still sees one device while a contended
    // telemetry read cannot provide its inventory. This is not an unplug.
    for(int i=0;i<10000;++i) {
        t=stableTelemetry;
        if(i%3==0) {t.pluginDeviceSnapshotValid=false;t.pluginDeviceCount=0;}
        if(i%3==1) {t.pluginDeviceCount=0;t.pluginHostDenseDeviceCount=1;}
        if(i%3==2) {t.deviceCount=0;}
        ok &= !KeyboardLayout_UpdateAutomatic(true,t) && g_automaticLocked &&
            KeyboardLayout_GetSnapshot()==stableSnapshot && g_currentPresetIdx==automatic;
    }
    t=stableTelemetry;
    ok &= !KeyboardLayout_UpdateAutomatic(true,t) && KeyboardLayout_GetSnapshot()==stableSnapshot;
    // Exercise the UI selector's freshness boundary, not just the cache.
    t=stableTelemetry;t.pluginHostLastPublishAgeMs=1000;
    ok &= !KeyboardLayout_UpdateAutomatic(true,t) && KeyboardLayout_GetSnapshot()==stableSnapshot;
    t.pluginHostLastPublishAgeMs=1001;
    KeyboardLayout_UpdateAutomatic(true,t);
    ok &= !g_automaticLocked && g_automaticPreview && g_currentPresetIdx==automatic && g_automaticStatus==AutomaticStatus::Missing;
    t=stableTelemetry;KeyboardLayout_UpdateAutomatic(true,t);
    ok &= g_automaticLocked && g_currentPresetIdx==automatic;
    t.pluginHostReady=false;
    KeyboardLayout_UpdateAutomatic(true,t);
    ok &= !g_automaticLocked && g_automaticPreview && g_currentPresetIdx==automatic;
    t=stableTelemetry;KeyboardLayout_UpdateAutomatic(true,t);
    // Repeat full disconnect/reconnect cycles and verify stable inventory does
    // not recreate the immutable render snapshot between actual transitions.
    for (int cycle=0;cycle<32;++cycle) {
        t=stableTelemetry;t.deviceCount=t.pluginDeviceCount=t.pluginHostDenseDeviceCount=0;
        KeyboardLayout_UpdateAutomatic(true,t);
        const auto disconnected=KeyboardLayout_GetSnapshot();
        ok &= disconnected==stableSnapshot;
        ok &= !g_automaticLocked && g_automaticPreview && g_currentPresetIdx==automatic;
        ok &= !KeyboardLayout_UpdateAutomatic(true,t) && KeyboardLayout_GetSnapshot()==disconnected;
        t=stableTelemetry;KeyboardLayout_UpdateAutomatic(true,t);
        const auto reconnected=KeyboardLayout_GetSnapshot();
        ok &= reconnected==stableSnapshot;
        ok &= g_automaticLocked && g_currentPresetIdx==automatic;
        ok &= !KeyboardLayout_UpdateAutomatic(true,t) && KeyboardLayout_GetSnapshot()==reconnected;
    }
    KeyboardLayout_SetAutomatic(false);KeyboardLayout_SetPresetIndex(2);
    const auto manualSnapshot=KeyboardLayout_GetSnapshot();
    for (int count=0;count<=2;++count) {
        t=stableTelemetry;t.deviceCount=t.pluginDeviceCount=t.pluginHostDenseDeviceCount=count;
        ok &= !KeyboardLayout_UpdateAutomatic(true,t) && !g_automaticLocked &&
            g_currentPresetIdx==2 && KeyboardLayout_GetSnapshot()==manualSnapshot;
    }
    KeyboardLayout_SetPresetIndex(0);KeyboardLayout_SetAutomatic(true);
    t=stableTelemetry;KeyboardLayout_UpdateAutomatic(true,t);
    if (!ok) throw std::runtime_error("automatic layout: freshness/reconnect/manual isolation failed");
    t.deviceCount=t.pluginDeviceCount=t.pluginHostDenseDeviceCount=0;
    KeyboardLayout_UpdateAutomatic(true,t);
    ok &= !g_automaticLocked && g_automaticPreview && g_currentPresetIdx==automatic;
    t=stableTelemetry;KeyboardLayout_UpdateAutomatic(true,t);
    KeyboardLayout_SetPresetIndex(2);
    ok &= g_currentPresetIdx==automatic;
    t.deviceCount=t.pluginDeviceCount=t.pluginHostDenseDeviceCount=2;
    KeyboardLayout_UpdateAutomatic(true,t);
    ok &= !g_automaticLocked && g_currentPresetIdx==0 && g_automaticStatus==AutomaticStatus::Multiple;
    KeyboardLayout_SetPresetIndex(2);
    t.deviceCount=t.pluginDeviceCount=t.pluginHostDenseDeviceCount=1;
    KeyboardLayout_UpdateAutomatic(true,t);
    KeyboardLayout_SetAutomatic(false);
    ok &= !g_automaticLocked && g_currentPresetIdx==2;
    KeyboardLayout_SetAutomatic(true);
    t={};t.deviceCount=1;t.nativeIdentityDeviceCount=1;t.nativeProtocolCount=1;t.nativeProtocols[0].connected=true;
    const auto token=halljoy::layout_identity::Token("hex80","HEX80-ANSI");
    t.nativeProtocols[0].verifiedLayoutToken=token;
    t.nativeIdentityDeviceCount=2;
    KeyboardLayout_UpdateAutomatic(true,t);
    ok &= !g_automaticLocked && g_automaticStatus==AutomaticStatus::Multiple;
    t.nativeIdentityDeviceCount=-1;
    KeyboardLayout_UpdateAutomatic(true,t);
    ok &= !g_automaticLocked && g_automaticStatus==AutomaticStatus::Searching;
    t.nativeIdentityDeviceCount=-2;
    KeyboardLayout_UpdateAutomatic(true,t);
    ok &= !g_automaticLocked && g_automaticStatus==AutomaticStatus::Missing;
    t.nativeIdentityDeviceCount=1;
    const int index=FindPresetByName(L"ATK Hex80 ANSI");
    ok &= token && index>=0;
    if (index>=0 && token) {
        const auto factory=g_presets[index].keys;
        std::vector<halljoy::native_layout::Key> keys;
        for (const auto& key:factory) keys.push_back({key.hid,key.hid});
        keys[0].assigned=keys[1].factory;keys[1].assigned=keys[0].factory;
        keys[2].assigned=0;keys[3].assigned=keys[1].factory;
        ok &= halljoy::native_layout::Publish(token,keys.data(),keys.size());
        KeyboardLayout_UpdateAutomatic(true,t);
        ok &= g_automaticLocked && halljoy::native_layout::UsesRemapping(token) &&
            g_automaticStatus==AutomaticStatus::Remapped && g_activeKeys.size()==factory.size();
        for (std::size_t i=0;i<factory.size();++i)
            ok &= g_activeKeys[i].hid==keys[i].assigned && g_activeKeys[i].x==factory[i].x &&
                g_activeKeys[i].y==factory[i].y && g_activeKeys[i].w==factory[i].w &&
                g_presets[index].keys[i].hid==factory[i].hid;
        ok &= !KeyboardLayout_UpdateAutomatic(true,t);
        BackendAnalogTelemetry disconnected{};
        KeyboardLayout_UpdateAutomatic(true,disconnected);
        ok &= !g_automaticLocked && g_automaticPreview && g_currentPresetIdx==index &&
            !halljoy::native_layout::UsesRemapping(token);
        for (std::size_t i=0;i<factory.size();++i)
            ok &= g_activeKeys[i].hid==factory[i].hid && g_activeKeys[i].x==factory[i].x;
        KeyboardLayout_UpdateAutomatic(true,t);
        ok &= g_automaticLocked && halljoy::native_layout::UsesRemapping(token);
        for (std::size_t i=0;i<factory.size();++i) ok &= g_activeKeys[i].hid==keys[i].assigned;
        ok &= !KeyboardLayout_SetKeyHid(0,5) && !KeyboardLayout_SaveActivePreset();
        const auto path=(fs::path(AppPaths_SettingsIni()).parent_path()/L"automatic-roundtrip.ini").wstring();
        ok &= KeyboardLayout_SaveToIni(path.c_str());
        wchar_t name[256]{};GetPrivateProfileStringW(L"KeyboardLayout",L"PresetName",L"",name,256,path.c_str());
        std::uint32_t preference=0;
        ok &= std::wstring(name)==g_presets[2].name &&
            halljoy::ini::ReadUnsigned(path.c_str(),L"KeyboardLayout",L"Automatic",1,0,preference) && preference==1;
        KeyboardLayout_SetAutomatic(false);
        ok &= !halljoy::native_layout::UsesRemapping(token) && g_currentPresetIdx==2;
        KeyboardLayout_LoadFromIni(path.c_str());
        ok &= KeyboardLayout_GetAutomatic() && g_currentPresetIdx==index && !g_automaticLocked && g_automaticPreview;
        ok &= !halljoy::native_layout::UsesRemapping(token) && g_activeKeys[0].hid==factory[0].hid;
        const auto previewSnapshot=KeyboardLayout_GetSnapshot();
        BackendAnalogTelemetry starting{};
        KeyboardLayout_UpdateAutomatic(false,starting);
        KeyboardLayout_UpdateAutomatic(true,starting);
        ok &= g_currentPresetIdx==index && KeyboardLayout_GetSnapshot()==previewSnapshot;
        ok &= KeyboardLayout_SaveToIni(path.c_str());
        GetPrivateProfileStringW(L"KeyboardLayout",L"PresetName",L"",name,256,path.c_str());
        ok &= std::wstring(name)==g_presets[2].name;
        KeyboardLayout_SetAutomatic(false);
        ok &= g_currentPresetIdx==2 && !g_automaticPreview;
        KeyboardLayout_LoadFromIni(path.c_str());
        KeyboardLayout_UpdateAutomatic(true,t);
        ok &= g_automaticLocked;
        keys.pop_back();
        ok &= halljoy::native_layout::Publish(token,keys.data(),keys.size());
        KeyboardLayout_UpdateAutomatic(true,t);
        ok &= !g_automaticLocked && g_currentPresetIdx==2 && g_automaticStatus==AutomaticStatus::MapFailed;
        halljoy::native_layout::Clear(token);
        KeyboardLayout_UpdateAutomatic(true,t);
        ok &= g_automaticLocked && g_automaticStatus==AutomaticStatus::Matched;
        t={};KeyboardLayout_UpdateAutomatic(true,t);
        ok &= !g_automaticLocked && g_automaticPreview && g_currentPresetIdx==index;
        KeyboardLayout_SetAutomatic(false);KeyboardLayout_SaveToIni(path.c_str());
        KeyboardLayout_SetAutomatic(true);KeyboardLayout_LoadFromIni(path.c_str());
        ok &= !KeyboardLayout_GetAutomatic();
        DeleteFileW(path.c_str());
        KeyboardLayout_LoadFromIni(path.c_str());
        ok &= KeyboardLayout_GetAutomatic();
    }
    // Native K4 lifecycle: admission closes, USB disappears, identity initializes,
    // then the same device returns. None of these steps may replace geometry.
    {
        KeyboardLayout_SetAutomatic(false);KeyboardLayout_SetPresetIndex(2);
        KeyboardLayout_SetAutomatic(true);
        BackendAnalogTelemetry k4{};
        k4.deviceCount=1;k4.nativeIdentityDeviceCount=1;k4.nativeProtocolCount=1;
        k4.nativeProtocols[0].connected=true;
        k4.nativeProtocols[0].verifiedLayoutToken=halljoy::k4_onboard::kLayoutToken;
        KeyboardLayout_UpdateAutomatic(true,k4);
        const auto snapshot=KeyboardLayout_GetSnapshot();
        const auto k4Index=FindPresetByName(halljoy::k4_onboard::kPreset);
        ok &= g_automaticLocked && g_currentPresetIdx==k4Index;
        for (int cycle=0;cycle<32;++cycle) {
            BackendAnalogTelemetry empty{};
            KeyboardLayout_UpdateAutomatic(false,empty);
            KeyboardLayout_UpdateAutomatic(true,empty);
            auto initializing=k4;initializing.nativeIdentityDeviceCount=-1;
            KeyboardLayout_UpdateAutomatic(true,initializing);
            ok &= !g_automaticLocked && g_automaticPreview && g_currentPresetIdx==k4Index &&
                KeyboardLayout_GetSnapshot()==snapshot && halljoy::native_layout::activeToken.load()==0;
            KeyboardLayout_UpdateAutomatic(true,k4);
            ok &= g_automaticLocked && !g_automaticPreview && KeyboardLayout_GetSnapshot()==snapshot;
        }
        KeyboardLayout_SetAutomatic(false);
        ok &= g_currentPresetIdx==2;
    }
    // Exact F75 identity selects geometry before analog exists. Preview neither
    // fabricates a connected source nor enables remaps, and stays render-stable.
    for(const auto* product:{"F75HE-38A6-2729-ANSI","F75HE-38A6-2742-ANSI","F75HE-0C45-FEFE-ANSI","BOOM68-0C45-80B5-ANSI"}) {
        KeyboardLayout_SetAutomatic(false);KeyboardLayout_SetPresetIndex(2);KeyboardLayout_SetAutomatic(true);
        const bool boom=strncmp(product,"BOOM68",6)==0;
        const auto f75Token=halljoy::layout_identity::Token(boom?"langtu-sonix":"aula-f75",product);
        const auto* preset=halljoy::layout_identity::Match(f75Token);
        ok &= preset && FindPresetByName(preset)>=0;
        BackendAnalogTelemetry f75{};f75.nativeProtocolCount=1;
        f75.nativeProtocols[0].present=true;f75.nativeProtocols[0].verifiedLayoutToken=f75Token;
        strcpy_s(f75.nativeProtocols[0].id,"aula-f75");
        KeyboardLayout_UpdateAutomatic(true,f75);
        ok &= g_automaticPreview && !g_automaticLocked && g_automaticStatus==AutomaticStatus::WaitingAnalog &&
            g_activeKeys.size()==(boom?67u:80u) && halljoy::native_layout::activeToken.load()==0;
        const auto snapshot=KeyboardLayout_GetSnapshot();
        ok &= !KeyboardLayout_UpdateAutomatic(true,f75) && KeyboardLayout_GetSnapshot()==snapshot;
        f75.deviceCount=1;f75.nativeIdentityDeviceCount=1;f75.nativeProtocols[0].connected=true;
        KeyboardLayout_UpdateAutomatic(true,f75);
        ok &= g_automaticLocked && !g_automaticPreview && KeyboardLayout_GetSnapshot()==snapshot;
        f75.deviceCount=0;f75.nativeProtocols[0].connected=false;
        KeyboardLayout_UpdateAutomatic(true,f75);
        ok &= g_automaticPreview && !g_automaticLocked && KeyboardLayout_GetSnapshot()==snapshot;
        f75.nativeProtocolCount=2;f75.nativeProtocols[1]=f75.nativeProtocols[0];
        KeyboardLayout_UpdateAutomatic(true,f75);
        ok &= !g_automaticLocked && !g_automaticPreview && g_automaticStatus==AutomaticStatus::Multiple && g_currentPresetIdx==2;
        KeyboardLayout_SetAutomatic(false);
    }
    // The AK980 identity can preview the official geometry while the
    // read-only probe is still evaluating whether depths are usable.
    {
        KeyboardLayout_SetAutomatic(false);KeyboardLayout_SetPresetIndex(2);KeyboardLayout_SetAutomatic(true);
        BackendAnalogTelemetry ak980{};ak980.nativeProtocolCount=1;
        auto& n=ak980.nativeProtocols[0];n.present=true;n.vendorId=0x0c45;n.productId=0x8044;
        n.verifiedLayoutToken=halljoy::layout_identity::Token("sonix-driveall","AK980MAX-0C45-8043");
        strcpy_s(n.id,"aula-mini60-he-pro");
        KeyboardLayout_UpdateAutomatic(true,ak980);
        ok &= !g_automaticPreview && !g_automaticLocked && g_currentPresetIdx==2;
        n.productId=0x8043;
        KeyboardLayout_UpdateAutomatic(true,ak980);
        ok &= n.verifiedLayoutToken && g_automaticPreview && !g_automaticLocked && g_activeKeys.size()==101 &&
              g_automaticStatus==AutomaticStatus::WaitingAnalog && halljoy::native_layout::activeToken.load()==0;
        ak980.nativeProtocolCount=2;ak980.nativeProtocols[1]=n;
        KeyboardLayout_UpdateAutomatic(true,ak980);
        ok &= !g_automaticPreview && !g_automaticLocked && g_currentPresetIdx==2 &&
              g_automaticStatus==AutomaticStatus::Multiple;
        KeyboardLayout_SetAutomatic(false);
    }
    // Exact SparkLink selectors appear after a live sample, and recover on reconnect.
    for (const auto& [product, count] : {
            std::pair{"SU75PRO-3002-00300002-ANSI", 81u},
            std::pair{"SU75ULTRA-3007-00300007-ANSI", 81u},
            std::pair{"FLASH75PRO-1A10-001A0010-ANSI", 82u}}) {
        KeyboardLayout_SetAutomatic(false);KeyboardLayout_SetPresetIndex(2);KeyboardLayout_SetAutomatic(true);
        const auto sparkToken=halljoy::layout_identity::Token("sparklink",product);
        BackendAnalogTelemetry sparkTelemetry{};sparkTelemetry.deviceCount=1;sparkTelemetry.nativeIdentityDeviceCount=1;sparkTelemetry.nativeProtocolCount=1;
        auto& n=sparkTelemetry.nativeProtocols[0];n.present=true;n.connected=true;n.verifiedLayoutToken=sparkToken;strcpy_s(n.id,"sparklink");
        KeyboardLayout_UpdateAutomatic(true,sparkTelemetry);
        ok &= sparkToken && g_automaticLocked && !g_automaticPreview && g_activeKeys.size()==count &&
            FindPresetByName(halljoy::layout_identity::Match(sparkToken))==g_currentPresetIdx;
        n.connected=false;n.verifiedLayoutToken=0;sparkTelemetry.deviceCount=0;
        KeyboardLayout_UpdateAutomatic(true,sparkTelemetry);ok &= !g_automaticLocked;
        n.connected=true;n.verifiedLayoutToken=sparkToken;sparkTelemetry.deviceCount=1;
        KeyboardLayout_UpdateAutomatic(true,sparkTelemetry);ok &= g_automaticLocked && g_activeKeys.size()==count;
        KeyboardLayout_SetAutomatic(false);ok &= g_currentPresetIdx==2;
    }
    {
        KeyboardLayout_SetAutomatic(false);
        KeyboardLayout_SetPresetIndex(2);
        KeyboardLayout_SetAutomatic(true);
        BackendAnalogTelemetry telemetry{};
        telemetry.deviceCount=1;
        telemetry.nativeIdentityDeviceCount=1;
        telemetry.nativeProtocolCount=1;
        auto& native=telemetry.nativeProtocols[0];
        native.present=true;
        native.connected=true;
        strcpy_s(native.id,"steelseries_apex");
        const auto apexToken=halljoy::layout_identity::Token("steelseries-apex","APEXPROMINIWIRELESS-1038-1626-ANSI");
        native.verifiedLayoutToken=apexToken;
        KeyboardLayout_UpdateAutomatic(true,telemetry);
        ok &= apexToken && g_automaticLocked && g_activeKeys.size()==61 &&
            FindPresetByName(L"SteelSeries Apex Pro Mini Wireless ANSI")==g_currentPresetIdx;
        native.verifiedLayoutToken=0;
        KeyboardLayout_UpdateAutomatic(true,telemetry);
        ok &= !g_automaticLocked;
        KeyboardLayout_SetAutomatic(false);
    }
    for(const auto& [protocol,product]:{
            std::pair{"mchose-ace68","ACE68III-3837-3003"},
            std::pair{"rongyuan-stream","RY1B-2729"},
            std::pair{"rongyuan-snapshot","AKKOMOD68HE-3163"}}) {
        KeyboardLayout_SetAutomatic(false);KeyboardLayout_SetPresetIndex(2);KeyboardLayout_SetAutomatic(true);
        BackendAnalogTelemetry proof{};
        proof.deviceCount=1;proof.nativeIdentityDeviceCount=1;proof.nativeProtocolCount=1;
        auto& provider=proof.nativeProtocols[0];
        provider.present=true;provider.connected=true;
        provider.verifiedLayoutToken=halljoy::layout_identity::Token(protocol,product);
        strcpy_s(provider.id,protocol);
        KeyboardLayout_UpdateAutomatic(true,proof);
        ok &= provider.verifiedLayoutToken && g_automaticLocked && g_activeKeys.size()==68 &&
            FindPresetByName(halljoy::layout_identity::Match(provider.verifiedLayoutToken))==g_currentPresetIdx;
        KeyboardLayout_SetAutomatic(false);ok &= g_currentPresetIdx==2;
    }
    // GT75 preview has81 magnetic keys plus two display-only RT controls.
    {
        KeyboardLayout_SetAutomatic(false);KeyboardLayout_SetPresetIndex(2);KeyboardLayout_SetAutomatic(true);
        BackendAnalogTelemetry gt{};gt.nativeProtocolCount=1;
        auto& n=gt.nativeProtocols[0];n.present=true;
        n.verifiedLayoutToken=halljoy::layout_identity::Token("mchose-gt75","GT75-3837-302D-ANSI");
        strcpy_s(n.id,"mchose-gt75");KeyboardLayout_UpdateAutomatic(true,gt);
        ok &= g_automaticPreview && !g_automaticLocked && g_activeKeys.size()==83 && halljoy::native_layout::activeToken.load()==0;
        const auto before=KeyboardLayout_GetSnapshot();
        gt.deviceCount=1;gt.nativeIdentityDeviceCount=1;n.connected=true;KeyboardLayout_UpdateAutomatic(true,gt);
        ok &= g_automaticLocked && !g_automaticPreview && KeyboardLayout_GetSnapshot()==before;
        KeyboardLayout_SetAutomatic(false);
    }
    // Akko3131 has87 mapped keyboard positions and a display-only calculator.
    // Both complete remaps and an unavailable cache must retain automatic geometry.
    {
        const auto akkoToken=halljoy::layout_identity::Token("rongyuan-snapshot","AKKO5087V3HE-3131");
        const int akkoIndex=FindPresetByName(L"Akko 5087 V3 HE ANSI");
        ok &= akkoToken && akkoIndex>=0;
        if(akkoToken && akkoIndex>=0) {
            KeyboardLayout_SetAutomatic(false);KeyboardLayout_SetPresetIndex(2);
            KeyboardLayout_SetAutomatic(true);
            t={};t.deviceCount=1;t.nativeIdentityDeviceCount=1;t.nativeProtocolCount=1;
            t.nativeProtocols[0].connected=true;t.nativeProtocols[0].verifiedLayoutToken=akkoToken;
            std::vector<halljoy::native_layout::Key> map;
            unsigned display=0;
            for(const auto& key:g_presets[akkoIndex].keys) {
                if(key.hid) map.push_back({key.hid,key.hid});else ++display;
            }
            ok &= map.size()==87 && display==1 && g_presets[akkoIndex].keys.size()==88;
            ok &= halljoy::native_layout::Publish(akkoToken,map.data(),map.size());
            KeyboardLayout_UpdateAutomatic(true,t);
            ok &= g_automaticLocked && g_currentPresetIdx==akkoIndex &&
                g_automaticStatus==AutomaticStatus::Remapped && g_activeKeys.size()==88;
            halljoy::native_layout::Clear(akkoToken);
            KeyboardLayout_UpdateAutomatic(true,t);
            ok &= g_automaticLocked && g_currentPresetIdx==akkoIndex && g_activeKeys.size()==88;
            KeyboardLayout_SetAutomatic(false);
        }
    }
    // HERO84 complete remaps preserve physical geometry, including modifiers and Fn.
    {
        const auto heroToken=halljoy::layout_identity::Token("aula-hero84","110000000005");
        const int heroIndex=FindPresetByName(L"Aula HERO84 HE ANSI");
        ok &= heroToken && heroIndex>=0;
        if (heroToken && heroIndex>=0) {
            std::vector<halljoy::native_layout::Key> map;
            for (const auto& key:g_presets[heroIndex].keys) map.push_back({key.hid,key.hid});
            for (auto& key:map) if(key.factory==26) key.assigned=4;
            ok &= halljoy::native_layout::Publish(heroToken,map.data(),map.size());
            KeyboardLayout_SetAutomatic(true);
            t={};t.deviceCount=1;t.nativeIdentityDeviceCount=1;t.nativeProtocolCount=1;
            t.nativeProtocols[0].connected=true;t.nativeProtocols[0].verifiedLayoutToken=heroToken;
            KeyboardLayout_UpdateAutomatic(true,t);
            ok &= g_automaticLocked && g_currentPresetIdx==heroIndex && g_automaticStatus==AutomaticStatus::Remapped;
            for (std::size_t i=0;i<map.size();++i) ok &= g_activeKeys[i].hid==map[i].assigned;
            t.nativeIdentityDeviceCount=2;KeyboardLayout_UpdateAutomatic(true,t);
            ok &= !g_automaticLocked && !halljoy::native_layout::UsesRemapping(heroToken);
            halljoy::native_layout::Clear(heroToken);
        }
    }
    {
        const auto o3cToken=halljoy::layout_identity::Token("sayo-o3c","O3C-8089-0009");
        const int o3cPreset=FindPresetByName(L"SayoDevice O3C ANSI");
        ok &= o3cToken && o3cPreset>=0;
        KeyboardLayout_SetAutomatic(false);KeyboardLayout_SetPresetIndex(o3cPreset);
        for(const auto bindings : {std::array<std::uint16_t,3>{}, {9,0,11}, {9,9,9}}) {
            KeyboardLayout_SetAutomatic(true);
            t={};t.deviceCount=1;t.nativeIdentityDeviceCount=1;t.nativeProtocolCount=1;
            t.nativeProtocols[0].connected=true;t.nativeProtocols[0].verifiedLayoutToken=o3cToken;
            const auto map=halljoy::sayo::o3c::Layout(bindings);
            ok &= halljoy::native_layout::Publish(o3cToken,map.data(),map.size());
            KeyboardLayout_UpdateAutomatic(true,t);
            ok &= g_automaticLocked && g_activeKeys.size()==3;
            if(g_activeKeys.size()==3) for(size_t i=0;i<3;++i) {
                ok &= g_activeKeys[i].hid==halljoy::keycode::kO3cFirst+i;
                if(!bindings[i]) ok &= g_ownedLabels[i]==L"Key "+std::to_wstring(i+1);
                else ok &= g_ownedLabels[i]==(bindings[i]==9 ? L"F" : L"H");
            }
            ok &= !KeyboardLayout_UpdateAutomatic(true,t);
            KeyboardLayout_SetAutomatic(false);
            ok &= !g_automaticLocked && g_activeKeys.size()==3;
            if(g_activeKeys.size()==3) for(size_t i=0;i<3;++i)
                ok &= g_activeKeys[i].hid==halljoy::sayo::o3c::Factory[i];
            halljoy::native_layout::Clear(o3cToken);
        }
    }
    for (const auto& model:ipi::models) {
        KeyboardLayout_SetAutomatic(true);
        t={};t.deviceCount=1;t.nativeIdentityDeviceCount=1;t.nativeProtocolCount=1;t.nativeProtocols[0].connected=true;
        const auto modelToken=halljoy::layout_identity::Token("ipi-addressed",model.product);
        t.nativeProtocols[0].verifiedLayoutToken=modelToken;
        std::vector<halljoy::native_layout::Key> map;
        for(std::size_t i=0;i<model.count;++i) {
            const auto hid=ipi::factoryHids[model.ids[i]];map.push_back({hid,hid});
        }
        ok &= halljoy::native_layout::Publish(modelToken,map.data(),map.size());
        KeyboardLayout_UpdateAutomatic(true,t);
        ok &= g_automaticLocked && g_automaticStatus==AutomaticStatus::Remapped;
        halljoy::native_layout::Clear(modelToken);
    }
    KeyboardLayout_SetAutomatic(false);KeyboardLayout_SetPresetIndex(savedPreset);
    KeyboardLayout_SetAutomatic(savedEnabled);g_manualPreset=savedManual;
    return ok;
}
#endif

void KeyboardLayout_ArmFirstRunSelection()
{
    g_firstRunLayout.Arm();
}

bool KeyboardLayout_TryFirstRunSelection(bool searchCompleted, const BackendAnalogTelemetry& t)
{
    if (!g_firstRunLayout.Pending() || !searchCompleted || !t.pluginHostReady ||
        !t.pluginHostSnapshotGeneration || t.pluginHostLastPublishAgeMs > 1000) return false;
    int nativeCount = 0;
    for (int i = 0; i < t.nativeProtocolCount && i < kBackendMaxNativeProtocols; ++i)
        if (t.nativeProtocols[i].connected) ++nativeCount;
    // Backend and host telemetry can arrive on adjacent ticks. Do not consume
    // a provisional zero or partial source list as a completed decision.
    if (t.pluginDeviceCount != t.pluginHostDenseDeviceCount ||
        t.deviceCount != t.pluginDeviceCount + nativeCount) return false;
    const wchar_t* preset = nullptr;
    if (t.deviceCount == 1 && t.pluginDeviceCount == 1)
    {
        const auto& d = t.pluginDevices[0];
        if (d.present && (d.flags & BackendAnalogDeviceFlag_Connected))
        {
            preset = halljoy::layout_selection::Match(d.vendorId, d.productId,
                d.usagePage, d.usage, d.rows, d.columns);
            if (!preset)
                preset = halljoy::layout_selection::MatchDrunkDeer(d.vendorId,d.productId,
                    d.rows,d.columns,(d.flags & BackendAnalogDeviceFlag_VerifiedModel)!=0,
                    std::string_view(d.name,strnlen_s(d.name,sizeof(d.name))));
        }
    }
    if (t.deviceCount == 1 && nativeCount == 1 && t.pluginDeviceCount == 0)
        for (int i=0;i<t.nativeProtocolCount && i<kBackendMaxNativeProtocols;++i)
            if (t.nativeProtocols[i].connected)
            {
                const auto token=t.nativeProtocols[i].verifiedLayoutToken;
                preset = halljoy::layout_identity::Match(token);
                if(const auto* hero=halljoy::hero_family::Match(token))preset=hero;
                if(const auto* rm=halljoy::aula_rm_family::Match(token))preset=rm;
                if(token==halljoy::k4_onboard::kLayoutToken) preset=halljoy::k4_onboard::kPreset;
#if defined(HALLJOY_RUST_MAPPING)
                if(const auto* farPreset=halljoy::keychron_far::MatchLayout(token)) preset=farPreset;
                if(const auto* drunkDeerPreset=halljoy::drunkdeer_rust::MatchLayout(token)) preset=drunkDeerPreset;
                if(const auto* nuphyPreset=halljoy::nuphy_rust::MatchLayout(token)) preset=nuphyPreset;
#endif
                if(const auto* shark=halljoy::sharklayout::Match(token))preset=shark;
#if defined(HALLJOY_AULA_MINI60_NATIVE)
                if(token==halljoy::mini60::LayoutToken)preset=halljoy::mini60::Preset;
                if(token==halljoy::mini60::BaseLayoutToken)preset=halljoy::mini60::BasePreset;
                if(token==halljoy::mini60::MaxLayoutToken)preset=halljoy::mini60::MaxPreset;
#endif
#if defined(HALLJOY_IROK_NA87_NATIVE)
                if (token==irok_na87::kAnsiLayoutToken) preset=irok_na87::kAnsiPreset;
#endif
            }
    if (!g_firstRunLayout.Consume(true, (unsigned)t.deviceCount, preset != nullptr)) return false;
    EnsureInit();
    const int index = FindPresetByName(preset);
    if (index < 0) return false;
    ActivatePreset(index); // Shared overlay snapshot follows unless explicitly selected.
    return true;
}

#if defined(HALLJOY_ANALOG_SIMULATOR)
int KeyboardLayout_RunStorageBenchmark()
{
    // Only called by an isolated file-only role before any logger/UI/device work.
    if (!wcsstr(GetCommandLineW(), L"--halljoy-test-data-root ") ||
        !wcsstr(GetCommandLineW(), L"--halljoy-test-legacy-root ")) return 70;
    if (!AppPaths_Initialize()) return 71;
    if (wcsstr(GetCommandLineW(), L"--profile-storage-verify")) {
        extern bool HallJoy_RunProfileTransactionTests();
        return HallJoy_RunProfileTransactionTests() ? 0 : 74;
    }
    LARGE_INTEGER frequency{}, start{}, end{};
    QueryPerformanceFrequency(&frequency);
    QueryPerformanceCounter(&start);
    EnsureInit();
    QueryPerformanceCounter(&end);
    const double initMs = 1000.0 * (end.QuadPart - start.QuadPart) / frequency.QuadPart;
    size_t files = 0;
    std::error_code ec;
    for (const auto& entry : fs::directory_iterator(AppPaths_LayoutsDir(), ec))
        if (entry.path().extension() == L".ini") ++files;
    bool verified = true;
    double saveMs = 0;
    if (wcsstr(GetCommandLineW(), L"--layout-storage-verify")) {
        verified = KeyboardLayout_TestFirstRunSelection();
        PresetStore candidate = g_presets.front();
        candidate.filePath = (fs::path(AppPaths_LayoutsDir()).parent_path() / L"storage-roundtrip.ini").wstring();
        candidate.brand = L"  Unicode \x0416 \x65E5  ";
        candidate.labels[0] = L"  \"quote\"|slash\\\n\x0416\x65E5  ";
        candidate.keys[0].y = 117;
        BindPresetLabels(candidate);
        QueryPerformanceCounter(&start);
        verified &= SavePresetFile(candidate);
        QueryPerformanceCounter(&end);
        saveMs = 1000.0 * (end.QuadPart - start.QuadPart) / frequency.QuadPart;
        PresetStore loaded;
        verified &= LoadPresetFile(candidate.filePath.c_str(), loaded, true) &&
            loaded.labels[0] == candidate.labels[0] && loaded.brand == candidate.brand && loaded.keys[0].y == 117;
        const auto previousLabel = candidate.labels[0];
        candidate.labels[0] = L"Rejected edit";
        BindPresetLabels(candidate);
        for (const auto stage : {HallJoyPersistence::SaveStage::Prepare, HallJoyPersistence::SaveStage::Write,
            HallJoyPersistence::SaveStage::Flush, HallJoyPersistence::SaveStage::Validate, HallJoyPersistence::SaveStage::Replace}) {
            IniUtil_TestSetFailureStage(stage);
            verified &= !SavePresetFile(candidate);
            IniUtil_TestSetFailureStage(HallJoyPersistence::SaveStage::None);
            verified &= LoadPresetFile(candidate.filePath.c_str(), loaded, true) && loaded.labels[0] == previousLabel;
        }
        // Production editor operations with a previously memory-only source.
        int created = -1;
        verified &= KeyboardLayout_CreatePreset(L"Storage custom", &created, 0, true, L"Custom");
        verified &= created >= 0 && KeyboardLayout_SetKeyGeometry(0, 0, 123, 42) && KeyboardLayout_SaveActivePreset();
        PresetStore edited;
        verified &= created >= 0 && LoadPresetFile(g_presets[created].filePath.c_str(), edited) && edited.keys[0].x == 123;
        verified &= KeyboardLayout_DeletePreset(created);
        candidate.filePath = (fs::path(AppPaths_LayoutsDir()) / L"Storage restart.ini").wstring();
        candidate.labels[0] = previousLabel;
        candidate.keys[0].x = 123;
        BindPresetLabels(candidate);
        verified &= SavePresetFile(candidate);
    }
    if (wcsstr(GetCommandLineW(), L"--layout-storage-check-restart")) {
        const int index = FindPresetByName(L"Storage restart");
        verified &= index >= 0;
        if (index >= 0) {
            const auto& restored = g_presets[index];
            verified &= restored.keys[0].x == 123 && restored.keys[0].y == 117 &&
                restored.brand == L"  Unicode \x0416 \x65E5  " &&
                restored.labels[0] == L"  \"quote\"|slash\\\n\x0416\x65E5  ";
        }
    }
    if (wcsstr(GetCommandLineW(), L"--settings-storage-verify")) {
        extern bool SettingsIni_Save(const wchar_t*);
        const auto settingsPath = (fs::path(AppPaths_LayoutsDir()).parent_path() / L"settings-benchmark.ini").wstring();
        QueryPerformanceCounter(&start);
        verified &= SettingsIni_Save(settingsPath.c_str());
        QueryPerformanceCounter(&end);
        saveMs = 1000.0 * (end.QuadPart - start.QuadPart) / frequency.QuadPart;
    }
    wchar_t text[512]{};
    swprintf_s(text, L"init_ms=%.3f\r\npresets=%zu\r\nlayout_files=%zu\r\nsave_ms=%.3f\r\nverified=%d\r\n",
        initMs, g_presets.size(), files, saveMs, verified ? 1 : 0);
    const auto path = (fs::path(AppPaths_LayoutsDir()).parent_path() / L"layout-storage-result.txt").wstring();
    HANDLE file = CreateFileW(path.c_str(), GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (file == INVALID_HANDLE_VALUE) return 72;
    DWORD written = 0;
    std::wstring reportText = text;
    if (wcsstr(GetCommandLineW(), L"--layout-storage-catalog"))
        for (const auto& preset : g_presets) reportText += L"preset=" + preset.name + L"\r\n";
    const DWORD bytes = static_cast<DWORD>(reportText.size() * sizeof(wchar_t));
    const bool ok = WriteFile(file, reportText.data(), bytes, &written, nullptr) && written == bytes;
    CloseHandle(file);
    return ok && verified ? 0 : 73;
}
#endif
