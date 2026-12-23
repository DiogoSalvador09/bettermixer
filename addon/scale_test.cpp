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
    for (double top : {100.0, 300.0}) {
        Near("left", ToPercent(0, top), 0.01); Near("stop 1", ToPercent(kQuiet, top), 1);
        Near("stop 100", ToPercent(Full(top), top), 100); Near("right", ToPercent(1, top), top);
        Near("even", ToPosition(60, top) - ToPosition(50, top), ToPosition(20, top) - ToPosition(10, top));
        for (double x = 0; x <= 1; x += 0.001) Near("round trip", ToPosition(ToPercent(x, top), top), x);
        double p = 0.01, up = 9 + 18 + 99 + (top - 100) / 5;
        int n = 0;
        while (p < top && n++ < 1000) p = Step(p, 1, top);
        Near("walk up count", n, up);
        n = 0;
        while (p > 0.01 && n++ < 1000) p = Step(p, -1, top);
        Near("walk down count", n, up);
    }
    Near("up .33", Step(0.33, 1, 300), 0.35); Near("up .95", Step(0.95, 1, 300), 1); Near("up 1", Step(1, 1, 300), 2);
    Near("up 100", Step(100, 1, 300), 105); Near("main stops", Step(100, 1, 100), 100);
    Near("down 105", Step(105, -1, 300), 100); Near("down 100", Step(100, -1, 300), 99);
    Near("down 1", Step(1, -1, 300), 0.95); Near("down 18.4", Step(18.4, -1, 300), 18);
    Near("jump from 30 stops at 100", Careful(0.99, 30, 99999, 300), 100);
    Near("too soon", Careful(0.99, 100, 100, 300), 100); Near("small push", Careful(0.77, 100, 5000, 300), 100);
    Near("one click adds 25", Careful(1, 100, 5000, 300), 125); Near("drag goes on", Careful(1, 280, 0, 300), 300);
    Near("down is free", Careful(0.3, 300, 0, 300), ToPercent(0.3, 300)); Near("snap 100", Careful(0.756, 140, 0, 300), 100);
    Near("snap 1", Careful(0.145, 50, 0, 300), 1); Near("main has no boost", Careful(1, 50, 0, 100), 100);
    Near("tidy", Tidy(183, 300), 185); Near("tidy 99.6", Tidy(99.6, 300), 100);
    Same(Text(0.01).c_str(), L"0.01%"); Same(Text(0.5).c_str(), L"0.5%"); Same(Text(1).c_str(), L"1%");
    Same(Text(100).c_str(), L"100%"); Same(Text(10).c_str(), L"10%"); Same(Text(0).c_str(), L"0%");
    Near("parse", *Parse(L"0,3 %", 300), 0.3); Near("parse 180", *Parse(L"180", 300), 180); Near("parse max", *Parse(L"999", 300), 300); Near("parse main", *Parse(L"180", 100), 100);
    if (Parse(L"", 300) || Parse(L"abc", 300) || Parse(L"1.2.3", 300) || Parse(L"-5", 300)) { puts("FAIL bad input accepted"); bad++; }
    puts(bad ? "scale: FAILED" : "scale: all passed");
    return bad != 0;
}
