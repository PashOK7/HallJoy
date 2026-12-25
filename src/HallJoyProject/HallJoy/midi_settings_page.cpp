#if defined(HALLJOY_RUST_MAPPING)
#include "../../HallJoyRust/include/halljoy_settings_pages.h"
#endif
#include "ui_font.h"
#include "ui_language_win32.h"
#include <array>
#include "ui_activity.h"
#include <windowsx.h>
#include <commctrl.h>
#include <algorithm>
#include <cmath>
#include <memory>
#include <optional>
#include <string>
#include "midi_settings_page.h"
#include "app.h"
#include "input_shortcuts_runtime.h"
#include "keyboard_scan_hid.h"
#include "midi_output.h"
#include "backend.h"
#include "keyboard_ui.h"
#include "custom_page_surface.h"
#include "custom_page_controls.h"
#include "ui_theme.h"
#include "win_util.h"

namespace {
using namespace Gdiplus;
using namespace halljoy::midi;
constexpr COLORREF purple = RGB(177, 146, 241), blue = RGB(100, 190, 228);
enum Action { None, Reset, ShowFullCurve, Start, Stop, Expression, BlockKeys, KeepAltTab, BlockShortcut, ClearBlockShortcut, Noise,
    SpeedField, VelocityField, AxisField, Point1, Point2, Point3, Point4, Point5, Curve1, Curve5 = Curve1 + 4 };
int S(HWND w, int value) { return WinUtil_ScalePx(w, value); }
Color C(COLORREF color, BYTE alpha = 255) { return Color(alpha, GetRValue(color), GetGValue(color), GetBValue(color)); }
std::wstring Percent(int milli) {
    return std::to_wstring(milli / 10) + (milli % 10 ? L"." + std::to_wstring(milli % 10) : L"") + L"%";
}
const wchar_t* FieldLabel(int field) {
    const wchar_t* labels[]{UiText(L"Point speed"), UiText(L"Point velocity"), UiText(L"X-axis limit")};
    return labels[field - SpeedField];
}
const wchar_t* NoteHelp() { return UiText(L"Drag the markers. Lift past blue to play the note again."); }
const wchar_t* AftertouchLabel() { return UiText(L"Send polyphonic aftertouch"); }
const wchar_t* AftertouchHelp() {
    return UiText(L"Key depth sends aftertouch for each held note. Only sounds that use polyphonic aftertouch will respond.");
}
constexpr UINT kWrappedText = DT_LEFT | DT_TOP | DT_WORDBREAK | DT_NOPREFIX;
SIZE Measure(HDC dc, const wchar_t* text) {
    SIZE size{};
    GetTextExtentPoint32W(dc, text, lstrlenW(text), &size);
    return size;
}
RECT WrappedBounds(HDC dc, RECT rect, const wchar_t* text) {
    DrawTextW(dc, text, -1, &rect, kWrappedText | DT_CALCRECT);
    return rect;
}
int TextHeight(HDC dc, int width, const wchar_t* text) {
    return WrappedBounds(dc, RECT{0, 0, width, 0}, text).bottom;
}
HFONT MidiTextFont(unsigned dpi) {
    return UiLocaleFont(static_cast<HFONT>(GetStockObject(SYSTEM_FONT)), dpi);
}

struct Layout {
    unsigned dpi = 96;
    int left = 0, right = 0, graphShift = 0;
    RECT title{}, reset{}, show{}, curveHelp{}, curveCard{}, noteCard{}, noteHelp{}, travel{}, noteDepth{};
    RECT filterLabel{}, noise{}, expression{}, expressionHelp{}, blockKeys{}, blockKeysLabel{}, expressionCard{};
    RECT keepAltTab{}, keepAltTabLabel{}, shortcutLabel{}, shortcut{}, shortcutClear{}, shortcutFeedback{};
    std::array<RECT,3> fieldLabels{}, fields{};
    std::array<RECT,5> points{};

    int Px(int units) const { return MulDiv(units, dpi, 96); }
    RECT Row(int top, int bottom) const { return {left, top, right, bottom}; }
    RECT InsetRow(int top, int bottom, int inset) const { return {left + inset, top, right - inset, bottom}; }
    RECT GraphRow(int top, int bottom) const { return Row(Px(top) + graphShift, Px(bottom) + graphShift); }
    RECT Plot() const { return {left + Px(46), Px(97) + graphShift, right - Px(24), Px(306) + graphShift}; }
    RECT Rect(int action) const {
        if (action >= Point1 && action <= Point5) return points[action - Point1];
        if (action >= SpeedField && action <= AxisField) return fields[action - SpeedField];
        switch (action) {
        case Reset: return reset;
        case ShowFullCurve: return show;
        case Expression: return expression;
        case BlockKeys: return blockKeys;
        case KeepAltTab: return keepAltTab;
        case BlockShortcut: return shortcut;
        case ClearBlockShortcut: return shortcutClear;
        case Noise: return noise;
        default: return {};
        }
    }
    int Height() const { return expressionCard.bottom + Px(16); }

    // The paint, hit-test and scroll code share these measured rectangles.
    Layout(int clientWidth, unsigned windowDpi, HDC dc, unsigned fontDpi,
           bool showBlockOptions, const std::wstring& shortcutError = {}) : dpi(windowDpi) {
        const auto old = SelectObject(dc, MidiTextFont(fontDpi));
        left = Px(16);
        right = std::max(left + Px(280), std::min(clientWidth - Px(28), Px(946)));
        const int contentWidth = right - left;
        const int inset = Px(14);
        const int innerWidth = contentWidth - 2 * inset;
        const int gap = Px(8);
        const auto buttonWidth = [&](const wchar_t* caption, int minimum) {
            return std::max(Px(minimum), int(Measure(dc, caption).cx) + 2 * gap);
        };
        const int resetWidth = buttonWidth(UiText(L"Reset curve"), 94);
        const bool stackTitle = Measure(dc, UiText(L"MIDI velocity curve")).cx + resetWidth + gap > contentWidth;
        title = {left, Px(6), stackTitle ? right : right - resetWidth - gap, Px(34)};
        graphShift = stackTitle ? Px(34) : 0;
        reset = {right - resetWidth, Px(6) + graphShift, right, Px(34) + graphShift};

        int labelTop = Px(332) + graphShift;
        std::array<int,3> fieldWidths{};
        int extra = innerWidth - 2 * gap;
        for (int i = 0; i < 3; ++i) {
            const RECT bounds = WrappedBounds(dc, RECT{0, 0, Px(56), 0}, FieldLabel(SpeedField + i));
            fieldWidths[i] = std::max(Px(56), int(bounds.right));
            extra -= fieldWidths[i];
        }
        const bool stackFields = extra < 0;
        int labelHeight = Px(17);
        for (int i = 0; i < 3; ++i) {
            fieldWidths[i] = stackFields ? innerWidth : fieldWidths[i] + extra / 3;
            labelHeight = std::max(labelHeight, TextHeight(dc, fieldWidths[i], FieldLabel(SpeedField + i)));
        }
        int fieldLeft = left + inset;
        for (int i = 0; i < 3; ++i) {
            const int fieldRight = fieldLeft + fieldWidths[i];
            fieldLabels[i] = {fieldLeft, labelTop, fieldRight, labelTop + labelHeight};
            fields[i] = {fieldLeft, labelTop + labelHeight + Px(3), fieldRight, labelTop + labelHeight + Px(33)};
            if (stackFields) labelTop = int(fields[i].bottom) + gap;
            else fieldLeft = fieldRight + gap;
        }

        const int buttonTop = int(fields.back().bottom) + Px(14);
        int x = left + inset;
        for (int i = 0; i < 5; ++i) {
            const int width = i == 0 ? buttonWidth(UiText(L"Start"), 56) :
                i == 4 ? buttonWidth(UiText(L"End"), 56) : Px(32);
            points[i] = {x, buttonTop, x + width, buttonTop + Px(27)};
            x += width + Px(5);
        }
        const int helpTop = buttonTop + Px(35);
        const int showWidth = buttonWidth(UiText(L"Show full curve"), 118);
        const bool stackShow = innerWidth - showWidth - gap < Px(148);
        const int helpWidth = stackShow ? innerWidth : innerWidth - showWidth - gap;
        const wchar_t* helpKeys[]{UiText(L"Enter to apply, Esc to cancel"), UiText(L"Points off-screen"),
            UiText(L"Silent before Start, capped at End velocity"), UiText(L"Enter an axis limit greater than zero."),
            UiText(L"Enter a value within the neighbouring points.")};
        int helpHeight = Px(28);
        for (auto* text : helpKeys) helpHeight = std::max(helpHeight, TextHeight(dc, helpWidth, text));
        curveHelp = InsetRow(helpTop, helpTop + helpHeight, inset);
        const int showTop = stackShow ? helpTop + helpHeight + gap : helpTop;
        show = {right - inset - showWidth, showTop, right - inset, showTop + Px(28)};
        curveCard = GraphRow(43, 43);
        curveCard.bottom = std::max(curveHelp.bottom, show.bottom) + Px(10);

        const int touchTop = int(curveCard.bottom) + Px(13);
        const int noteHelpTop = touchTop + Px(34);
        const int noteHelpHeight = TextHeight(dc, innerWidth, NoteHelp());
        noteHelp = InsetRow(noteHelpTop, noteHelpTop + noteHelpHeight, inset);
        const int travelTop = int(noteHelp.bottom) + Px(14);
        travel = InsetRow(travelTop, travelTop + Px(28), Px(18));
        const int depthTop = int(travel.bottom) + Px(12);
        const auto depthExample = UiCompose(L"Start {0}, stop {1}, deepest bound key {2}", {L"100%", L"100%", L"100%"});
        noteDepth = InsetRow(depthTop, depthTop + TextHeight(dc, innerWidth, depthExample.c_str()) + Px(3), inset);
        const int filterTop = int(noteDepth.bottom) + gap;
        filterLabel = InsetRow(filterTop, filterTop + Px(23), inset);
        noise = InsetRow(filterTop + Px(23), filterTop + Px(49), inset);
        noteCard = Row(touchTop, int(noise.bottom) + Px(12));

        const int expressionTop = int(noteCard.bottom) + Px(12);
        expression = InsetRow(expressionTop + Px(5), expressionTop + Px(35), inset);
        const int expressionHelpTop = expressionTop + Px(37);
        expressionHelp = InsetRow(expressionHelpTop, expressionHelpTop + TextHeight(dc, innerWidth, AftertouchHelp()), inset);
        const int blockTop = int(expressionHelp.bottom) + gap;
        const auto checkbox = [&](int top, int leftInset, const wchar_t* caption, RECT& box, RECT& label) {
            const int textInset = Px(28);
            const int labelHeight = TextHeight(dc, contentWidth - leftInset - inset - textInset, caption);
            const int height = std::max(Px(30), labelHeight + Px(6));
            box = {left + leftInset, top, right - inset, top + height};
            const int labelTop = top + (height - labelHeight) / 2;
            label = {box.left + textInset, labelTop, box.right, labelTop + labelHeight};
        };
        checkbox(blockTop, inset, UiText(L"Block Bound Keys"), blockKeys, blockKeysLabel);
        int bottom = blockKeys.bottom;
        if (showBlockOptions) {
            const int childInset = inset + Px(16);
            const int childWidth = contentWidth - childInset - inset;
#if defined(HALLJOY_RUST_MAPPING)
            const auto plan = halljoy_midi_shortcut_layout_v1(dpi, innerWidth,
                TextHeight(dc, childWidth - Px(28), UiText(L"Keep Alt and Tab unblocked")),
                TextHeight(dc, childWidth, UiText(L"Toggle shortcut")),
                std::max(Measure(dc, UiText(L"Press shortcut...")).cx, Measure(dc, UiText(L"Set shortcut")).cx),
                Measure(dc, UiText(L"Clear")).cx,
                shortcutError.empty() ? 0 : TextHeight(dc, childWidth, shortcutError.c_str()));
            const auto at = [&](HallJoySettingsRect row) -> RECT {
                return {left + inset + row.left, bottom + row.top, left + inset + row.right, bottom + row.bottom};
            };
            keepAltTab = at(plan.keep);
            keepAltTabLabel = at(plan.text);
            shortcutLabel = at(plan.label);
            shortcut = at(plan.set);
            shortcutClear = at(plan.clear);
            if (!shortcutError.empty()) shortcutFeedback = at(plan.error);
            bottom += plan.next;
#else
            checkbox(bottom + Px(3), childInset, UiText(L"Keep Alt and Tab unblocked"), keepAltTab, keepAltTabLabel);
            const int shortcutLabelTop = keepAltTab.bottom + gap;
            const int shortcutLabelHeight = TextHeight(dc, childWidth, UiText(L"Toggle shortcut"));
            shortcutLabel = {left + childInset, shortcutLabelTop, right - inset, shortcutLabelTop + shortcutLabelHeight};
            const int shortcutTop = shortcutLabel.bottom + Px(4);
            const int clearWidth = buttonWidth(UiText(L"Clear"), 62);
            const int minShortcutWidth = std::max(buttonWidth(UiText(L"Press shortcut..."), 116),
                buttonWidth(UiText(L"Set shortcut"), 116));
            const bool stack = minShortcutWidth + clearWidth + gap > childWidth;
            shortcut = {shortcutLabel.left, shortcutTop, right - inset - (stack ? 0 : clearWidth + gap), shortcutTop + Px(28)};
            const int clearTop = stack ? shortcut.bottom + gap : shortcutTop;
            shortcutClear = {right - inset - clearWidth, clearTop, right - inset, clearTop + Px(28)};
            bottom = shortcutClear.bottom;
            if (!shortcutError.empty()) {
                const int errorTop = bottom + gap;
                shortcutFeedback = {shortcutLabel.left, errorTop, right - inset,
                    errorTop + TextHeight(dc, childWidth, shortcutError.c_str())};
                bottom = shortcutFeedback.bottom;
            }
#endif
        }
        expressionCard = Row(expressionTop, bottom + Px(7));
        SelectObject(dc, old);
    }
    static Layout Capture(HWND window, const std::wstring& shortcutError = {}) {
        RECT client{};
        GetClientRect(window, &client);
        HDC dc = GetDC(window);
        const auto dpi = WinUtil_GetDpiForWindowCompat(window);
        Layout layout(client.right, dpi, dc, dc ? GetDeviceCaps(dc, LOGPIXELSY) : dpi,
            Get()->blockBoundKeys, shortcutError);
        if (dc) ReleaseDC(window, dc);
        return layout;
    }
};

struct State {
    explicit State(HWND w) : layout(Layout::Capture(w)) {}
    Layout layout;
    CustomPageSurface surface;
    CustomPageScrollController scroll;
    std::shared_ptr<const Profile> displayed;
    MidiTelemetry live{};
    std::shared_ptr<const Profile> dragBase;
    std::optional<Profile> draft;
    unsigned depth = 0;
    int hot = None, pressed = None, drag = None;
    bool edited = false;
    POINT dragOrigin{};
    unsigned selectedPoint = 0;
    int field = None;
    HWND editor = nullptr;
    std::shared_ptr<const Profile> editBase;
    UiMessage feedback, blockShortcutError;
    bool blockShortcutCapturing = false;
};
void Text(HDC dc, RECT r, const std::wstring& text, bool muted = false, UINT format = DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS) {
    const auto previous = SelectObject(dc, GetStockObject(SYSTEM_FONT));
    CustomPage_DrawText(dc, text, r, muted ? UiTheme::Color_TextMuted() : UiTheme::Color_Text(), format);
    SelectObject(dc, previous);
}
void DrawNumberField(HWND w, Graphics& g, HDC dc, RECT field,
                     const std::wstring& text, bool hot, bool editing) {
    CustomPage_DrawRoundRect(g, field, UiTheme::Color_PanelBg(),
        editing ? blue : hot ? UiTheme::Color_TextMuted() : UiTheme::Color_Border(), REAL(S(w, 3)));
    InflateRect(&field, -S(w, 9), 0);
    if (!editing) Text(dc, field, text);
}
void Card(Graphics& g, RECT r) { CustomPage_DrawRoundRect(g, r, UiTheme::Color_ControlBg(), UiTheme::Color_Border(), 10); }
void Reflow(HWND w, State& st) {
    st.layout = Layout::Capture(w, st.blockShortcutError.Resolve());
    CustomPageSurface_SetContentHeight(w, &st.surface, st.layout.Height());
    CustomPageSurface_MarkDirty(w, &st.surface);
}
void EndBlockShortcutCapture(HWND w, State& st) {
    if (!st.blockShortcutCapturing) return;
    App_EndShortcutCapture(w);
    st.blockShortcutCapturing = false;
    CustomPageSurface_MarkDirty(w, &st.surface);
}
void SyncBlockOptions(HWND w, State& st) {
    const bool expanded = Get()->blockBoundKeys;
    if (expanded == !IsRectEmpty(&st.layout.keepAltTab)) return;
    if (!expanded) {
        EndBlockShortcutCapture(w, st);
        st.blockShortcutError = {};
    }
    Reflow(w, st);
}
void SaveBlockPreferences(HWND w) {
    if (HWND root = GetAncestor(w, GA_ROOT)) PostMessageW(root, WM_APP + 1, 0, 0);
}
void CommitBlockShortcut(HWND w, State& st, unsigned shortcut) {
    EndBlockShortcutCapture(w, st);
    const DWORD error = App_ValidateCommandShortcut(static_cast<unsigned>(halljoy::shortcuts::Action::MidiBlockToggle), shortcut);
    if (error) {
        st.blockShortcutError = error == ERROR_ALREADY_ASSIGNED
            ? UiMessage(L"This shortcut is already used by another command.")
            : UiMessage(L"This shortcut is unavailable. Choose another.");
    } else {
        st.blockShortcutError = {};
        blockKeysShortcut.store(shortcut, std::memory_order_release);
        SaveBlockPreferences(w);
    }
    Reflow(w, st);
}
void Save(HWND w, State& st) {
    if (st.edited) { st.edited = false; KeyboardUI_QueueBindingSave(w); }
}
void Finish(HWND w, State& st, bool commit = false) {
    if (st.draft) {
        const auto current = Get();
        if (commit && st.dragBase == current && !SamePerformance(*current, *st.draft)) {
            Apply(*st.draft);
            st.edited = true;
        }
        st.draft.reset(); st.dragBase.reset();
        CustomPageSurface_MarkDirty(w, &st.surface);
    }
    st.drag = None; st.pressed = None;
    if (GetCapture() == w) ReleaseCapture();
    Save(w, st);
}
template<class Change> void ChangeValue(HWND w, State& st, Change change) {
    const auto current = Get();
    const auto& before = st.draft ? *st.draft : *current;
    Profile value = before; change(value);
    if (!ValidTouch(value) || (SamePerformance(value, before) &&
        value.velocityAxisMaximum == before.velocityAxisMaximum &&
        value.blockBoundKeys == before.blockBoundKeys)) return;
    if (st.draft) *st.draft = std::move(value);
    else { Apply(value); st.edited = true; }
    CustomPageSurface_MarkDirty(w, &st.surface);
}
std::wstring SpeedText(unsigned milli) {
    std::wstring text=std::to_wstring(milli/1000);
    if (const unsigned fraction=milli%1000) {
        auto decimals=std::to_wstring(1000+fraction).substr(1);
        while(decimals.back()==L'0')decimals.pop_back();
        text+=L"."+decimals;
    }
    return text;
}
bool ParseSpeed(const std::wstring& text,unsigned& milli) {
    unsigned whole=0, fraction=0, digits=0;
    bool decimal=false, hasDigit=false;
    for(wchar_t c:text) {
        if(c==L'.' && !decimal){decimal=true;continue;}
        if(c<L'0' || c>L'9')return false;
        hasDigit=true;
        if(decimal) {
            if(++digits>3)return false;
            fraction=fraction*10+(c-L'0');
        }else{
            whole=whole*10+(c-L'0');
            if(whole>1000000)return false;
        }
    }
    while(digits++<3)fraction*=10;
    if(!hasDigit || (whole==1000000 && fraction))return false;
    milli=whole*1000+fraction;
    return true;
}
REAL SpeedX(const RECT& plot,unsigned speed,const Profile& config) {
    return REAL(plot.left+(plot.right-plot.left)*double(speed)/CurveAxisMaximum(config));
}
PointF CurvePoint(const RECT& plot, unsigned point, const Profile& config) {
    return {SpeedX(plot,CurveSpeed(config,point),config),
        REAL(plot.bottom-(plot.bottom-plot.top)*CurveLevel(config,point)/1000.0)};
}
std::wstring FieldText(const Profile& config,unsigned point,int field) {
    if(field==VelocityField)return std::to_wstring((CurveLevel(config,point)*127+500)/1000);
    return SpeedText(field==AxisField?CurveAxisMaximum(config):CurveSpeed(config,point));
}
bool SetPoint(Profile& value,unsigned point,unsigned speed,int level,bool clamp) {
#if defined(HALLJOY_RUST_MAPPING)
    if (point >= 5) return false;
    const auto left = point ? point - 1 : 0;
    const auto right = std::min(point + 1, 4u);
    const auto edited = halljoy_midi_point_v1(point, speed, level,
        value.velocitySpeed[left], value.velocitySpeed[right],
        value.velocityCurve[left], value.velocityCurve[right], clamp);
    if (edited.level < 0) return false;
    value.velocitySpeed[point] = edited.speed;
    value.velocityCurve[point] = edited.level;
#else
    const unsigned left=point?value.velocitySpeed[point-1]+1:0;
    const unsigned right=point<4?value.velocitySpeed[point+1]-1:1000000000u;
    const int bottom=point?value.velocityCurve[point-1]:0;
    const int top=point<4?value.velocityCurve[point+1]:1000;
    if(!clamp && (speed<left || speed>right || level<bottom || level>top))return false;
    value.velocitySpeed[point]=std::clamp(speed,left,right);
    value.velocityCurve[point]=std::clamp(level,bottom,top);
#endif
    return true;
}
constexpr UINT NumberFieldBlur = WM_APP + 394;
LRESULT CALLBACK NumberFieldProc(HWND edit, UINT msg, WPARAM wp, LPARAM lp, UINT_PTR, DWORD_PTR);

void EndField(HWND w, State& st, bool commit) {
    if (!st.editor) return;
    wchar_t input[12]{};
    GetWindowTextW(st.editor, input, static_cast<int>(std::size(input)));
    const auto editor = st.editor;
    const int field = st.field;
    st.editor = nullptr;
    st.field = None;
    RemoveWindowSubclass(editor, NumberFieldProc, 1);
    DestroyWindow(editor);
    const auto base=std::move(st.editBase);
    if(commit && base==Get()) {
        auto value=*base;
        if(field!=AxisField)MakeEditableCurve(value);
        unsigned amount=0;
        bool valid=ParseSpeed(input,amount);
        if(field==AxisField) {
            valid=valid && amount>0;
            if(valid)value.velocityAxisMaximum=amount;
        }else if(field==SpeedField) {
            valid=valid && SetPoint(value,st.selectedPoint,amount,value.velocityCurve[st.selectedPoint],false);
        }else{
            valid=valid && amount<=127000 && amount%1000==0 &&
                SetPoint(value,st.selectedPoint,value.velocitySpeed[st.selectedPoint],int((amount/1000*1000+63)/127),false);
        }
        if(valid && (FieldText(*base,st.selectedPoint,field)!=FieldText(value,st.selectedPoint,field))) {
            Apply(value);st.edited=true;Save(w,st);
        }
        st.feedback = valid ? UiMessage{} : field == AxisField
            ? UiMessage(L"Enter an axis limit greater than zero.")
            : UiMessage(L"Enter a value within the neighbouring points.");
    }
    CustomPageSurface_MarkDirty(w,&st.surface);
}
LRESULT CALLBACK NumberFieldProc(HWND edit, UINT msg, WPARAM wp, LPARAM lp, UINT_PTR, DWORD_PTR) {
    const auto page = GetParent(edit);
    if (msg == WM_CHAR && (wp == VK_RETURN || wp == VK_ESCAPE)) return 0;
    if (msg == WM_KEYDOWN && (wp == VK_RETURN || wp == VK_ESCAPE)) {
        auto* state = reinterpret_cast<State*>(GetWindowLongPtrW(page, GWLP_USERDATA));
        if (state) EndField(page, *state, wp == VK_RETURN);
        return 0;
    }
    if (msg == WM_KILLFOCUS) PostMessageW(page, NumberFieldBlur, 0, reinterpret_cast<LPARAM>(edit));
    return DefSubclassProc(edit, msg, wp, lp);
}

void BeginField(HWND w, State& st, int field, POINT pointer) {
    const auto editProfile = Get();
    auto rect = CustomPageSurface_ContentToClient(&st.surface, st.layout.Rect(field));
    InflateRect(&rect, -S(w, 7), -S(w, 6));
    const auto editor = CreateWindowExW(0, L"EDIT", FieldText(*editProfile, st.selectedPoint, field).c_str(),
        WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL,
        rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top,
        w, nullptr, GetModuleHandleW(nullptr), nullptr);
    if (!editor) return;
    if (!SetWindowSubclass(editor, NumberFieldProc, 1, 0)) {
        DestroyWindow(editor);
        return;
    }
    st.editor = editor;
    st.field = field;
    st.editBase = editProfile;
    st.feedback = {};
    SendMessageW(editor, WM_SETFONT, reinterpret_cast<WPARAM>(GetStockObject(SYSTEM_FONT)), FALSE);
    SendMessageW(editor, EM_SETLIMITTEXT, 11, 0);
    SetFocus(editor);
    MapWindowPoints(w, editor, &pointer, 1);
    RECT client{};
    GetClientRect(editor, &client);
    pointer.x = std::clamp(pointer.x, 0L, std::max(0L, client.right - 1));
    pointer.y = std::clamp(pointer.y, 0L, std::max(0L, client.bottom - 1));
    SendMessageW(editor, WM_LBUTTONDOWN, MK_LBUTTON, MAKELPARAM(pointer.x, pointer.y));
    CustomPageSurface_MarkDirty(w, &st.surface);
}

void Render(HWND w, HDC dc, const RECT&, void* context) {
    auto& st = *static_cast<State*>(context);
    const auto current = Get(); const auto* config = st.draft ? &*st.draft : current.get();
    const auto& l = st.layout;
    Graphics g(dc); g.SetSmoothingMode(SmoothingModeAntiAlias);
    const auto previousFont = SelectObject(dc, GetStockObject(SYSTEM_FONT));
    Text(dc, l.title, UiText(L"MIDI velocity curve"));
    CustomPage_DrawButton(g, dc, l.reset, UiText(L"Reset curve"), st.hot==Reset, st.pressed==Reset, true);
    Card(g, l.curveCard);
    const RECT plot=l.Plot();
    const auto axis=CurveAxisMaximum(*config);
    const auto endSpeed = CurveSpeed(*config, 4);
    const bool curveClipped = endSpeed > axis;
    SolidBrush background(C(UiTheme::Color_PanelBg()));
    g.FillRectangle(&background, Rect(plot.left,plot.top,plot.right-plot.left,plot.bottom-plot.top));
    const auto first=CurvePoint(plot,0,*config),last=CurvePoint(plot,4,*config);
    SolidBrush zone(C(blue,25));
    g.FillRectangle(&zone, REAL(plot.left), REAL(plot.top),
        std::min(first.X, REAL(plot.right)) - plot.left, REAL(plot.bottom - plot.top));
    if (endSpeed < axis)
        g.FillRectangle(&zone, last.X, REAL(plot.top), REAL(plot.right) - last.X, REAL(plot.bottom - plot.top));
    Pen grid(C(UiTheme::Color_Border()),1);
    for(int i=0;i<=4;++i) {
        const int x=plot.left+(plot.right-plot.left)*i/4;
        const int y=plot.bottom-(plot.bottom-plot.top)*i/4;
        g.DrawLine(&grid,x,plot.top,x,plot.bottom);g.DrawLine(&grid,plot.left,y,plot.right,y);
        Text(dc,{l.left+S(w,3),y-S(w,9),plot.left-S(w,6),y+S(w,9)},
            std::to_wstring((127*i+2)/4),true,DT_RIGHT|DT_VCENTER|DT_SINGLELINE);
        Text(dc,{x-S(w,34),l.GraphRow(311,330).top,x+S(w,34),l.GraphRow(311,330).bottom},
            SpeedText(static_cast<unsigned>(std::uint64_t(axis)*i/4)),true,DT_CENTER|DT_VCENTER|DT_SINGLELINE|DT_END_ELLIPSIS);
    }
    auto axisLabel=l.GraphRow(49,71);axisLabel.left+=S(w,14);
    Text(dc,axisLabel,UiText(L"Velocity / Speed (key travels/s)"),true);
    PointF points[8] = {{REAL(plot.left), REAL(plot.bottom)}};
    unsigned count = 1;
    for (unsigned i = 0; i < 5 && CurveSpeed(*config, i) <= axis; ++i) {
        const auto point = CurvePoint(plot, i, *config);
        if (i == 0) points[count++] = {point.X, REAL(plot.bottom)};
        points[count++] = point;
    }
    // Clip at the right edge by evaluating the response at that speed.
    if (endSpeed != axis) {
        const auto edgeY = !curveClipped ? last.Y
            : REAL(plot.bottom - (plot.bottom - plot.top) * VelocityForSpeed(axis, *config) / 127.0);
        points[count++] = {REAL(plot.right), edgeY};
    }
    GraphicsPath area;
    area.AddLines(points, count);
    area.AddLine(points[count - 1], PointF(REAL(plot.right), REAL(plot.bottom)));
    area.CloseFigure();
    SolidBrush fill(C(purple, 28));
    g.FillPath(&fill, &area);
    Pen curve(C(purple), REAL(S(w, 2)));
    g.DrawLines(&curve, points, count);
    for(unsigned i=0;i<5;++i) {
        if (CurveSpeed(*config, i) > axis) break;
        const auto point = CurvePoint(plot, i, *config);
        const bool selected=i==st.selectedPoint;
        const int radius=S(w,selected?7:5);
        SolidBrush handle(C(selected?UiTheme::Color_Text():purple));
        Pen border(C(UiTheme::Color_PanelBg()),REAL(S(w,2)));
        g.FillEllipse(&handle,point.X-radius,point.Y-radius,REAL(2*radius),REAL(2*radius));
        g.DrawEllipse(&border,point.X-radius,point.Y-radius,REAL(2*radius),REAL(2*radius));
    }
    for(const int field:{SpeedField,VelocityField,AxisField}) {
        const auto r = l.Rect(field);
        Text(dc, l.fieldLabels[field - SpeedField], FieldLabel(field), true, kWrappedText);
        const bool editing = st.field == field;
        DrawNumberField(w, g, dc, r, FieldText(*config, st.selectedPoint, field), st.hot == field, editing);
    }
    for(int i=0;i<5;++i) {
        const auto action=Point1+i;
        CustomPage_DrawButton(g,dc,l.Rect(action),i==0?UiText(L"Start"):i==4?UiText(L"End"):std::to_wstring(i+1),
            st.hot==action || st.selectedPoint==unsigned(i),st.pressed==action,true);
    }
    auto helpText = l.curveHelp;
    if (curveClipped) {
        if (l.show.top == helpText.top) helpText.right = l.show.left - l.Px(8);
        CustomPage_DrawButton(g, dc, l.show, UiText(L"Show full curve"), st.hot == ShowFullCurve, st.pressed == ShowFullCurve, true);
    }
    const auto fieldHelp = !st.feedback.empty() ? st.feedback.Resolve() :
        UiText(st.field ? L"Enter to apply, Esc to cancel" :
            curveClipped ? L"Points off-screen" : L"Silent before Start, capped at End velocity");
    Text(dc, helpText, fieldHelp, true, kWrappedText);

    Card(g, l.noteCard);
    Text(dc, l.InsetRow(l.noteCard.top + l.Px(5), l.noteHelp.top, l.Px(14)),
        UiText(L"When a note starts and stops"));
    Text(dc, l.noteHelp, NoteHelp(), true, kWrappedText);
    Text(dc, l.filterLabel, UiCompose(L"Motion filter: {0}", {Percent(config->noiseMilli)}));
    CustomPage_DrawSlider(g, w, l.noise, 0,
        std::min(50, config->attackMilli - config->releaseMilli - 1), config->noiseMilli);

    Card(g, l.expressionCard);
    CustomPage_DrawCheckbox(g, dc, w, l.expression, AftertouchLabel(), config->depthPressure);
    Text(dc, l.expressionHelp, AftertouchHelp(), true, kWrappedText);
    CustomPage_DrawCheckbox(g, dc, w, l.blockKeys, L"", config->blockBoundKeys);
    Text(dc, l.blockKeysLabel, UiText(L"Block Bound Keys"), false, kWrappedText);
    if (config->blockBoundKeys && !IsRectEmpty(&l.keepAltTab)) {
        CustomPage_DrawCheckbox(g, dc, w, l.keepAltTab, L"", blockKeysAllowAltTab.load());
        Text(dc, l.keepAltTabLabel, UiText(L"Keep Alt and Tab unblocked"), false, kWrappedText);
        Text(dc, l.shortcutLabel, UiText(L"Toggle shortcut"), true, kWrappedText);
        const unsigned shortcut = blockKeysShortcut.load();
        std::wstring caption = shortcut ? ShortcutText(shortcut) : UiText(L"Set shortcut");
        if (st.blockShortcutCapturing) caption = UiText(L"Press shortcut...");
        CustomPage_DrawButton(g, dc, l.shortcut, caption,
            st.hot == BlockShortcut || st.blockShortcutCapturing, st.pressed == BlockShortcut, true);
        CustomPage_DrawButton(g, dc, l.shortcutClear, UiText(L"Clear"),
            st.hot == ClearBlockShortcut, st.pressed == ClearBlockShortcut, shortcut != 0);
        if (!st.blockShortcutError.empty())
            Text(dc, l.shortcutFeedback, st.blockShortcutError.Resolve(), true, kWrappedText);
    }
    SelectObject(dc, previousFont);
}
void Overlay(HWND w, HDC dc, void* context) {
    auto& st = *static_cast<State*>(context); const auto& l = st.layout;
    const auto current = Get(); const auto* config = st.draft ? &*st.draft : current.get();
    RECT visible{}; GetClientRect(w, &visible); OffsetRect(&visible, 0, st.surface.scrollY);
    Graphics g(dc); g.SetSmoothingMode(SmoothingModeAntiAlias);
    g.TranslateTransform(0, REAL(-st.surface.scrollY));
    const RECT plot = l.Plot();
    if (visible.top < l.curveCard.bottom && visible.bottom > l.curveCard.top && st.live.touch.attacks) {
        const bool useCurveEnd = st.live.touch.quality >= TouchQuality::SparseInterval;
        const auto speed = useCurveEnd ? CurveSpeed(*config, 4) : st.live.touch.speedMilli;
        const auto velocity = st.live.touch.velocity;
        const bool onScale = speed <= CurveAxisMaximum(*config);
        if (onScale) {
            const REAL x = SpeedX(plot, speed, *config);
            const REAL y = REAL(plot.bottom - (plot.bottom - plot.top) * velocity / 127.0);
            SolidBrush dot(C(blue)); Pen guide(C(blue,120),1);
            guide.SetDashStyle(DashStyleDash); g.DrawLine(&guide,x,REAL(plot.bottom),x,y);
            g.FillEllipse(&dot,x-S(w,3),y-S(w,3),REAL(S(w,6)),REAL(S(w,6)));
        }
        auto result=l.GraphRow(70,93);result.left=plot.left;result.right=plot.right;
        auto text = useCurveEnd ?
            UiCompose(L"Velocity {0}", {std::to_wstring(velocity)}) :
            UiCompose(L"{0} travels/s, velocity {1}", {SpeedText(speed), std::to_wstring(velocity)});
        if (!onScale && !useCurveEnd) text += UiText(L" · Off scale");
        Text(dc,CustomPageSurface_ContentToClient(&st.surface,result),text,true,DT_RIGHT|DT_VCENTER|DT_SINGLELINE|DT_END_ELLIPSIS);
    }
    if (visible.top < l.noteDepth.bottom && visible.bottom > l.travel.top - l.Px(14)) {
        const auto bar = l.travel;
        SolidBrush rest(C(UiTheme::Color_PanelBg())), depth(C(purple, 105));
        g.FillRectangle(&rest, Rect(bar.left, bar.top, bar.right - bar.left, bar.bottom - bar.top));
        g.FillRectangle(&depth, Rect(bar.left, bar.top, (bar.right - bar.left) * int(st.depth) / 1000, bar.bottom - bar.top));
        for (const auto action : {Stop, Start}) {
            const int amount = action == Start ? config->attackMilli : config->releaseMilli;
            const int x = bar.left + (bar.right - bar.left) * amount / 1000;
            const auto color = action == Start ? purple : blue;
            Pen pen(C(color), REAL(S(w, 2))); g.DrawLine(&pen, x, bar.top - S(w, 6), x, bar.bottom + S(w, 6));
            const int y = action == Start ? bar.top - S(w, 4) : bar.bottom + S(w, 4), r = S(w, 5);
            SolidBrush knob(C(color)); g.FillEllipse(&knob, x - r, y - r, 2 * r, 2 * r);
        }
        Text(dc, CustomPageSurface_ContentToClient(&st.surface, l.noteDepth),
            UiCompose(L"Start {0}, stop {1}, deepest bound key {2}",
                {Percent(config->attackMilli), Percent(config->releaseMilli), Percent(st.depth)}),
            true, kWrappedText);
    }
}
int Hit(HWND w, State& st, POINT p) {
    const auto& l = st.layout; const auto config = Get();
    const auto plot = l.Plot();
    int closest=None;
    double best=double(S(w,12))*S(w,12);
    for(unsigned i=0;i<5;++i) {
        if (CurveSpeed(*config, i) > CurveAxisMaximum(*config)) break;
        const auto point=CurvePoint(plot,i,*config);
        const double dx=p.x-point.X,dy=p.y-point.Y,distance=dx*dx+dy*dy;
        if(distance<best || (distance==best && i==st.selectedPoint)){best=distance;closest=Curve1+i;}
    }
    if(closest)return closest;
    const auto bar = l.travel;
    if (p.x >= bar.left - S(w, 12) && p.x <= bar.right + S(w, 12) && p.y >= bar.top - S(w, 14) && p.y <= bar.bottom + S(w, 14)) {
        const int start = bar.left + (bar.right - bar.left) * config->attackMilli / 1000;
        const int stop = bar.left + (bar.right - bar.left) * config->releaseMilli / 1000;
        // Upper/lower handles remain individually reachable at close thresholds.
        return std::abs(p.x - start) == std::abs(p.x - stop) ? (p.y < (bar.top + bar.bottom) / 2 ? Start : Stop) : std::abs(p.x - start) < std::abs(p.x - stop) ? Start : Stop;
    }
    for (int a : {Reset, ShowFullCurve, Expression, BlockKeys, KeepAltTab, BlockShortcut, ClearBlockShortcut,
                  Noise, SpeedField, VelocityField, AxisField, Point1, Point2, Point3, Point4, Point5}) {
        if (!config->blockBoundKeys && (a == KeepAltTab || a == BlockShortcut || a == ClearBlockShortcut)) continue;
        if (a == ClearBlockShortcut && !blockKeysShortcut.load()) continue;
        if (a == ShowFullCurve && CurveSpeed(*config, 4) <= CurveAxisMaximum(*config)) continue;
        RECT r = l.Rect(a); if (PtInRect(&r, p)) return a;
    }
    return None;
}
struct MidiSliderValue {
    int action = None;
    RECT bounds{};
};

MidiSliderValue SliderCaptionAt(HWND w, const State& st, const Profile& editProfile, POINT point)
{
    const auto& layout = st.layout;
    constexpr wchar_t startMarker = L'\uE000';
    constexpr wchar_t stopMarker = L'\uE001';
    const auto findValue = [&](RECT row, std::wstring caption, wchar_t marker,
                               const std::wstring& value, int action, bool wraps) {
        const auto offset = caption.find(marker);
        if (offset == std::wstring::npos) return MidiSliderValue{};
        caption.replace(offset, 1, value);
        const auto bounds = CustomPage_SliderCaptionValueBounds(w, row, caption, offset, value.size(), wraps);
        return PtInRect(&bounds, point) ? MidiSliderValue{action, bounds} : MidiSliderValue{};
    };
    if (PtInRect(&layout.filterLabel, point))
        return findValue(layout.filterLabel, UiCompose(L"Motion filter: {0}", {std::wstring(1, startMarker)}),
            startMarker, Percent(editProfile.noiseMilli), Noise, false);
    if (PtInRect(&layout.noteDepth, point)) {
        const auto start = Percent(editProfile.attackMilli);
        const auto stop = Percent(editProfile.releaseMilli);
        const auto depth = Percent(st.depth);
        const auto first = findValue(layout.noteDepth,
            UiCompose(L"Start {0}, stop {1}, deepest bound key {2}", {std::wstring(1, startMarker), stop, depth}),
            startMarker, start, Start, true);
        if (first.action) return first;
        return findValue(layout.noteDepth,
            UiCompose(L"Start {0}, stop {1}, deepest bound key {2}", {start, std::wstring(1, stopMarker), depth}),
            stopMarker, stop, Stop, true);
    }
    return {};
}

void EditSliderCaption(HWND w, State& st, MidiSliderValue field, std::shared_ptr<const Profile> editProfile)
{
#if defined(HALLJOY_RUST_MAPPING)
    const unsigned kind = field.action == Start ? 0u : field.action == Stop ? 1u : 2u;
    const int value = kind == 0 ? editProfile->attackMilli : kind == 1 ? editProfile->releaseMilli : editProfile->noiseMilli;
    const auto limits = halljoy_midi_limits_v1(kind, editProfile->attackMilli,
        editProfile->releaseMilli, editProfile->noiseMilli, editProfile->touchVersion == 1);
    const int min = limits.min, max = limits.max;
#else
    int value = editProfile->noiseMilli, min = 0, max = std::min(50, editProfile->attackMilli - editProfile->releaseMilli - 1);
    if (field.action == Start) {
        value = editProfile->attackMilli;
        min = std::max(editProfile->touchVersion == 1 ? 100 : 1, editProfile->releaseMilli + editProfile->noiseMilli + 1);
        max = editProfile->touchVersion == 1 ? 800 : 1000;
    } else if (field.action == Stop) {
        value = editProfile->releaseMilli;
        max = editProfile->attackMilli - editProfile->noiseMilli - 1;
    }
#endif
    CustomPage_BeginSliderEdit(w, CustomPageSurface_ContentToClient(&st.surface, field.bounds),
        value, min, max, 1, [w, &st, action = field.action, editProfile = std::move(editProfile)](int ticks) {
            if (editProfile != Get()) return;
            ChangeValue(w, st, [&](Profile& next) {
                if (action == Start) next.attackMilli = ticks;
                else if (action == Stop) next.releaseMilli = ticks;
                else next.noiseMilli = ticks;
            });
            Save(w, st);
        });
}

void Drag(HWND w, State& st, POINT p) {
    const auto& l = st.layout;
    ChangeValue(w, st, [&](Profile& value) {
        if (st.drag >= Curve1 && st.drag <= Curve5) {
            const unsigned i=st.drag-Curve1;
            const auto plot=l.Plot();
            const auto axis=CurveAxisMaximum(value);
            const auto startSpeed=CurveSpeed(*st.dragBase,i);
            const auto startLevel=CurveLevel(*st.dragBase,i);
            const auto dx=std::llround(double(p.x-st.dragOrigin.x)*axis/(plot.right-plot.left));
            const auto dy=std::lround(1000.0*(st.dragOrigin.y-p.y)/(plot.bottom-plot.top));
            MakeEditableCurve(value);
            SetPoint(value,i,static_cast<unsigned>(std::clamp<long long>(startSpeed+dx,0,axis)),startLevel+int(dy),true);
            if(value.velocitySpeed[i]==startSpeed && value.velocityCurve[i]==startLevel)value=*st.dragBase;
        }
#if defined(HALLJOY_RUST_MAPPING)
        else {
            const unsigned kind = st.drag == Start ? 0u : st.drag == Stop ? 1u : 2u;
            const auto limits = halljoy_midi_limits_v1(kind, value.attackMilli,
                value.releaseMilli, value.noiseMilli, value.touchVersion == 1);
            if (st.drag == Noise) {
                value.noiseMilli = CustomPage_SliderValueFromPoint(w, l.Rect(Noise), limits.min, limits.max, p.x);
            } else if (st.drag == Start || st.drag == Stop) {
                const auto bar = l.travel;
                const int milli = int(std::lround(1000.0 * (p.x - bar.left) / std::max(1L, bar.right - bar.left)));
                (st.drag == Start ? value.attackMilli : value.releaseMilli) =
                    std::clamp(milli, int(limits.min), int(limits.max));
            }
        }
#else
        else if (st.drag == Noise) value.noiseMilli = CustomPage_SliderValueFromPoint(w, l.Rect(Noise), 0, std::min(50, value.attackMilli - value.releaseMilli - 1), p.x);
        else {
            const auto bar = l.travel; const int milli = int(std::lround(1000.0 * (p.x - bar.left) / std::max(1L, bar.right - bar.left)));
            if (st.drag == Start) {
                const bool legacy=value.touchVersion==1;
                value.attackMilli=std::clamp(milli,std::max(legacy?100:1,value.releaseMilli+value.noiseMilli+1),legacy?800:1000);
            } else if (st.drag == Stop) value.releaseMilli = std::clamp(milli, 0, value.attackMilli - value.noiseMilli - 1);
        }
#endif
    });
}
void Activate(HWND w, State& st, int action) {
    st.feedback = {};
    switch (action) {
    case KeepAltTab:
        blockKeysAllowAltTab.store(!blockKeysAllowAltTab.load(), std::memory_order_release);
        SaveBlockPreferences(w);
        CustomPageSurface_MarkDirty(w, &st.surface);
        return;
    case BlockShortcut:
        if (st.blockShortcutCapturing) EndBlockShortcutCapture(w, st);
        else {
            st.blockShortcutCapturing = true;
            st.blockShortcutError = {};
            App_BeginShortcutCapture(w);
        }
        Reflow(w, st);
        return;
    case ClearBlockShortcut:
        CommitBlockShortcut(w, st, 0);
        return;
    }
    if(action>=Point1 && action<=Point5)st.selectedPoint=action-Point1;
    else ChangeValue(w,st,[&](Profile& value) {
        if(action==Expression)value.depthPressure=!value.depthPressure;
        if (action == BlockKeys) value.blockBoundKeys = !value.blockBoundKeys;
        if (action == ShowFullCurve) value.velocityAxisMaximum = CurveSpeed(value, 4);
        if(action==Reset) {
            const Profile factory;
            value.touchVersion=factory.touchVersion;
            value.velocitySpeed=factory.velocitySpeed;
            value.velocityCurve=factory.velocityCurve;
            value.velocityAxisMaximum=factory.velocityAxisMaximum;
        }
    });
    SyncBlockOptions(w, st);
    Save(w, st); CustomPageSurface_MarkDirty(w, &st.surface);
}
LRESULT CALLBACK Proc(HWND w, UINT msg, WPARAM wp, LPARAM lp) {
    auto* st = reinterpret_cast<State*>(GetWindowLongPtrW(w, GWLP_USERDATA));
    if (msg == WM_CREATE) {
        st = new State(w); SetWindowLongPtrW(w, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(st));
        st->displayed = Get(); CustomPageSurface_SetContentHeight(w, &st->surface, st->layout.Height()); return 0;
    }
    if (!st) return DefWindowProcW(w, msg, wp, lp);
    if (msg == halljoy::shortcuts::kCaptureMessage) {
        if (st->blockShortcutCapturing) {
            const auto shortcut = static_cast<unsigned>(lp);
            if (shortcut && shortcut != halljoy::shortcuts::kCaptureCancelled && Get()->blockBoundKeys)
                CommitBlockShortcut(w, *st, shortcut);
            else EndBlockShortcutCapture(w, *st);
        }
        return 0;
    }
    if (msg == WM_APP_MIDI_SETTINGS_CHANGED) {
        SyncBlockOptions(w, *st);
        return 0;
    }
    if (msg == UiLanguageChangedMessage() || msg == WM_DPICHANGED_AFTERPARENT) {
        EndField(w, *st, false);
        Finish(w, *st);
        Reflow(w, *st);
        return 0;
    }
    if ((msg == WM_SHOWWINDOW && !wp) || msg == WM_CANCELMODE) {
        EndBlockShortcutCapture(w, *st);
        EndField(w, *st, true);
        Finish(w, *st);
    }
    if (msg == WM_MOUSEWHEEL || msg == WM_LBUTTONDOWN) EndField(w, *st, true);
    if (msg == WM_MOUSEWHEEL && st->drag != None) Finish(w, *st);
    const auto scroll = CustomPageSurface_HandleScrollMessage(w, &st->surface, &st->scroll, msg, wp, lp, 44);
    if (scroll != CustomPageScrollResult::NotHandled) return 0;
    switch (msg) {
    case WM_ERASEBKGND: return 1;
    case WM_PAINT:
    case WM_PRINTCLIENT:
        CustomPageSurface_Paint(w, msg, wp, &st->surface, Render, st, st->scroll.draggingThumb, Overlay, st); return 0;
    case WM_SIZE:
        EndField(w, *st, true);
        Finish(w, *st);
        Reflow(w, *st); return 0;
    case WM_SHOWWINDOW:
        if (wp) { st->displayed = Get(); MidiSettingsPage_Tick(w); CustomPageSurface_MarkDirty(w, &st->surface); } return 0;
    case NumberFieldBlur:
        if (st->editor && reinterpret_cast<HWND>(lp) == st->editor && GetFocus() != st->editor)
            EndField(w, *st, true);
        return 0;
    case WM_CTLCOLOREDIT:
        if (reinterpret_cast<HWND>(lp) == st->editor) {
            const auto dc = reinterpret_cast<HDC>(wp);
            SetTextColor(dc, UiTheme::Color_Text());
            SetBkColor(dc, UiTheme::Color_PanelBg());
            return reinterpret_cast<LRESULT>(UiTheme::Brush_PanelBg());
        }
        break;
    case WM_APP_MIDI_SETTINGS_CHANGED:
        if(st->field && st->editBase!=Get())EndField(w,*st,false);
        if (st->draft && st->dragBase != Get()) Finish(w, *st);
        if (st->displayed != Get()) { st->displayed = Get(); CustomPageSurface_MarkDirty(w, &st->surface); }
        return 0;
    case WM_MOUSEMOVE: {
        POINT p = CustomPageSurface_ClientToContent(&st->surface, {GET_X_LPARAM(lp), GET_Y_LPARAM(lp)});
        if (st->drag != None) Drag(w, *st, p);
        else { const int hot = Hit(w, *st, p); if (hot != st->hot) { st->hot = hot; CustomPageSurface_MarkDirty(w, &st->surface); } }
        TRACKMOUSEEVENT track{sizeof(track), TME_LEAVE, w, 0}; TrackMouseEvent(&track); return 0;
    }
    case WM_MOUSELEAVE: st->hot = None; CustomPageSurface_MarkDirty(w, &st->surface); return 0;
    case WM_LBUTTONDOWN: {
        POINT p = CustomPageSurface_ClientToContent(&st->surface, {GET_X_LPARAM(lp), GET_Y_LPARAM(lp)});
        auto editProfile = Get();
        if (const auto slider = SliderCaptionAt(w, *st, *editProfile, p); slider.action) {
            EditSliderCaption(w, *st, slider, std::move(editProfile));
            return 0;
        }
        const int action = Hit(w, *st, p);
        if (action >= SpeedField && action <= AxisField) {
            BeginField(w, *st, action, {GET_X_LPARAM(lp), GET_Y_LPARAM(lp)});
            return 0;
        }
        if (!action) return 0;
        SetFocus(w); st->pressed = action; SetCapture(w);
        if (action == Start || action == Stop || action == Noise || action >= Curve1) {
            st->drag = action; st->feedback = {};st->dragOrigin=p;
            if(action>=Curve1)st->selectedPoint=action-Curve1;
            st->dragBase = Get(); st->draft = *st->dragBase;
            if (action == Noise) Drag(w, *st, p);
        }
        CustomPageSurface_MarkDirty(w, &st->surface); return 0;
    }
    case WM_LBUTTONUP: {
        if (st->field && st->pressed == None) return 0;
        POINT p = CustomPageSurface_ClientToContent(&st->surface, {GET_X_LPARAM(lp), GET_Y_LPARAM(lp)});
        const int action = st->pressed; const bool click = st->drag == None && action && Hit(w, *st, p) == action;
        Finish(w, *st, true);
        if (click) Activate(w, *st, action);
        CustomPageSurface_MarkDirty(w, &st->surface); return 0;
    }
    case WM_CAPTURECHANGED: Finish(w, *st); return 0;
    case WM_SETCURSOR:
        if (LOWORD(lp) == HTCLIENT) {
            POINT pointer{};
            int action = st->drag;
            if (action == None && GetCursorPos(&pointer) && ScreenToClient(w, &pointer)) {
                const auto point = CustomPageSurface_ClientToContent(&st->surface, pointer);
                if (SliderCaptionAt(w, *st, *Get(), point).action) {
                    SetCursor(LoadCursorW(nullptr, IDC_IBEAM));
                    return TRUE;
                }
                action = Hit(w, *st, point);
            }
            if (action != None) {
                const auto cursor = action >= SpeedField && action <= AxisField ? IDC_IBEAM
                    : action >= Curve1 ? IDC_SIZEALL : IDC_HAND;
                SetCursor(LoadCursorW(nullptr, cursor));
                return TRUE;
            }
        }
        break;
    case WM_DESTROY:
        EndBlockShortcutCapture(w, *st);
        EndField(w,*st,false);Finish(w, *st); CustomPageSurface_Destroy(&st->surface); delete st; SetWindowLongPtrW(w, GWLP_USERDATA, 0); return 0;
    }
    return DefWindowProcW(w, msg, wp, lp);
}
}
HWND MidiSettingsPage_Create(HWND parent, HINSTANCE instance) {
    WNDCLASSW wc{}; wc.lpfnWndProc = Proc; wc.hInstance = instance;
    wc.lpszClassName = L"HallJoyMidiSettingsPage"; wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
    if (!GetClassInfoW(instance, wc.lpszClassName, &wc)) {
        wc.lpfnWndProc = Proc; wc.hInstance = instance; wc.lpszClassName = L"HallJoyMidiSettingsPage"; wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
        RegisterClassW(&wc);
    }
    return CreateWindowW(L"HallJoyMidiSettingsPage", L"", WS_CHILD | WS_CLIPCHILDREN, 0, 0, 100, 100, parent, nullptr, instance, nullptr);
}
void MidiSettingsPage_Tick(HWND page) {
    if (!HallJoyUiVisible(page) || !NeedsAnalog()) return;
    auto* st = reinterpret_cast<State*>(GetWindowLongPtrW(page, GWLP_USERDATA)); if (!st) return;
    const auto config = Get();
    if (st->displayed != config) {
        st->displayed = config;
        SyncBlockOptions(page, *st);
        CustomPageSurface_MarkDirty(page, &st->surface);
    }
    MidiTelemetry live; MidiOutput_GetTelemetry(live);
    unsigned depth = 0;
    for (std::uint16_t hid = 1; hid < config->keys.size(); ++hid)
        if (config->keys[hid]) depth = std::max(depth, unsigned(BackendUI_GetRawMilli(hid)));
    if (depth == st->depth && live.touch.attacks == st->live.touch.attacks && live.generatedActive == st->live.generatedActive) return;

    st->depth = depth; st->live = std::move(live);
    const auto& l = st->layout;
    for (RECT r : {l.GraphRow(70, 314), l.Row(l.travel.top - l.Px(14), l.noteDepth.bottom)}) {
        r = CustomPageSurface_ContentToClient(&st->surface, r); InvalidateRect(page, &r, FALSE);
    }
}

bool MidiSettingsPage_TestLayout() {
    HDC dc = CreateCompatibleDC(nullptr);
    if (!dc) return false;
    using namespace halljoy::ui_language;
    const auto language = halljoy::ui_language::Get();
    bool ok = true;
    for (unsigned index = 0; index < count; ++index) {
        Set(static_cast<Language>(index));
        for (const unsigned dpi : {96u, 144u, 192u}) {
            const auto old = SelectObject(dc, MidiTextFont(dpi));
            for (const int width : {330, 510, 940}) {
                const Layout layout(MulDiv(width, dpi, 96), dpi, dc, dpi, true,
                    UiText(L"This shortcut is already used by another command."));
                const Layout collapsed(MulDiv(width, dpi, 96), dpi, dc, dpi, false);
                const auto buttonFits = [&](const RECT& rect, const wchar_t* text, int padding) {
                    const auto size = Measure(dc, text);
                    return rect.left >= layout.left && rect.right <= layout.right &&
                        size.cx + layout.Px(padding) <= rect.right - rect.left &&
                        size.cy <= rect.bottom - rect.top;
                };
                const auto wrappedFits = [&](const RECT& rect, const wchar_t* text) {
                    const auto bounds = WrappedBounds(dc, rect, text);
                    return bounds.right <= rect.right && bounds.bottom <= rect.bottom;
                };
                ok &= buttonFits(layout.reset, UiText(L"Reset curve"), 16) &&
                    buttonFits(layout.show, UiText(L"Show full curve"), 16) &&
                    buttonFits(layout.points.front(), UiText(L"Start"), 16) &&
                    buttonFits(layout.points.back(), UiText(L"End"), 16) &&
                    buttonFits(layout.expression, AftertouchLabel(), 32) &&
                    wrappedFits(layout.blockKeysLabel, UiText(L"Block Bound Keys")) &&
                    wrappedFits(layout.keepAltTabLabel, UiText(L"Keep Alt and Tab unblocked")) &&
                    wrappedFits(layout.shortcutLabel, UiText(L"Toggle shortcut")) &&
                    buttonFits(layout.shortcut, UiText(L"Set shortcut"), 16) &&
                    buttonFits(layout.shortcut, UiText(L"Press shortcut..."), 16) &&
                    buttonFits(layout.shortcutClear, UiText(L"Clear"), 16) &&
                    wrappedFits(layout.shortcutFeedback, UiText(L"This shortcut is already used by another command.")) &&
                    IsRectEmpty(&collapsed.keepAltTab) && IsRectEmpty(&collapsed.shortcut) &&
                    collapsed.Height() < layout.Height() &&
                    buttonFits(layout.title, UiText(L"MIDI velocity curve"), 0) &&
                    wrappedFits(layout.noteHelp, NoteHelp()) && wrappedFits(layout.expressionHelp, AftertouchHelp());
                const auto filter = UiCompose(L"Motion filter: {0}", {L"5%"});
                ok &= buttonFits(layout.filterLabel, filter.c_str(), 0) &&
                    layout.filterLabel.bottom <= layout.noise.top &&
                    layout.expressionCard.bottom <= layout.Height();
                for (int field = SpeedField; field <= AxisField; ++field)
                    ok &= wrappedFits(layout.fieldLabels[field - SpeedField], FieldLabel(field));
            }
            SelectObject(dc, old);
        }
    }
    Set(language);
    DeleteDC(dc);
    return ok;
}

#if defined(HALLJOY_ANALOG_SIMULATOR)
#include "test_thread_desktop.h"
bool MidiSettingsPage_TestInteractions(int& failedLine) {
    return halljoy::test_desktop::RunOnPrivateDesktop(L"HJ-MidiSettings", [&failedLine] {
        const auto original = Get();
        const Profile factory;
        Apply(factory);
        HWND owner = CreateWindowW(L"STATIC", L"", WS_OVERLAPPEDWINDOW, 0, 0, 700, 600, nullptr, nullptr, GetModuleHandleW(nullptr), nullptr);
        HWND page = MidiSettingsPage_Create(owner, GetModuleHandleW(nullptr));
        if (!owner || !page) { if (owner) DestroyWindow(owner); Apply(*original); return false; }
        SetWindowPos(page, nullptr, 0, 0, 650, 520, SWP_NOZORDER);
        auto* st = reinterpret_cast<State*>(GetWindowLongPtrW(page, GWLP_USERDATA));
        const auto l = st->layout;
        auto mouse = [&](UINT msg, int x, int y) { SendMessageW(page, msg, 0, MAKELPARAM(x, y - st->surface.scrollY)); };
        const auto plot = l.Plot();
        auto click = [&](RECT control) {
            const int x = (control.left + control.right) / 2;
            const int y = (control.top + control.bottom) / 2;
            mouse(WM_LBUTTONDOWN, x, y);
            mouse(WM_LBUTTONUP, x, y);
        };
        auto allHandlesReachable = [&] {
            const auto current = Get();
            bool reachable = true;
            for (unsigned i = 0; i < 5; ++i) {
                const auto point = CurvePoint(plot, i, *current);
                mouse(WM_LBUTTONDOWN, int(point.X), int(point.Y));
                reachable &= st->drag == Curve1 + int(i) && st->selectedPoint == i;
                mouse(WM_LBUTTONUP, int(point.X), int(point.Y));
            }
            return reachable && current == Get();
        };
        const auto check = [&](int line, bool passed) {
            if (!passed && !failedLine) failedLine = line;
        };
        check(__LINE__, allHandlesReachable());
        Profile fixture; fixture.keys[4] = 61; fixture.port = L"Preserved exact route";
        fixture.velocitySpeed = {0, 25000, 50000, 75000, 100000};
        fixture.velocityAxisMaximum = 200000;
        Apply(fixture);
        auto middle = CurvePoint(plot, 2, *Get());
        mouse(WM_LBUTTONDOWN, int(middle.X), int(middle.Y));
        const int movedX=int(middle.X)+S(page,24);
        mouse(WM_MOUSEMOVE, movedX, plot.top-S(page,40));
        check(__LINE__, Get()->velocityCurve==fixture.velocityCurve && Get()->velocitySpeed==fixture.velocitySpeed &&
            st->draft && st->draft->velocitySpeed[2]>fixture.velocitySpeed[2] &&
            st->draft->velocityCurve[2]==fixture.velocityCurve[3]);
        mouse(WM_LBUTTONUP, movedX, plot.top-S(page,40));
        check(__LINE__, Get()->velocityCurve[2]==fixture.velocityCurve[3] && Get()->velocitySpeed[2]>fixture.velocitySpeed[2] &&
            Get()->velocityAxisMaximum==fixture.velocityAxisMaximum && ValidTouch(*Get()));
        for(unsigned i:{0u,1u,3u,4u})
            check(__LINE__, Get()->velocitySpeed[i]==fixture.velocitySpeed[i] && Get()->velocityCurve[i]==fixture.velocityCurve[i]);
        const auto enter = [&](RECT bounds, const wchar_t* text) {
            click(bounds);
            const auto field = FindWindowExW(page, nullptr, L"Edit", nullptr);
            if (!field) return false;
            SetWindowTextW(field, text);
            SendMessageW(field, WM_KEYDOWN, VK_RETURN, 0);
            return !IsWindow(field);
        };
        const auto filterValue = [&](const Profile& current) {
            const auto amount = Percent(current.noiseMilli);
            const auto caption = UiCompose(L"Motion filter: {0}", {amount});
            return CustomPage_SliderCaptionValueBounds(page, l.filterLabel, caption,
                caption.rfind(amount), amount.size(), false);
        };
        // A numeric editor needs visible client bounds, including at high DPI.
        CustomPageSurface_SetScrollY(page, &st->surface, std::max(0, int(l.filterLabel.top) - S(page, 40)));
        check(__LINE__, enter(filterValue(*Get()), L"2,7") && Get()->noiseMilli == 27);
        check(__LINE__, enter(filterValue(*Get()), L"5.1") && Get()->noiseMilli == 27);
        Apply(fixture);
        const auto bar = l.travel;
        const int attackX = bar.left + (bar.right - bar.left) * Get()->attackMilli / 1000;
        mouse(WM_LBUTTONDOWN, attackX, bar.top);
        mouse(WM_MOUSEMOVE, bar.left, bar.top); mouse(WM_LBUTTONUP, bar.left, bar.top);
        check(__LINE__, Get()->attackMilli==fixture.releaseMilli+fixture.noiseMilli+1 &&
            Get()->releaseMilli==fixture.releaseMilli && ValidTouch(*Get()));
        const auto noise = l.Rect(Noise);
        const auto beforeNoise = Get()->noiseMilli;
        click(noise);
        check(__LINE__, Get()->noiseMilli != beforeNoise && ValidTouch(*Get()));
        const auto beforeAftertouch = Get()->depthPressure;
        click(l.Rect(Expression));
        check(__LINE__, Get()->depthPressure != beforeAftertouch && st->surface.contentHeight == l.Height());
        const auto beforeBlockKeys = Get();
        click(l.Rect(BlockKeys));
        check(__LINE__, Get()->blockBoundKeys && SamePerformance(*Get(), *beforeBlockKeys));
        // Scrolled client input still edits the intended content-space handle.
        CustomPageSurface_SetScrollY(page, &st->surface, S(page, 90));
        auto first = CurvePoint(plot, 1, *Get());
        mouse(WM_LBUTTONDOWN, int(first.X), int(first.Y));
        mouse(WM_MOUSEMOVE, int(first.X), plot.bottom); mouse(WM_LBUTTONUP, int(first.X), plot.bottom);
        check(__LINE__, Get()->velocityCurve[1]==0 && Get()->velocitySpeed[1]==fixture.velocitySpeed[1] && ValidTouch(*Get()));
        auto firstEdge=CurvePoint(plot,0,*Get());
        mouse(WM_LBUTTONDOWN,int(firstEdge.X),int(firstEdge.Y));
        mouse(WM_MOUSEMOVE,int(firstEdge.X)+S(page,15),int(firstEdge.Y));
        mouse(WM_LBUTTONUP,int(firstEdge.X)+S(page,15),int(firstEdge.Y));
        check(__LINE__, Get()->velocitySpeed.front()>0);
        auto endEdge=CurvePoint(plot,4,*Get());
        mouse(WM_LBUTTONDOWN,int(endEdge.X),int(endEdge.Y));
        mouse(WM_MOUSEMOVE,int(endEdge.X)+S(page,18),int(endEdge.Y)+S(page,12));
        mouse(WM_LBUTTONUP,int(endEdge.X)+S(page,18),int(endEdge.Y)+S(page,12));
        check(__LINE__, Get()->velocitySpeed.back()>fixture.velocitySpeed.back() && Get()->velocityCurve.back()<1000);
        const auto curveBeforeAxis=*Get();
        const auto axisField = l.Rect(AxisField);
        const int fieldX = (axisField.left + axisField.right) / 2;
        const int fieldY = (axisField.top + axisField.bottom) / 2;
        mouse(WM_LBUTTONDOWN, fieldX, fieldY);
        check(__LINE__, st->field == AxisField && st->editor);
        if (st->editor) {
            const auto editor = st->editor;
            SendMessageW(editor, WM_LBUTTONUP, 0, 0);
            DWORD start = 0, end = 0;
            SendMessageW(editor, EM_GETSEL, reinterpret_cast<WPARAM>(&start), reinterpret_cast<LPARAM>(&end));
            check(__LINE__, start == end);
            SendMessageW(editor, EM_SETSEL, 1, 2);
            SendMessageW(editor, WM_CHAR, L'7', 0);
            wchar_t draft[12]{};
            GetWindowTextW(editor, draft, static_cast<int>(std::size(draft)));
            check(__LINE__, std::wstring(draft) == L"270" && Get()->velocityAxisMaximum == 200000);
            SendMessageW(editor, WM_KEYDOWN, VK_ESCAPE, 0);
        }
        check(__LINE__, !st->editor && Get()->velocityAxisMaximum == 200000);
        mouse(WM_LBUTTONDOWN, fieldX, fieldY);
        if (st->editor) {
            const auto editor = st->editor;
            SendMessageW(editor, WM_LBUTTONUP, 0, 0);
            SetWindowTextW(editor, L"70");
            SetFocus(page);
            SendMessageW(page, NumberFieldBlur, 0, reinterpret_cast<LPARAM>(editor));
        } else check(__LINE__, false);
        check(__LINE__, !st->editor && Get()->velocityAxisMaximum == 70000 &&
            CurveAxisMaximum(*Get()) < CurveSpeed(*Get(), 4) && SamePerformance(*Get(), curveBeforeAxis));
        mouse(WM_LBUTTONDOWN, fieldX, fieldY);
        if (st->editor) {
            SendMessageW(st->editor, WM_LBUTTONUP, 0, 0);
            SetWindowTextW(st->editor, L"360");
            SendMessageW(st->editor, WM_KEYDOWN, VK_RETURN, 0);
        } else check(__LINE__, false);
        check(__LINE__, !st->editor && Get()->velocityAxisMaximum == 360000 && SamePerformance(*Get(), curveBeforeAxis));
        Profile cropped = fixture;
        cropped.velocityAxisMaximum = 70000;
        Apply(cropped);
        const auto show = l.Rect(ShowFullCurve);
        const POINT showCenter{(show.left + show.right) / 2, (show.top + show.bottom) / 2};
        check(__LINE__, Hit(page, *st, showCenter) == ShowFullCurve);
        click(show);
        check(__LINE__, SamePerformance(*Get(), cropped) && Get()->velocityAxisMaximum == 100000 &&
            Hit(page, *st, showCenter) == None);
        CustomPageSurface_SetScrollY(page, &st->surface, 0);
        check(__LINE__, allHandlesReachable());
        check(__LINE__, Get()->port == fixture.port && Get()->keys == fixture.keys && Get()->enabled == fixture.enabled);
        check(__LINE__, Percent(50) == L"5%" && Percent(2) == L"0.2%");
        HDC dc = CreateCompatibleDC(nullptr); HBITMAP bitmap = CreateBitmap(650, 520, 1, 32, nullptr);
        const auto old = SelectObject(dc, bitmap);
        SendMessageW(page, WM_PRINTCLIENT, reinterpret_cast<WPARAM>(dc), PRF_CLIENT);
        const auto builds = st->surface.cacheRebuilds;
        st->depth = 750; st->live.touch.attacks = 1; st->live.touch.speedMilli = 10000;
        st->live.touch.quality = TouchQuality::CapturedMotion;
        SendMessageW(page, WM_PRINTCLIENT, reinterpret_cast<WPARAM>(dc), PRF_CLIENT);
        CustomPageSurface_SetScrollY(page, &st->surface, S(page, 140));
        SendMessageW(page, WM_PRINTCLIENT, reinterpret_cast<WPARAM>(dc), PRF_CLIENT);
        check(__LINE__, builds > 0 && st->surface.cacheRebuilds == builds);
        SelectObject(dc, old); DeleteObject(bitmap); DeleteDC(dc);
        CustomPageSurface_SetScrollY(page, &st->surface, 0);
        click(l.Rect(Reset));
        check(__LINE__, Get()->velocityAxisMaximum == 70000 && Get()->velocitySpeed == factory.velocitySpeed);
        check(__LINE__, allHandlesReachable());
        const auto end = CurvePoint(plot, 4, *Get());
        mouse(WM_LBUTTONDOWN, int(end.X), int(end.Y));
        mouse(WM_MOUSEMOVE, int(end.X) - S(page, 16), int(end.Y) + S(page, 14));
        mouse(WM_LBUTTONUP, int(end.X) - S(page, 16), int(end.Y) + S(page, 14));
        check(__LINE__, CurveSpeed(*Get(), 4) < 70000 && CurveLevel(*Get(), 4) < 1000 &&
            CurveAxisMaximum(*Get()) == 70000 && ValidTouch(*Get()));
        DestroyWindow(owner); Apply(*original); return failedLine == 0;
    });
}
#endif
