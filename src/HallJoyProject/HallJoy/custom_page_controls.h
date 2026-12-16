#pragma once
#define WIN32_LEAN_AND_MEAN
#include <windows.h>

#include <functional>
#include <string>
#include <string_view>

#include <objidl.h>
#include <gdiplus.h>

class CustomPageTextMetrics {
public:
    explicit CustomPageTextMetrics(HWND window);
    ~CustomPageTextMetrics();
    CustomPageTextMetrics(const CustomPageTextMetrics&) = delete;
    CustomPageTextMetrics& operator=(const CustomPageTextMetrics&) = delete;
    int Width(std::wstring_view text) const;
    int WrappedHeight(std::wstring_view text, int width) const;
private:
    HWND window_;
    HDC dc_;
    HGDIOBJ original_ = nullptr;
};

struct CustomPageControlRow {
    CustomPageControlRow(int left, int right, int top, int height, int gap);
    RECT Place(int preferredWidth);
    int Bottom() const;
private:
    int left_, right_, x_, y_, height_, gap_;
};

void CustomPage_DrawText(HDC hdc, const std::wstring& text, RECT rc, COLORREF color, UINT fmt);
void CustomPage_DrawRoundRect(Gdiplus::Graphics& g, const RECT& rc, COLORREF fill, COLORREF border, float radius, BYTE alpha = 255);
void CustomPage_DrawButton(Gdiplus::Graphics& g, HDC hdc, const RECT& rc, const std::wstring& text, bool hot, bool pressed, bool enabled);
void CustomPage_DrawChip(Gdiplus::Graphics& g, HDC hdc, const RECT& rc, const std::wstring& text, bool enabled = true);
void CustomPage_DrawCheckbox(Gdiplus::Graphics& g, HDC hdc, HWND hWnd, const RECT& rc, const std::wstring& text, bool checked, bool enabled = true);
void CustomPage_DrawSlider(Gdiplus::Graphics& g, HWND hWnd, const RECT& rc, int minV, int maxV, int value);
int CustomPage_SliderValueFromPoint(HWND hWnd, const RECT& rc, int minV, int maxV, int x);

// Locates a formatted value within a left-aligned caption for a precise click target.
RECT CustomPage_SliderCaptionValueBounds(HWND page, RECT row, std::wstring_view caption,
    size_t offset, size_t length, bool wraps);

// Opens an in-place numeric field in client coordinates. The callback receives validated
// slider ticks. One decimal means the caption displays a value in tenths of a unit.
void CustomPage_BeginSliderEdit(HWND page, RECT bounds, int value, int minimum, int maximum,
    unsigned decimals, std::function<void(int)> commit);
