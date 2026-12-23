// Runs inside the Windows shell process that hosts the volume mixer. Watches
// for the volume sliders, main and per app, and gives each one a 0.01% range.
#include <windows.h>
#include <unknwn.h>
#include <ocidl.h>
#include <xamlOM.h>
#undef GetCurrentTime
#include <winrt/base.h>
#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.Foundation.Collections.h>
#include <winrt/Windows.System.h>
#include <winrt/Windows.UI.h>
#include <winrt/Windows.UI.Core.h>
#include <winrt/Windows.UI.Input.h>
#include <winrt/Windows.UI.Text.h>
#include <winrt/Windows.UI.Xaml.h>
#include <winrt/Windows.UI.Xaml.Automation.h>
#include <winrt/Windows.UI.Xaml.Controls.h>
#include <winrt/Windows.UI.Xaml.Controls.Primitives.h>
#include <winrt/Windows.UI.Xaml.Input.h>
#include <winrt/Windows.UI.Xaml.Media.h>
#include <winrt/Windows.UI.Xaml.Shapes.h>
#include <atomic>
#include <chrono>
#include <cstdio>
#include <map>
#include <memory>
#include <mutex>
#include <string>
#include <thread>
#include <utility>
#include <vector>

#ifdef BETTERMIXER_LOG
static void Log(const wchar_t* fmt, ...) {
    static std::mutex m;
    std::lock_guard lock(m);
    static FILE* f = [] {
        wchar_t dir[MAX_PATH]{};
        GetTempPathW(MAX_PATH, dir);
        return _wfsopen((std::wstring(dir) + L"bettermixer.log").c_str(), L"w, ccs=UTF-8", _SH_DENYNO);
    }();
    if (!f) return;
    va_list a;
    va_start(a, fmt);
    vfwprintf(f, fmt, a);
    va_end(a);
    fputwc(L'\n', f);
    fflush(f);
}
#else
#define Log(...) ((void)0)
#endif

#ifdef BETTERMIXER_LOG
// Adds up time spent in one kind of work.
struct Spent {
    static inline LONGLONG total[3]{}, count[3]{};
    int kind; LARGE_INTEGER from;
    Spent(int k) : kind(k) { QueryPerformanceCounter(&from); }
    ~Spent() { LARGE_INTEGER to; QueryPerformanceCounter(&to); total[kind] += to.QuadPart - from.QuadPart; count[kind]++; }
    static void Report() {
        Log(L"time: tree events %lld in %.2f ms, rows built %lld in %.2f ms, updates %lld in %.2f ms", count[0], total[0] / 1e4,
            count[1], total[1] / 1e4, count[2], total[2] / 1e4);
    }
};
#define SPENT(k) Spent spent_(k)
#else
#define SPENT(k) ((void)0)
#endif

#include "ids.h"
#include "link.h"
#include "scale.h"
#include "row.h"
#ifdef BETTERMIXER_LOG
#include "selftest.h"
#endif

struct Addon : winrt::implements<Addon, IObjectWithSite, IVisualTreeServiceCallback2, winrt::non_agile> {
    winrt::com_ptr<IUnknown> site;

    HRESULT STDMETHODCALLTYPE SetSite(IUnknown* s) noexcept override {
        site.copy_from(s);
        if (!s) return S_OK;
        // The background app may load us again if we were slow to answer.
        static std::atomic_bool taken = false;
        if (taken.exchange(true)) return S_OK;
        auto tree = site.try_as<IVisualTreeService3>();
        if (!tree) {
            taken = false;
            return E_NOINTERFACE;
        }
        // Advising from this thread can deadlock with the UI thread.
        std::thread([self = get_strong(), tree] {
            // Refused while the panel isn't ready, so keep asking.
            for (int i = 0;; i++) {
                HRESULT hr = tree->AdviseVisualTreeChange(self.get());
                if (i == 0 || SUCCEEDED(hr)) Log(L"attached %08X on try %d", (unsigned)hr, i + 1);
                if (SUCCEEDED(hr)) {
                    // Tells the background app we are really in. Goes away with the panel.
                    auto name = std::wstring(L"bettermixer-attached");
                    if (InSettings()) name += L"-" + std::to_wstring(GetCurrentProcessId());
                    CreateEventW(nullptr, TRUE, TRUE, name.c_str());
                    return;
                }
                Sleep(i < 40 ? 100 : 1000);
            }
        }).detach();
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE GetSite(REFIID iid, void** out) noexcept override {
        *out = nullptr;
        return site ? site->QueryInterface(iid, out) : E_FAIL;
    }
    HRESULT STDMETHODCALLTYPE OnVisualTreeChange(ParentChildRelation, VisualElement e,
                                                 VisualMutationType t) noexcept override {
        SPENT(0);
        if (t != Add) return S_OK;
        const bool main = e.Type && !wcscmp(e.Type, L"QuickActions.AsyncVolumeSlider");
        const bool heading = !InSettings() && e.Name && !wcscmp(e.Name, L"MixerGroupTitle");
        const bool setting = InSettings() && e.Type && !wcscmp(e.Type, L"Windows.UI.Xaml.Controls.Slider");
        if (!main && !heading && !setting && (!e.Name || wcscmp(e.Name, L"AppVolumeLevel"))) return S_OK;
        Guard([&] {
            winrt::com_ptr<::IInspectable> o;
            winrt::check_hresult(site.as<IXamlDiagnostics>()->GetIInspectableFromHandle(e.Handle, o.put()));
            if (heading) {
                if (auto t = o.try_as<XC::TextBlock>()) Row::heading = t;
                return;
            }
            auto s = o.try_as<XC::Slider>();
            if (!s) return;
            // The tree must not change during this call, and the row still needs its data.
            s.Dispatcher().RunAsync(winrt::Windows::UI::Core::CoreDispatcherPriority::Low, [s, main, setting] {
                Guard([&] {
                    const auto label = setting ? SettingsLabel(s) : std::wstring();
                    if (setting && label.empty()) return;
                    SPENT(1);
                    [[maybe_unused]] auto row = AttachRow(s, main || label == L"@main");
#ifdef BETTERMIXER_LOG
                    if (row) { Log(L"rows alive %d", Row::alive); Spent::Report(); SelfTest(row); }
#endif
                });
            });
        });
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE OnElementStateChanged(InstanceHandle, VisualElementState, LPCWSTR) noexcept override {
        return S_OK;
    }
};

struct Factory : winrt::implements<Factory, IClassFactory> {
    HRESULT STDMETHODCALLTYPE CreateInstance(IUnknown* outer, REFIID iid, void** out) noexcept override {
        *out = nullptr;
        if (outer) return CLASS_E_NOAGGREGATION;
        return winrt::make<Addon>().as(iid, out);
    }
    HRESULT STDMETHODCALLTYPE LockServer(BOOL) noexcept override { return S_OK; }
};

STDAPI DllGetClassObject(REFCLSID clsid, REFIID iid, void** out) {
    *out = nullptr;
    if (clsid != CLSID_BetterMixerAddon) return CLASS_E_CLASSNOTAVAILABLE;
    return winrt::make<Factory>().as(iid, out);
}
STDAPI DllCanUnloadNow() { return S_FALSE; }
