#include "ui_language_win32.h"
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <windowsx.h>
#include <commdlg.h>
#include <shellapi.h>
#include <commctrl.h>
#include <algorithm>
#include <filesystem>
#include <map>
#include <string>
#include <vector>
#include <objidl.h>
#include <gdiplus.h>

#include "profiles_page.h"
#include "game_profile_service.h"
#include "custom_page_controls.h"
#include "custom_page_surface.h"
#include "premium_combo.h"
#include "ui_theme.h"
#include "ui_activity.h"
#include "win_util.h"
#include "app.h"
#include "keyboard_scan_hid.h"
#include "ui_popup_menu.h"
#if defined(HALLJOY_RUST_MAPPING)
#include "halljoy_profile_strip.h"
#include "halljoy_profiles_page.h"
#endif
#if defined(HALLJOY_RUST_MAPPING) || defined(HALLJOY_ANALOG_SIMULATOR)
#include "test_thread_desktop.h"
#endif

#pragma comment(lib, "Comdlg32.lib")
#pragma comment(lib, "Shell32.lib")
#pragma comment(lib, "Comctl32.lib")

using namespace Gdiplus;
namespace svc = halljoy::profiles::service;
namespace prof = halljoy::profiles;
namespace sc = halljoy::shortcuts;

namespace {

int S(HWND hwnd, int px) { return WinUtil_ScalePx(hwnd, px); }

enum Id : int {
    ID_NONE = 0, ID_NEW = 1, ID_IMPORT, ID_ACTIVATE, ID_DUPLICATE, ID_RENAME, ID_EXPORT, ID_DELETE,
    ID_ADD_RUNNING, ID_ADD_BROWSE, ID_SHORTCUT, ID_SHORTCUT_CLEAR, ID_AUTOMATIC, ID_FOCUS_COMBO,
    ID_NOTIFY, ID_NEXT_SC, ID_NEXT_SC_CLEAR, ID_AUTO_SC, ID_AUTO_SC_CLEAR, ID_RETURN_AUTO, ID_UNDO,
    ID_CARD = 1000, ID_RULE_TITLE = 2000, ID_RULE_REMOVE = 3000, ID_RECENT = 4000,
};
constexpr int kComboId = 7801, kEditId = 7802;
enum class Capture { None, Profile, Next, Auto };
enum class Edit { None, Rename, Title };

struct Hit { int id; RECT rc; bool enabled; };
struct RuleRow { std::size_t index; RECT rc, icon, text, title, remove; };
struct Chip { RECT rc; std::wstring exe, label; };

struct Page {
    CustomPageSurface surface;
    CustomPageScrollController scroll;
    int scrollY = 0, contentHeight = 0;
    std::wstring selected;
    std::vector<std::wstring> names;
    std::vector<Hit> hits;
    std::vector<RECT> cards;
    std::vector<RuleRow> rows;
    std::vector<Chip> chips;
    int hotId = 0, pressedId = 0;
    // Static layout
    RECT status{}, statusText{}, returnAuto{}, undo{}, error{};
    RECT leftLabel{}, newBtn{}, importBtn{};
    RECT name{}, subtitle{}, actions[5]{};
    RECT gamesLabel{}, gamesHint{}, emptyGames{}, addRunning{}, addBrowse{}, recentLabel{};
    RECT shortcutLabel{}, shortcutBtn{}, shortcutClear{};
    RECT autoLabel{}, automatic{}, focusLabel{}, focusCombo{}, notify{};
    RECT nextLabel{}, nextBtn{}, nextClear{}, autoScLabel{}, autoScBtn{}, autoScClear{};
    bool isDefault = false;
    HWND combo = nullptr;
    HWND edit = nullptr;
    Edit editKind = Edit::None;
    std::size_t editRule = 0;
    RECT editRect{};
    Capture capture = Capture::None;
    bool visualPending = false;
    std::map<std::wstring, HICON> icons; // lower-case exe file name
    std::map<std::wstring, std::wstring> knownPaths;
};

HWND g_page = nullptr;
HWND g_selector = nullptr;

Page* State(HWND h) { return reinterpret_cast<Page*>(GetWindowLongPtrW(h, GWLP_USERDATA)); }

std::wstring Lower(std::wstring s) { for (auto& c : s) c = prof::Fold(c); return s; }

// --- Data helpers ---------------------------------------------------------------
std::vector<std::size_t> RulesOf(const std::wstring& profile) {
    std::vector<std::size_t> out;
    const auto& games = svc::session.catalog.games;
    for (std::size_t i = 0; i < games.size(); ++i) if (prof::Same(games[i].profile, profile)) out.push_back(i);
    return out;
}

std::wstring ModeText() {
    if (!svc::Automatic()) return UiText(L"Automatic switching is off");
    return svc::Manual() ? UiText(L"Automatic: editing this profile until a game gains focus") : UiText(L"Automatic: follows the game in focus");
}

HICON IconFor(Page* st, const std::wstring& exe) {
    const auto key = Lower(std::wstring(prof::FileName(exe)));
    if (auto it = st->icons.find(key); it != st->icons.end()) return it->second;
    std::wstring path = prof::IsFullPath(exe) ? exe : std::wstring();
    for (const auto& rule : svc::session.catalog.games)
        if (path.empty() && !rule.path.empty() && prof::Same(prof::FileName(rule.path), key)) path = rule.path;
    if (path.empty()) if (auto it = st->knownPaths.find(key); it != st->knownPaths.end()) path = it->second;
    if (path.empty()) for (const auto& r : svc::recent) if (prof::Same(prof::FileName(r.exe), key)) path = r.exe;
    if (path.empty()) return nullptr; // retry later, when the path becomes known
    SHFILEINFOW info{};
    HICON icon = nullptr;
    if (SHGetFileInfoW(path.c_str(), 0, &info, sizeof(info), SHGFI_ICON | SHGFI_LARGEICON)) icon = info.hIcon;
    st->icons[key] = icon;
    return icon;
}

// --- Layout -----------------------------------------------------------------------
void AddHit(Page* st, int id, const RECT& rc, bool enabled = true) { st->hits.push_back({ id, rc, enabled }); }

SIZE TextSize(HWND h, const std::wstring& text) {
    HDC dc = GetDC(h);
    HGDIOBJ old = SelectObject(dc, UiLocaleFont(static_cast<HFONT>(GetStockObject(SYSTEM_FONT)), WinUtil_GetDpiForWindowCompat(h)));
    RECT r{ 0, 0, 0, 0 };
    DrawTextW(dc, text.c_str(), -1, &r, DT_CALCRECT | DT_SINGLELINE);
    SelectObject(dc, old);
    ReleaseDC(h, dc);
    return { r.right - r.left, r.bottom - r.top };
}

void Layout(HWND h, Page* st) {
    RECT client{}; GetClientRect(h, &client);
    const int m = S(h, 16), gap = S(h, 8);
    const int width = std::max<int>(2 * m + 1, CustomPageSurface_GetScrollTrackRect(h).left - S(h, 8) + m);
#if defined(HALLJOY_RUST_MAPPING)
    const auto dpi = WinUtil_GetDpiForWindowCompat(h);
    const CustomPageTextMetrics metrics(h);
    const auto measure = [&](const wchar_t* caption){ return metrics.Width(UiText(caption)); };
    const auto at = [](HallJoySettingsRect r, int x, int y) -> RECT {
        if (r.right<=r.left || r.bottom<=r.top) return {};
        return {x+r.left,y+r.top,x+r.right,y+r.bottom};
    };
    const auto status = UiText(L"Active: ") + GlobalProfiles_GetActiveName() + L"   |   " + ModeText();
    const auto header = halljoy_profiles_header_v1(dpi,width-2*m,metrics.Width(status),
        svc::Automatic() && svc::Manual() ? measure(L"Return to automatic") : -1,measure(L"Undo edits"));
    const bool twoCol = header.right!=0;
    const int leftW = header.left, xL = m, xR = m+header.right;
#else
    const bool twoCol = width >= S(h, 640);
    const int leftW = twoCol ? std::clamp(width * 32 / 100, S(h, 200), S(h, 280)) : width - 2 * m;
    const int xL = m, xR = twoCol ? m + leftW + S(h, 28) : m;
#endif
    const int rightW = std::max(1, width - xR - m);
    const int rightEnd = xR + rightW;
    const CustomPageTextMetrics text(h);
#if !defined(HALLJOY_RUST_MAPPING)
    const auto buttonWidth = [&](const wchar_t* caption, int preferred) {
        return std::max(preferred, text.Width(UiText(caption)) + S(h, 18));
    };
#endif
    const auto wrapped = [&](const wchar_t* caption, int available, int minimum) {
        return std::max(minimum, text.WrappedHeight(UiText(caption), available));
    };
#if !defined(HALLJOY_RUST_MAPPING)
    const int clearW = std::min(rightW / 2, buttonWidth(L"Clear", S(h, 80)));
    auto shortcutButtons = [&](int left, int y, RECT& button, RECT& clear) {
        clear = RECT{rightEnd-clearW,y,rightEnd,y+S(h,30)};
        button = RECT{left,y,std::max(left, static_cast<int>(clear.left)-gap),y+S(h,30)};
    };
#endif
    st->hits.clear(); st->cards.clear(); st->rows.clear(); st->chips.clear();
    GlobalProfiles_List(st->names);
    if (st->selected.empty() || !prof::Exists(st->selected)) st->selected = GlobalProfiles_GetActiveName();
    st->isDefault = GlobalProfiles_IsDefault(st->selected);
    const bool active = prof::Same(st->selected, GlobalProfiles_GetActiveName());

    int y = m;
    const bool showReturn = svc::Automatic() && svc::Manual();
#if defined(HALLJOY_RUST_MAPPING)
    st->status = at(header.bar,m,y);
    st->statusText = at(header.status,m,y);
    st->returnAuto = at(header.resume,m,y);
    st->undo = at(header.undo,m,y);
#else
    const int undoW = buttonWidth(L"Undo edits", S(h, 150));
    const int returnW = buttonWidth(L"Return to automatic", S(h, 170));
    const int statusAvailable = width - 2 * m - S(h, 12);
    const auto status = UiText(L"Active: ") + GlobalProfiles_GetActiveName() + L"   |   " + ModeText();
    const int buttonsW = undoW + (showReturn ? returnW + gap : 0);
    const bool stackStatus = text.Width(status) + buttonsW + gap > statusAvailable;
    const int buttonY = y + (stackStatus ? S(h, 34) : 0);
    st->statusText = {m + S(h, 12), y, width - m - (stackStatus ? S(h, 6) : buttonsW + gap), y + S(h, 30)};
    const int buttonLeft = std::max(m, width - m - buttonsW);
    CustomPageControlRow statusButtons(buttonLeft, width - m, buttonY, S(h, 30), gap);
    st->returnAuto = showReturn ? statusButtons.Place(returnW) : RECT{};
    st->undo = statusButtons.Place(undoW);
    st->status = {m, y, width - m, statusButtons.Bottom()};
#endif
    AddHit(st, ID_UNDO, st->undo, bool(svc::session.checkpoint));
    if (showReturn) AddHit(st, ID_RETURN_AUTO, st->returnAuto);
    y = st->status.bottom + S(h, 12);
    st->error = RECT{};
    if (!svc::session.error.empty()) {
        const int height = std::max(S(h, 36), text.WrappedHeight(svc::session.error.Resolve(), width - 2 * m));
        st->error = {m, y, width - m, y + height};
        y += height + S(h, 10);
    }
    const int top = y;

    // Left: profile cards.
    int yl = top;
    st->leftLabel = RECT{ xL, yl, xL + leftW, yl + S(h, 20) }; yl += S(h, 26);
    for (std::size_t i = 0; i < st->names.size(); ++i) {
        RECT rc{ xL, yl, xL + leftW, yl + S(h, 52) };
        st->cards.push_back(rc);
        AddHit(st, ID_CARD + static_cast<int>(i), rc);
        yl += S(h, 58);
    }
#if defined(HALLJOY_RUST_MAPPING)
    const int leftText[5]={measure(L"+ New profile"),measure(L"Import...")};
    const auto create = halljoy_profiles_buttons_v1(dpi,leftW,leftText,2,svc::session.readOnly?4:0);
    yl += S(h,4);
    st->newBtn=at(create.button[0],xL,yl);
    st->importBtn=at(create.button[1],xL,yl);
    AddHit(st,ID_NEW,st->newBtn,(create.enabled&1)!=0);
    AddHit(st,ID_IMPORT,st->importBtn,(create.enabled&2)!=0);
    yl += create.bottom+m;
#else
    const int halfL = (leftW - gap) / 2;
    CustomPageControlRow leftButtons(xL, xL + leftW, yl + S(h, 4), S(h, 30), gap);
    st->newBtn = leftButtons.Place(buttonWidth(L"+ New profile", halfL));
    st->importBtn = leftButtons.Place(buttonWidth(L"Import...", halfL));
    AddHit(st, ID_NEW, st->newBtn); AddHit(st, ID_IMPORT, st->importBtn);
    yl = leftButtons.Bottom() + m;

#endif
    // Right: selected profile.
    int yr = twoCol ? top : yl + S(h, 8);
    st->name = RECT{ xR, yr, rightEnd, yr + S(h, 26) }; yr += S(h, 26);
    st->subtitle = RECT{ xR, yr, rightEnd, yr + S(h, 20) }; yr += S(h, 30);
#if !defined(HALLJOY_RUST_MAPPING)
    const int bw = std::min(S(h, 112), (rightW - 4 * gap) / 5);
#endif
    const int actionIds[5] = { ID_ACTIVATE, ID_DUPLICATE, ID_RENAME, ID_EXPORT, ID_DELETE };
    const wchar_t* actionLabels[] = {active ? L"Active" : L"Activate", L"Duplicate", L"Rename", L"Export...", L"Delete"};
#if defined(HALLJOY_RUST_MAPPING)
    int measured[5]{};
    for (int i=0;i<5;++i) measured[i]=measure(actionLabels[i]);
    const auto actions=halljoy_profiles_buttons_v1(dpi,rightW,measured,5,
        (active?1:0)|(st->isDefault?2:0)|(svc::session.readOnly?4:0));
    for (int i=0;i<5;++i) {
        st->actions[i]=at(actions.button[i],xR,yr);
        AddHit(st,actionIds[i],st->actions[i],(actions.enabled&(1u<<i))!=0);
    }
    yr += actions.bottom+S(h,26);
#else
    CustomPageControlRow actions(xR, rightEnd, yr, S(h, 30), gap);
    for (int i = 0; i < 5; ++i) {
        st->actions[i] = actions.Place(buttonWidth(actionLabels[i], bw));
        bool enabled = true;
        if (actionIds[i] == ID_ACTIVATE) enabled = !active;
        if (actionIds[i] == ID_RENAME) enabled = !st->isDefault;
        if (actionIds[i] == ID_DELETE) enabled = !st->isDefault && !active;
        AddHit(st, actionIds[i], st->actions[i], enabled && !svc::session.readOnly);
    }
    yr = actions.Bottom() + S(h, 26);

#endif
    if (!st->isDefault) {
        st->gamesLabel = RECT{ xR, yr, rightEnd, yr + S(h, 20) }; yr += S(h, 20);
        const int gamesHintHeight = wrapped(L"This profile is selected automatically while one of these programs is in focus.",
            rightW, S(h, 20));
        st->gamesHint = RECT{ xR, yr, rightEnd, yr + gamesHintHeight }; yr += gamesHintHeight + S(h, 8);
        const auto rules = RulesOf(st->selected);
        st->emptyGames = RECT{};
        if (rules.empty()) {
            const int height = wrapped(L"No games yet. Start the game, then use \"Add running app\" or a suggestion below.",
                rightW - S(h, 16), S(h, 22)) + S(h, 18);
            st->emptyGames = {xR, yr, rightEnd, yr + height};
            yr += height + S(h, 8);
        }
        for (std::size_t k = 0; k < rules.size(); ++k) {
            RuleRow row{};
            row.index = rules[k];
#if defined(HALLJOY_RUST_MAPPING)
            const auto plan=halljoy_profiles_rule_v1(dpi,rightW,measure(
                svc::session.catalog.games[row.index].title.empty()?L"Match title...":L"Edit title..."));
            row.rc=at(plan.row,xR,yr);
            row.icon=at(plan.icon,xR,yr);
            row.text=at(plan.text,xR,yr);
            row.title=at(plan.title,xR,yr);
            row.remove=at(plan.remove,xR,yr);
#else
            row.rc = RECT{ xR, yr, rightEnd, yr + S(h, 48) };
            const int is = S(h, 28);
            row.icon = RECT{ xR + S(h, 10), yr + (S(h, 48) - is) / 2, xR + S(h, 10) + is, yr + (S(h, 48) + is) / 2 };
            row.remove = RECT{ rightEnd - S(h, 10) - S(h, 30), yr + S(h, 10), rightEnd - S(h, 10), yr + S(h, 38) };
            const int titleWidth = std::min(rightW / 2,
                buttonWidth(svc::session.catalog.games[row.index].title.empty() ? L"Match title..." : L"Edit title...", S(h, 128)));
            row.title = RECT{ row.remove.left - gap - titleWidth, yr + S(h, 10), row.remove.left - gap, yr + S(h, 38) };
            row.text = RECT{ row.icon.right + S(h, 10), yr + S(h, 6), row.title.left - gap, yr + S(h, 42) };
#endif
            AddHit(st, ID_RULE_TITLE + static_cast<int>(row.index), row.title);
            AddHit(st, ID_RULE_REMOVE + static_cast<int>(row.index), row.remove);
            st->rows.push_back(row);
            yr = row.rc.bottom + S(h,6);
        }
#if defined(HALLJOY_RUST_MAPPING)
        const int gameText[5]={measure(L"Add running app..."),measure(L"Browse for EXE...")};
        const auto gameActions=halljoy_profiles_buttons_v1(dpi,rightW,gameText,2,8|(svc::session.readOnly?4:0));
        st->addRunning=at(gameActions.button[0],xR,yr);
        st->addBrowse=at(gameActions.button[1],xR,yr);
        AddHit(st,ID_ADD_RUNNING,st->addRunning,(gameActions.enabled&1)!=0);
        AddHit(st,ID_ADD_BROWSE,st->addBrowse,(gameActions.enabled&2)!=0);
        yr+=gameActions.bottom+S(h,10);
#else
        const int ab = std::min(S(h, 170), (rightW - gap) / 2);
        CustomPageControlRow gameActions(xR, rightEnd, yr, S(h, 30), gap);
        st->addRunning = gameActions.Place(buttonWidth(L"Add running app...", ab));
        st->addBrowse = gameActions.Place(buttonWidth(L"Browse for EXE...", ab));
        AddHit(st, ID_ADD_RUNNING, st->addRunning, !svc::session.readOnly);
        AddHit(st, ID_ADD_BROWSE, st->addBrowse, !svc::session.readOnly);
        yr = gameActions.Bottom() + S(h, 10);
#endif
        // One-click suggestions: recently focused programs that have no rule.
        std::vector<svc::RecentApp> suggestions;
        for (const auto& r : svc::recent) {
            bool assigned = false;
            for (const auto& g : svc::session.catalog.games)
                if (g.title.empty() && prof::Match(prof::Catalog{ false, {}, false, 0, 0, { g }, {} }, r.exe, r.title) >= 0) assigned = true;
            if (!assigned && suggestions.size() < 4) suggestions.push_back(r);
        }
        st->recentLabel = RECT{};
        if (!suggestions.empty()) {
            st->recentLabel = RECT{ xR, yr, rightEnd, yr + S(h, 20) }; yr += S(h, 24);
            int x = xR;
            for (std::size_t i = 0; i < suggestions.size(); ++i) {
                const std::wstring exe(prof::FileName(suggestions[i].exe));
                const std::wstring label = L"+  " + exe;
                const int w = std::min(rightW, int(TextSize(h, label).cx) + S(h, 28));
                if (x + w > rightEnd && x > xR) { x = xR; yr += S(h, 34); }
                Chip chip{ RECT{ x, yr, x + w, yr + S(h, 28) }, suggestions[i].exe, label };
                st->knownPaths[Lower(exe)] = suggestions[i].exe;
                AddHit(st, ID_RECENT + static_cast<int>(st->chips.size()), chip.rc, !svc::session.readOnly);
                st->chips.push_back(std::move(chip));
                x += w + gap;
            }
            yr += S(h, 40);
        }
        yr += S(h, 8);
    } else {
        st->gamesLabel = st->gamesHint = st->emptyGames = st->addRunning = st->addBrowse = st->recentLabel = RECT{};
    }
    const int shortcutTitleHeight = wrapped(L"Profile shortcut (Auto resumes when a game gains focus)", rightW, S(h, 20));
    st->shortcutLabel = {xR, yr, rightEnd, yr + shortcutTitleHeight}; yr += shortcutTitleHeight + S(h, 4);
#if defined(HALLJOY_RUST_MAPPING)
    const auto binding=halljoy_profiles_pair_v1(dpi,rightW,0,measure(st->capture==Capture::Profile?L"Cancel":L"Clear"),0);
    st->shortcutBtn=at(binding.field,xR,yr);
    st->shortcutClear=at(binding.clear,xR,yr);
#else
    shortcutButtons(xR, yr, st->shortcutBtn, st->shortcutClear);
#endif
    AddHit(st, ID_SHORTCUT, st->shortcutBtn, !svc::session.readOnly);
    AddHit(st, ID_SHORTCUT_CLEAR, st->shortcutClear, prof::ShortcutFor(svc::session.catalog, st->selected) != 0 || st->capture == Capture::Profile);
    yr += S(h, 30) + S(h, 28);

    // Automatic switching (application-wide).
    st->autoLabel = RECT{ xR, yr, rightEnd, yr + S(h, 20) }; yr += S(h, 26);
    st->automatic = RECT{ xR, yr, rightEnd, yr + S(h, 28) }; AddHit(st, ID_AUTOMATIC, st->automatic, !svc::session.readOnly); yr += S(h, 36);
#if defined(HALLJOY_RUST_MAPPING)
    const auto focus=halljoy_profiles_pair_v1(dpi,rightW,measure(L"When a game loses focus:"),-1,
        std::max(measure(L"Keep its profile while it runs"),measure(L"Switch to Default")));
    st->focusLabel=at(focus.label,xR,yr);
    st->focusCombo=at(focus.field,xR,yr);
    AddHit(st,ID_FOCUS_COMBO,st->focusCombo,!svc::session.readOnly);
    yr+=focus.height+S(h,10);
    st->notify={xR,yr,rightEnd,yr+S(h,28)};
    AddHit(st,ID_NOTIFY,st->notify,!svc::session.readOnly);
    yr+=S(h,40);
    auto shortcutRow = [&](RECT& label,RECT& btn,RECT& clear,int id,int clearId,bool assigned,bool capturing) {
        const auto pair=halljoy_profiles_pair_v1(dpi,rightW,measure(id==ID_NEXT_SC?L"Next profile:":L"Return to automatic:"),
            measure(capturing?L"Cancel":L"Clear"),0);
        label=at(pair.label,xR,yr);
        btn=at(pair.field,xR,yr);
        clear=at(pair.clear,xR,yr);
        AddHit(st,id,btn,!svc::session.readOnly);
        AddHit(st,clearId,clear,assigned||capturing);
        yr+=pair.height+S(h,8);
    };
#else
    const int labelW = std::min(S(h, 200), std::max(S(h,80), rightW-clearW-gap-S(h,100)));
    st->focusLabel = RECT{ xR, yr, xR + labelW, yr + S(h, 30) };
    st->focusCombo = RECT{ xR + labelW, yr, std::min(rightEnd, xR + labelW + S(h, 280)), yr + S(h, 30) };
    AddHit(st, ID_FOCUS_COMBO, st->focusCombo, !svc::session.readOnly); yr += S(h, 40);
    st->notify = RECT{ xR, yr, rightEnd, yr + S(h, 28) }; AddHit(st, ID_NOTIFY, st->notify, !svc::session.readOnly); yr += S(h, 40);
    auto shortcutRow = [&](RECT& label, RECT& btn, RECT& clear, int id, int clearId, bool assigned, bool capturing) {
        label = RECT{ xR, yr, xR + labelW, yr + S(h, 30) };
        shortcutButtons(xR + labelW, yr, btn, clear);
        AddHit(st, id, btn, !svc::session.readOnly);
        AddHit(st, clearId, clear, assigned || capturing);
        yr += S(h, 38);
    };
#endif
    shortcutRow(st->nextLabel, st->nextBtn, st->nextClear, ID_NEXT_SC, ID_NEXT_SC_CLEAR,
        svc::session.catalog.nextShortcut != 0, st->capture == Capture::Next);
    shortcutRow(st->autoScLabel, st->autoScBtn, st->autoScClear, ID_AUTO_SC, ID_AUTO_SC_CLEAR,
        svc::session.catalog.autoShortcut != 0, st->capture == Capture::Auto);
    yr += m;

    st->contentHeight = std::max(yl, yr);
    CustomPageSurface_SetContentHeight(h, &st->surface, st->contentHeight);
    st->scrollY = std::clamp(st->scrollY, 0, CustomPageSurface_GetMaxScroll(h, &st->surface));
    st->surface.scrollY = st->scrollY;
    CustomPageSurface_MarkDirty(h, &st->surface);
}

// --- Rendering -----------------------------------------------------------------
const Hit* FindHit(Page* st, int id) {
    for (const auto& hit : st->hits) if (hit.id == id) return &hit;
    return nullptr;
}
bool Enabled(Page* st, int id) { const Hit* hit = FindHit(st, id); return hit && hit->enabled; }

std::wstring CaptureText(Page* st, Capture which, unsigned shortcut) {
    if (st->capture == which) return L"Press keys... (Esc cancels)";
    return shortcut ? ShortcutText(shortcut) : L"Set shortcut";
}

void Render(HWND h, HDC hdc, const RECT&, void* user) {
    auto* st = static_cast<Page*>(user);
    HGDIOBJ oldFont = SelectObject(hdc, UiLocaleFont(static_cast<HFONT>(GetStockObject(SYSTEM_FONT)), WinUtil_GetDpiForWindowCompat(h)));
    Graphics g(hdc);
    g.SetSmoothingMode(SmoothingModeAntiAlias);
    g.SetPixelOffsetMode(PixelOffsetModeHighQuality);
    const COLORREF text = UiTheme::Color_Text(), muted = UiTheme::Color_TextMuted();
    const UINT one = DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS;
    auto button = [&](int id, const RECT& rc, const std::wstring& label) {
        CustomPage_DrawButton(g, hdc, rc, UiText(label.c_str()), st->hotId == id, st->pressedId == id, Enabled(st, id));
    };
    const auto& catalog = svc::session.catalog;
    const auto active = GlobalProfiles_GetActiveName();

    // Status strip.
    CustomPage_DrawRoundRect(g, st->status, UiTheme::Color_ControlBg(), UiTheme::Color_Border(), (float)S(h, 6));
    CustomPage_DrawText(hdc, UiText(L"Active: ") + active + L"   |   " + ModeText(), st->statusText, text, one);
    if (FindHit(st, ID_RETURN_AUTO)) button(ID_RETURN_AUTO, st->returnAuto, UiText(L"Return to automatic"));
    button(ID_UNDO, st->undo, UiText(L"Undo edits"));
    if (st->error.bottom > st->error.top)
        CustomPage_DrawText(hdc, svc::session.error.Resolve(), st->error, RGB(255, 185, 100), DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);

    // Profile cards.
    CustomPage_DrawText(hdc, UiText(L"Profiles"), st->leftLabel, muted, one);
    for (std::size_t i = 0; i < st->cards.size(); ++i) {
        const RECT& rc = st->cards[i];
        const auto& name = st->names[i];
        const bool sel = prof::Same(name, st->selected), hot = st->hotId == ID_CARD + int(i);
        const bool isActive = prof::Same(name, active);
        CustomPage_DrawRoundRect(g, rc, sel ? RGB(46, 46, 50) : hot ? RGB(40, 40, 42) : UiTheme::Color_ControlBg(),
            sel ? UiTheme::Color_Accent() : UiTheme::Color_Border(), (float)S(h, 6));
        if (isActive) {
            const int d = S(h, 8);
            SolidBrush dot(Color(255, GetRValue(UiTheme::Color_Accent()), GetGValue(UiTheme::Color_Accent()), GetBValue(UiTheme::Color_Accent())));
            g.FillEllipse(&dot, rc.left + S(h, 10), (rc.top + rc.bottom - d) / 2, d, d);
        }
        RECT line1{ rc.left + S(h, 26), rc.top + S(h, 7), rc.right - S(h, 10), rc.top + S(h, 27) };
        RECT line2{ rc.left + S(h, 26), rc.top + S(h, 27), rc.right - S(h, 10), rc.bottom - S(h, 6) };
        CustomPage_DrawText(hdc, name, line1, text, one);
        std::wstring detail;
        if (GlobalProfiles_IsDefault(name)) detail = UiText(L"When no game is in focus");
        else {
            const auto n = RulesOf(name).size();
            detail = n == 0 ? UiText(L"No games") : n == 1 ? UiText(L"1 game") : std::to_wstring(n) + UiText(L" games");
        }
        if (isActive) detail = UiText(L"Active  |  ") + detail;
        if (const unsigned s = prof::ShortcutFor(catalog, name)) detail += L"  |  " + ShortcutText(s);
        CustomPage_DrawText(hdc, detail, line2, muted, one);
    }
    button(ID_NEW, st->newBtn, UiText(L"+ New profile"));
    button(ID_IMPORT, st->importBtn, UiText(L"Import..."));

    // Selected profile.
    if (st->editKind != Edit::Rename) CustomPage_DrawText(hdc, st->selected, st->name, text, one);
    const bool selActive = prof::Same(st->selected, active);
    std::wstring sub = selActive ? UiText(L"Active profile. Edits in Remap and Configuration are saved automatically.")
                                 : UiText(L"Not active. Activate it to edit its bindings and curves.");
    if (st->isDefault) sub = (selActive ? UiText(L"Active. ") : L"") + std::wstring(UiText(L"Used when no assigned game is in focus."));
    CustomPage_DrawText(hdc, sub, st->subtitle, muted, one);
    const wchar_t* actionLabels[5] = { selActive ? L"Active" : L"Activate", L"Duplicate", L"Rename", L"Export...", L"Delete" };
    const int actionIds[5] = { ID_ACTIVATE, ID_DUPLICATE, ID_RENAME, ID_EXPORT, ID_DELETE };
    for (int i = 0; i < 5; ++i) {
        if (actionIds[i] == ID_DELETE && Enabled(st, ID_DELETE)) {
            const bool hot = st->hotId == ID_DELETE, pressed = st->pressedId == ID_DELETE;
            CustomPage_DrawRoundRect(g, st->actions[i], pressed ? RGB(82, 28, 34) : hot ? RGB(128, 41, 50) : RGB(108, 35, 43),
                RGB(222, 78, 91), 3.0f);
            CustomPage_DrawText(hdc, UiText(actionLabels[i]), st->actions[i], RGB(255, 238, 240), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        } else button(actionIds[i], st->actions[i], actionLabels[i]);
    }

    if (!st->isDefault) {
        CustomPage_DrawText(hdc, UiText(L"Games"), st->gamesLabel, text, one);
        CustomPage_DrawText(hdc, UiText(L"This profile is selected automatically while one of these programs is in focus."), st->gamesHint, muted, DT_LEFT | DT_WORDBREAK);
        if (st->emptyGames.bottom > st->emptyGames.top) {
            CustomPage_DrawRoundRect(g, st->emptyGames, UiTheme::Color_PanelBg(), UiTheme::Color_Border(), (float)S(h, 6));
            auto message = st->emptyGames;
            InflateRect(&message, -S(h, 8), -S(h, 9));
            CustomPage_DrawText(hdc, UiText(L"No games yet. Start the game, then use \"Add running app\" or a suggestion below."),
                message, muted, DT_CENTER | DT_WORDBREAK);
        }
        for (const auto& row : st->rows) {
            if (row.index >= catalog.games.size()) continue;
            const auto& rule = catalog.games[row.index];
            CustomPage_DrawRoundRect(g, row.rc, UiTheme::Color_ControlBg(), UiTheme::Color_Border(), (float)S(h, 6));
            if (HICON icon = IconFor(st, rule.exe))
                DrawIconEx(hdc, row.icon.left, row.icon.top, icon, row.icon.right - row.icon.left, row.icon.bottom - row.icon.top, 0, nullptr, DI_NORMAL);
            else {
                CustomPage_DrawRoundRect(g, row.icon, RGB(60, 60, 64), UiTheme::Color_Border(), (float)S(h, 5));
                const std::wstring letter(1, rule.exe.empty() ? L'?' : static_cast<wchar_t>(towupper(prof::FileName(rule.exe)[0])));
                CustomPage_DrawText(hdc, letter, row.icon, text, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            }
            RECT l1{ row.text.left, row.text.top, row.text.right, row.text.top + S(h, 18) };
            RECT l2{ row.text.left, row.text.top + S(h, 18), row.text.right, row.text.bottom };
            CustomPage_DrawText(hdc, std::wstring(prof::FileName(rule.exe)), l1, text, one);
            std::wstring where = rule.title.empty() ? UiText(L"Any window") : UiCompose(L"Window title contains “{0}”", {rule.title});
            if (prof::IsFullPath(rule.exe)) where += L"  |  " + rule.exe;
            CustomPage_DrawText(hdc, where, l2, muted, one);
            const int titleId = ID_RULE_TITLE + int(row.index), removeId = ID_RULE_REMOVE + int(row.index);
            if (!(st->editKind == Edit::Title && st->editRule == row.index))
                button(titleId, row.title, rule.title.empty() ? UiText(L"Match title...") : UiText(L"Edit title..."));
            button(removeId, row.remove, L"X");
        }
        button(ID_ADD_RUNNING, st->addRunning, UiText(L"Add running app..."));
        button(ID_ADD_BROWSE, st->addBrowse, UiText(L"Browse for EXE..."));
        if (st->recentLabel.bottom > st->recentLabel.top) {
            CustomPage_DrawText(hdc, UiText(L"Recently in focus (click to add):"), st->recentLabel, muted, one);
            for (std::size_t i = 0; i < st->chips.size(); ++i) {
                const bool hot = st->hotId == ID_RECENT + int(i);
                CustomPage_DrawRoundRect(g, st->chips[i].rc, hot ? RGB(46, 46, 50) : UiTheme::Color_ControlBg(),
                    hot ? UiTheme::Color_Accent() : UiTheme::Color_Border(), (float)S(h, 12));
                CustomPage_DrawText(hdc, st->chips[i].label, st->chips[i].rc, text, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            }
        }
    }
    CustomPage_DrawText(hdc, UiText(L"Profile shortcut (Auto resumes when a game gains focus)"), st->shortcutLabel, text, DT_LEFT | DT_WORDBREAK);
    button(ID_SHORTCUT, st->shortcutBtn, CaptureText(st, Capture::Profile, prof::ShortcutFor(catalog, st->selected)));
    button(ID_SHORTCUT_CLEAR, st->shortcutClear, st->capture == Capture::Profile ? UiText(L"Cancel") : UiText(L"Clear"));

    CustomPage_DrawText(hdc, UiText(L"Automatic switching"), st->autoLabel, text, one);
    CustomPage_DrawCheckbox(g, hdc, h, st->automatic, UiText(L"Select the profile of the game in focus"), catalog.automatic, Enabled(st, ID_AUTOMATIC));
    CustomPage_DrawText(hdc, UiText(L"When a game loses focus:"), st->focusLabel, catalog.automatic ? text : muted, one);
    if (st->combo) PremiumCombo::PaintRetainedFace(st->combo, hdc, st->focusCombo, st->hotId == ID_FOCUS_COMBO);
    CustomPage_DrawCheckbox(g, hdc, h, st->notify, UiText(L"Show a notification when the profile changes"), catalog.notify, Enabled(st, ID_NOTIFY));
    CustomPage_DrawText(hdc, UiText(L"Next profile:"), st->nextLabel, text, one);
    button(ID_NEXT_SC, st->nextBtn, CaptureText(st, Capture::Next, catalog.nextShortcut));
    button(ID_NEXT_SC_CLEAR, st->nextClear, st->capture == Capture::Next ? UiText(L"Cancel") : UiText(L"Clear"));
    CustomPage_DrawText(hdc, UiText(L"Return to automatic:"), st->autoScLabel, text, one);
    button(ID_AUTO_SC, st->autoScBtn, CaptureText(st, Capture::Auto, catalog.autoShortcut));
    button(ID_AUTO_SC_CLEAR, st->autoScClear, st->capture == Capture::Auto ? UiText(L"Cancel") : UiText(L"Clear"));
    SelectObject(hdc, oldFont);
}

int HitTest(Page* st, POINT client) {
    const POINT pt = CustomPageSurface_ClientToContent(&st->surface, client);
    for (auto it = st->hits.rbegin(); it != st->hits.rend(); ++it)
        if (PtInRect(&it->rc, pt)) return it->enabled ? it->id : -1;
    return 0;
}

// --- Actions -----------------------------------------------------------------------
void Refresh(HWND h, Page* st) { Layout(h, st); InvalidateRect(h, nullptr, FALSE); }

void ShowError(HWND h, const std::wstring& message) {
    MessageBoxW(h, message.c_str(), UiText(L"Profiles"), MB_OK | MB_ICONWARNING);
}

bool StoreRule(HWND h, prof::Rule rule) {
    for (const auto& a : svc::session.catalog.games)
        if (prof::SameTarget(a, rule)) {
            if (prof::Same(a.profile, rule.profile)) return true;
            ShowError(h, UiCompose(L"{0} is already assigned to “{1}”. Remove it there first.", {prof::FileName(rule.exe), a.profile}));
            return false;
        }
    auto next = svc::session.catalog;
    next.games.push_back(std::move(rule));
    if (!svc::Store(std::move(next))) { ShowError(h, svc::session.error.Resolve()); return false; }
    return true;
}

void AssignExe(HWND h, Page* st, const std::wstring& path, const std::wstring& title = {}) {
    if (path.empty()) return;
    const std::wstring exe(prof::FileName(path));
    st->knownPaths[Lower(exe)] = path;
    st->icons.erase(Lower(exe));
    StoreRule(h, prof::Rule{ exe, title, st->selected, path });
}

struct Running { std::wstring path, title; };
void AddRunningApp(HWND h, Page* st, const RECT& anchorContent) {
    std::vector<Running> apps;
    EnumWindows([](HWND w, LPARAM raw) -> BOOL {
        if (!IsWindowVisible(w) || GetWindow(w, GW_OWNER)) return TRUE;
        wchar_t title[256]{};
        if (!GetWindowTextW(w, title, 256)) return TRUE;
        DWORD pid = 0; GetWindowThreadProcessId(w, &pid);
        if (pid == GetCurrentProcessId()) return TRUE;
        auto path = svc::ProcessPath(pid);
        if (path.empty()) return TRUE;
        auto& list = *reinterpret_cast<std::vector<Running>*>(raw);
        for (const auto& a : list) if (prof::Same(a.path, path)) return TRUE;
        if (list.size() < 60) list.push_back({ std::move(path), title });
        return TRUE;
    }, reinterpret_cast<LPARAM>(&apps));
    std::sort(apps.begin(), apps.end(), [](const Running& a, const Running& b) { return _wcsicmp(a.title.c_str(), b.title.c_str()) < 0; });
    std::vector<halljoy::ui_menu::Item> items;
    std::vector<HICON> icons;
    for (std::size_t i = 0; i < apps.size(); ++i) {
        halljoy::ui_menu::Item item;
        item.id = static_cast<UINT>(i + 1);
        item.text = apps[i].title;
        item.detail = std::wstring(prof::FileName(apps[i].path));
        SHFILEINFOW info{};
        if (SHGetFileInfoW(apps[i].path.c_str(), 0, &info, sizeof(info), SHGFI_ICON | SHGFI_SMALLICON)) {
            item.icon = info.hIcon;
            icons.push_back(info.hIcon);
        }
        items.push_back(std::move(item));
    }
    if (apps.empty()) {
        halljoy::ui_menu::Item none; none.text = UiText(L"No accessible applications are running"); none.enabled = false;
        items.push_back(none);
    }
    RECT anchor = CustomPageSurface_ContentToClient(&st->surface, anchorContent);
    POINT pt{ anchor.left, anchor.bottom }; ClientToScreen(h, &pt);
    const UINT id = halljoy::ui_menu::Track(h, items, pt);
    for (HICON icon : icons) DestroyIcon(icon);
    if (id && id <= apps.size()) AssignExe(h, st, apps[id - 1].path);
}

std::wstring FileDialogFilters(std::initializer_list<std::pair<const wchar_t*, const wchar_t*>> filters) {
    std::wstring result;
    for (const auto& [label, pattern] : filters) {
        result.append(label);
        result.push_back(L'\0');
        result.append(pattern);
        result.push_back(L'\0');
    }
    return result;
}

void BrowseExe(HWND h, Page* st) {
    std::wstring path(32768, L'\0');
    OPENFILENAMEW of{ sizeof(of) };
    const auto filters = FileDialogFilters({{UiText(L"Applications (*.exe)"), L"*.exe"}});
    of.hwndOwner = h; of.lpstrFilter = filters.c_str();
    of.lpstrFile = path.data(); of.nMaxFile = static_cast<DWORD>(path.size());
    of.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
    of.lpstrTitle = UiText(L"Choose the game's executable (not its launcher)");
    if (GetOpenFileNameW(&of)) AssignExe(h, st, path.c_str());
}

void EndEdit(HWND h, Page* st, bool commit);

LRESULT CALLBACK EditProc(HWND e, UINT m, WPARAM w, LPARAM l, UINT_PTR, DWORD_PTR) {
    HWND page = GetParent(e);
    if (m == WM_KEYDOWN && (w == VK_RETURN || w == VK_ESCAPE)) {
        if (Page* st = State(page)) EndEdit(page, st, w == VK_RETURN);
        return 0;
    }
    if (m == WM_CHAR && (w == VK_RETURN || w == VK_ESCAPE)) return 0;
    if (m == WM_KILLFOCUS && State(page)) PostMessageW(page, WM_APP + 30, 0, 0);
    return DefSubclassProc(e, m, w, l);
}

void BeginEdit(HWND h, Page* st, Edit kind, const RECT& contentRect, const std::wstring& initial, std::size_t rule = 0) {
    EndEdit(h, st, false);
    st->editKind = kind; st->editRule = rule; st->editRect = contentRect;
    RECT r = CustomPageSurface_ContentToClient(&st->surface, contentRect);
    st->edit = CreateWindowExW(0, L"EDIT", initial.c_str(), WS_CHILD | WS_VISIBLE | WS_BORDER | ES_AUTOHSCROLL,
        r.left, r.top, r.right - r.left, r.bottom - r.top, h, reinterpret_cast<HMENU>(static_cast<INT_PTR>(kEditId)),
        GetModuleHandleW(nullptr), nullptr);
    if (!st->edit) { st->editKind = Edit::None; return; }
    SendMessageW(st->edit, WM_SETFONT, reinterpret_cast<WPARAM>(GetStockObject(SYSTEM_FONT)), TRUE);
    SendMessageW(st->edit, EM_SETLIMITTEXT, kind == Edit::Rename ? 120 : prof::kMaxTitleChars, 0);
    UiTheme::ApplyToControl(st->edit);
    SetWindowSubclass(st->edit, EditProc, 1, 0);
    SetFocus(st->edit);
    SendMessageW(st->edit, EM_SETSEL, 0, -1);
    CustomPageSurface_MarkDirty(h, &st->surface);
}

void EndEdit(HWND h, Page* st, bool commit) {
    if (!st->edit) return;
    wchar_t buffer[256]{};
    GetWindowTextW(st->edit, buffer, 256);
    HWND edit = st->edit; st->edit = nullptr;
    const Edit kind = st->editKind; st->editKind = Edit::None;
    RemoveWindowSubclass(edit, EditProc, 1);
    DestroyWindow(edit);
    std::wstring value(buffer);
    while (!value.empty() && value.back() == L' ') value.pop_back();
    while (!value.empty() && value.front() == L' ') value.erase(value.begin());
    if (commit && kind == Edit::Rename && !value.empty() && value != st->selected) {
        const auto clean = GlobalProfiles_SanitizeName(value);
        if (clean != value || !prof::NewName(value)) ShowError(h, UiText(L"Choose a unique profile name without reserved characters."));
        else if (svc::Rename(st->selected, value)) st->selected = value;
        else ShowError(h, svc::session.error.Resolve());
    }
    if (commit && kind == Edit::Title && st->editRule < svc::session.catalog.games.size()) {
        auto next = svc::session.catalog;
        auto& rule = next.games[st->editRule];
        prof::Rule changed = rule; changed.title = value;
        bool clash = false;
        for (std::size_t i = 0; i < next.games.size(); ++i)
            if (i != st->editRule && prof::SameTarget(next.games[i], changed)) clash = true;
        if (clash) ShowError(h, UiText(L"Another rule already uses this program and title."));
        else if (changed.title != rule.title) { rule = changed; if (!svc::Store(std::move(next))) ShowError(h, svc::session.error.Resolve()); }
    }
    Refresh(h, st);
}

void StopCapture(HWND h, Page* st) {
    if (st->capture == Capture::None) return;
    st->capture = Capture::None;
    App_EndShortcutCapture(h);
}

void StartCapture(HWND h, Page* st, Capture which) {
    const bool same = st->capture == which;
    StopCapture(h, st);
    if (!same) { st->capture = which; SetFocus(h); App_BeginShortcutCapture(h); }
    Refresh(h, st);
}

unsigned ActionFor(Page* st, Capture which) {
    if (which == Capture::Next) return static_cast<unsigned>(sc::Action::NextProfile);
    if (which == Capture::Auto) return static_cast<unsigned>(sc::Action::AutoProfiles);
    const auto& list = svc::session.catalog.shortcuts;
    for (std::size_t i = 0; i < list.size() && i < sc::kProfileSlots; ++i)
        if (prof::Same(list[i].profile, st->selected)) return static_cast<unsigned>(sc::ProfileSlot(static_cast<unsigned>(i)));
    return 0;
}

void SetShortcut(HWND h, Page* st, Capture which, unsigned shortcut) {
    auto next = svc::session.catalog;
    if (which == Capture::Next) next.nextShortcut = shortcut;
    else if (which == Capture::Auto) next.autoShortcut = shortcut;
    else {
        next.shortcuts.erase(std::remove_if(next.shortcuts.begin(), next.shortcuts.end(),
            [&](const auto& s) { return prof::Same(s.profile, st->selected); }), next.shortcuts.end());
        if (shortcut) {
            if (next.shortcuts.size() >= prof::kMaxProfileShortcuts) { ShowError(h, UiText(L"At most 12 profiles can have their own shortcut.")); return; }
            next.shortcuts.push_back({ st->selected, shortcut });
        }
    }
    if (!svc::Store(std::move(next))) ShowError(h, svc::session.error.Resolve());
}

void OnCaptured(HWND h, Page* st, unsigned result) {
    const Capture which = st->capture;
    StopCapture(h, st);
    if (which != Capture::None && result && result != sc::kCaptureCancelled) {
        const DWORD error = App_ValidateCommandShortcut(ActionFor(st, which), result);
        if (error == ERROR_ALREADY_ASSIGNED) ShowError(h, UiText(L"This shortcut is already used by another command."));
        else if (error) ShowError(h, UiText(L"This key cannot be used as a shortcut."));
        else SetShortcut(h, st, which, result);
    }
    Refresh(h, st);
}

void NewProfile(HWND h, Page* st) {
    std::vector<halljoy::ui_menu::Item> items(2);
    items[0].id = 1; items[0].text = UiText(L"Copy of the active profile"); items[0].detail = GlobalProfiles_GetActiveName();
    items[1].id = 2; items[1].text = UiText(L"Factory defaults"); items[1].detail = UiText(L"empty bindings");
    RECT anchor = CustomPageSurface_ContentToClient(&st->surface, st->newBtn);
    POINT pt{ anchor.left, anchor.bottom }; ClientToScreen(h, &pt);
    const UINT choice = halljoy::ui_menu::Track(h, items, pt);
    if (!choice) return;
    const auto name = prof::UniqueName(L"New profile");
    if (name.empty() || !prof::Duplicate(GlobalProfiles_GetActiveName(), name, choice == 2)) { ShowError(h, UiText(L"Could not create a profile.")); return; }
    st->selected = name;
    Refresh(h, st);
    BeginEdit(h, st, Edit::Rename, st->name, name);
}

void ExportProfile(HWND h, Page* st) {
    std::wstring path(32768, L'\0');
    const auto suggested = st->selected + prof::kExportExtension;
    std::copy(suggested.begin(), suggested.end(), path.begin());
    OPENFILENAMEW of{ sizeof(of) };
    const auto filters = FileDialogFilters({{UiText(L"HallJoy profile (*.hjprofile)"), L"*.hjprofile"}});
    of.hwndOwner = h; of.lpstrFilter = filters.c_str();
    of.lpstrDefExt = L"hjprofile"; of.lpstrFile = path.data(); of.nMaxFile = static_cast<DWORD>(path.size());
    of.Flags = OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
    of.lpstrTitle = UiText(L"Export profile");
    if (!GetSaveFileNameW(&of)) return;
    std::wstring error;
    if (!prof::Export(st->selected, svc::session.catalog, path.c_str(), error)) ShowError(h, error);
}

void ImportProfile(HWND h, Page* st) {
    std::wstring path(32768, L'\0');
    OPENFILENAMEW of{ sizeof(of) };
    const auto filters = FileDialogFilters({
        {UiText(L"HallJoy profile (*.hjprofile)"), L"*.hjprofile"}, {UiText(L"All files"), L"*.*"}});
    of.hwndOwner = h; of.lpstrFilter = filters.c_str();
    of.lpstrFile = path.data(); of.nMaxFile = static_cast<DWORD>(path.size());
    of.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
    of.lpstrTitle = UiText(L"Import profile");
    if (!GetOpenFileNameW(&of)) return;
    prof::Imported imported; std::wstring error;
    if (!prof::Import(path.c_str(), imported, error)) { ShowError(h, error); return; }
    st->selected = imported.name;
    auto next = svc::session.catalog;
    std::size_t added = 0, skipped = 0;
    for (auto& rule : imported.rules) {
        bool clash = false;
        for (const auto& a : next.games) if (prof::SameTarget(a, rule)) clash = true;
        if (clash || next.games.size() >= prof::kMaxRules) { ++skipped; continue; }
        next.games.push_back(rule); ++added;
    }
    if (added && !svc::Store(std::move(next))) ShowError(h, svc::session.error.Resolve());
    std::wstring message = UiCompose(L"Imported profile “{0}”.", {imported.name});
    if (added) message += L" " + UiCompose(L"Games assigned: {0}.", {std::to_wstring(added)});
    if (skipped) message += L" " + UiCompose(L"Games skipped because another profile already uses them: {0}.", {std::to_wstring(skipped)});
    MessageBoxW(h, message.c_str(), UiText(L"Profiles"), MB_OK | MB_ICONINFORMATION);
    Refresh(h, st);
}

void Command(HWND h, Page* st, int id) {
    auto& catalog = svc::session.catalog;
    if (id >= ID_RECENT) {
        const std::size_t i = static_cast<std::size_t>(id - ID_RECENT);
        if (i < st->chips.size()) AssignExe(h, st, st->chips[i].exe);
    } else if (id >= ID_RULE_REMOVE) {
        const std::size_t i = static_cast<std::size_t>(id - ID_RULE_REMOVE);
        if (i < catalog.games.size()) { auto next = catalog; next.games.erase(next.games.begin() + static_cast<std::ptrdiff_t>(i)); svc::Store(std::move(next)); }
    } else if (id >= ID_RULE_TITLE) {
        const std::size_t i = static_cast<std::size_t>(id - ID_RULE_TITLE);
        for (const auto& row : st->rows)
            if (row.index == i && i < catalog.games.size()) {
                RECT edit = row.title; edit.left = row.text.left + (row.text.right - row.text.left) / 3;
                BeginEdit(h, st, Edit::Title, edit, catalog.games[i].title, i);
            }
        return;
    } else if (id >= ID_CARD) {
        const std::size_t i = static_cast<std::size_t>(id - ID_CARD);
        if (i < st->names.size()) st->selected = st->names[i];
    } else switch (id) {
    case ID_NEW: NewProfile(h, st); return;
    case ID_IMPORT: ImportProfile(h, st); break;
    case ID_ACTIVATE: if (!svc::UserActivate(st->selected)) ShowError(h, svc::session.error.Resolve()); break;
    case ID_DUPLICATE: {
        const auto name = prof::UniqueName(st->selected + L" copy");
        if (name.empty() || !prof::Duplicate(st->selected, name)) { ShowError(h, UiText(L"Could not duplicate this profile.")); break; }
        st->selected = name; Refresh(h, st);
        BeginEdit(h, st, Edit::Rename, st->name, name);
        return;
    }
    case ID_RENAME: BeginEdit(h, st, Edit::Rename, st->name, st->selected); return;
    case ID_EXPORT: ExportProfile(h, st); break;
    case ID_DELETE:
        if (MessageBoxW(h, UiCompose(L"Delete profile “{0}” and its game assignments? A recovery copy is kept.", {st->selected}).c_str(),
                UiText(L"Profiles"), MB_YESNO | MB_ICONQUESTION) == IDYES && !svc::Remove(st->selected)) ShowError(h, svc::session.error.Resolve());
        break;
    case ID_ADD_RUNNING: AddRunningApp(h, st, st->addRunning); break;
    case ID_ADD_BROWSE: BrowseExe(h, st); break;
    case ID_SHORTCUT: StartCapture(h, st, Capture::Profile); return;
    case ID_NEXT_SC: StartCapture(h, st, Capture::Next); return;
    case ID_AUTO_SC: StartCapture(h, st, Capture::Auto); return;
    case ID_SHORTCUT_CLEAR: if (st->capture == Capture::Profile) StopCapture(h, st); else SetShortcut(h, st, Capture::Profile, 0); break;
    case ID_NEXT_SC_CLEAR: if (st->capture == Capture::Next) StopCapture(h, st); else SetShortcut(h, st, Capture::Next, 0); break;
    case ID_AUTO_SC_CLEAR: if (st->capture == Capture::Auto) StopCapture(h, st); else SetShortcut(h, st, Capture::Auto, 0); break;
    case ID_AUTOMATIC: { auto next = catalog; next.automatic = !next.automatic; if (!svc::Store(std::move(next))) ShowError(h, svc::session.error.Resolve()); break; }
    case ID_NOTIFY: { auto next = catalog; next.notify = !next.notify; if (!svc::Store(std::move(next))) ShowError(h, svc::session.error.Resolve()); break; }
    case ID_FOCUS_COMBO:
        if (st->combo) {
            RECT view = CustomPageSurface_ContentToClient(&st->surface, st->focusCombo);
            SetWindowPos(st->combo, HWND_TOP, view.left, view.top, view.right - view.left, view.bottom - view.top, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            SetFocus(st->combo);
            PremiumCombo::ShowDropDown(st->combo, true);
        }
        return;
    case ID_RETURN_AUTO: svc::ReturnToAutomatic(); break;
    case ID_UNDO:
        if (MessageBoxW(h, UiText(L"Undo all edits made since this profile was activated?"), UiText(L"Profiles"), MB_YESNO | MB_ICONQUESTION) == IDYES)
            svc::Undo();
        break;
    default: return;
    }
    Refresh(h, st);
}

void SyncCombo(Page* st) {
    if (!st->combo) return;
    PremiumCombo::SetCurSel(st->combo, svc::session.catalog.focusLoss == prof::FocusLoss::FollowFocus ? 1 : 0, false);
    PremiumCombo::SetEnabled(st->combo, !svc::session.readOnly);
}

LRESULT CALLBACK PageProc(HWND h, UINT m, WPARAM w, LPARAM l) {
    Page* st = State(h);
    if (st && m == UiLanguageChangedMessage()) { Layout(h,st); return 0; }
    if (st && m == PremiumCombo::MsgDropStateChanged()) {
        if (!w) { ShowWindow(reinterpret_cast<HWND>(l), SW_HIDE); CustomPageSurface_MarkDirty(h, &st->surface); }
        return 0;
    }
    switch (m) {
    case WM_CREATE: {
        st = new Page();
        SetWindowLongPtrW(h, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(st));
        g_page = h;
        st->combo = PremiumCombo::Create(h, GetModuleHandleW(nullptr), 0, 0, 10, 10, kComboId, WS_CHILD | WS_TABSTOP);
        PremiumCombo::SetFont(st->combo, static_cast<HFONT>(GetStockObject(SYSTEM_FONT)), false);
        PremiumCombo::AddUiString(st->combo, L"Keep its profile while it runs");
        PremiumCombo::AddUiString(st->combo, L"Switch to Default");
        ShowWindow(st->combo, SW_HIDE);
        SyncCombo(st);
        st->selected = GlobalProfiles_GetActiveName();
        Layout(h, st);
        return 0;
    }
    case WM_ERASEBKGND: return 1;
    case WM_PRINTCLIENT:
    case WM_PAINT:
        if (st) {
            st->surface.scrollY = st->scrollY;
            st->surface.contentHeight = st->contentHeight;
        }
        CustomPageSurface_Paint(h, m, w, st ? &st->surface : nullptr, Render, st, st && st->scroll.draggingThumb);
        return 0;
    case WM_SIZE: if (st) { EndEdit(h, st, false); Layout(h, st); } return 0;
    case WM_SHOWWINDOW:
        if (st && w) { SyncCombo(st); Layout(h, st); }
        if (st && !w) { StopCapture(h, st); EndEdit(h, st, false); }
        break;
    case WM_APP + 30: if (st && st->edit && GetFocus() != st->edit) EndEdit(h, st, true); return 0;
    case WM_LBUTTONDOWN:
    case WM_LBUTTONDBLCLK:
        if (st) {
            if (st->edit) EndEdit(h, st, true);
            CustomPageSurface_SetState(&st->surface, st->scrollY, st->contentHeight);
            if (CustomPageSurface_HandleScrollMessage(h, &st->surface, &st->scroll, WM_LBUTTONDOWN, w, l, S(h, 54)) != CustomPageScrollResult::NotHandled) {
                st->scrollY = st->surface.scrollY; return 0;
            }
            POINT pt{ GET_X_LPARAM(l), GET_Y_LPARAM(l) };
            const int id = HitTest(st, pt);
            if (m == WM_LBUTTONDBLCLK && id >= ID_CARD && id < ID_RULE_TITLE) {
                const std::size_t i = static_cast<std::size_t>(id - ID_CARD);
                if (i < st->names.size() && !svc::UserActivate(st->names[i])) ShowError(h, svc::session.error.Resolve());
                Refresh(h, st);
                return 0;
            }
            st->pressedId = id > 0 ? id : 0;
            if (st->pressedId) { SetCapture(h); CustomPageSurface_MarkDirty(h, &st->surface); }
            return 0;
        }
        break;
    case WM_MOUSEMOVE:
        if (st) {
            if (CustomPageSurface_HandleScrollMessage(h, &st->surface, &st->scroll, m, w, l, S(h, 54)) != CustomPageScrollResult::NotHandled) {
                st->scrollY = st->surface.scrollY; return 0;
            }
            POINT pt{ GET_X_LPARAM(l), GET_Y_LPARAM(l) };
            const int hot = std::max(0, HitTest(st, pt));
            if (hot != st->hotId) {
                st->hotId = hot;
                CustomPageSurface_MarkDirty(h, &st->surface);
                TRACKMOUSEEVENT tme{ sizeof(tme), TME_LEAVE, h, 0 }; TrackMouseEvent(&tme);
            }
            return 0;
        }
        break;
    case WM_MOUSELEAVE: if (st && st->hotId) { st->hotId = 0; CustomPageSurface_MarkDirty(h, &st->surface); } return 0;
    case WM_LBUTTONUP:
        if (st) {
            const bool wasScroll = st->scroll.draggingThumb;
            CustomPageSurface_HandleScrollMessage(h, &st->surface, &st->scroll, m, w, l, S(h, 54));
            POINT pt{ GET_X_LPARAM(l), GET_Y_LPARAM(l) };
            const int pressed = st->pressedId;
            st->pressedId = 0;
            if (GetCapture() == h) ReleaseCapture();
            if (!wasScroll && pressed && HitTest(st, pt) == pressed) Command(h, st, pressed);
            CustomPageSurface_MarkDirty(h, &st->surface);
            return 0;
        }
        break;
    case WM_CAPTURECHANGED:
    case WM_CANCELMODE:
        if (st) {
            CustomPageSurface_HandleScrollMessage(h, &st->surface, &st->scroll, m, w, l, S(h, 54));
            st->pressedId = 0; CustomPageSurface_MarkDirty(h, &st->surface);
        }
        return 0;
    case WM_MOUSEWHEEL:
        if (st) {
            if (st->edit) EndEdit(h, st, true);
            if (st->combo) { PremiumCombo::ShowDropDown(st->combo, false); ShowWindow(st->combo, SW_HIDE); }
            CustomPageSurface_HandleScrollMessage(h, &st->surface, &st->scroll, m, w, l, S(h, 54), {&st->scrollY});
            st->scrollY = st->surface.scrollY;
            return 0;
        }
        break;
    case WM_COMMAND:
        if (st && LOWORD(w) == kComboId && HIWORD(w) == CBN_SELCHANGE) {
            auto next = svc::session.catalog;
            next.focusLoss = PremiumCombo::GetCurSel(st->combo) == 1 ? prof::FocusLoss::FollowFocus : prof::FocusLoss::KeepWhileRunning;
            if (next.focusLoss != svc::session.catalog.focusLoss && !svc::Store(std::move(next))) ShowError(h, svc::session.error.Resolve());
            SyncCombo(st);
            Refresh(h, st);
            return 0;
        }
        break;
    case WM_CTLCOLOREDIT:
        SetTextColor(reinterpret_cast<HDC>(w), UiTheme::Color_Text());
        SetBkColor(reinterpret_cast<HDC>(w), UiTheme::Color_ControlBg());
        return reinterpret_cast<LRESULT>(UiTheme::Brush_ControlBg());
    case sc::kCaptureMessage:
        if (st) OnCaptured(h, st, static_cast<unsigned>(l));
        return 0;
    case WM_DESTROY:
        if (st) {
            StopCapture(h, st);
            for (auto& [_, icon] : st->icons) if (icon) DestroyIcon(icon);
            CustomPageSurface_Destroy(&st->surface);
            delete st;
            SetWindowLongPtrW(h, GWLP_USERDATA, 0);
        }
        if (g_page == h) g_page = nullptr;
        return 0;
    }
    return DefWindowProcW(h, m, w, l);
}

// --- Header selector -------------------------------------------------------------
// Always visible at the right end of the tab strip, in the width that is left:
//   Full    - profile drop-down + mode button "Auto" / "Auto edit" / "Auto off"
//   Compact - narrower drop-down + mode button "Auto" / "Auto edit" / "Off"
//   Icon    - profile button (initial; opens the profile menu) + square mode
//             button (status dot)
// The mode button always works the same: Auto -> automatic switching off,
// Off -> on, Auto edit -> follow the current game now.
constexpr int kSelectorCombo = 7811;
enum class SelectorMode : unsigned { Full = 0, Compact = 1, Icon = 2 };
// hot: 0 none, 1 mode button, 2 profile button (icon mode)
struct Selector { HWND combo = nullptr; RECT chip{}; RECT button{}; int hot = 0; SelectorMode mode = SelectorMode::Full; };

constexpr UINT kMenuReturnAuto = 1, kMenuManage = 2, kMenuAutomatic = 3, kMenuProfileBase = 100;

void ModeClick(HWND h) {
#if defined(HALLJOY_RUST_MAPPING)
    const auto action=halljoy_profiles_mode_v1(svc::Automatic(),svc::Manual(),false);
    if(action==2){svc::ReturnToAutomatic();return;}
    auto next=svc::session.catalog;
    next.automatic=action==1;
#else
    if (svc::Automatic() && svc::Manual()) { svc::ReturnToAutomatic(); return; }
    auto next = svc::session.catalog;
    next.automatic = !next.automatic;
#endif
    if (!svc::Store(std::move(next))) MessageBoxW(h, svc::session.error.Resolve().c_str(), UiText(L"Profiles"), MB_OK | MB_ICONWARNING);
}

std::wstring ChipText(bool compact) {
    if (!svc::Automatic()) return compact ? L"Off" : L"Auto off";
    return svc::Manual() && !compact ? L"Auto edit" : L"Auto";
}
COLORREF StatusColor() {
    if (!svc::Automatic()) return UiTheme::Color_TextMuted();
    return svc::Manual() ? RGB(214, 150, 62) : UiTheme::Color_Accent();
}

void SelectorFill(HWND h) {
    auto* s = reinterpret_cast<Selector*>(GetWindowLongPtrW(h, GWLP_USERDATA));
    if (!s || !s->combo) return;
    std::vector<std::wstring> names; GlobalProfiles_List(names);
    PremiumCombo::Clear(s->combo);
    int sel = 0;
    for (std::size_t i = 0; i < names.size(); ++i) {
        PremiumCombo::AddString(s->combo, names[i].c_str());
        if (prof::Same(names[i], GlobalProfiles_GetActiveName())) sel = static_cast<int>(i);
    }
    PremiumCombo::AddUiString(s->combo, L"Manage profiles...");
    PremiumCombo::SetDropMaxVisible(s->combo, 12);
    PremiumCombo::SetCurSel(s->combo, sel, false);
    InvalidateRect(h, nullptr, FALSE);
}

void SelectorLayout(HWND h, Selector* s) {
    RECT rc{}; GetClientRect(h, &rc);
    const int inset = S(h, 2);
    s->chip = s->button = RECT{};
    if (s->mode == SelectorMode::Icon) {
        s->chip = RECT{ rc.right - rc.bottom, rc.top, rc.right, rc.bottom };
        s->button = RECT{ s->chip.left - S(h, 4) - rc.bottom, rc.top, s->chip.left - S(h, 4), rc.bottom };
        ShowWindow(s->combo, SW_HIDE);
    } else {
        const int chipW = std::max(s->mode == SelectorMode::Full ? S(h,74) : S(h,56),
            static_cast<int>(TextSize(h, UiText(ChipText(s->mode == SelectorMode::Compact).c_str())).cx)+S(h,20));
        s->chip = RECT{ rc.right - chipW - inset, rc.top + inset, rc.right - inset, rc.bottom - inset };
        SetWindowPos(s->combo, nullptr, inset, inset, std::max<int>(10, s->chip.left - S(h, 6) - inset), rc.bottom - 2*inset,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOCOPYBITS);
        InvalidateRect(s->combo, nullptr, FALSE);
    }
    InvalidateRect(h, nullptr, FALSE);
}

void ShowProfileMenu(HWND h, const RECT& anchorClient) {
    std::vector<std::wstring> names; GlobalProfiles_List(names);
    std::vector<halljoy::ui_menu::Item> items;
    for (std::size_t i = 0; i < names.size(); ++i) {
        halljoy::ui_menu::Item item;
        item.id = kMenuProfileBase + static_cast<UINT>(i);
        item.text = names[i];
        if (prof::Same(names[i], GlobalProfiles_GetActiveName())) item.detail = UiText(L"Active");
        items.push_back(std::move(item));
    }
    items.push_back(halljoy::ui_menu::Separator());
    halljoy::ui_menu::Item automatic; automatic.id = kMenuAutomatic; automatic.text = UiText(L"Automatic switching");
    automatic.detail = UiText(svc::Automatic() ? L"on" : L"off"); items.push_back(automatic);
    if (svc::Automatic() && svc::Manual()) {
        halljoy::ui_menu::Item back; back.id = kMenuReturnAuto; back.text = UiText(L"Return to automatic"); items.push_back(back);
    }
    halljoy::ui_menu::Item manage; manage.id = kMenuManage; manage.text = UiText(L"Manage profiles..."); items.push_back(manage);
    POINT pt{ anchorClient.left, anchorClient.bottom }; ClientToScreen(h, &pt);
    const UINT id = halljoy::ui_menu::Track(h, items, pt);
    if (id == kMenuReturnAuto) svc::ReturnToAutomatic();
    else if (id == kMenuAutomatic) {
        auto next = svc::session.catalog;
        next.automatic = !next.automatic;
        if (!svc::Store(std::move(next))) MessageBoxW(h, svc::session.error.Resolve().c_str(), UiText(L"Profiles"), MB_OK | MB_ICONWARNING);
    }
    else if (id == kMenuManage) PostMessageW(GetParent(h), WM_APP_PROFILES_OPEN_TAB, 0, 0);
    else if (id >= kMenuProfileBase && id - kMenuProfileBase < names.size()) {
        if (!svc::UserActivate(names[id - kMenuProfileBase]))
            MessageBoxW(h, svc::session.error.Resolve().c_str(), UiText(L"Profiles"), MB_OK | MB_ICONWARNING);
    }
}

void DrawDot(Graphics& g, const RECT& area, int diameter, COLORREF color) {
    SolidBrush brush(Color(255, GetRValue(color), GetGValue(color), GetBValue(color)));
    g.FillEllipse(&brush, (area.left + area.right - diameter) / 2, (area.top + area.bottom - diameter) / 2, diameter, diameter);
}

LRESULT CALLBACK SelectorProc(HWND h, UINT m, WPARAM w, LPARAM l) {
    auto* s = reinterpret_cast<Selector*>(GetWindowLongPtrW(h, GWLP_USERDATA));
    if (s && m == UiLanguageChangedMessage()) { SelectorLayout(h,s); return 0; }
    switch (m) {
    case WM_CREATE:
        s = new Selector();
        SetWindowLongPtrW(h, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(s));
        s->combo = PremiumCombo::Create(h, GetModuleHandleW(nullptr), 0, 0, 10, 10, kSelectorCombo, WS_CHILD | WS_VISIBLE | WS_TABSTOP);
        PremiumCombo::SetFont(s->combo, static_cast<HFONT>(GetStockObject(SYSTEM_FONT)), false);
        SelectorFill(h);
        return 0;
    case WM_SIZE:
        if (s) SelectorLayout(h, s);
        return 0;
    case WM_ERASEBKGND: return 1;
    case WM_PRINTCLIENT:
    case WM_PAINT: {
        CustomPagePaintScope paint(h, m, w);
        HDC mem = paint.Dc();
        RECT rc{}; GetClientRect(h, &rc);
        // The tab strip behind the selector is painted with the panel colour.
        FillRect(mem, &rc, UiTheme::Brush_PanelBg());
        if (s) {
            HGDIOBJ oldFont = SelectObject(mem, GetStockObject(SYSTEM_FONT));
            Graphics g(mem); g.SetSmoothingMode(SmoothingModeAntiAlias);
            const bool chipHot = s->hot == 1, buttonHot = s->hot == 2;
            const COLORREF chipFill = chipHot ? RGB(46, 46, 50) : UiTheme::Color_ControlBg();
            const COLORREF chipBorder = svc::Automatic() ? StatusColor() : UiTheme::Color_Border();
            if (s->mode == SelectorMode::Icon) {
                CustomPage_DrawRoundRect(g, s->chip, chipFill, chipBorder, (float)S(h, 4));
                DrawDot(g, s->chip, S(h, 8), StatusColor());
                CustomPage_DrawRoundRect(g, s->button, buttonHot ? RGB(46, 46, 50) : UiTheme::Color_ControlBg(), UiTheme::Color_Border(), (float)S(h, 4));
                const auto name = GlobalProfiles_GetActiveName();
                const std::wstring letter(1, name.empty() ? L'?' : static_cast<wchar_t>(towupper(name[0])));
                CustomPage_DrawText(mem, letter, s->button, UiTheme::Color_Text(), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            } else {
                CustomPage_DrawRoundRect(g, s->chip, chipFill, chipBorder, (float)S(h, 4));
                CustomPage_DrawText(mem, UiText(ChipText(s->mode == SelectorMode::Compact).c_str()), s->chip,
                    svc::Automatic() ? UiTheme::Color_Text() : UiTheme::Color_TextMuted(), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            }
            SelectObject(mem, oldFont);
        }
        return 0;
    }
    case WM_MOUSEMOVE:
        if (s) {
            POINT pt{ GET_X_LPARAM(l), GET_Y_LPARAM(l) };
            const int hot = PtInRect(&s->chip, pt) ? 1 : PtInRect(&s->button, pt) ? 2 : 0;
            if (hot != s->hot) {
                s->hot = hot; InvalidateRect(h, nullptr, FALSE);
                TRACKMOUSEEVENT tme{ sizeof(tme), TME_LEAVE, h, 0 }; TrackMouseEvent(&tme);
            }
        }
        return 0;
    case WM_MOUSELEAVE: if (s && s->hot) { s->hot = 0; InvalidateRect(h, nullptr, FALSE); } return 0;
    case WM_LBUTTONUP:
        if (s) {
            POINT pt{ GET_X_LPARAM(l), GET_Y_LPARAM(l) };
            if (PtInRect(&s->button, pt)) ShowProfileMenu(h, s->button);
            else if (PtInRect(&s->chip, pt)) ModeClick(h);
        }
        return 0;
    case WM_COMMAND:
        if (s && LOWORD(w) == kSelectorCombo && HIWORD(w) == CBN_SELCHANGE) {
            const int sel = PremiumCombo::GetCurSel(s->combo), count = PremiumCombo::GetCount(s->combo);
            if (sel == count - 1) { SelectorFill(h); PostMessageW(GetParent(h), WM_APP_PROFILES_OPEN_TAB, 0, 0); return 0; }
            wchar_t name[260]{};
            PremiumCombo::GetLBText(s->combo, sel, name, 260);
            if (!svc::UserActivate(name)) MessageBoxW(h, svc::session.error.Resolve().c_str(), UiText(L"Profiles"), MB_OK | MB_ICONWARNING);
            SelectorFill(h);
            return 0;
        }
        break;
    case WM_DESTROY:
        delete s;
        SetWindowLongPtrW(h, GWLP_USERDATA, 0);
        if (g_selector == h) g_selector = nullptr;
        return 0;
    }
    return DefWindowProcW(h, m, w, l);
}

} // namespace

HWND ProfilesPage_Create(HWND parent, HINSTANCE instance) {
    WNDCLASSW wc{};
    wc.style = CS_DBLCLKS;
    wc.lpfnWndProc = PageProc; wc.hInstance = instance;
    wc.lpszClassName = L"HallJoyProfilesPage"; wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
    RegisterClassW(&wc);
    return CreateWindowW(wc.lpszClassName, L"", WS_CHILD | WS_CLIPCHILDREN, 0, 0, 100, 100, parent, nullptr, instance, nullptr);
}

HWND ProfilesPage_Window() { return g_page; }

HWND ProfileSelector_Create(HWND parent, HINSTANCE instance) {
    WNDCLASSW wc{};
    wc.lpfnWndProc = SelectorProc; wc.hInstance = instance;
    wc.lpszClassName = L"HallJoyProfileSelector"; wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
    RegisterClassW(&wc);
    g_selector = CreateWindowW(wc.lpszClassName, L"", WS_CHILD | WS_CLIPSIBLINGS | WS_CLIPCHILDREN, 0, 0, 10, 10,
        parent, nullptr, instance, nullptr);
    return g_selector;
}

void ProfileSelector_Place(HWND selector, HWND tab, bool tabSetChanged) {
    if (!selector || !tab) return;
    auto* s = reinterpret_cast<Selector*>(GetWindowLongPtrW(selector, GWLP_USERDATA));
    RECT previous{};
    const bool wasVisible = (GetWindowLongW(selector, GWL_STYLE) & WS_VISIBLE) != 0;
    if (wasVisible && GetWindowRect(selector, &previous))
        MapWindowPoints(nullptr, tab, reinterpret_cast<POINT*>(&previous), 2);
    const int count = TabCtrl_GetItemCount(tab);
    RECT last{}, tabRc{};
    if (count <= 0 || !TabCtrl_GetItemRect(tab, count - 1, &last)) {
        ShowWindow(selector, SW_HIDE);
        InvalidateRect(tab, &previous, FALSE);
        return;
    }
    GetClientRect(tab, &tabRc);
#if defined(HALLJOY_RUST_MAPPING)
    HallJoyProfileSelectorPlacement placement{};
    halljoy_profile_selector_place_v1(tabRc.right, &last, WinUtil_GetDpiForWindowCompat(tab), &placement);
    const RECT next = placement.bounds;
    const auto mode = static_cast<SelectorMode>(placement.mode);
#else
    const int height = std::max<int>(WinUtil_ScalePx(tab, 22), last.bottom - last.top - WinUtil_ScalePx(tab, 2));
    const int room = static_cast<int>(tabRc.right - last.right) - WinUtil_ScalePx(tab, 10);
    // Never hidden: shrink to the room that is left, down to one square button.
    SelectorMode mode = SelectorMode::Full;
    int width = std::min(WinUtil_ScalePx(tab, 300), room);
    if (width < WinUtil_ScalePx(tab, 200)) { mode = SelectorMode::Compact; width = std::min(WinUtil_ScalePx(tab, 180), room); }
    if (width < WinUtil_ScalePx(tab, 130)) { mode = SelectorMode::Icon; width = height * 2 + WinUtil_ScalePx(tab, 4); }
    const LONG right = tabRc.right - WinUtil_ScalePx(tab, 2);
    const LONG top = last.top + (last.bottom - last.top - height) / 2;
    const RECT next{right - width, top, right, top + height};
#endif
    const bool boundsChanged = !wasVisible || !EqualRect(&previous, &next);
    if (!boundsChanged && !tabSetChanged && s && s->mode == mode) return;

    if (s) {
        if (PremiumCombo::GetDroppedState(s->combo)) PremiumCombo::ShowDropDown(s->combo, false);
        s->mode = mode;
    }
    POINT origin{next.left, next.top};
    MapWindowPoints(tab, GetParent(selector), &origin, 1);
    if (boundsChanged) {
        SetWindowPos(selector, HWND_TOP, origin.x, origin.y, next.right - next.left, next.bottom - next.top,
            SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOCOPYBITS);
    }
    const bool sizeChanged = next.right - next.left != previous.right - previous.left ||
        next.bottom - next.top != previous.bottom - previous.top;
    if (s && (!boundsChanged || !sizeChanged)) SelectorLayout(selector, s);

    // Repaint the exposed strip and the new face from their own painters.
    // In particular, the native tab update can leave the old combo's arrow in
    // the strip when the optional MIDI tab shifts the selector to the right.
    RECT damage{};
    UnionRect(&damage, &previous, &next);
    if (tabSetChanged) {
        RECT page = tabRc;
        TabCtrl_AdjustRect(tab, FALSE, &page);
        const RECT header{tabRc.left, tabRc.top, tabRc.right, page.top};
        UnionRect(&damage, &damage, &header);
    }
    InvalidateRect(tab, &damage, FALSE);
    InvalidateRect(selector, nullptr, FALSE);
    if (s) InvalidateRect(s->combo, nullptr, FALSE);
}

void ProfilesUi_Refresh() {
    if (g_selector) SelectorFill(g_selector);
    if (g_page) {
        if (Page* st = State(g_page)) {
            if (IsWindowVisible(g_page)) { SyncCombo(st); Layout(g_page, st); InvalidateRect(g_page, nullptr, FALSE); }
            else st->visualPending = true;
        }
    }
}

#if defined(HALLJOY_RUST_MAPPING)
bool ProfileSelector_TestReflow() {
    return halljoy::test_desktop::RunOnPrivateDesktop(L"HallJoyProfileReflow", [] {
        INITCOMMONCONTROLSEX controls{sizeof(controls), ICC_TAB_CLASSES};
        if (!InitCommonControlsEx(&controls)) return false;
        const HINSTANCE instance = GetModuleHandleW(nullptr);
        const HWND root = CreateWindowW(L"STATIC", L"", WS_POPUP | WS_CLIPCHILDREN,
            0, 0, 1100, 400, nullptr, nullptr, instance, nullptr);
        if (!root) return false;
        const HWND tab = CreateWindowW(WC_TABCONTROLW, L"",
            WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | TCS_FIXEDWIDTH,
            0, 0, 850, 200, root, nullptr, instance, nullptr);
        const HWND selector = ProfileSelector_Create(root, instance);
        if (!tab || !selector) {
            DestroyWindow(root);
            return false;
        }
        ShowWindow(root, SW_SHOWNOACTIVATE);
        auto* state = reinterpret_cast<Selector*>(GetWindowLongPtrW(selector, GWLP_USERDATA));
        TabCtrl_SetItemSize(tab, S(tab, 100), S(tab, 24));
        TCITEMW item{TCIF_TEXT};
        item.pszText = const_cast<LPWSTR>(L"Profiles");
        TabCtrl_InsertItem(tab, 0, &item);
        RECT firstTab{};
        TabCtrl_GetItemRect(tab, 0, &firstTab);

        auto clearUpdates = [&] {
            ValidateRect(tab, nullptr);
            ValidateRect(selector, nullptr);
            ValidateRect(state->combo, nullptr);
        };
        auto boundsInTab = [&] {
            RECT bounds{};
            GetWindowRect(selector, &bounds);
            MapWindowPoints(nullptr, tab, reinterpret_cast<POINT*>(&bounds), 2);
            return bounds;
        };
        bool ok = state && state->combo;
        if (ok) {
            for (const int room : {225, 260}) {
                SetWindowPos(tab, nullptr, 0, 0, firstTab.right + S(tab, room), S(tab, 180), SWP_NOZORDER);
                ProfileSelector_Place(selector, tab);
                const RECT before = boundsInTab();
                const int selected = PremiumCombo::GetCurSel(state->combo);
                ok &= state->mode == SelectorMode::Full && IsWindowVisible(state->combo);
                item.pszText = const_cast<LPWSTR>(L"MIDI settings");
                for (int repeat = 0; repeat < 3; ++repeat) {
                    const bool icon = room == 225;
                    ok &= TabCtrl_InsertItem(tab, 1, &item) == 1;
                    clearUpdates();
                    ProfileSelector_Place(selector, tab, true);
                    const RECT after = boundsInTab();
                    const POINT exposed{before.left + 1, before.top + 1};
                    RECT update{};
                    ok &= state->mode == (icon ? SelectorMode::Icon : SelectorMode::Compact) &&
                        after.left > before.left && IsWindowVisible(state->combo) == !icon &&
                        GetUpdateRect(tab, &update, FALSE) && PtInRect(&update, exposed) &&
                        GetUpdateRect(selector, nullptr, FALSE);
                    ok &= TabCtrl_DeleteItem(tab, 1) != FALSE;
                    clearUpdates();
                    ProfileSelector_Place(selector, tab, true);
                    const RECT restored = boundsInTab();
                    ok &= state->mode == SelectorMode::Full && EqualRect(&before, &restored) &&
                        IsWindowVisible(state->combo) && GetUpdateRect(state->combo, nullptr, FALSE) &&
                        PremiumCombo::GetCurSel(state->combo) == selected;
                }
            }
        }
        DestroyWindow(root);
        return ok;
    });
}
#endif

#if defined(HALLJOY_ANALOG_SIMULATOR)
bool ProfilesPage_Test() {
    return halljoy::test_desktop::RunOnPrivateDesktop(L"HallJoyProfilesTest", []() -> bool {
        extern bool PremiumCombo_TestLocalizedSearch();
        if (!PremiumCombo_TestLocalizedSearch()) return false;
        HWND root = CreateWindowW(L"STATIC", L"Profiles test", WS_POPUP, 0, 0, 900, 640, nullptr, nullptr, GetModuleHandleW(nullptr), nullptr);
        HWND view = ProfilesPage_Create(root, GetModuleHandleW(nullptr));
        bool ok = view != nullptr && ProfilesPage_Window() == view;
        // Actual selector/service entry: a manual choice must keep Auto armed.
        const auto savedSession=svc::session;const auto savedPolicy=svc::policy;
        svc::session.catalog.automatic=true;svc::session.catalog.focusLoss=prof::FocusLoss::FollowFocus;
        svc::session.catalog.games={{L"edit-game.exe",L"",L"Editing test"}};
        ok &= svc::UserActivate(GlobalProfiles_GetActiveName()) && svc::Automatic() && svc::Manual();
        prof::Focus own;own.ownWindow=true;
        svc::policy.ManualSelection(own);
        ok &= svc::TargetForFocus(own).empty() && svc::Manual() && ChipText(false)==L"Auto edit";
        prof::Focus desktop;desktop.exe=L"explorer.exe";desktop.pid=21;
        ok &= svc::TargetForFocus(desktop).empty() && svc::Manual();
        prof::Focus game;game.exe=L"edit-game.exe";game.pid=22;
        ok &= svc::TargetForFocus(game)==L"Editing test" && !svc::Manual() && svc::Automatic() && ChipText(false)==L"Auto";
        svc::session=savedSession;svc::policy=savedPolicy;
        if (view) {
            Page* st = State(view);
            const auto before = GlobalProfiles_GetActiveName();
            SetWindowPos(view, nullptr, 0, 0, 760, 300, SWP_NOZORDER | SWP_SHOWWINDOW);
            ok &= st && !st->cards.empty() && st->contentHeight > 300;
            // Selecting a card browses only; it never activates.
            if (st && st->names.size() > 1) {
                const std::size_t other = prof::Same(st->names[0], before) ? 1 : 0;
                Command(view, st, ID_CARD + static_cast<int>(other));
                ok &= GlobalProfiles_GetActiveName() == before && prof::Same(st->selected, st->names[other]);
            }
            // Narrow windows stack the columns instead of overlapping them.
            SetWindowPos(view, nullptr, 0, 0, 420, 300, SWP_NOZORDER);
            ok &= st && st->name.top > st->newBtn.bottom;
            SendMessageW(view, WM_MOUSEWHEEL, MAKEWPARAM(0, static_cast<WORD>(-WHEEL_DELTA * 3)), 0);
            ok &= st && st->scrollY >= 0;
            const auto savedLanguage = halljoy::ui_language::Get();
            for (unsigned language = 0; language < halljoy::ui_language::count; ++language) {
                halljoy::ui_language::Set(static_cast<halljoy::ui_language::Language>(language));
                for (int width : {420,640,760,1100}) {
                    SetWindowPos(view,nullptr,0,0,S(view,width),S(view,300),SWP_NOZORDER);
                    Layout(view,st);
                    const int edge = CustomPageSurface_GetScrollTrackRect(view).left-S(view,8);
                    for (const auto& pair : {std::make_pair(st->shortcutBtn,st->shortcutClear),
                                            std::make_pair(st->nextBtn,st->nextClear),std::make_pair(st->autoScBtn,st->autoScClear)})
                        ok &= pair.second.right <= edge && pair.first.right+S(view,8) <= pair.second.left &&
                            pair.first.right > pair.first.left && pair.second.right > pair.second.left;
                }
            }
            halljoy::ui_language::Set(savedLanguage);
            DestroyWindow(view);
            ok &= ProfilesPage_Window() == nullptr;
        }
        HWND tab = CreateWindowW(WC_TABCONTROLW, L"", WS_CHILD | WS_VISIBLE, 0, 0, 900, 200, root, nullptr, GetModuleHandleW(nullptr), nullptr);
        TCITEMW item{ TCIF_TEXT }; item.pszText = const_cast<LPWSTR>(L"Remap"); TabCtrl_InsertItem(tab, 0, &item);
        HWND selector = ProfileSelector_Create(root, GetModuleHandleW(nullptr));
        ProfileSelector_Place(selector, tab);
        auto shown = [](HWND w) { return (GetWindowLongW(w, GWL_STYLE) & WS_VISIBLE) != 0; }; // root stays hidden
        auto* sel = selector ? reinterpret_cast<Selector*>(GetWindowLongPtrW(selector, GWLP_USERDATA)) : nullptr;
        ok &= selector && shown(selector) && sel && sel->mode == SelectorMode::Full;
        if (sel && sel->combo) {
            RECT bounds{}; GetClientRect(sel->combo,&bounds);
            HDC dc=CreateCompatibleDC(nullptr);
            HBITMAP bitmap=CreateBitmap(bounds.right,bounds.bottom,1,32,nullptr);
            const auto previous=SelectObject(dc,bitmap);
            SendMessageW(sel->combo,WM_PRINTCLIENT,reinterpret_cast<WPARAM>(dc),PRF_CLIENT);
            // Both top corners must expose the parent background, not a square
            // control/arrow fill. The centre still contains the control face.
            ok &= GetPixel(dc,0,0)==UiTheme::Color_PanelBg() &&
                GetPixel(dc,bounds.right-1,0)==UiTheme::Color_PanelBg() &&
                GetPixel(dc,bounds.right/2,2)==UiTheme::Color_ControlBg();
            SelectObject(dc,previous); DeleteObject(bitmap); DeleteDC(dc);
        }
        // Less room: never hidden, never over the tabs, just more compact.
        RECT last{}; TabCtrl_GetItemRect(tab, 0, &last);
        auto fits = [&]() { RECT r{}; GetWindowRect(selector, &r); MapWindowPoints(nullptr, root, reinterpret_cast<POINT*>(&r), 2);
            POINT edge{ last.right, 0 }; MapWindowPoints(tab, root, &edge, 1); return r.left >= edge.x; };
        // Use the same logical-pixel scale as the production mode thresholds.
        SetWindowPos(tab, nullptr, 0, 0, last.right + S(tab, 190), 200, SWP_NOZORDER);
        ProfileSelector_Place(selector, tab);
        ok &= shown(selector) && sel && sel->mode == SelectorMode::Compact && fits();
        SetWindowPos(tab, nullptr, 0, 0, last.right + S(tab, 80), 200, SWP_NOZORDER);
        ProfileSelector_Place(selector, tab);
        RECT icon{}; GetClientRect(selector, &icon);
        ok &= shown(selector) && sel && sel->mode == SelectorMode::Icon && fits() &&
            sel->chip.right > sel->chip.left && sel->button.right > sel->button.left && sel->button.right <= sel->chip.left;
        DestroyWindow(root);
        return ok;
    });
}
#endif

#if defined(HALLJOY_RUST_MAPPING)
// Uses the isolated file owned by SettingsIni_TestAutosave. No application
// data root, driver or foreground window is involved in this round trip.
bool ProfilesPage_TestPortable(const wchar_t* path) {
    using namespace halljoy::profiles;
    const std::wstring name=L"Профиль A";
    Catalog catalog;
    catalog.automatic=true;
    catalog.focusLoss=FocusLoss::FollowFocus;
    catalog.nextShortcut=0x23b;
    catalog.notify=true;
    catalog.games.push_back({L"C:\\Games\\game.exe",L"Сезон",name,L"C:\\Games\\game.exe"});
    catalog.shortcuts.push_back({name,0x23a});
    if(!detail::Encode(1,path,catalog,name)||!ValidBundle(path))return false;
    std::wstring exe;
    if(!halljoy::ini::Read(path,L"HallJoyExport",L"Exe0",exe)||exe!=L"game.exe")return false;
    auto emit=[](void* context,unsigned,const wchar_t*,const wchar_t* exe,const wchar_t* title,
                 const wchar_t* hint,unsigned) noexcept -> bool {
        ++*static_cast<int*>(context);
        return wcscmp(exe,L"game.exe")==0 && wcscmp(title,L"Сезон")==0 && !*hint;
    };
    int count=0;
    if(!detail::Encode(2,path,{},name,&count,emit)||count!=1||!ValidBundle(path))return false;
    Catalog restored;
    return detail::Encode(0,path,catalog) && ReadCatalog(path,restored) && CatalogEqual(restored,catalog);
}
#endif
