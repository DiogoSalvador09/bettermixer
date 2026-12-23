#include <cstdio>
#include "scale.h"
static int bad = 0;
static void Near(const char* what, double got, double want) {
    if (std::fabs(got - want) > 1e-6) { printf("FAIL %s: got %.9g want %.9g\n", what, got, want); bad++; }
}
static void Same(const wchar_t* got, const wchar_t* want) {
    if (wcscmp(got, want)) { printf("FAIL text: got %ls want %ls\n", got, want); bad++; }
}
int main() {
    using namespace scale;
    Near("left", ToPercent(0), 0.01); Near("stop 1", ToPercent(kQuiet), 1); Near("halfway", ToPercent((1 + kQuiet) / 2), 50.5);
    Near("even", ToPosition(60) - ToPosition(50), ToPosition(20) - ToPosition(10)); Near("right", ToPercent(1), 100);
    for (double x = 0; x <= 1; x += 0.001) Near("round trip", ToPosition(ToPercent(x)), x);
    Near("up .01", Step(0.01, 1), 0.02); Near("up .1", Step(0.1, 1), 0.15); Near("up .33", Step(0.33, 1), 0.35);
    Near("up .95", Step(0.95, 1), 1); Near("up 1", Step(1, 1), 2); Near("up 100", Step(100, 1), 100);
    Near("down 2", Step(2, -1), 1); Near("down 1", Step(1, -1), 0.95); Near("down .1", Step(0.1, -1), 0.09);
    Near("down .01", Step(0.01, -1), 0.01); Near("down 18.4", Step(18.4, -1), 18);
    double p = 0.01; int n = 0;
    while (p < 100 && n++ < 1000) p = Step(p, 1);
    Near("walk up count", n, 9 + 18 + 99);
    n = 0; while (p > 0.01 && n++ < 1000) p = Step(p, -1);
    Near("walk down count", n, 9 + 18 + 99);
    Same(Text(0.01).c_str(), L"0.01%"); Same(Text(0.5).c_str(), L"0.5%"); Same(Text(1).c_str(), L"1%");
    Same(Text(100).c_str(), L"100%"); Same(Text(10).c_str(), L"10%"); Same(Text(0).c_str(), L"0%");
    Near("parse", *Parse(L"0,3 %"), 0.3); Near("parse max", *Parse(L"180"), 100);
    if (Parse(L"") || Parse(L"abc") || Parse(L"1.2.3") || Parse(L"-5")) { puts("FAIL bad input accepted"); bad++; }
    puts(bad ? "scale: FAILED" : "scale: all passed");
    return bad != 0;
}
