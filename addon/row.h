#pragma once
// One app's row in the mixer: our slider and value on top of the Windows one,
// which stays in place (hidden) and comes back whenever we can't help.

namespace X = winrt::Windows::UI::Xaml;
namespace XC = X::Controls;
namespace XP = XC::Primitives;
using X::Automation::AutomationProperties;

constexpr double kTicks = 1000;       // slider positions
constexpr wchar_t kHostName[] = L"BetterMixerRow";

// The add-on runs in two places: the mixer panel, and the Settings app.
inline bool InSettings() {
    static const bool yes = [] {
        wchar_t path[MAX_PATH]{};
        GetModuleFileNameW(nullptr, path, MAX_PATH);
        return std::wstring(path).find(L"SystemSettings.exe") != std::wstring::npos;
    }();
    return yes;
}

// Settings puts each row's process number in its slider's id. Gives the text
// the background app understands, or nothing for unrelated sliders.
inline std::wstring SettingsLabel(X::DependencyObject const& slider) {
    const std::wstring id(AutomationProperties::GetAutomationId(slider)), before = L"SystemSettings_Audio_Mixer_App", after = L"_Slider";
    if (id == L"SystemSettings_Audio_Output_VolumeValue_Slider") return L"@main";
    if (id.size() <= before.size() + after.size() || id.compare(0, before.size(), before) ||
        id.compare(id.size() - after.size(), after.size(), after)) return {};
    return L"@pid " + id.substr(before.size(), id.size() - before.size() - after.size());
}

// An error escaping an event handler would take the whole panel down.
template <typename F>
void Guard(F&& f) noexcept {
    try { f(); } catch (...) { Log(L"error %08X", (unsigned)winrt::to_hresult()); }
}

struct Row : std::enable_shared_from_this<Row> {
    winrt::weak_ref<XC::Slider> native, slider;
    winrt::weak_ref<XC::Button> icon;
    winrt::weak_ref<XC::Button> value;
    winrt::weak_ref<XC::TextBox> box;
    X::DispatcherTimer timer{nullptr};
    winrt::Windows::UI::Core::CoreDispatcher ui{nullptr};
    double percent = -1;
    bool quiet = false;               // true while we move the slider ourselves
    ULONGLONG touched = 0;            // when the user last changed it
    ULONGLONG reached = 0;            // when it last arrived at 100%
    int misses = 0;
    int hint = -1;

#ifdef BETTERMIXER_LOG
    static inline int alive = 0;
    Row() { ++alive; }
    ~Row() { --alive; }
#endif
    double top = 100;                 // highest percent this slider offers
    // Held directly. A weak reference to an element without event handlers can
    // go dead while the element is still on screen. The other weak ones have some.
    XC::TextBlock number{nullptr};
    bool main = false;                // the PC's own volume, not an app's
    winrt::weak_ref<XC::TextBlock> text;  // the number Settings shows itself
    winrt::weak_ref<XC::ProgressBar> meter;  // and its sound meter, behind the main slider
    std::wstring shown;               // whose level is on screen

    // The panel's "Volume mixer" heading. Ours while our sliders are.
    static inline winrt::weak_ref<XC::TextBlock> heading;
    static inline winrt::hstring heading_was;
    static void Heading(bool ours) {
        auto h = heading.get();
        if (!h || (h.Text() == L"BetterMixer") == ours) return;
        if (ours) heading_was = h.Text();
        h.Text(ours ? winrt::hstring(L"BetterMixer") : heading_was);
    }

    std::wstring Label() const {
        if (main) return L"@main";
        if (InSettings()) {
            auto n = native.get();
            return n ? SettingsLabel(n) : L"";
        }
        auto b = icon.get();
        return b ? std::wstring(AutomationProperties::GetName(b)) : L"";
    }

    void Use(bool ours) {
        auto s = slider.get();
        auto n = native.get();
        auto h = s ? s.Parent().try_as<XC::Grid>() : nullptr;
        if (!h || !n) return;
        if (ours != (h.Visibility() == X::Visibility::Visible)) Log(L"%s: %s slider", Label().c_str(), ours ? L"our" : L"Windows");
        h.Visibility(ours ? X::Visibility::Visible : X::Visibility::Collapsed);
        n.Visibility(ours ? X::Visibility::Collapsed : X::Visibility::Visible);
        if (auto t = text.get()) t.Visibility(n.Visibility());
        if (auto m = meter.get()) m.Opacity(ours ? 0 : 1);
        if (!main) Heading(ours);
    }

    // Last level seen for each row, so a reopened mixer is right at once. All
    // rows live on the panel's one UI thread.
    static inline std::map<std::wstring, double> known;

    void Show(double p) {
        SPENT(2);
        if (auto l = Label(); !l.empty()) {
            if (known.size() > 200) known.clear();  // titles in labels change over time
            known[l] = p;
        }
        if (p != percent && std::fabs(p - 100) < 0.001) reached = GetTickCount64();
        percent = p;
        auto text = winrt::hstring(scale::Text(p));
        if (auto s = slider.get()) {
            quiet = true;
            s.Value(scale::ToPosition(p, top) * kTicks);
            quiet = false;
            AutomationProperties::SetName(s, (main || InSettings() ? winrt::hstring(L"Volume") : winrt::hstring(Label())) + L" " + text);
        }
        const bool loud = p > 100.001;
        if (auto t = number) {
            t.Text(text);
            if (loud) t.Foreground(X::Media::SolidColorBrush(t.ActualTheme() == X::ElementTheme::Light
                ? winrt::Windows::UI::Color{255, 196, 43, 28} : winrt::Windows::UI::Color{255, 255, 153, 164}));
            else if (auto v = value.get()) t.Foreground(v.Foreground());
        }
    }

    void Hint(bool cannot_boost) {
        if (auto v = value.get(); v && hint != (int)cannot_boost) {
            hint = cannot_boost;
            XC::ToolTipService::SetToolTip(v, winrt::box_value(cannot_boost
                ? L"This app can't go past 100%: Windows won't let its sound be captured"
                : top > 100 ? L"Type a volume, up to 300" : L"Type a volume"));
        }
    }

    Link::Reply OnReply(bool wrote) {
        return [weak = weak_from_this(), d = ui, wrote](std::optional<Link::Answer> r) {
            d.RunAsync(winrt::Windows::UI::Core::CoreDispatcherPriority::Normal, [weak, r, wrote] {
                Guard([&] {
                    auto self = weak.lock();
                    if (!self) return;
                    if (!r) {
                        // One miss can be an app closing. Two means we can't help here.
                        if (++self->misses >= 2 || self->percent < 0) self->Use(false);
                        return;
                    }
                    self->misses = 0;
                    self->Use(true);
                    self->Hint(r->cannot_boost);
                    const double off = std::fabs(r->percent - self->percent);
                    // After a change, only step in if it was refused, as with
                    // system sounds, which can't be boosted.
                    const bool settled = GetTickCount64() - self->touched > 700;
                    if (settled ? off > 0.002 : wrote && r->percent <= 100.001 && self->percent > 100.001)
                        self->Show(r->percent);
                });
            });
        };
    }

    void Refresh() {
        auto label = Label();
        // Settings reuses rows for other apps while scrolling.
        if (label != shown) touched = 0;
        shown = label;
        if (!label.empty()) Link::Get().Read(label, OnReply(false));
    }

    void Choose(double p) {
        touched = GetTickCount64();
        Show(p);
        Link::Get().Write(Label(), p, OnReply(true));
    }

    // Made on first use: most rows are never typed into.
    XC::TextBox Box() {
        if (auto b = box.get()) return b;
        auto s = slider.get();
        auto h = s ? s.Parent().try_as<XC::Grid>() : nullptr;
        if (!h) return nullptr;
        XC::TextBox b;
        b.Visibility(X::Visibility::Collapsed);
        b.FontSize(12);
        b.MinWidth(0);
        b.Width(50);
        b.MinHeight(0);
        b.Padding({4, 3, 4, 3});
        b.MaxLength(7);
        b.VerticalAlignment(X::VerticalAlignment::Center);
        b.HorizontalAlignment(X::HorizontalAlignment::Right);
        AutomationProperties::SetName(b, L"Volume percent");
        XC::Grid::SetColumn(b, InSettings() ? 0 : 1);
        b.PreviewKeyDown([row = shared_from_this()](auto&&, X::Input::KeyRoutedEventArgs const& a) {
            Guard([&] {
                using K = winrt::Windows::System::VirtualKey;
                if (a.Key() == K::Enter) { a.Handled(true); row->Edit(false, true); }
                if (a.Key() == K::Escape) { a.Handled(true); row->Edit(false); }
            });
        });
        b.LostFocus([row = shared_from_this()](auto&&, auto&&) { Guard([&] { row->Edit(false, true); }); });
        h.Children().Append(b);
        box = b;
        return b;
    }

    void Edit(bool on, bool accept = false) {
        auto b = on ? Box() : box.get();
        auto v = value.get();
        if (!b || !v || on == (b.Visibility() == X::Visibility::Visible)) return;
        if (on) {
            auto t = scale::Text(percent);
            t.pop_back();
            b.Text(t);
        } else if (accept) {
            if (auto p = scale::Parse(std::wstring(b.Text()), top)) Choose(*p);
        }
        b.Visibility(on ? X::Visibility::Visible : X::Visibility::Collapsed);
        v.Visibility(on ? X::Visibility::Collapsed : X::Visibility::Visible);
        if (on) {
            b.UpdateLayout();
            b.Focus(X::FocusState::Programmatic);
            b.SelectAll();
        } else if (accept) {
            v.Focus(X::FocusState::Programmatic);
        }
    }
};

inline std::shared_ptr<Row> AttachRow(XC::Slider const& native, bool main) {
    auto grid = X::Media::VisualTreeHelper::GetParent(native).try_as<XC::Grid>();
    if (!grid) return {};
    XC::Button icon{nullptr};
    for (auto const& c : grid.Children()) {
        if (auto e = c.try_as<X::FrameworkElement>(); e && e.Name() == kHostName) return {};
        if (!icon) icon = c.try_as<XC::Button>();
    }
    if (!icon) return {};
    XC::TextBlock text{nullptr};
    if (InSettings()) for (auto const& c : grid.Children()) if (!text) text = c.try_as<XC::TextBlock>();
    if (InSettings() && !text) return {};

    auto row = std::make_shared<Row>();
    row->main = main;
    row->top = main ? 100 : scale::kBoost;
    XC::Grid host;
    host.Name(kHostName);
    host.Visibility(X::Visibility::Collapsed);
    // In Settings the number goes where Windows has it, left of the slider.
    const int number_at = text ? 0 : 1, slider_at = text ? 1 : 0;
    const int from = text ? XC::Grid::GetColumn(text) : XC::Grid::GetColumn(native);
    XC::Grid::SetColumn(host, from);
    XC::Grid::SetColumnSpan(host, XC::Grid::GetColumn(native) - from + XC::Grid::GetColumnSpan(native));
    XC::ColumnDefinition wide, narrow;
    wide.Width({1, X::GridUnitType::Star});
    narrow.Width({54, X::GridUnitType::Pixel});
    if (text) {
        // These columns are as wide as what is in them. Together ours are no
        // wider than Windows' own, or the row would break onto two lines.
        const double w = native.ActualWidth() - 34;
        wide.Width({w > 100 ? w : 166, X::GridUnitType::Pixel});
        host.ColumnDefinitions().Append(narrow);
        host.ColumnDefinitions().Append(wide);
    } else {
        host.ColumnDefinitions().Append(wide);
        host.ColumnDefinitions().Append(narrow);
    }

    // Small marks under the track at the 1% and 100% stops.
    std::vector<std::pair<X::Shapes::Rectangle, double>> marks;
    for (double at : {scale::kQuiet, scale::Full(row->top)}) {
        if (at >= 1) continue;
        X::Shapes::Rectangle mark;
        mark.Width(2);
        mark.Height(5);
        mark.HorizontalAlignment(X::HorizontalAlignment::Left);
        mark.VerticalAlignment(X::VerticalAlignment::Center);
        mark.IsHitTestVisible(false);
        mark.Opacity(0.55);
        XC::Grid::SetColumn(mark, slider_at);
        host.Children().Append(mark);
        marks.emplace_back(mark, at);
    }

    XC::Slider s;
    if (auto st = native.Style(); st && st.TargetType().Name == L"Windows.UI.Xaml.Controls.Slider") s.Style(st);
    s.Minimum(0);
    s.Maximum(kTicks);
    s.StepFrequency(1);
    s.IsThumbToolTipEnabled(false);
    s.VerticalAlignment(native.VerticalAlignment());
    s.Margin(native.Margin());
    XC::Grid::SetColumn(s, slider_at);
    host.Children().Append(s);

    XC::Button v;
    v.Padding({4, 4, 4, 4});
    v.HorizontalAlignment(X::HorizontalAlignment::Right);
    v.VerticalAlignment(X::VerticalAlignment::Center);
    v.Background(X::Media::SolidColorBrush(winrt::Windows::UI::Colors::Transparent()));
    v.BorderThickness({0, 0, 0, 0});
    v.MinWidth(0);
    XC::TextBlock number;
    number.FontSize(text ? text.FontSize() : 12);
    // Text made in code is black by default, even on a dark panel.
    number.Foreground(v.Foreground());
    v.Content(number);
    XC::Grid::SetColumn(v, number_at);
    host.Children().Append(v);

    row->native = native;
    if (text) row->text = text;
    if (InSettings()) for (auto const& c : grid.Children()) if (auto m = c.try_as<XC::ProgressBar>()) row->meter = m;
    row->icon = icon;
    row->slider = s;
    row->value = v;
    row->number = number;
    row->Hint(false);
    row->ui = native.Dispatcher();
    row->timer = X::DispatcherTimer();
    row->timer.Interval(std::chrono::milliseconds(500));
    row->timer.Tick([w = std::weak_ptr(row)](auto&&, auto&&) {
        Guard([&] { if (auto r = w.lock()) r->Refresh(); });
    });

    for (auto& m : marks) m.first.Fill(v.Foreground());
    // The thumb's centre travels between half a thumb from each end.
    s.SizeChanged([marks, margin = s.Margin()](auto&&, X::SizeChangedEventArgs const& a) {
        Guard([&] {
            const double thumb = 20;
            for (auto& [mark, at] : marks)
                mark.Margin({margin.Left + thumb / 2 + (a.NewSize().Width - thumb) * at - 1, 15, 0, 0});
        });
    });

    s.ValueChanged([row](auto&&, XP::RangeBaseValueChangedEventArgs const& a) {
        Guard([&] {
            if (row->quiet) return;
            double x = a.NewValue();
            row->Choose(scale::Tidy(scale::Careful(x / kTicks, row->percent, GetTickCount64() - row->reached, row->top), row->top));
        });
    });
    s.PreviewKeyDown([row](auto&&, X::Input::KeyRoutedEventArgs const& a) {
        Guard([&] {
            using K = winrt::Windows::System::VirtualKey;
            int dir = a.Key() == K::Right || a.Key() == K::Up ? 1 : a.Key() == K::Left || a.Key() == K::Down ? -1 : 0;
            if (!dir || row->percent < 0) return;
            a.Handled(true);
            row->Choose(scale::Step(row->percent, dir, row->top));
        });
    });
    host.Background(X::Media::SolidColorBrush(winrt::Windows::UI::Colors::Transparent()));
    // Only for the main volume. Elsewhere the wheel scrolls the page.
    if (main && !InSettings()) host.PointerWheelChanged([row](auto&&, X::Input::PointerRoutedEventArgs const& a) {
        Guard([&] {
            int d = a.GetCurrentPoint(nullptr).Properties().MouseWheelDelta();
            if (!d || row->percent < 0) return;
            a.Handled(true);
            row->Choose(scale::Step(row->percent, d > 0 ? 1 : -1, row->top));
        });
    });
    v.Click([row](auto&&, auto&&) { Guard([&] { row->Edit(true); }); });
    native.Loaded([row](auto&&, auto&&) { Guard([&] { row->Refresh(); row->timer.Start(); }); });
    native.Unloaded([row](auto&&, auto&&) { Guard([&] { row->timer.Stop(); }); });

    grid.Children().Append(host);
    if (auto k = Row::known.find(row->Label()); k != Row::known.end()) {
        row->Show(k->second);
        row->Use(true);
    }
    row->Refresh();
    row->timer.Start();
    return row;
}
