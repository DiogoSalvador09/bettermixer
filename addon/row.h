#pragma once
// One app's row in the mixer: our slider and value on top of the Windows one,
// which stays in place (hidden) and comes back whenever we can't help.

namespace X = winrt::Windows::UI::Xaml;
namespace XC = X::Controls;
namespace XP = XC::Primitives;
using X::Automation::AutomationProperties;

constexpr double kTicks = 1000;       // slider positions
constexpr double kSnap = 8;           // how near a stop pulls a drag in
constexpr wchar_t kHostName[] = L"BetterMixerRow";

// An error escaping an event handler would take the whole panel down.
template <typename F>
void Guard(F&& f) noexcept {
    try { f(); } catch (...) { Log(L"error %08X", (unsigned)winrt::to_hresult()); }
}

struct Row : std::enable_shared_from_this<Row> {
    winrt::weak_ref<XC::Slider> native, slider;
    winrt::weak_ref<XC::Button> icon;
    winrt::weak_ref<XC::Grid> host;
    winrt::weak_ref<XC::Button> value;
    winrt::weak_ref<XC::TextBox> box;
    X::DispatcherTimer timer{nullptr};
    winrt::Windows::UI::Core::CoreDispatcher ui{nullptr};
    double percent = -1;
    bool quiet = false;               // true while we move the slider ourselves
    ULONGLONG touched = 0;            // when the user last changed it
    int misses = 0;

#ifdef BETTERMIXER_LOG
    static inline int alive = 0;
    Row() { ++alive; }
    ~Row() { --alive; }
#endif
    bool main = false;                // the PC's own volume, not an app's

    std::wstring Label() const {
        if (main) return L"@main";
        auto b = icon.get();
        return b ? std::wstring(AutomationProperties::GetName(b)) : L"";
    }

    void Use(bool ours) {
        auto h = host.get();
        auto n = native.get();
        if (!h || !n) return;
        if (ours != (h.Visibility() == X::Visibility::Visible)) Log(L"%s: %s slider", Label().c_str(), ours ? L"our" : L"Windows");
        h.Visibility(ours ? X::Visibility::Visible : X::Visibility::Collapsed);
        n.Visibility(ours ? X::Visibility::Collapsed : X::Visibility::Visible);
    }

    void Show(double p) {
        percent = p;
        auto text = winrt::hstring(scale::Text(p));
        if (auto s = slider.get()) {
            quiet = true;
            s.Value(scale::ToPosition(p) * kTicks);
            quiet = false;
            AutomationProperties::SetName(s, (main ? winrt::hstring(L"Volume") : winrt::hstring(Label())) + L" " + text);
        }
        if (auto v = value.get()) v.Content(winrt::box_value(text));
    }

    Link::Reply OnReply(bool wrote) {
        return [weak = weak_from_this(), d = ui, wrote](std::optional<double> r) {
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
                    if (!wrote && GetTickCount64() - self->touched > 700 &&
                        std::fabs(*r - self->percent) > 0.002)
                        self->Show(*r);
                });
            });
        };
    }

    void Refresh() {
        auto label = Label();
        if (!label.empty()) Link::Get().Read(label, OnReply(false));
    }

    void Choose(double p) {
        touched = GetTickCount64();
        Show(p);
        Link::Get().Write(Label(), p, OnReply(true));
    }

    void Edit(bool on, bool accept = false) {
        auto b = box.get();
        auto v = value.get();
        if (!b || !v || on == (b.Visibility() == X::Visibility::Visible)) return;
        if (on) {
            auto t = scale::Text(percent);
            t.pop_back();
            b.Text(t);
        } else if (accept) {
            if (auto p = scale::Parse(std::wstring(b.Text()))) Choose(*p);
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

    auto row = std::make_shared<Row>();
    row->main = main;
    XC::Grid host;
    host.Name(kHostName);
    host.Visibility(X::Visibility::Collapsed);
    XC::Grid::SetColumn(host, XC::Grid::GetColumn(native));
    XC::Grid::SetColumnSpan(host, XC::Grid::GetColumnSpan(native));
    XC::ColumnDefinition wide, narrow;
    wide.Width({1, X::GridUnitType::Star});
    narrow.Width({54, X::GridUnitType::Pixel});
    host.ColumnDefinitions().Append(wide);
    host.ColumnDefinitions().Append(narrow);

    // A small mark under the track at the 1% stop.
    X::Shapes::Rectangle mark;
    mark.Width(2);
    mark.Height(5);
    mark.HorizontalAlignment(X::HorizontalAlignment::Left);
    mark.VerticalAlignment(X::VerticalAlignment::Center);
    mark.IsHitTestVisible(false);
    mark.Opacity(0.55);
    host.Children().Append(mark);

    XC::Slider s;
    if (auto st = native.Style(); st && st.TargetType().Name == L"Windows.UI.Xaml.Controls.Slider") s.Style(st);
    s.Minimum(0);
    s.Maximum(kTicks);
    s.StepFrequency(1);
    s.IsThumbToolTipEnabled(false);
    s.VerticalAlignment(native.VerticalAlignment());
    s.Margin(native.Margin());
    host.Children().Append(s);

    XC::Button v;
    v.Padding({4, 4, 4, 4});
    v.HorizontalAlignment(X::HorizontalAlignment::Right);
    v.VerticalAlignment(X::VerticalAlignment::Center);
    v.Background(X::Media::SolidColorBrush(winrt::Windows::UI::Colors::Transparent()));
    v.BorderThickness({0, 0, 0, 0});
    v.MinWidth(0);
    v.FontSize(12);
    XC::ToolTipService::SetToolTip(v, winrt::box_value(L"Type a volume"));
    XC::Grid::SetColumn(v, 1);
    host.Children().Append(v);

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
    XC::Grid::SetColumn(b, 1);
    host.Children().Append(b);

    row->native = native;
    row->icon = icon;
    row->host = host;
    row->slider = s;
    row->value = v;
    row->box = b;
    row->ui = native.Dispatcher();
    row->timer = X::DispatcherTimer();
    row->timer.Interval(std::chrono::milliseconds(500));
    row->timer.Tick([w = std::weak_ptr(row)](auto&&, auto&&) {
        Guard([&] { if (auto r = w.lock()) r->Refresh(); });
    });

    mark.Fill(v.Foreground());
    // The thumb's centre travels between half a thumb from each end.
    s.SizeChanged([mark, margin = s.Margin()](auto&&, X::SizeChangedEventArgs const& a) {
        Guard([&] {
            const double thumb = 20;
            mark.Margin({margin.Left + thumb / 2 + (a.NewSize().Width - thumb) * scale::kQuiet - 1, 15, 0, 0});
        });
    });

    s.ValueChanged([row](auto&&, XP::RangeBaseValueChangedEventArgs const& a) {
        Guard([&] {
            if (row->quiet) return;
            double x = a.NewValue();
            if (std::fabs(x - scale::kQuiet * kTicks) <= kSnap) x = scale::kQuiet * kTicks;
            row->Choose(scale::Tidy(scale::ToPercent(x / kTicks)));
        });
    });
    s.PreviewKeyDown([row](auto&&, X::Input::KeyRoutedEventArgs const& a) {
        Guard([&] {
            using K = winrt::Windows::System::VirtualKey;
            int dir = a.Key() == K::Right || a.Key() == K::Up ? 1 : a.Key() == K::Left || a.Key() == K::Down ? -1 : 0;
            if (!dir || row->percent < 0) return;
            a.Handled(true);
            row->Choose(scale::Step(row->percent, dir));
        });
    });
    host.Background(X::Media::SolidColorBrush(winrt::Windows::UI::Colors::Transparent()));
    host.PointerWheelChanged([row](auto&&, X::Input::PointerRoutedEventArgs const& a) {
        Guard([&] {
            int d = a.GetCurrentPoint(nullptr).Properties().MouseWheelDelta();
            if (!d || row->percent < 0) return;
            a.Handled(true);
            row->Choose(scale::Step(row->percent, d > 0 ? 1 : -1));
        });
    });
    v.Click([row](auto&&, auto&&) { Guard([&] { row->Edit(true); }); });
    b.PreviewKeyDown([row](auto&&, X::Input::KeyRoutedEventArgs const& a) {
        Guard([&] {
            using K = winrt::Windows::System::VirtualKey;
            if (a.Key() == K::Enter) { a.Handled(true); row->Edit(false, true); }
            if (a.Key() == K::Escape) { a.Handled(true); row->Edit(false); }
        });
    });
    b.LostFocus([row](auto&&, auto&&) { Guard([&] { row->Edit(false, true); }); });

    native.Loaded([row](auto&&, auto&&) { Guard([&] { row->Refresh(); row->timer.Start(); }); });
    native.Unloaded([row](auto&&, auto&&) { Guard([&] { row->timer.Stop(); }); });

    grid.Children().Append(host);
    row->Refresh();
    row->timer.Start();
    return row;
}
