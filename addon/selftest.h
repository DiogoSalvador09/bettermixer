#pragma once
// Test builds only: works the controls of the "testtone" row and logs what they do.
inline void SelfTest(std::shared_ptr<Row> const& row) {
    static bool started = false;
    if (started || row->Label().find(L"testtone") == std::wstring::npos) return;
    started = true;
    auto step = std::make_shared<int>(0);
    X::DispatcherTimer t;
    t.Interval(std::chrono::milliseconds(250));
    t.Tick([row, step, t](auto&&, auto&&) {
        Guard([&] {
            auto s = row->slider.get();
            auto b = row->box.get();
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
                case 5: row->Choose(scale::Step(row->percent, 1)); say(L"one step up"); break;
                case 6: type(L"180", true); say(L"typed 180"); break;
                case 7: type(L"abc", true); say(L"typed abc"); break;
                case 8: type(L"7", false); say(L"7 then Esc"); break;
                case 9: type(L"0,3", true); say(L"typed 0,3"); break;
                case 10: case 11: case 12: case 13: case 14: case 15: break;
                default: say(L"1.5 s later"); t.Stop();
            }
        });
    });
    t.Start();
}
