#pragma once
#include <windows.h>
#include <condition_variable>
#include <deque>
#include <functional>
#include <mutex>
#include <optional>
#include <string>
#include <thread>

// Talks to the background app on its own thread, so the panel never waits.
class Link {
public:
    struct Answer { double percent; bool cannot_boost; };
    using Reply = std::function<void(std::optional<Answer>)>;

    static Link& Get() {
        static Link* l = new Link;  // lives as long as the panel does
        return *l;
    }
    void Read(std::wstring label, Reply r) { Push({std::move(label), {}, std::move(r)}); }
    void Write(std::wstring label, double percent, Reply r) { Push({std::move(label), percent, std::move(r)}); }

private:
    struct Job { std::wstring label; std::optional<double> set; Reply reply; };
    std::mutex m_;
    std::condition_variable cv_;
    std::deque<Job> jobs_;
    HANDLE pipe_ = INVALID_HANDLE_VALUE;

    Link() { std::thread([this] { Run(); }).detach(); }

    void Push(Job j) {
        {
            std::lock_guard lock(m_);
            // While dragging only the newest value matters.
            for (auto& q : jobs_)
                if (q.set.has_value() == j.set.has_value() && q.label == j.label) { q = std::move(j); return; }
            jobs_.push_back(std::move(j));
        }
        cv_.notify_one();
    }

    void Run() {
        for (;;) {
            Job j;
            {
                std::unique_lock lock(m_);
                cv_.wait(lock, [&] { return !jobs_.empty(); });
                j = std::move(jobs_.front());
                jobs_.pop_front();
            }
            std::wstring label = j.label;
            for (auto& c : label) if (c < 32) c = L' ';
            char num[40] = "";
            if (j.set) sprintf_s(num, "%.6f\t", *j.set);
            std::string line = (j.set ? "SET\t" : "GET\t") + std::string(num) + Utf8(label) + "\n";
            auto r = Ask(line);
            try { j.reply(r); } catch (...) {}
        }
    }

    static std::string Utf8(std::wstring const& w) {
        int n = WideCharToMultiByte(CP_UTF8, 0, w.data(), (int)w.size(), nullptr, 0, nullptr, nullptr);
        std::string s(n, 0);
        WideCharToMultiByte(CP_UTF8, 0, w.data(), (int)w.size(), s.data(), n, nullptr, nullptr);
        return s;
    }

    std::optional<Answer> Ask(std::string const& line) {
        for (int attempt = 0; attempt < 2; attempt++) {
            if (pipe_ == INVALID_HANDLE_VALUE)
                pipe_ = CreateFileW(L"\\\\.\\pipe\\bettermixer", GENERIC_READ | GENERIC_WRITE, 0, nullptr, OPEN_EXISTING,
                                    SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION, nullptr);
            if (pipe_ == INVALID_HANDLE_VALUE) return {};
            DWORD n = 0;
            if (WriteFile(pipe_, line.data(), (DWORD)line.size(), &n, nullptr)) {
                std::string in;
                char c;
                while (in.size() < 200 && ReadFile(pipe_, &c, 1, &n, nullptr) && n == 1) {
                    if (c == '\n') {
                        double v;
                        if (sscanf_s(in.c_str(), "LEVEL\t%lf", &v) == 1)
                            return Answer{v, in.find("\tcannot") != in.npos};
                        return {};
                    }
                    in += c;
                }
            }
            CloseHandle(pipe_);  // the background app restarted: try once more
            pipe_ = INVALID_HANDLE_VALUE;
        }
        return {};
    }
};
