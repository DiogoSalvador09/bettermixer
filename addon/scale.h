#pragma once
#include <algorithm>
#include <cmath>
#include <cwchar>
#include <optional>
#include <string>

// Slider position (0..1) to volume percent and back. The first part covers
// 0.01% to 1%, so tiny changes are easy to hit. From 1% up it is evenly spaced,
// like the Windows slider. Apps go on to 300% in the last quarter. `top` is the
// highest percent the slider offers: 100 or 300.
namespace scale {
constexpr double kMin = 0.01, kBoost = 300.0, kQuiet = 0.15;

// Where 100% sits.
inline double Full(double top) { return top > 100 ? 0.75 : 1.0; }

inline double ToPercent(double x, double top) {
    x = std::clamp(x, 0.0, 1.0);
    const double full = Full(top);
    if (x < kQuiet) return kMin * std::pow(1.0 / kMin, x / kQuiet);
    if (x <= full) return 1 + 99 * (x - kQuiet) / (full - kQuiet);
    return 100 + (top - 100) * (x - full) / (1 - full);
}

inline double ToPosition(double p, double top) {
    const double full = Full(top);
    if (p <= kMin) return 0;
    if (p >= top) return 1;
    if (p < 1) return kQuiet * std::log(p / kMin) / std::log(1.0 / kMin);
    if (p <= 100) return kQuiet + (full - kQuiet) * (p - 1) / 99;
    return full + (1 - full) * (p - 100) / (top - 100);
}

// Rounded to what the label can show.
inline double Tidy(double p, double top) {
    double unit = p < 0.995 ? 0.01 : p < 9.95 ? 0.1 : p <= 100 ? 1 : 5;
    return std::clamp(std::round(p / unit) * unit, 0.0, top);
}

// What a drag or click to `x` should choose, coming from percent `now`. Stops
// pull it in. Going past 100% must be on purpose: it takes a clear extra push
// after resting at 100% (`rested` ms), and rises at most 25% per move, so one
// click can't cause full boost.
inline double Careful(double x, double now, unsigned long long rested, double top) {
    constexpr double snap = 0.008, push = 0.03;
    if (std::fabs(x - kQuiet) <= snap) return 1;
    const double full = Full(top);
    if (top > 100) {
        if (std::fabs(x - full) <= snap) return 100;
        if (x > full && now <= 100.001 && (now < 99.999 || rested < 400 || x < full + push)) return 100;
        return std::min(ToPercent(x, top), std::max(now, 100.0) + 25);
    }
    return ToPercent(x, top);
}

inline double Step(double p, int dir, double top) {
    const double e = 1e-6;
    double unit = dir > 0 ? (p < 0.1 - e ? 0.01 : p < 1 - e ? 0.05 : p < 100 - e ? 1 : 5)
                          : (p <= 0.1 + e ? 0.01 : p <= 1 + e ? 0.05 : p <= 100 + e ? 1 : 5);
    // Land on whole steps: 0.33 goes to 0.35, not 0.38.
    double k = p / unit;
    double next = (dir > 0 ? std::floor(k + e) + 1 : std::ceil(k - e) - 1) * unit;
    return std::clamp(next, kMin, top);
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

inline std::optional<double> Parse(std::wstring s, double top) {
    std::erase_if(s, [](wchar_t c) { return iswspace(c) || c == L'%'; });
    std::replace(s.begin(), s.end(), L',', L'.');
    if (s.empty() || s.find_first_not_of(L"0123456789.") != s.npos) return {};
    wchar_t* end = nullptr;
    double v = wcstod(s.c_str(), &end);
    if (*end) return {};
    return std::min(v, top);
}
}  // namespace scale
