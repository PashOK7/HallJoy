#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>

#include <algorithm>
#include <cmath>

#include "custom_page_controls.h"
#include "ui_theme.h"
#include "ui_font.h"
#include "win_util.h"
#if defined(HALLJOY_RUST_MAPPING)
#include <cstdio>
#include <cstring>
#include "halljoy_page_controls.h"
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

// Submit the Rust plan to the page's existing drawing context. In particular,
// keep its clip, transform and antialiasing settings for both cached and live paint.
static void CpcPaintPlan(Graphics& g, const HallJoyPagePaintPlan& plan,
    HDC hdc = nullptr, const std::wstring* text = nullptr)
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

    if (text && plan.caption_align != HallJoyPageCaptionNone)
    {
        const UINT align = plan.caption_align == HallJoyPageCaptionCenter ? DT_CENTER : DT_LEFT;
        CustomPage_DrawText(hdc, *text, plan.caption, plan.caption_color,
            align | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
    }
}
#endif

void CustomPage_DrawText(HDC hdc, const std::wstring& text, RECT rc, COLORREF color, UINT fmt)
{
    SetBkMode(hdc, TRANSPARENT);
    SetTextColor(hdc, color);
    const auto original = static_cast<HFONT>(GetCurrentObject(hdc,OBJ_FONT));
    SelectObject(hdc, UiLocaleFont(original, static_cast<unsigned>(GetDeviceCaps(hdc,LOGPIXELSY))));
    DrawTextW(hdc, text.c_str(), -1, &rc, fmt);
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

        for (const bool clipped : {false, true})
            for (const bool quality : {false, true})
                for (const int widthDelta : {0, 23, 86})
                {
                    if (!paint(baseline, false, clipped, quality, widthDelta) ||
                        !paint(migrated, true, clipped, quality, widthDelta) ||
                        std::memcmp(baseline.pixels, migrated.pixels, width * height * sizeof(uint32_t)) != 0)
                    {
                        std::printf("PAGE_CONTROLS_PIXELS=FAIL clip=%d quality=%d width_delta=%d\n",
                            clipped, quality, widthDelta);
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
        std::printf("PAGE_CONTROLS_PIXELS=PASS scenes=12\n");
        return true;
    });
}
#endif
