#include "ui_language.h"
#include "ui_font.h"
// premium_combo_paint.cpp
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>

#include <algorithm>
#include <cmath>
#include <vector>
#include <string>

#include <objidl.h>
#include <gdiplus.h>
#pragma comment(lib, "gdiplus.lib")

#include "premium_combo_internal.h"
#include "ui_theme.h"
#if defined(HALLJOY_RUST_MAPPING)
#include <array>
#include <cstdio>
#include <cstring>
#include "test_thread_desktop.h"
#endif

using namespace PremiumComboInternal;
using namespace Gdiplus;

static float EaseInOutCubic01(float t)
{
    t = Clamp01(t);
    if (t < 0.5f)
        return 4.0f * t * t * t;

    float u = -2.0f * t + 2.0f;
    return 1.0f - (u * u * u) * 0.5f;
}

// Returns display text for a given selection index.
// sel >=0 => items[sel]
// sel <0  => placeholderText (may be empty)
static std::wstring GetDisplayTextForSel(State* st, int sel, bool& outIsPlaceholder)
{
    outIsPlaceholder = false;
    if (!st) return L"";

    if (sel >= 0 && sel < (int)st->items.size())
        return st->uiItems[sel] ? UiText(st->items[sel].c_str()) : st->items[sel];

    if (sel < 0 && !st->placeholderText.empty())
    {
        outIsPlaceholder = true;
        return UiText(st->placeholderText.c_str());
    }

    return L"";
}

static LOGFONTW ComboAnimationFont(HFONT source)
{
    LOGFONTW font{};
    GetObjectW(source, sizeof(font), &font);
    // GDI+ cannot animate the bitmap System face. Match its size and weight
    // with an installed scalable face for the duration of the animation.
    if (source == GetStockObject(SYSTEM_FONT)) {
        wcscpy_s(font.lfFaceName, L"Segoe UI");
        font.lfOutPrecision = OUT_TT_PRECIS;
    }
    return font;
}

static void DrawTextGpEllipsis(Graphics& g, const Font& font,
    const std::wstring& text, const RectF& r, const Color& c)
{
    if (text.empty()) return;

    g.SetTextRenderingHint(TextRenderingHintAntiAliasGridFit);

    StringFormat fmt;
    fmt.SetAlignment(StringAlignmentNear);
    fmt.SetLineAlignment(StringAlignmentCenter);
    fmt.SetTrimming(StringTrimmingEllipsisCharacter);
    fmt.SetFormatFlags(StringFormatFlagsNoWrap);

    SolidBrush br(c);
    g.DrawString(text.c_str(), -1, &font, r, &fmt, &br);
}

// -----------------------------------------------------------------------------
// Helpers
// -----------------------------------------------------------------------------
static COLORREF LerpColor(COLORREF a, COLORREF b, float t)
{
    t = Clamp01(t);

    int ar = (int)GetRValue(a), ag = (int)GetGValue(a), ab = (int)GetBValue(a);
    int br = (int)GetRValue(b), bg = (int)GetGValue(b), bb = (int)GetBValue(b);

    int rr = (int)std::lroundf((float)ar + ((float)br - (float)ar) * t);
    int rg = (int)std::lroundf((float)ag + ((float)bg - (float)ag) * t);
    int rb = (int)std::lroundf((float)ab + ((float)bb - (float)ab) * t);

    rr = std::clamp(rr, 0, 255);
    rg = std::clamp(rg, 0, 255);
    rb = std::clamp(rb, 0, 255);

    return RGB(rr, rg, rb);
}

// Rounded rect with chamfer on top-right corner
static void AddRoundRectExceptTR_Chamfer(GraphicsPath& p, const RectF& r, float rad, float chamfer)
{
    float w = r.Width;
    float h = r.Height;

    rad = std::clamp(rad, 0.0f, std::min(w, h) * 0.5f);
    chamfer = std::clamp(chamfer, 0.0f, std::min(w, h) * 0.6f);

    float left = r.X;
    float top = r.Y;
    float right = r.GetRight();
    float bottom = r.GetBottom();
    float d = rad * 2.0f;

    p.StartFigure();

    p.AddLine(PointF(left + rad, top), PointF(right - chamfer, top));
    p.AddLine(PointF(right - chamfer, top), PointF(right, top + chamfer));
    p.AddLine(PointF(right, top + chamfer), PointF(right, bottom - rad));

    if (rad > 0.0f)
        p.AddArc(right - d, bottom - d, d, d, 0.0f, 90.0f);

    p.AddLine(PointF(right - rad, bottom), PointF(left + rad, bottom));

    if (rad > 0.0f)
        p.AddArc(left, bottom - d, d, d, 90.0f, 90.0f);

    p.AddLine(PointF(left, bottom - rad), PointF(left, top + rad));

    if (rad > 0.0f)
        p.AddArc(left, top, d, d, 180.0f, 90.0f);

    p.CloseFigure();
}

static Color GpFromColorRef(COLORREF c, BYTE a = 255)
{
    return Color(a, GetRValue(c), GetGValue(c), GetBValue(c));
}

// -----------------------------------------------------------------------------
// Premium Floppy icon config (Save)
// -----------------------------------------------------------------------------
namespace FloppyCfg
{
    static constexpr float kPaddingRatio = 0.00f;

    static constexpr float kCornerRadiusRatio = 0.12f;
    static constexpr float kChamferSizeRatio = 0.28f;
    static constexpr float kStrokeWidthRatio = 0.08f;

    static constexpr float kTopBarHeightRatio = 0.4f;
    static constexpr float kTopBarMarginLeft = 0.15f;
    static constexpr float kTopBarMarginRight = 0.31f;

    static constexpr float kBottomBarHeightRatio = 0.25f;
    static constexpr float kBottomBarMarginLeft = 0.15f;
    static constexpr float kBottomBarMarginRight = 0.15f;

    static constexpr COLORREF kColorBody = RGB(50, 50, 55);
    static constexpr COLORREF kColorAccent = RGB(255, 140, 0);
    static constexpr COLORREF kColorBorder = RGB(160, 160, 170);

    static constexpr BYTE kBodyAlpha = 255;
    static constexpr BYTE kAccentAlpha = 230;
}

// -----------------------------------------------------------------------------
// Icons
// -----------------------------------------------------------------------------
static void DrawIconSave(HDC hdc, const RECT& rr, COLORREF color)
{
#if defined(HALLJOY_RUST_MAPPING)
    if (RustPopupEnabled() && halljoy_combo_icon_draw_v1(hdc, &rr, HallJoyComboIcon::Save, color)) return;
#endif
    int w = rr.right - rr.left;
    int h = rr.bottom - rr.top;
    if (w < 6 || h < 6) return;

    int sI = std::min(w, h);
    float s = (float)sI;
    float x0 = (float)rr.left + (float)(w - sI) * 0.5f;
    float y0 = (float)rr.top + (float)(h - sI) * 0.5f;

    Graphics g(hdc);
    g.SetSmoothingMode(SmoothingModeHighQuality);
    g.SetPixelOffsetMode(PixelOffsetModeHighQuality);
    g.SetCompositingQuality(CompositingQualityHighQuality);

    float pad = s * FloppyCfg::kPaddingRatio;
    RectF bodyRect(x0 + pad, y0 + pad, s - 2 * pad, s - 2 * pad);

    float radius = bodyRect.Width * FloppyCfg::kCornerRadiusRatio;
    float chamfer = bodyRect.Width * FloppyCfg::kChamferSizeRatio;
    float strokeW = std::max(1.0f, bodyRect.Width * FloppyCfg::kStrokeWidthRatio);

    RectF pathRect = bodyRect;
    pathRect.Inflate(-strokeW * 0.5f, -strokeW * 0.5f);

    GraphicsPath pathBody;
    AddRoundRectExceptTR_Chamfer(pathBody, pathRect, radius, chamfer);

    Color cBody = GpFromColorRef(FloppyCfg::kColorBody, FloppyCfg::kBodyAlpha);
    Color cAccent = GpFromColorRef(FloppyCfg::kColorAccent, FloppyCfg::kAccentAlpha);
    Color cBorder = GpFromColorRef(FloppyCfg::kColorBorder);

    SolidBrush brBody(cBody);
    g.FillPath(&brBody, &pathBody);

    Region rgn(&pathBody);
    g.SetClip(&rgn);

    {
        SolidBrush brAccent(cAccent);

        float topH = bodyRect.Height * FloppyCfg::kTopBarHeightRatio;
        float topPadL = bodyRect.Width * FloppyCfg::kTopBarMarginLeft;
        float topPadR = bodyRect.Width * FloppyCfg::kTopBarMarginRight;

        RectF rectTop(
            bodyRect.X + topPadL,
            bodyRect.Y,
            bodyRect.Width - (topPadL + topPadR),
            topH
        );
        g.FillRectangle(&brAccent, rectTop);

        float botH = bodyRect.Height * FloppyCfg::kBottomBarHeightRatio;
        float botPadL = bodyRect.Width * FloppyCfg::kBottomBarMarginLeft;
        float botPadR = bodyRect.Width * FloppyCfg::kBottomBarMarginRight;

        RectF rectBot(
            bodyRect.X + botPadL,
            bodyRect.GetBottom() - botH,
            bodyRect.Width - (botPadL + botPadR),
            botH
        );
        g.FillRectangle(&brAccent, rectBot);
    }

    g.ResetClip();

    Pen penBorder(cBorder, strokeW);
    penBorder.SetLineJoin(LineJoinRound);
    g.DrawPath(&penBorder, &pathBody);
}

// Revert ("undo") icon: counter-clockwise arc ending in an arrowhead.
static void DrawIconRevert(HDC hdc, const RECT& rr, COLORREF color)
{
#if defined(HALLJOY_RUST_MAPPING)
    if (RustPopupEnabled() && halljoy_combo_icon_draw_v1(hdc, &rr, HallJoyComboIcon::Revert, color)) return;
#endif
    const int w = rr.right - rr.left, h = rr.bottom - rr.top;
    if (w < 6 || h < 6) return;
    const float s = (float)std::min(w, h);
    const float cx = rr.left + w * 0.5f, cy = rr.top + h * 0.5f + s * 0.06f;
    const float r = s * 0.34f;

    Graphics g(hdc);
    g.SetSmoothingMode(SmoothingModeHighQuality);
    g.SetPixelOffsetMode(PixelOffsetModeHighQuality);
    const Color c = GpFromColorRef(color);
    Pen pen(c, std::max(1.2f, s * 0.13f));
    pen.SetStartCap(LineCapRound);
    pen.SetEndCap(LineCapFlat);
    constexpr float kStart = 30.0f, kSweep = -250.0f; // through the top, ends upper-left
    g.DrawArc(&pen, cx - r, cy - r, r * 2.0f, r * 2.0f, kStart, kSweep);

    const float end = (kStart + kSweep) * 3.14159265f / 180.0f;
    const float ex = cx + r * std::cos(end), ey = cy + r * std::sin(end);
    const float tx = std::sin(end), ty = -std::cos(end); // counter-clockwise tangent
    const float nx = std::cos(end), ny = std::sin(end);
    const float head = s * 0.30f;
    PointF tri[3] = {
        PointF(ex + tx * head * 0.8f, ey + ty * head * 0.8f),
        PointF(ex - tx * head * 0.2f + nx * head * 0.6f, ey - ty * head * 0.2f + ny * head * 0.6f),
        PointF(ex - tx * head * 0.2f - nx * head * 0.6f, ey - ty * head * 0.2f - ny * head * 0.6f),
    };
    SolidBrush brush(c);
    g.FillPolygon(&brush, tri, 3);
}

static void DrawRoundBorder(HDC hdc, const RECT& rc, int radiusPx, COLORREF color, int penW)
{
    HPEN pen = CreatePen(PS_SOLID, std::max(1, penW), color);
    HGDIOBJ oldPen = SelectObject(hdc, pen);
    HGDIOBJ oldBrush = SelectObject(hdc, GetStockObject(HOLLOW_BRUSH));

    RoundRect(hdc, rc.left, rc.top, rc.right, rc.bottom, radiusPx, radiusPx);

    SelectObject(hdc, oldBrush);
    SelectObject(hdc, oldPen);
    DeleteObject(pen);
}

static void DrawChevronRotated(HDC hdc, int cx, int cy, int sizePx, float t01, COLORREF color)
{
    t01 = Clamp01(t01);
    float ang = t01 * 3.14159265f;

    float cs = cosf(ang);
    float sn = sinf(ang);

    float x0 = (float)(-sizePx);
    float y0 = (float)(-sizePx) * 0.5f;
    float x1 = 0.0f;
    float y1 = (float)(+sizePx) * 0.5f;
    float x2 = (float)(+sizePx);
    float y2 = (float)(-sizePx) * 0.5f;

    auto rot = [&](float x, float y, POINT& out)
        {
            float rx = x * cs - y * sn;
            float ry = x * sn + y * cs;
            out.x = cx + (int)std::lroundf(rx);
            out.y = cy + (int)std::lroundf(ry);
        };

    POINT p0{}, p1{}, p2{};
    rot(x0, y0, p0);
    rot(x1, y1, p1);
    rot(x2, y2, p2);

    HPEN pen = CreatePen(PS_SOLID, 2, color);
    HGDIOBJ oldPen = SelectObject(hdc, pen);

    MoveToEx(hdc, p0.x, p0.y, nullptr);
    LineTo(hdc, p1.x, p1.y);
    LineTo(hdc, p2.x, p2.y);

    SelectObject(hdc, oldPen);
    DeleteObject(pen);
}

static void DrawIconDelete(HDC hdc, const RECT& r, COLORREF color)
{
#if defined(HALLJOY_RUST_MAPPING)
    if (RustPopupEnabled() && halljoy_combo_icon_draw_v1(hdc, &r, HallJoyComboIcon::Delete, color)) return;
#endif
    int w = r.right - r.left;
    int h = r.bottom - r.top;
    int cx = (r.left + r.right) / 2;
    int cy = (r.top + r.bottom) / 2;

    int s = std::min(w, h) / 2;

    HPEN pen = CreatePen(PS_SOLID, 2, color);
    HGDIOBJ oldPen = SelectObject(hdc, pen);

    MoveToEx(hdc, cx - s, cy - s, nullptr);
    LineTo(hdc, cx + s + 1, cy + s + 1);

    MoveToEx(hdc, cx + s, cy - s, nullptr);
    LineTo(hdc, cx - s - 1, cy + s + 1);

    SelectObject(hdc, oldPen);
    DeleteObject(pen);
}

static void DrawIconRename(HDC hdc, const RECT& r, COLORREF color)
{
#if defined(HALLJOY_RUST_MAPPING)
    if (RustPopupEnabled() && halljoy_combo_icon_draw_v1(hdc, &r, HallJoyComboIcon::Rename, color)) return;
#endif
    int w = r.right - r.left;
    int h = r.bottom - r.top;
    if (w < 6 || h < 6) return;

    int cx = (r.left + r.right) / 2;
    int cy = (r.top + r.bottom) / 2;

    int s = std::min(w, h);
    int len = std::max(6, (int)std::lround(s * 0.65));
    int off = std::max(2, (int)std::lround(s * 0.18));

    POINT a{ cx - len / 2, cy + len / 2 - off };
    POINT b{ cx + len / 2, cy - len / 2 - off };

    HPEN pen = CreatePen(PS_SOLID, 2, color);
    HGDIOBJ oldPen = SelectObject(hdc, pen);

    MoveToEx(hdc, a.x, a.y, nullptr);
    LineTo(hdc, b.x, b.y);

    POINT t1{ b.x - std::max(2, s / 8), b.y + std::max(2, s / 10) };
    POINT t2{ b.x + std::max(2, s / 10), b.y + std::max(2, s / 8) };
    MoveToEx(hdc, t1.x, t1.y, nullptr);
    LineTo(hdc, b.x, b.y);
    LineTo(hdc, t2.x, t2.y);

    int uy = r.bottom - std::max(2, s / 6);
    MoveToEx(hdc, r.left + 3, uy, nullptr);
    LineTo(hdc, r.right - 3, uy);

    SelectObject(hdc, oldPen);
    DeleteObject(pen);
}

// -----------------------------------------------------------------------------
// Double-buffer helper
// -----------------------------------------------------------------------------
struct PcBuf
{
    HDC memDC = nullptr;
    HBITMAP bmp = nullptr;
    HGDIOBJ oldBmp = nullptr;
    int w = 0;
    int h = 0;

    bool Begin(HDC outDC, int ww, int hh)
    {
        w = ww; h = hh;
        memDC = CreateCompatibleDC(outDC);
        if (!memDC) return false;

        bmp = CreateCompatibleBitmap(outDC, w, h);
        if (!bmp)
        {
            DeleteDC(memDC);
            memDC = nullptr;
            return false;
        }

        oldBmp = SelectObject(memDC, bmp);
        return true;
    }

    void End(HDC outDC, int dstX, int dstY)
    {
        if (!memDC || !bmp) return;
        BitBlt(outDC, dstX, dstY, w, h, memDC, 0, 0, SRCCOPY);
        SelectObject(memDC, oldBmp);
        DeleteObject(bmp);
        DeleteDC(memDC);
        memDC = nullptr;
        bmp = nullptr;
        oldBmp = nullptr;
        w = h = 0;
    }
};

static SelectionFrame SampleSelection(const State* st, DWORD now)
{
#if defined(HALLJOY_RUST_MAPPING)
    if (RustPopupEnabled())
    {
        SelectionFrame frame{};
        halljoy_combo_selection_frame_v1(st->selAnimStartTick, now, st->selAnimDurationMs,
            st->selAnimDistPx, st->selAnimDir, &frame);
        return frame;
    }
#endif
    const float t = Clamp01((float)(now - st->selAnimStartTick) / std::max<DWORD>(1, st->selAnimDurationMs));
    const float eased = EaseInOutCubic01(t);
    const float distance = st->selAnimDistPx > 0.0f ? st->selAnimDistPx : 22.0f;
    const float direction = st->selAnimDir >= 0 ? 1.0f : -1.0f;
    return {-direction * distance * eased, direction * distance * (1.0f - eased),
        (uint32_t)std::lroundf((1.0f - eased) * 255.0f), (uint32_t)std::lroundf(eased * 255.0f),
        t >= 1.0f - 1e-4f};
}

// Native and retained faces use the same geometry and renderer. The retained
// view supplies a stable presentation without temporarily changing live state.
static void PaintCombo_Impl(HWND hwndCombo, State* st, HDC hdc, const RECT* targetRect = nullptr,
    bool retainedHovered = false, PremiumCombo::ExtraIconKind retainedHot = PremiumCombo::ExtraIconKind::None)
{
    RECT rc{};
    if (targetRect)
        rc = *targetRect;
    else
        GetClientRect(hwndCombo, &rc);

    int w = rc.right - rc.left;
    int h = rc.bottom - rc.top;
    if (w <= 1 || h <= 1) return;

    using Icon = PremiumCombo::ExtraIconKind;
    const bool retained = targetRect != nullptr;
    const bool enabled = !st || st->enabled;
    const bool hovered = retained ? retainedHovered : st && st->hovered;
    const bool arrowHot = !retained && st && st->arrowHot;
    const bool saveHot = retained ? retainedHot == Icon::Save : st && st->extraIconHot;
    const bool revertHot = retained ? retainedHot == Icon::Revert : st && st->revertIconHot;
    const auto icons = !st ? Icon::None : retained ? st->extraIcon : st->extraIconDraw;
    const float iconProgress = !st ? 0.0f : retained ? 1.0f : st->extraIconT;
    const float accentT = !retained && st ? Clamp01(st->arrowT) : 0.0f;
    const UINT dpi = WinUtil_GetDpiForWindowCompat(hwndCombo);
    const auto faceGeometry = GetFaceGeometry(rc, dpi, icons, iconProgress);

    const RECT& rcArrow = faceGeometry.arrow;
    RECT rcText = faceGeometry.text;
    bool sharedFace = false;
#if defined(HALLJOY_RUST_MAPPING)
    if (RustPopupEnabled())
    {
        const uint32_t colors[] = { UiTheme::Color_PanelBg(), UiTheme::Color_ControlBg(),
            UiTheme::Color_Border(), UiTheme::Color_Accent(), UiTheme::Color_TextMuted() };
        sharedFace = halljoy_combo_face_draw_v1(hdc, &rc, dpi, colors, hovered, arrowHot && enabled, accentT);
    }
#endif
    if (!sharedFace)
    {
        // Paint the outside corners with the parent surface, then fill only the
        // rounded face. The arrow's hover fill uses the same outer clipping region.
        FillRect(hdc, &rc, UiTheme::Brush_PanelBg());
        const int radius = faceGeometry.radius;
        HRGN face = CreateRoundRectRgn(rc.left,rc.top,rc.right+1,rc.bottom+1,radius,radius);
        const int savedClip = SaveDC(hdc);
        ExtSelectClipRgn(hdc,face,RGN_AND);
        FillRect(hdc, &rc, UiTheme::Brush_ControlBg());

        if (arrowHot && enabled)
        {
            HBRUSH br = CreateSolidBrush(Brighten(UiTheme::Color_ControlBg(), 10));
            FillRect(hdc, &faceGeometry.arrow_inner, br);
            DeleteObject(br);
        }

        COLORREF baseBorder = UiTheme::Color_Border();
        if (hovered)
            baseBorder = Brighten(baseBorder, 18);

        COLORREF borderC = LerpColor(baseBorder, UiTheme::Color_Accent(), accentT);

        RestoreDC(hdc,savedClip);
        DeleteObject(face);
        DrawRoundBorder(hdc, rc, radius, borderC, 1);

        {
            HPEN p2 = CreatePen(PS_SOLID, 1, UiTheme::Color_Border());
            HGDIOBJ op = SelectObject(hdc, p2);
            MoveToEx(hdc, rcArrow.left, rc.top + 2, nullptr);
            LineTo(hdc, rcArrow.left, rc.bottom - 2);
            SelectObject(hdc, op);
            DeleteObject(p2);
        }
    }

    if ((icons == Icon::Save || icons == Icon::SaveAndRevert) && !IsRectEmpty(&faceGeometry.save))
        DrawIconSave(hdc, faceGeometry.save_draw, saveHot ? UiTheme::Color_Accent() : UiTheme::Color_TextMuted());
    if (!IsRectEmpty(&faceGeometry.revert))
        DrawIconRevert(hdc, faceGeometry.revert_draw, revertHot ? UiTheme::Color_Accent() : UiTheme::Color_TextMuted());

    // ---------------- TEXT (static or animated scroll) ----------------
    HFONT hFont = UiLocaleFont(GetFont(st), dpi);

    // Determine current displayed text (for non-animated path)
    bool curIsPlaceholder = false;
    std::wstring curText = GetDisplayTextForSel(st, st ? st->curSel : -1, curIsPlaceholder);

    auto textColorFor = [&](bool isPlaceholder) -> COLORREF
        {
            if (!enabled) return UiTheme::Color_TextMuted();
            if (isPlaceholder) return UiTheme::Color_TextMuted();
            return UiTheme::Color_Text();
        };

    const auto drawCaption = [&](RECT bounds, const wchar_t* label, int size, COLORREF ink) {
#if defined(HALLJOY_RUST_MAPPING)
        if (const auto font = RustPopupEnabled() ? UiRustCaptionFont(hdc) : UiCaptionFont{};
            font && halljoy_ui_caption_draw_v1(hdc, &bounds, label, size,
                font.em, font.weight, ink, HallJoyCaptionEllipsis)) return;
#endif
        DrawTextW(hdc, label, size, &bounds, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);
    };

    // Animate only in closed state
    if (!retained && st && st->selAnimRunning && !st->dropped)
    {
        const auto frame = SampleSelection(st, static_cast<DWORD>(halljoy::display_pacer::AnimationMilliseconds()));
        if (frame.finished)
        {
            st->selAnimRunning = false;

            COLORREF tc = textColorFor(curIsPlaceholder);
            SetBkMode(hdc, TRANSPARENT);
            HFONT oldFont = (HFONT)SelectObject(hdc, hFont);
            SetTextColor(hdc, tc);

            drawCaption(rcText, curText.c_str(), static_cast<int>(curText.size()), tc);

            SelectObject(hdc, oldFont);
        }
        else
        {
            // Old/New texts
            bool oldIsPlaceholder = false;
            bool newIsPlaceholder = false;

            std::wstring oldText = GetDisplayTextForSel(st, st->selAnimFromSel, oldIsPlaceholder);
            std::wstring newText = GetDisplayTextForSel(st, st->selAnimToSel, newIsPlaceholder);

            // Colors (placeholder uses muted)
            COLORREF oldCRef = textColorFor(oldIsPlaceholder);
            COLORREF newCRef = textColorFor(newIsPlaceholder);

            Graphics g(hdc);
            g.SetSmoothingMode(SmoothingModeHighQuality);
            g.SetPixelOffsetMode(PixelOffsetModeHighQuality);
            g.SetCompositingQuality(CompositingQualityHighQuality);

            // Clip strictly to text area so it doesn't overlap icons/arrow
            RectF clip((REAL)rcText.left, (REAL)rcText.top,
                (REAL)(rcText.right - rcText.left),
                (REAL)(rcText.bottom - rcText.top));

            GraphicsState stSave = g.Save();
            g.SetClip(clip);

            RectF rOld = clip; rOld.Y += frame.old_y;
            RectF rNew = clip; rNew.Y += frame.new_y;

            Color oldCol((BYTE)frame.old_alpha, GetRValue(oldCRef), GetGValue(oldCRef), GetBValue(oldCRef));
            Color newCol((BYTE)frame.new_alpha, GetRValue(newCRef), GetGValue(newCRef), GetBValue(newCRef));

            const auto description = ComboAnimationFont(hFont);
            const Font font(hdc, &description);
            DrawTextGpEllipsis(g, font, oldText, rOld, oldCol);
            DrawTextGpEllipsis(g, font, newText, rNew, newCol);

            g.Restore(stSave);
        }
    }
    else
    {
        // Static (no scroll animation)
        COLORREF tc = textColorFor(curIsPlaceholder);

        HFONT oldFont = (HFONT)SelectObject(hdc, hFont);
        SetBkMode(hdc, TRANSPARENT);
        SetTextColor(hdc, tc);

        drawCaption(rcText, curText.c_str(), static_cast<int>(curText.size()), tc);

        SelectObject(hdc, oldFont);
    }

    if (!sharedFace)
    {
        int cx = (rcArrow.left + rcArrow.right) / 2;
        int cy = (rcArrow.top + rcArrow.bottom) / 2;
        COLORREF chev = UiTheme::Color_TextMuted();
        if (arrowHot && enabled) chev = Brighten(chev, 25);
        DrawChevronRotated(hdc, cx, cy, faceGeometry.chevron, accentT, chev);
    }
}

// ============================================================================
// Paint dropdown popup list (impl)
// ============================================================================
static void PaintPopup_Impl(HWND hwndPopup, State* st, HDC hdc)
{
    RECT rc{};
    GetClientRect(hwndPopup, &rc);

    int w = rc.right - rc.left;
    int h = rc.bottom - rc.top;
    if (w <= 1 || h <= 1) return;

    FillRect(hdc, &rc, UiTheme::Brush_ControlBg());

    {
        HPEN pen = CreatePen(PS_SOLID, 1, UiTheme::Color_Border());
        HGDIOBJ oldPen = SelectObject(hdc, pen);
        HGDIOBJ oldBrush = SelectObject(hdc, GetStockObject(HOLLOW_BRUSH));
        Rectangle(hdc, rc.left, rc.top, rc.right, rc.bottom);
        SelectObject(hdc, oldBrush);
        SelectObject(hdc, oldPen);
        DeleteObject(pen);
    }

    if (!st) return;

    int ih = GetItemHeightPx(st->hwnd, st);
    int rows = GetVisibleRows(st);
    int n = (int)st->items.size();

    ClampScroll(st);
#if defined(HALLJOY_RUST_MAPPING)
    const bool rustPopup = RustPopupEnabled();
    const auto popup = rustPopup ? BuildRustPopup(st, rc) : HallJoyComboPopup{};
#endif

    HFONT oldFont = (HFONT)SelectObject(hdc, UiLocaleFont(GetFont(st), WinUtil_GetDpiForWindowCompat(hwndPopup)));
    SetBkMode(hdc, TRANSPARENT);
#if defined(HALLJOY_RUST_MAPPING)
    const auto captionFont = rustPopup ? UiRustCaptionFont(hdc) : UiCaptionFont{};
#endif
    const auto drawCaption = [&](RECT bounds, const wchar_t* text, COLORREF ink, bool centered) {
        if (IsRectEmpty(&bounds)) return;
        const int length = lstrlenW(text);
#if defined(HALLJOY_RUST_MAPPING)
        const uint32_t flags = HallJoyCaptionEllipsis | (centered ? HallJoyCaptionCentered : 0u);
        if (captionFont && halljoy_ui_caption_draw_v1(hdc, &bounds, text, length,
            captionFont.em, captionFont.weight, ink, flags)) return;
#endif
        SetTextColor(hdc, ink);
        const UINT format = centered ? DT_CENTER : DT_LEFT | DT_END_ELLIPSIS | DT_NOPREFIX;
        DrawTextW(hdc, text, length, &bounds, format | DT_VCENTER | DT_SINGLELINE);
    };

    int y = 0;
    for (int r = 0; r < rows; ++r)
    {
        int idx = st->scrollTop + r;
        if (idx < 0 || idx >= n) break;

        RECT row{};
        row.left = 0;
        row.right = w;
        row.top = y;
        row.bottom = y + ih;
#if defined(HALLJOY_RUST_MAPPING)
        HallJoyComboPopupRow plan{};
        const bool planned = rustPopup && PlanRustPopupRow(st, popup, idx, plan);
        if (planned) row = plan.bounds;
#endif

        bool hotRow = (idx == st->hotIndex);
        bool sel = (idx == st->curSel);
        const bool confirming = idx == st->deleteConfirmation;

        uint32_t rowText = UiTheme::Color_Text();
        uint32_t rowFill = UINT32_MAX;
#if defined(HALLJOY_RUST_MAPPING)
        if (rustPopup)
            rowFill = halljoy_combo_row_colors_v1(UiTheme::Color_Accent(), rowText, hotRow, sel, confirming, &rowText);
        else
#endif
        {
            if (hotRow || sel || confirming)
                rowFill = confirming ? RGB(61, 34, 40) : hotRow ? UiTheme::Color_Accent() : RGB(55, 55, 55);
            if (hotRow && !confirming) rowText = RGB(12, 12, 12);
        }
        if (rowFill != UINT32_MAX)
        {
            HBRUSH br = CreateSolidBrush(rowFill);
            FillRect(hdc, &row, br);
            DeleteObject(br);
        }

        RECT textRc = row;
#if defined(HALLJOY_RUST_MAPPING)
        if (planned) textRc = plan.text;
        else
#endif
        {
            textRc.left += S(hwndPopup, 10);
            textRc.right -= S(hwndPopup, 10);
        }

        ItemBtnMask mask = BTN_NONE;
        if (idx >= 0 && idx < (int)st->itemBtnMask.size())
            mask = st->itemBtnMask[idx];

        if (confirming) {
            for (auto kind : {PremiumCombo::ItemButtonKind::ConfirmDelete, PremiumCombo::ItemButtonKind::CancelDelete}) {
                const bool destructive = kind == PremiumCombo::ItemButtonKind::ConfirmDelete;
                RECT button{};
#if defined(HALLJOY_RUST_MAPPING)
                if (planned) button = destructive ? plan.primary : plan.secondary;
                else
#endif
                {
                    button = GetPopupItemButtonRect(st, idx, kind);
                    textRc.right = std::min(textRc.right, button.left - S(hwndPopup, 6));
                }
                const bool hot = st->hotBtnIndex == idx && st->hotBtnKind == kind;
                HBRUSH brush = CreateSolidBrush(destructive ? (hot ? RGB(167, 62, 77) : RGB(126, 47, 59))
                    : (hot ? RGB(65, 57, 60) : RGB(43, 38, 40)));
                HGDIOBJ oldBrush = SelectObject(hdc, brush), oldPen = SelectObject(hdc, GetStockObject(NULL_PEN));
                RoundRect(hdc, button.left, button.top, button.right, button.bottom, S(hwndPopup, 6), S(hwndPopup, 6));
                SelectObject(hdc, oldPen); SelectObject(hdc, oldBrush); DeleteObject(brush);
                drawCaption(button, UiText(destructive ? L"Delete" : L"Cancel"), UiTheme::Color_Text(), true);
            }
        }
        else if (mask != BTN_NONE)
        {
            RECT rDel{}, rRen{};
#if defined(HALLJOY_RUST_MAPPING)
            if (planned)
            {
                rDel = plan.primary;
                rRen = plan.secondary;
            }
            else
#endif
            {
                rDel = GetPopupItemButtonRect(st, idx, PremiumCombo::ItemButtonKind::Delete);
                rRen = GetPopupItemButtonRect(st, idx, PremiumCombo::ItemButtonKind::Rename);
                int minLeft = INT_MAX;
                if (rDel.right > rDel.left) minLeft = std::min(minLeft, (int)rDel.left);
                if (rRen.right > rRen.left) minLeft = std::min(minLeft, (int)rRen.left);
                if (minLeft != INT_MAX)
                    textRc.right = minLeft - S(hwndPopup, PC_ITEMBTN_GAP);
            }

            if (rRen.right > rRen.left)
            {
                bool btnHot = (st->hotBtnIndex == idx && st->hotBtnKind == PremiumCombo::ItemButtonKind::Rename);
                COLORREF iconC = btnHot ? Brighten(UiTheme::Color_TextMuted(), 35) : UiTheme::Color_TextMuted();
                if (hotRow) iconC = RGB(12, 12, 12);
                DrawIconRename(hdc, rRen, iconC);
            }

            if (rDel.right > rDel.left)
            {
                bool btnHot = (st->hotBtnIndex == idx && st->hotBtnKind == PremiumCombo::ItemButtonKind::Delete);
                COLORREF iconC = btnHot ? RGB(255, 80, 80) : UiTheme::Color_TextMuted();
                if (hotRow && !btnHot) iconC = RGB(25, 25, 25);
                DrawIconDelete(hdc, rDel, iconC);
            }
        }

        const bool editingThisRow = st->hwndEdit && st->editIndex == idx;
        if (!editingThisRow)
            drawCaption(textRc, st->uiItems[idx] ? UiText(st->items[idx].c_str()) : st->items[idx].c_str(), rowText, false);

        y += ih;
        if (y >= h) break;
    }

    // Scrollbar
    ScrollGeometry scroll;
    if (GetScrollGeometry(st, scroll))
    {
        int maxTop = GetMaxScrollTop(st);
        if (maxTop > 0)
        {
            const RECT track = scroll.track;

            {
                HBRUSH br = CreateSolidBrush(RGB(42, 42, 42));
                FillRect(hdc, &track, br);
                DeleteObject(br);
            }

            const RECT thumb = scroll.thumb;

            {
                HBRUSH br = CreateSolidBrush(RGB(90, 90, 90));
                FillRect(hdc, &thumb, br);
                DeleteObject(br);
            }
        }
    }

    SelectObject(hdc, oldFont);
}

// ============================================================================
// Public paint entrypoints (buffered)
// ============================================================================
void PremiumComboInternal::PaintCombo(HWND hwndCombo, State* st, HDC hdc)
{
    RECT rc{};
    GetClientRect(hwndCombo, &rc);
    int w = rc.right - rc.left;
    int h = rc.bottom - rc.top;
    if (w <= 1 || h <= 1) return;

    PcBuf buf;
    if (!buf.Begin(hdc, w, h))
    {
        PaintCombo_Impl(hwndCombo, st, hdc);
        return;
    }

    RECT local{ 0,0,w,h };
    FillRect(buf.memDC, &local, UiTheme::Brush_ControlBg());

    SaveDC(buf.memDC);
    SetViewportOrgEx(buf.memDC, -rc.left, -rc.top, nullptr);

    PaintCombo_Impl(hwndCombo, st, buf.memDC);

    RestoreDC(buf.memDC, -1);
    buf.End(hdc, 0, 0);
}

void PremiumComboInternal::PaintPopup(HWND hwndPopup, State* st, HDC hdc)
{
    RECT rc{};
    GetClientRect(hwndPopup, &rc);
    int w = rc.right - rc.left;
    int h = rc.bottom - rc.top;
    if (w <= 1 || h <= 1) return;

    PcBuf buf;
    if (!buf.Begin(hdc, w, h))
    {
        PaintPopup_Impl(hwndPopup, st, hdc);
        return;
    }

    RECT local{ 0,0,w,h };
    FillRect(buf.memDC, &local, UiTheme::Brush_ControlBg());

    SaveDC(buf.memDC);
    SetViewportOrgEx(buf.memDC, -rc.left, -rc.top, nullptr);

    PaintPopup_Impl(hwndPopup, st, buf.memDC);

    RestoreDC(buf.memDC, -1);
    buf.End(hdc, 0, 0);
}

void PremiumCombo::PaintRetainedFace(HWND hCombo, HDC hdc, const RECT& rect, bool hovered,
    ExtraIconKind hotIcon)
{
    State* st = PremiumComboInternal::Get(hCombo);
    if (!st || !hdc || rect.right <= rect.left || rect.bottom <= rect.top)
        return;

    PaintCombo_Impl(hCombo, st, hdc, &rect, hovered, hotIcon);
}

PremiumCombo::ExtraIconKind PremiumCombo::HitTestRetainedExtraIcon(HWND hCombo, const RECT& comboRect, POINT pt)
{
    const State* st = PremiumComboInternal::Get(hCombo);
    if (!st || st->extraIcon == ExtraIconKind::None) return ExtraIconKind::None;
    const auto face = GetFaceGeometry(comboRect, WinUtil_GetDpiForWindowCompat(hCombo), st->extraIcon, 1.0f);
    return HitTestFaceIcons(face, pt);
}

bool PremiumCombo::GetRetainedExtraIconRect(HWND hCombo, const RECT& comboRect, RECT* outRect)
{
    if (!outRect) return false;
    *outRect = {};
    const State* st = PremiumComboInternal::Get(hCombo);
    if (!st || st->extraIcon == ExtraIconKind::None) return false;
    *outRect = GetFaceGeometry(comboRect, WinUtil_GetDpiForWindowCompat(hCombo), st->extraIcon, 1.0f).save;
    return !IsRectEmpty(outRect);
}

#if defined(HALLJOY_RUST_MAPPING)
bool PremiumCombo_TestRustFace()
{
    struct GdiSession {
        ULONG_PTR token = 0;
        ~GdiSession() { if (token) GdiplusShutdown(token); }
    } gdi;
    GdiplusStartupInput input;
    if (GdiplusStartup(&gdi.token, &input, nullptr) != Ok) return false;

    const auto body = ComboAnimationFont(static_cast<HFONT>(GetStockObject(SYSTEM_FONT)));
    HDC fontDc = GetDC(nullptr);
    if (!fontDc) return false;
    bool fontAvailable = false;
    {
        const Font animated(fontDc, &body);
        fontAvailable = animated.GetLastStatus() == Ok;
    }
    ReleaseDC(nullptr, fontDc);
    if (!fontAvailable) return false;

    return halljoy::test_desktop::RunOnPrivateDesktop(L"HallJoyComboFace", [] {
        struct RestoreMode {
            bool previous = RustPopupEnabled();
            ~RestoreMode() { PremiumCombo_EnableRustPopup(previous); }
        } restore;
        constexpr int width = 246, height = 60;
        const HINSTANCE module = GetModuleHandleW(nullptr);
        const HWND parent = CreateWindowW(L"STATIC", L"", WS_POPUP | WS_VISIBLE,
            0, 0, 300, 240, nullptr, nullptr, module, nullptr);
        if (!parent) return false;
        const HWND combo = PremiumCombo::Create(parent, module, 10, 10, 200, 28, 132, WS_CHILD);
        auto* st = Get(combo);
        if (!st) { DestroyWindow(parent); return false; }
        const std::wstring name = L"Test option";
        PremiumCombo::AddString(combo, name.c_str());

        HDC dc = CreateCompatibleDC(nullptr);
        BITMAPINFO dib{};
        dib.bmiHeader = {sizeof(BITMAPINFOHEADER), width, -height, 1, 32, BI_RGB};
        void* bits = nullptr;
        HBITMAP image = CreateDIBSection(dc, &dib, DIB_RGB_COLORS, &bits, nullptr, 0);
        const HGDIOBJ original = image && dc ? SelectObject(dc, image) : nullptr;
        std::array<uint32_t, width * height> reference{};
        bool ok = dc && bits && original && original != HGDI_ERROR;

        using Icon = PremiumCombo::ExtraIconKind;
        const Icon styles[] = {Icon::None, Icon::Save, Icon::SaveAndRevert};
        const RECT boxes[] = {{9, 6, 212, 34}, {25, 12, 72, 30}, {11, 6, 233, 44}, {9, 6, 64, 34}};
        const auto center = [](const RECT& r) -> POINT { return {(r.left + r.right) / 2, (r.top + r.bottom) / 2}; };
        for (const RECT& bounds : boxes)
        {
            if (!ok) break;
            for (const Icon icon : styles)
            {
                for (const UINT dpi : {96u, 120u, 144u, 192u})
                    for (const float progress : {0.0f, 0.13f, 0.6f, 1.0f})
                    {
                        PremiumCombo_EnableRustPopup(false);
                        const auto baseline = GetFaceGeometry(bounds, dpi, icon, progress);
                        PremiumCombo_EnableRustPopup(true);
                        const auto rust = GetFaceGeometry(bounds, dpi, icon, progress);
                        ok &= std::memcmp(&baseline, &rust, sizeof(rust)) == 0;
                    }
                st->extraIcon = icon;
                st->extraIconDraw = Icon::None;
                st->extraIconT = 0.3f;
                st->arrowT = 0.7f;
                st->dropped = true;
                st->selAnimRunning = true;
                for (const bool enabled : {false, true})
                {
                    st->enabled = enabled;
                    for (const bool rust : {false, true})
                    {
                        PremiumCombo_EnableRustPopup(rust);
                        std::memset(bits, 0x7d, sizeof(reference));
                        PremiumCombo::PaintRetainedFace(combo, dc, bounds, enabled, Icon::Revert);
                        GdiFlush();
                        if (rust)
                        {
                            // Both faces preserve text, action icons and their clipping. The
                            // software rasterizer antialiases the outer edge and chevron.
                            const auto geometry = GetFaceGeometry(bounds, WinUtil_GetDpiForWindowCompat(combo), icon, 1.0f);
                            const auto* actual = static_cast<const uint32_t*>(bits);
                            // The legacy icons use GDI+ coverage. Compare their contrast against
                            // the original without relaxing the pixel check on the caption.
                            for (const RECT iconRect : {geometry.save_draw, geometry.revert_draw}) {
                                if (IsRectEmpty(&iconRect)) continue;
                                int changed = 0, totalError = 0, pixels = 0;
                                for (int iy = iconRect.top; iy < iconRect.bottom; ++iy)
                                    for (int ix = iconRect.left; ix < iconRect.right; ++ix) {
                                        const auto p = actual[iy * width + ix], q = reference[iy * width + ix];
                                        for (int shift : {0, 8, 16}) {
                                            const int value = (p >> shift) & 255;
                                            totalError += std::abs(value - int((q >> shift) & 255));
                                            changed += value > 70;
                                        }
                                        ++pixels;
                                    }
                                ok &= changed >= pixels / 6 && totalError < pixels * 3 * 40;
                            }
                            for (int y = 0; y < height; ++y) for (int x = 0; x < width; ++x)
                            {
                                const bool border = x < bounds.left + 5 || x >= bounds.right - 5 ||
                                    y < bounds.top + 5 || y >= bounds.bottom - 5;
                                const bool arrow = x >= geometry.arrow.left && x < bounds.right &&
                                    y >= bounds.top && y < bounds.bottom;
                                const bool inside = x >= bounds.left && x < bounds.right &&
                                    y >= bounds.top && y < bounds.bottom;
                                const POINT at{x, y};
                                if (inside && (border || arrow || PtInRect(&geometry.save_draw, at) ||
                                               PtInRect(&geometry.revert_draw, at))) continue;
                                ok &= ((actual[y * width + x] ^ reference[y * width + x]) & 0x00ffffff) == 0;
                            }
                        }
                        else std::memcpy(reference.data(), bits, sizeof(reference));
                        ok &= static_cast<const uint32_t*>(bits)[bounds.top * width + bounds.left + 5] != 0x7d7d7d7du;
                    }
                }
                const auto face = GetFaceGeometry(bounds, WinUtil_GetDpiForWindowCompat(combo), icon, 1.0f);
                if (!IsRectEmpty(&face.save))
                    ok &= PremiumCombo::HitTestRetainedExtraIcon(combo, bounds, center(face.save)) == Icon::Save;
                if (!IsRectEmpty(&face.revert))
                    ok &= PremiumCombo::HitTestRetainedExtraIcon(combo, bounds, center(face.revert)) == Icon::Revert;
                ok &= st->dropped && st->selAnimRunning && st->extraIconT == 0.3f &&
                    st->extraIconDraw == Icon::None && st->arrowT == 0.7f;
            }
        }

        if (original && original != HGDI_ERROR) SelectObject(dc, original);
        if (image) DeleteObject(image);
        if (dc) DeleteDC(dc);
        DestroyWindow(parent);
        std::printf("COMBO_FACE_AND_ICONS=%s\n", ok ? "PASS" : "FAIL");
        return ok;
    });
}
#endif
