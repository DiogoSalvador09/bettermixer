#pragma once
// Test builds only: works the controls of the "testtone" row and logs what they do.
inline void SelfTest(std::shared_ptr<Row> const& row) {
    static bool started = false;
    auto step = std::make_shared<int>(-40);  // the row gets its name a little later
    X::DispatcherTimer t;
    t.Interval(std::chrono::milliseconds(40));
    t.Tick([row, step, t](auto&&, auto&&) {
        Guard([&] {
            if (*step < 0) {
                if (!started && row->Label().find(L"testtone") != std::wstring::npos) { started = true; *step = 0; }
                else if (++*step == 0) t.Stop();
                return;
            }
            auto s = row->slider.get();
            auto b = row->Box();
            auto n = row->native.get();
            if (!s || !b || !n) { t.Stop(); return; }
            auto say = [&](const wchar_t* what) {
                Log(L"test %-14s -> %s (thumb at %g, Windows slider says %g)", what, scale::Text(row->percent).c_str(),
                    s.Value(), n.Value());
            };
            auto type = [&](const wchar_t* text, bool enter) {
                row->Edit(true);
                b.Text(text);
                row->Edit(false, enter);
            };
            switch ((*step)++) {
                case 0: s.StartBringIntoView(); say(L"start"); break;
                case 1: s.Value(0); say(L"far left"); break;
                case 2: s.Value(scale::kQuiet * kTicks / 2); say(L"half of quiet"); break;
                case 3: s.Value(scale::kQuiet * kTicks - 5); say(L"near 1% stop"); break;
                case 4: s.Value(700); say(L"position 700"); break;
                case 5: s.Value(990); say(L"jump far right"); break;
                case 6: s.Value(990); say(L"again at once"); break;
                case 7: if (GetTickCount64() - row->reached < 450) --*step; break;  // rest at 100%
                case 8: break;
                case 9: s.Value(770); say(L"small push"); break;
                case 10: s.Value(990); say(L"clear push"); break;
                case 11: s.Value(990); say(L"keeps going"); break;
                case 12: row->Choose(scale::Step(row->percent, 1, row->top)); say(L"one step up"); break;
                case 13: type(L"180", true); say(L"typed 180"); break;
                case 14: type(L"abc", true); say(L"typed abc"); break;
                case 15: type(L"7", false); say(L"7 then Esc"); break;
                case 16: case 17: case 18: case 19: case 20: break;
                default: say(L"1.3 s later"); t.Stop();
            }
        });
    });
    t.Start();
}
