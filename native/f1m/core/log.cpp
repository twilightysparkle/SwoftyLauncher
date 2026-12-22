#include "log.hpp"

#include <chrono>
#include <cstdarg>
#include <ctime>
#include <system_error>

namespace f1m {

bool Log::open(const std::filesystem::path &file)
{
    std::lock_guard<std::mutex> lock(m_);
    if (f_)
        std::fclose(f_);
    f_ = nullptr;
    std::error_code ec;
    std::filesystem::create_directories(file.parent_path(), ec);
    if (std::filesystem::exists(file, ec)) {
        auto old = file;
        old.replace_extension(".1.log");
        std::filesystem::rename(file, old, ec);
        std::filesystem::remove(file, ec);
    }
#if defined(_WIN32)
    f_ = _wfopen(file.c_str(), L"ab");
#else
    f_ = std::fopen(file.c_str(), "ab");
#endif
    path_ = f_ ? file : std::filesystem::path();
    return f_ != nullptr;
}

void Log::close()
{
    std::lock_guard<std::mutex> lock(m_);
    if (f_)
        std::fclose(f_);
    f_ = nullptr;
}

std::filesystem::path Log::path() const
{
    std::lock_guard<std::mutex> lock(m_);
    return path_;
}

void Log::set_sink(std::function<void(const std::string &)> sink)
{
    std::lock_guard<std::mutex> lock(m_);
    sink_ = std::move(sink);
}

void Log::put(std::string_view text)
{
    auto now = std::chrono::system_clock::now();
    auto ms = std::chrono::duration_cast<std::chrono::milliseconds>(now.time_since_epoch()).count();
    std::time_t secs = static_cast<std::time_t>(ms / 1000);
    std::tm tm{};
#if defined(_WIN32)
    gmtime_s(&tm, &secs);
#else
    gmtime_r(&secs, &tm);
#endif
    char stamp[32];
    std::snprintf(stamp, sizeof stamp, "%02d:%02d:%02d.%03d ", tm.tm_hour, tm.tm_min, tm.tm_sec, static_cast<int>(ms % 1000));
    std::string line = stamp;
    line.append(text);
    std::lock_guard<std::mutex> lock(m_);
    if (f_) {
        std::fwrite(line.data(), 1, line.size(), f_);
        std::fwrite("\n", 1, 1, f_);
        std::fflush(f_);
    }
    if (sink_)
        sink_(std::string(text));
}

void Log::line(const char *fmt, ...)
{
    char buf[2048];
    va_list ap;
    va_start(ap, fmt);
    int n = std::vsnprintf(buf, sizeof buf, fmt, ap);
    va_end(ap);
    if (n < 0)
        return;
    put(std::string_view(buf, static_cast<size_t>(n) < sizeof buf ? static_cast<size_t>(n) : sizeof buf - 1));
}

Log &log()
{
    static Log *l = new Log;
    return *l;
}

} // namespace f1m
