#pragma once
#include <algorithm>
#include <cmath>
#include <cwchar>
#include <optional>
#include <string>

// Slider position (0..1) to volume percent and back. The first part covers
// 0.01% to 1%, so tiny changes are easy to hit. From 1% up it is evenly spaced,
// like the Windows slider.
namespace scale {
constexpr double kMin = 0.01, kMax = 100.0, kQuiet = 0.15;

inline double ToPercent(double x) {
    x = std::clamp(x, 0.0, 1.0);
    return x < kQuiet ? kMin * std::pow(1.0 / kMin, x / kQuiet) : 1 + (kMax - 1) * (x - kQuiet) / (1 - kQuiet);
}

inline double ToPosition(double p) {
    if (p <= kMin) return 0;
    if (p >= kMax) return 1;
    return p < 1 ? kQuiet * std::log(p / kMin) / std::log(1.0 / kMin)
                 : kQuiet + (1 - kQuiet) * (p - 1) / (kMax - 1);
}

// Rounded to what the label can show.
inline double Tidy(double p) {
    double unit = p < 0.995 ? 0.01 : p < 9.95 ? 0.1 : 1;
    return std::clamp(std::round(p / unit) * unit, 0.0, kMax);
}

inline double Step(double p, int dir) {
    const double e = 1e-6;
    double unit = dir > 0 ? (p < 0.1 - e ? 0.01 : p < 1 - e ? 0.05 : 1) : (p <= 0.1 + e ? 0.01 : p <= 1 + e ? 0.05 : 1);
    // Land on whole steps: 0.33 goes to 0.35, not 0.38.
    double k = p / unit;
    double next = (dir > 0 ? std::floor(k + e) + 1 : std::ceil(k - e) - 1) * unit;
    return std::clamp(next, kMin, kMax);
}

inline std::wstring Text(double p) {
    wchar_t b[32];
    if (p < 0.995) swprintf_s(b, L"%.2f", p);
    else if (p < 9.95) swprintf_s(b, L"%.1f", p);
    else swprintf_s(b, L"%.0f", p);
    std::wstring s = b;
    if (s.find(L'.') != s.npos) {
        while (s.back() == L'0') s.pop_back();
        if (s.back() == L'.') s.pop_back();
    }
    return s + L"%";
}

inline std::optional<double> Parse(std::wstring s) {
    std::erase_if(s, [](wchar_t c) { return iswspace(c) || c == L'%'; });
    std::replace(s.begin(), s.end(), L',', L'.');
    if (s.empty() || s.find_first_not_of(L"0123456789.") != s.npos) return {};
    wchar_t* end = nullptr;
    double v = wcstod(s.c_str(), &end);
    if (*end) return {};
    return std::min(v, kMax);
}
}  // namespace scale
