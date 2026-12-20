#pragma once

namespace f1m {

inline constexpr int REENTRY_LIMIT = 32;

class Reentry {
public:
    explicit Reentry(int &depth) : depth_(depth), level_(++depth) {}
    ~Reentry() { --depth_; }
    Reentry(const Reentry &) = delete;
    Reentry &operator=(const Reentry &) = delete;

    int level() const { return level_; }
    bool outermost() const { return level_ == 1; }
    bool tripped() const { return level_ > REENTRY_LIMIT; }

private:
    int &depth_;
    int level_;
};

template <typename Tag> struct ReentryDepth {
    static inline thread_local int value = 0;
};

inline bool reentry_cut(const Reentry &in, const char *hook, void (*report)(const char *, int))
{
    if (!in.tripped())
        return false;
    if (in.level() == REENTRY_LIMIT + 1 && report)
        report(hook, REENTRY_LIMIT);
    return true;
}

} // namespace f1m
