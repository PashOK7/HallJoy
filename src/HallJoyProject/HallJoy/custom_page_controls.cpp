#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>

#include <algorithm>
#include <cmath>
#include <commctrl.h>
#include <memory>
#include <utility>

#include "custom_page_controls.h"
#include "ui_theme.h"
#include "ui_font.h"
#include "win_util.h"
#if defined(HALLJOY_RUST_MAPPING)
#include <cstdio>
#include <vector>
#include "halljoy_page_controls.h"
#include "profile_runtime_gate.h"
#include "test_thread_desktop.h"
#endif

using namespace Gdiplus;

static int CpcScale(HWND hwnd, int px)
{
    return WinUtil_ScalePx(hwnd, px);
}

static Color CpcColor(COLORREF c, BYTE a = 255)
{
    return Color(a, GetRValue(c), GetGValue(c), GetBValue(c));
}

static void CpcAddRoundRectPath(GraphicsPath& path, const RectF& r, float rad)
{
    float d = rad * 2.0f;
    if (d <= 0.0f)
    {
        path.AddRectangle(r);
        return;
    }
    path.AddArc(r.X, r.Y, d, d, 180.0f, 90.0f);
    path.AddArc(r.X + r.Width - d, r.Y, d, d, 270.0f, 90.0f);
    path.AddArc(r.X + r.Width - d, r.Y + r.Height - d, d, d, 0.0f, 90.0f);
    path.AddArc(r.X, r.Y + r.Height - d, d, d, 90.0f, 90.0f);
    path.CloseFigure();
}

#if defined(HALLJOY_RUST_MAPPING)
static bool g_rustPageControls = true;

static_assert(sizeof(HallJoyPageControlTheme) == 20);
static_assert(sizeof(HallJoyPagePaintCommand) == 36);
static_assert(sizeof(HallJoyPagePaintPlan) == 136);

void CustomPage_EnableRustControls(bool enable) { g_rustPageControls = enable; }

static HallJoyPageControlTheme CpcTheme()
{
    return {UiTheme::Color_ControlBg(), UiTheme::Color_Border(), UiTheme::Color_Accent(),
        UiTheme::Color_Text(), UiTheme::Color_TextMuted()};
}

// Present the premultiplied Rust pixels through the existing clip and transform.
static bool CpcPaintRaster(Graphics& graphics, const HallJoyPagePaintPlan& plan)
{
    const auto bounds = halljoy_page_raster_bounds_v1(&plan);
    const int width = bounds.right - bounds.left, height = bounds.bottom - bounds.top;
    if (width <= 0 || height <= 0 || static_cast<uint64_t>(width) * height > 4194304)
        return false;
    static thread_local std::vector<uint8_t> pixels;
    pixels.resize(static_cast<size_t>(width) * height * 4);
    const auto offsetMode = graphics.GetPixelOffsetMode();
    const bool halfPixelAligned = offsetMode == PixelOffsetModeHighQuality || offsetMode == PixelOffsetModeHalf;
    if (!halljoy_page_raster_paint_v1(&plan, &bounds, pixels.data(), pixels.size(), halfPixelAligned))
        return false;
    Bitmap image(width, height, width * 4, PixelFormat32bppPARGB, pixels.data());
    if (image.GetLastStatus() != Ok) return false;
    const auto state = graphics.Save();
    graphics.SetInterpolationMode(InterpolationModeNearestNeighbor);
    graphics.SetPixelOffsetMode(PixelOffsetModeHalf);
    const auto result = graphics.DrawImage(&image, Rect(bounds.left, bounds.top, width, height),
        0, 0, width, height, UnitPixel);
    graphics.Restore(state);
    return result == Ok;
}

static void CpcPaintVectorFallback(Graphics& g, const HallJoyPagePaintPlan& plan)
{
    for (uint32_t i = 0; i < plan.count; ++i)
    {
        const auto& item = plan.commands[i];
        if (item.shape == HallJoyPageLine)
        {
            Pen pen(Color(item.stroke), item.stroke_width);
            g.DrawLine(&pen, (INT)item.x, (INT)item.y,
                (INT)(item.x + item.width), (INT)(item.y + item.height));
            continue;
        }
        const RectF bounds(item.x, item.y, item.width, item.height);
        SolidBrush brush{Color(item.fill)};
        if (item.shape == HallJoyPageEllipse)
        {
            g.FillEllipse(&brush, bounds);
            Pen pen(Color(item.stroke), item.stroke_width);
            g.DrawEllipse(&pen, bounds);
        }
        else
        {
            GraphicsPath path;
            CpcAddRoundRectPath(path, bounds, item.radius);
            g.FillPath(&brush, &path);
            if (item.stroke_width > 0.0f)
            {
                Pen pen(Color(item.stroke), item.stroke_width);
                g.DrawPath(&pen, &path);
            }
        }
    }
}

static void CpcPaintPlan(Graphics& g, const HallJoyPagePaintPlan& plan,
    HDC hdc = nullptr, const std::wstring* text = nullptr)
{
    if (!CpcPaintRaster(g, plan)) CpcPaintVectorFallback(g, plan);

    if (text && plan.caption_align != HallJoyPageCaptionNone)
    {
        const UINT align = plan.caption_align == HallJoyPageCaptionCenter ? DT_CENTER : DT_LEFT;
        CustomPage_DrawText(hdc, *text, plan.caption, plan.caption_color,
            align | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
    }
}
#endif

CustomPageTextMetrics::CustomPageTextMetrics(HWND window)
    : window_(window), dc_(GetDC(window))
{
    if (dc_)
        original_ = SelectObject(dc_, UiLocaleFont(static_cast<HFONT>(GetStockObject(SYSTEM_FONT)),
            WinUtil_GetDpiForWindowCompat(window)));
}

CustomPageTextMetrics::~CustomPageTextMetrics()
{
    if (dc_) {
        if (original_) SelectObject(dc_, original_);
        ReleaseDC(window_, dc_);
    }
}

int CustomPageTextMetrics::Width(std::wstring_view text) const
{
    RECT rect{};
    if (dc_ && !text.empty()) {
#if defined(HALLJOY_RUST_MAPPING)
        if (const auto font = g_rustPageControls ? UiRustCaptionFont(dc_) : UiCaptionFont{}) {
            const int width = halljoy_ui_caption_width_v1(text.data(), text.size(), font.em, font.weight);
            if (width >= 0) return width;
        }
#endif
        DrawTextW(dc_, text.data(), static_cast<int>(text.size()), &rect, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
    }
    return rect.right;
}

int CustomPageTextMetrics::WrappedHeight(std::wstring_view text, int width) const
{
    RECT rect{0, 0, std::max(1, width), 0};
    if (dc_ && !text.empty())
        DrawTextW(dc_, text.data(), static_cast<int>(text.size()), &rect, DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX);
    return rect.bottom;
}

CustomPageControlRow::CustomPageControlRow(int left, int right, int top, int height, int gap)
    : left_(left), right_(std::max(left, right)), x_(left), y_(top), height_(height), gap_(gap)
{}

RECT CustomPageControlRow::Place(int preferredWidth)
{
    const int width = std::clamp(preferredWidth, 0, right_ - left_);
    if (x_ != left_ && x_ + width > right_) {
        x_ = left_;
        y_ += height_ + gap_;
    }
    const RECT result{x_, y_, x_ + width, y_ + height_};
    x_ = result.right + gap_;
    return result;
}

int CustomPageControlRow::Bottom() const
{
    return y_ + height_;
}

void CustomPage_DrawText(HDC hdc, const std::wstring& text, RECT rc, COLORREF color, UINT fmt)
{
    SetBkMode(hdc, TRANSPARENT);
    SetTextColor(hdc, color);
    const auto original = static_cast<HFONT>(GetCurrentObject(hdc,OBJ_FONT));
    SelectObject(hdc, UiLocaleFont(original, static_cast<unsigned>(GetDeviceCaps(hdc,LOGPIXELSY))));
#if defined(HALLJOY_RUST_MAPPING)
    constexpr UINT supported = DT_SINGLELINE | DT_VCENTER | DT_CENTER | DT_END_ELLIPSIS | DT_NOPREFIX;
    const bool simple = (fmt & (DT_SINGLELINE | DT_VCENTER)) == (DT_SINGLELINE | DT_VCENTER)
        && !(fmt & ~supported);
    if (const auto font = g_rustPageControls && simple ? UiRustCaptionFont(hdc) : UiCaptionFont{}) {
        const uint32_t flags = ((fmt & DT_CENTER) ? HallJoyCaptionCentered : 0u)
            | ((fmt & DT_END_ELLIPSIS) ? HallJoyCaptionEllipsis : 0u);
        if (halljoy_ui_caption_draw_v1(hdc, &rc, text.data(), text.size(), font.em, font.weight, color, flags)) {
            SelectObject(hdc, original);
            return;
        }
    }
#endif
    DrawTextW(hdc, text.c_str(), -1, &rc, fmt | DT_NOPREFIX);
    SelectObject(hdc, original);
}

void CustomPage_DrawRoundRect(Graphics& g, const RECT& rc, COLORREF fill, COLORREF border, float radius, BYTE alpha)
{
#if defined(HALLJOY_RUST_MAPPING)
    if (g_rustPageControls)
    {
        HallJoyPagePaintPlan plan{};
        halljoy_page_round_box_plan_v1(&rc, fill, border, radius, alpha, &plan);
        CpcPaintPlan(g, plan);
        return;
    }
#endif
    RectF r((REAL)rc.left, (REAL)rc.top, (REAL)(rc.right - rc.left), (REAL)(rc.bottom - rc.top));
    r.Inflate(-0.5f, -0.5f);
    GraphicsPath p;
    CpcAddRoundRectPath(p, r, radius);
    SolidBrush br(CpcColor(fill, alpha));
    g.FillPath(&br, &p);
    Pen pen(CpcColor(border, alpha), 1.0f);
    g.DrawPath(&pen, &p);
}

void CustomPage_DrawButton(Graphics& g, HDC hdc, const RECT& rc, const std::wstring& text, bool hot, bool pressed, bool enabled)
{
#if defined(HALLJOY_RUST_MAPPING)
    if (g_rustPageControls)
    {
        const auto theme = CpcTheme();
        HallJoyPagePaintPlan plan{};
        halljoy_page_button_plan_v1(&rc, &theme, hot, pressed, enabled, false, &plan);
        CpcPaintPlan(g, plan, hdc, &text);
        return;
    }
#endif
    COLORREF fill = pressed ? RGB(42, 42, 44) : (hot ? RGB(40, 40, 42) : UiTheme::Color_ControlBg());
    CustomPage_DrawRoundRect(g, rc, fill, UiTheme::Color_Border(), 3.0f, enabled ? 255 : 150);
    CustomPage_DrawText(hdc, text, rc, enabled ? UiTheme::Color_Text() : UiTheme::Color_TextMuted(),
        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
}

void CustomPage_DrawChip(Graphics& g, HDC hdc, const RECT& rc, const std::wstring& text, bool enabled)
{
#if defined(HALLJOY_RUST_MAPPING)
    if (g_rustPageControls)
    {
        const auto theme = CpcTheme();
        HallJoyPagePaintPlan plan{};
        halljoy_page_button_plan_v1(&rc, &theme, false, false, enabled, true, &plan);
        CpcPaintPlan(g, plan, hdc, &text);
        return;
    }
#endif
    CustomPage_DrawRoundRect(g, rc, UiTheme::Color_ControlBg(), UiTheme::Color_Border(), 10.0f, enabled ? 255 : 150);
    CustomPage_DrawText(hdc, text, rc, enabled ? UiTheme::Color_Text() : UiTheme::Color_TextMuted(),
        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
}

void CustomPage_DrawCheckbox(Graphics& g, HDC hdc, HWND hWnd, const RECT& rc, const std::wstring& text, bool checked, bool enabled)
{
#if defined(HALLJOY_RUST_MAPPING)
    if (g_rustPageControls)
    {
        const auto theme = CpcTheme();
        HallJoyPagePaintPlan plan{};
        halljoy_page_checkbox_plan_v1(&rc, &theme, WinUtil_GetDpiForWindowCompat(hWnd), checked, enabled, &plan);
        CpcPaintPlan(g, plan, hdc, &text);
        return;
    }
#endif
    int box = std::min((int)(rc.bottom - rc.top - 6), CpcScale(hWnd, 18));
    RECT brc{ rc.left + 1, rc.top + ((rc.bottom - rc.top) - box) / 2, rc.left + 1 + box, rc.top + ((rc.bottom - rc.top) + box) / 2 };
    CustomPage_DrawRoundRect(g, brc,
        checked ? UiTheme::Color_Accent() : UiTheme::Color_ControlBg(),
        checked ? UiTheme::Color_Accent() : UiTheme::Color_Border(),
        2.0f,
        enabled ? 255 : 150);
    if (checked)
    {
        Pen check(CpcColor(RGB(255, 255, 255)), 2.0f);
        g.DrawLine(&check, (INT)(brc.left + box / 4), (INT)(brc.top + box / 2), (INT)(brc.left + box / 2 - 1), (INT)(brc.bottom - box / 4));
        g.DrawLine(&check, (INT)(brc.left + box / 2 - 1), (INT)(brc.bottom - box / 4), (INT)(brc.right - box / 5), (INT)(brc.top + box / 4));
    }
    RECT trc{ brc.right + CpcScale(hWnd, 8), rc.top, rc.right, rc.bottom };
    CustomPage_DrawText(hdc, text, trc, enabled ? UiTheme::Color_Text() : UiTheme::Color_TextMuted(),
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
}

struct CustomSliderMetrics { int trackLeft, trackRight; };

static CustomSliderMetrics LegacySliderMetrics(const RECT& rc)
{
    const int pad = std::clamp((int)(rc.bottom - rc.top) / 3, 8, 14);
    CustomSliderMetrics m{rc.left + pad, rc.right - pad};
    if (m.trackRight <= m.trackLeft)
        m.trackRight = m.trackLeft + 1;
    return m;
}

void CustomPage_DrawSlider(Graphics& g, HWND, const RECT& rc, int minV, int maxV, int value)
{
#if defined(HALLJOY_RUST_MAPPING)
    if (g_rustPageControls)
    {
        HallJoyPagePaintPlan plan{};
        halljoy_page_slider_plan_v1(&rc, UiTheme::Color_Accent(), UiTheme::Color_Border(), minV, maxV, value, &plan);
        CpcPaintPlan(g, plan);
        return;
    }
#endif
    int h = rc.bottom - rc.top;
    int trackH = std::clamp(h / 5, 6, 10);
    int cy = (rc.top + rc.bottom) / 2;
    CustomSliderMetrics m = LegacySliderMetrics(rc);
    int trackW = std::max(1, m.trackRight - m.trackLeft);
    RectF track((REAL)m.trackLeft, (REAL)(cy - trackH / 2), (REAL)trackW, (REAL)trackH);
    float t = (float)(std::clamp(value, minV, maxV) - minV) / (float)std::max(1, maxV - minV);

    GraphicsPath tp;
    CpcAddRoundRectPath(tp, track, track.Height * 0.5f);
    SolidBrush trackBr(CpcColor(RGB(55, 55, 55)));
    g.FillPath(&trackBr, &tp);
    Pen border(CpcColor(UiTheme::Color_Border()), 1.0f);
    g.DrawPath(&border, &tp);

    if (t > 0.0f)
    {
        RectF fill = track;
        fill.Width = std::max(0.0f, track.Width * t);
        GraphicsPath fp;
        CpcAddRoundRectPath(fp, fill, fill.Height * 0.5f);
        SolidBrush fillBr(CpcColor(UiTheme::Color_Accent()));
        g.FillPath(&fillBr, &fp);
    }

    float knobX = track.X + track.Width * t;
    float knobR = std::clamp((float)h * 0.22f, 7.0f, 12.0f);
    SolidBrush knobFill(CpcColor(RGB(235, 235, 235)));
    Pen knobBorder(CpcColor(RGB(15, 15, 15), 220), 1.5f);
    g.FillEllipse(&knobFill, RectF(knobX - knobR, (REAL)cy - knobR, knobR * 2.0f, knobR * 2.0f));
    g.DrawEllipse(&knobBorder, RectF(knobX - knobR, (REAL)cy - knobR, knobR * 2.0f, knobR * 2.0f));
}

int CustomPage_SliderValueFromPoint(HWND, const RECT& rc, int minV, int maxV, int x)
{
#if defined(HALLJOY_RUST_MAPPING)
    if (g_rustPageControls) return halljoy_page_slider_value_v1(&rc, minV, maxV, x);
#endif
    CustomSliderMetrics m = LegacySliderMetrics(rc);
    double t = (double)(x - m.trackLeft) / (double)std::max(1, m.trackRight - m.trackLeft);
    return minV + (int)std::lround(std::clamp(t, 0.0, 1.0) * (double)(maxV - minV));
}

#if defined(HALLJOY_RUST_MAPPING)
namespace {
constexpr UINT_PTR kSliderEditSubclass = 1;
constexpr UINT kSliderEditBlur = WM_APP + 1;
constexpr wchar_t kSliderEditProperty[] = L"HallJoy.ExactSliderEdit";

struct SliderEdit {
    HWND page;
    HWND editor;
    int previous, minimum, maximum;
    unsigned decimals;
    uint64_t profileRevision;
    std::function<void(int)> commit;
};

LRESULT CALLBACK SliderEditPageProc(HWND, UINT, WPARAM, LPARAM, UINT_PTR, DWORD_PTR);

void FinishSliderEdit(SliderEdit& state, bool accept, bool restoreFocus)
{
    const HWND page = state.page;
    const HWND editor = state.editor;
    wchar_t text[34]{};
    const int length = accept && state.profileRevision == halljoy::profile_runtime::revision.load(std::memory_order_acquire)
        && GetWindowTextLengthW(editor) <= 32 ? GetWindowTextW(editor, text, ARRAYSIZE(text)) : 0;
    int value = 0;
    const bool apply = length && halljoy_page_parse_slider_number_v1(
        reinterpret_cast<const uint16_t*>(text), length, state.decimals, state.minimum, state.maximum, &value) &&
        value != state.previous;
    auto commit = std::move(state.commit);
    DestroyWindow(editor);
    if (!IsWindow(page)) return;
    if (restoreFocus) SetFocus(page);
    if (apply) commit(value);
}

LRESULT CALLBACK SliderEditProc(HWND editor, UINT msg, WPARAM wp, LPARAM lp, UINT_PTR id, DWORD_PTR ref)
{
    auto& state = *reinterpret_cast<SliderEdit*>(ref);
    switch (msg) {
    case WM_GETDLGCODE: return DefSubclassProc(editor, msg, wp, lp) | DLGC_WANTALLKEYS;
    case WM_CHAR:
        if (wp == VK_RETURN || wp == VK_ESCAPE) return 0;
        break;
    case WM_KEYDOWN:
        if (wp == VK_RETURN || wp == VK_ESCAPE) {
            FinishSliderEdit(state, wp == VK_RETURN, true);
            return 0;
        }
        break;
    case WM_KILLFOCUS:
        PostMessageW(editor, kSliderEditBlur, 0, 0);
        break;
    case kSliderEditBlur:
        if (GetFocus() != editor) FinishSliderEdit(state, true, false);
        return 0;
    case WM_MOUSEWHEEL:
        return SendMessageW(state.page, msg, wp, lp);
    case WM_NCDESTROY:
        RemovePropW(state.page, kSliderEditProperty);
        RemoveWindowSubclass(state.page, SliderEditPageProc, kSliderEditSubclass);
        RemoveWindowSubclass(editor, SliderEditProc, id);
        delete &state;
        break;
    }
    return DefSubclassProc(editor, msg, wp, lp);
}

LRESULT CALLBACK SliderEditPageProc(HWND page, UINT msg, WPARAM wp, LPARAM lp, UINT_PTR, DWORD_PTR ref)
{
    auto& state = *reinterpret_cast<SliderEdit*>(ref);
    if (msg == WM_CTLCOLOREDIT && reinterpret_cast<HWND>(lp) == state.editor) {
        const auto dc = reinterpret_cast<HDC>(wp);
        SetTextColor(dc, UiTheme::Color_Text());
        SetBkColor(dc, UiTheme::Color_PanelBg());
        return reinterpret_cast<LRESULT>(UiTheme::Brush_PanelBg());
    }
    // A scroll, second page click or resize leaves the original field position.
    // Hiding or destroying a page discards pending input so it cannot change the next profile.
    if (msg == WM_SIZE || msg == WM_MOUSEWHEEL || msg == WM_VSCROLL ||
        msg == WM_LBUTTONDOWN || msg == WM_RBUTTONDOWN)
        FinishSliderEdit(state, true, false);
    else if ((msg == WM_SHOWWINDOW && !wp) || msg == WM_CANCELMODE || msg == WM_DESTROY)
        FinishSliderEdit(state, false, false);
    return DefSubclassProc(page, msg, wp, lp);
}
}
#endif

RECT CustomPage_SliderCaptionValueBounds(HWND page, RECT row, std::wstring_view caption,
    size_t offset, size_t length, bool wraps)
{
    if (!length || offset >= caption.size() || IsRectEmpty(&row)) return {};
    const CustomPageTextMetrics text(page);
    size_t start = 0;
    const int width = row.right - row.left;
    if (wraps && text.Width(caption) > width) {
        const int lineHeight = std::max(1, text.WrappedHeight(L"0", width));
        const auto breaks = L" \t\n";
        size_t end = caption.find_first_of(breaks, start);
        size_t lineEnd = start;
        while (end != std::wstring_view::npos) {
            if (text.Width(caption.substr(start, end - start)) > width && lineEnd > start) {
                if (offset < lineEnd) break;
                start = caption.find_first_not_of(breaks, lineEnd);
                if (start == std::wstring_view::npos) return {};
                row.top += lineHeight;
                lineEnd = start;
            }
            lineEnd = end;
            end = caption.find_first_of(breaks, end + 1);
        }
        if (end == std::wstring_view::npos && offset >= lineEnd && lineEnd > start &&
            text.Width(caption.substr(start)) > width) {
            start = caption.find_first_not_of(breaks, lineEnd);
            if (start == std::wstring_view::npos) return {};
            row.top += lineHeight;
        }
        row.bottom = std::min(row.bottom, row.top + lineHeight);
    }
    if (start > offset) return {};
    const int left = row.left + text.Width(caption.substr(start, offset - start));
    const int right = row.left + text.Width(caption.substr(start, offset - start + length));
    const RECT value{left, row.top, right, row.bottom};
    RECT visible{};
    IntersectRect(&visible, &value, &row);
    return visible;
}

void CustomPage_BeginSliderEdit(HWND page, RECT bounds, int value, int minimum, int maximum,
    unsigned decimals, std::function<void(int)> commit)
{
#if defined(HALLJOY_RUST_MAPPING)
    if (!commit || minimum > maximum || decimals > 1) return;
    if (auto* previous = static_cast<SliderEdit*>(GetPropW(page, kSliderEditProperty)))
        FinishSliderEdit(*previous, false, false);
    RECT client{};
    GetClientRect(page, &client);
    if (!IntersectRect(&bounds, &bounds, &client)) return;
    const auto minWidth = static_cast<LONG>(CpcScale(page, 52));
    if (bounds.right - bounds.left < minWidth) {
        bounds.right = std::min(client.right, bounds.left + minWidth);
        bounds.left = std::max(client.left, bounds.right - minWidth);
    }
    const auto initial = decimals == 0 ? std::to_wstring(value)
        : std::to_wstring(value / 10) + L"." + std::to_wstring(value % 10);
    const auto editor = CreateWindowExW(0, L"EDIT", initial.c_str(),
        WS_CHILD | WS_BORDER | ES_CENTER | ES_AUTOHSCROLL,
        bounds.left, bounds.top, bounds.right - bounds.left, bounds.bottom - bounds.top,
        page, nullptr, GetModuleHandleW(nullptr), nullptr);
    if (!editor) return;
    auto state = std::make_unique<SliderEdit>(SliderEdit{page, editor, value, minimum, maximum, decimals,
        halljoy::profile_runtime::revision.load(std::memory_order_acquire), std::move(commit)});
    const auto ref = reinterpret_cast<DWORD_PTR>(state.get());
    if (!SetPropW(page, kSliderEditProperty, state.get()) ||
        !SetWindowSubclass(page, SliderEditPageProc, kSliderEditSubclass, ref) ||
        !SetWindowSubclass(editor, SliderEditProc, kSliderEditSubclass, ref)) {
        RemovePropW(page, kSliderEditProperty);
        RemoveWindowSubclass(page, SliderEditPageProc, kSliderEditSubclass);
        DestroyWindow(editor);
        return;
    }
    state.release();
    const auto font = UiLocaleFont(static_cast<HFONT>(GetStockObject(SYSTEM_FONT)), WinUtil_GetDpiForWindowCompat(page));
    SendMessageW(editor, WM_SETFONT, reinterpret_cast<WPARAM>(font), FALSE);
    SendMessageW(editor, EM_SETLIMITTEXT, 33, 0);
    SetWindowPos(editor, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
    SetFocus(editor);
    SendMessageW(editor, EM_SETSEL, 0, -1);
#endif
}

#if defined(HALLJOY_RUST_MAPPING)
bool CustomPage_TestRustControls()
{
    struct GdiSession {
        ULONG_PTR token = 0;
        ~GdiSession() { if (token) GdiplusShutdown(token); }
    } gdi;
    GdiplusStartupInput input;
    if (GdiplusStartup(&gdi.token, &input, nullptr) != Ok) return false;

    return halljoy::test_desktop::RunOnPrivateDesktop(L"HallJoyPageControls", [] {
        constexpr int width = 300, height = 220;
        struct Target {
            HDC dc = CreateCompatibleDC(nullptr);
            HBITMAP image = nullptr;
            HGDIOBJ original = nullptr;
            uint32_t* pixels = nullptr;

            bool Initialize()
            {
                BITMAPINFO dib{};
                dib.bmiHeader = {sizeof(BITMAPINFOHEADER), width, -height, 1, 32, BI_RGB};
                void* bits = nullptr;
                if (!dc) return false;
                image = CreateDIBSection(dc, &dib, DIB_RGB_COLORS, &bits, nullptr, 0);
                if (!image) return false;
                original = SelectObject(dc, image);
                pixels = static_cast<uint32_t*>(bits);
                return pixels && original && original != HGDI_ERROR;
            }

            ~Target()
            {
                if (original && original != HGDI_ERROR) SelectObject(dc, original);
                if (image) DeleteObject(image);
                if (dc) DeleteDC(dc);
            }
        } baseline, migrated;
        if (!baseline.Initialize() || !migrated.Initialize()) return false;
        struct RestoreMode {
            bool previous = g_rustPageControls;
            ~RestoreMode() { g_rustPageControls = previous; }
        } restoreMode;

        const auto paint = [](Target& target, bool rust, bool clipped, bool quality, int widthDelta)
        {
            g_rustPageControls = rust;
            Graphics graphics(target.dc);
            if (graphics.Clear(Color(255, 18, 19, 20)) != Ok) return false;
            graphics.SetSmoothingMode(SmoothingModeAntiAlias);
            graphics.SetPixelOffsetMode(quality ? PixelOffsetModeHighQuality : PixelOffsetModeDefault);
            if (clipped)
            {
                graphics.TranslateTransform(3.0f, 4.0f);
                graphics.SetClip(Rect(1, 1, 270, 192));
            }
            const HDC dc = target.dc;
            const std::wstring shortCaption = L"Test";
            const std::wstring longCaption = L"Long caption for testing ellipsis";
            CustomPage_DrawRoundRect(graphics, {6, 8, 102, 39}, RGB(80, 51, 40), RGB(149, 110, 97), 6.0f, 177);
            CustomPage_DrawRoundRect(graphics, {110, 8, 202, 39}, RGB(76, 80, 46), RGB(177, 175, 129), 0.0f);
            CustomPage_DrawButton(graphics, dc, {8, 44, 71, 72}, shortCaption, false, false, true);
            CustomPage_DrawButton(graphics, dc, {81, 44, 144, 72}, shortCaption, true, false, true);
            CustomPage_DrawButton(graphics, dc, {154, 44, 217, 72}, longCaption, false, true, true);
            CustomPage_DrawButton(graphics, dc, {227, 44, 290, 72}, shortCaption, false, false, false);
            CustomPage_DrawChip(graphics, dc, {8, 80, 90, 106}, longCaption, true);
            CustomPage_DrawChip(graphics, dc, {100, 80, 180, 106}, shortCaption, false);
            CustomPage_DrawCheckbox(graphics, dc, nullptr, {8, 110, 180, 135}, shortCaption, true, true);
            CustomPage_DrawCheckbox(graphics, dc, nullptr, {8, 138, 180, 163}, longCaption, false, true);
            CustomPage_DrawCheckbox(graphics, dc, nullptr, {8, 166, 180, 191}, shortCaption, true, false);
            CustomPage_DrawSlider(graphics, nullptr, {180, 110, 280 - widthDelta, 134}, 0, 100, 0);
            CustomPage_DrawSlider(graphics, nullptr, {180, 138, 280 - widthDelta, 162}, -20, 20, -9);
            CustomPage_DrawSlider(graphics, nullptr, {180, 167, 280 - widthDelta, 191}, 0, 100, 100);
            const Status status = graphics.GetLastStatus();
            graphics.Flush(FlushIntentionSync);
            GdiFlush();
            return status == Ok && target.pixels[20 * width + 15] != target.pixels[0];
        };

        unsigned worstDelta = 0, worstEdges = 0;
        for (const bool clipped : {false, true})
            for (const bool quality : {false, true})
                for (const int widthDelta : {0, 23, 86})
                {
                    if (!paint(baseline, false, clipped, quality, widthDelta) ||
                        !paint(migrated, true, clipped, quality, widthDelta)) return false;
                    unsigned delta = 0, significant = 0;
                    for (int i = 0; i < width * height; ++i)
                    {
                        const auto a = baseline.pixels[i], b = migrated.pixels[i];
                        unsigned maxChannel = 0;
                        for (const int shift : {0, 8, 16})
                        {
                            const auto d = static_cast<unsigned>(std::abs(int((a >> shift) & 255) - int((b >> shift) & 255)));
                            delta += d;
                            maxChannel = std::max(maxChannel, d);
                        }
                        significant += maxChannel > 16;
                    }
                    worstDelta = std::max(worstDelta, delta);
                    worstEdges = std::max(worstEdges, significant);
                    // Rounded edges are scanned by a different rasterizer. Limit
                    // both the total error and the extent of visible edge changes.
                    if (delta > width * height * 4 || significant > width * height / 40)
                    {
                        std::printf("PAGE_CONTROLS_PIXELS=FAIL clip=%d quality=%d width_delta=%d mae=%.3f edges=%u\n",
                            clipped, quality, widthDelta, double(delta) / (3.0 * width * height), significant);
                        return false;
                    }
                }

        struct Range { int min, max; };
        for (const Range range : {Range{0, 0}, Range{0, 100}, Range{-18, 35}, Range{1, 1000}})
            for (const int sliderWidth : {12, 27, 86, 204})
                for (const int sliderHeight : {14, 33, 54})
                {
                    const RECT bounds{-18, -5, -18 + sliderWidth, -5 + sliderHeight};
                    for (int x = bounds.left - 10; x <= bounds.right + 10; ++x)
                    {
                        g_rustPageControls = false;
                        const int legacy = CustomPage_SliderValueFromPoint(nullptr, bounds, range.min, range.max, x);
                        g_rustPageControls = true;
                        if (legacy != CustomPage_SliderValueFromPoint(nullptr, bounds, range.min, range.max, x))
                        {
                            std::printf("PAGE_CONTROLS_POINTER=FAIL x=%d width=%d min=%d max=%d\n",
                                x, sliderWidth, range.min, range.max);
                            return false;
                        }
                    }
                }
        // Check the production Rust caption entry with the installed face.
        const HFONT scalable = CreateFontW(-14, 0, 0, 0, FW_NORMAL, FALSE, FALSE, FALSE,
            DEFAULT_CHARSET, OUT_TT_PRECIS, CLIP_DEFAULT_PRECIS, DEFAULT_QUALITY,
            DEFAULT_PITCH | FF_DONTCARE, L"Segoe UI");
        if (!scalable) return false;
        const auto previousFont = SelectObject(migrated.dc, scalable);
        const auto caption = UiRustCaptionFont(migrated.dc);
        SelectObject(migrated.dc, previousFont);
        DeleteObject(scalable);
        if (caption) {
            constexpr wchar_t label[] = L"Configuration and diagnostics";
            const int measured = halljoy_ui_caption_width_v1(label, ARRAYSIZE(label) - 1,
                caption.em, caption.weight);
            const int complex = halljoy_ui_caption_width_v1(L"A\u0301", 2, caption.em, caption.weight);
            if (measured <= 80 || complex != -1) return false;
            // Tall narrow bounds can fit the ellipsis but not the full label.
            RECT area{15, 20, 72, 48};
            PatBlt(migrated.dc, 0, 0, width, height, BLACKNESS);
            if (!halljoy_ui_caption_draw_v1(migrated.dc, &area, label, ARRAYSIZE(label) - 1,
                caption.em, caption.weight, RGB(80, 160, 255), HallJoyCaptionCentered | HallJoyCaptionEllipsis) ||
                !GdiFlush()) return false;
            int inkPixels = 0;
            for (int y = 0; y < height; ++y) for (int x = 0; x < width; ++x) {
                if ((migrated.pixels[y * width + x] & 0x00ffffff) == 0) continue;
                if (x < area.left || x >= area.right || y < area.top || y >= area.bottom) return false;
                ++inkPixels;
            }
            if (inkPixels <= 20) return false;
            std::printf("UI_CAPTION_MASK=PASS measured=%d narrow_ink_pixels=%d\n", measured, inkPixels);
        }
        std::printf("PAGE_CONTROLS_PIXELS=PASS scenes=12 worst_mae=%.3f edges=%u\n",
            double(worstDelta) / (3.0 * width * height), worstEdges);
        return true;
    });
}
#endif
