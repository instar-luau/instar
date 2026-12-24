#ifndef INSTAR_QUEUE
#define INSTAR_QUEUE

#include <condition_variable>
#include <deque>
#include <functional>
#include <memory>
#include <mutex>
#include <vector>

namespace instar {
    class Queue {
    public:
        void push(std::vector<std::function<void()>> tasks) const;
        void work() const;
        void close() const;

    private:
        mutable std::mutex mutex;
        mutable std::condition_variable available;
        mutable std::deque<std::function<void()>> pending;
        mutable bool is_closed = false;
    };

    std::unique_ptr<Queue> queue();
}

#endif
