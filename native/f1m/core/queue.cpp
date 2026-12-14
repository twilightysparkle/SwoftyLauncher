#include "queue.hpp"

namespace f1m {

void GameQueue::set_available(bool on, std::string why)
{
    std::lock_guard<std::mutex> lock(m_);
    on_ = on;
    why_ = on ? std::string() : (why.empty() ? std::string("engine.tick") : std::move(why));
}

bool GameQueue::available() const
{
    std::lock_guard<std::mutex> lock(m_);
    return on_;
}

Status GameQueue::post(std::function<void()> job)
{
    std::lock_guard<std::mutex> lock(m_);
    if (!on_)
        return Status::unavailable(why_);
    if (!job)
        return Status::refused("no job");
    jobs_.push_back(std::move(job));
    return Status::good();
}

size_t GameQueue::drain(size_t max)
{
    size_t ran = 0;
    while (ran < max) {
        std::function<void()> job;
        {
            std::lock_guard<std::mutex> lock(m_);
            if (jobs_.empty())
                break;
            job = std::move(jobs_.front());
            jobs_.pop_front();
        }
        job();
        ran++;
    }
    return ran;
}

size_t GameQueue::pending() const
{
    std::lock_guard<std::mutex> lock(m_);
    return jobs_.size();
}

GameQueue &game_queue()
{
    static GameQueue *q = new GameQueue;
    return *q;
}

} // namespace f1m
