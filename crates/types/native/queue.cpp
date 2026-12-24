#include "queue.hpp"

#include <iterator>
#include <utility>

namespace instar {
    void Queue::push(std::vector<std::function<void()>> tasks) const {
        {
            const std::lock_guard<std::mutex> lock(mutex);

            pending.insert(pending.end(), std::make_move_iterator(tasks.begin()), std::make_move_iterator(tasks.end()));
        }

        available.notify_all();
    }

    void Queue::work() const {
        std::unique_lock<std::mutex> lock(mutex);

        while (true) {
            available.wait(lock, [this] { return is_closed || !pending.empty(); });

            if (pending.empty()) {
                return;
            }

            const auto task = std::move(pending.front());
            pending.pop_front();
            lock.unlock();
            task();
            lock.lock();
        }
    }

    void Queue::close() const {
        {
            const std::lock_guard<std::mutex> lock(mutex);
            is_closed = true;
        }

        available.notify_all();
    }

    std::unique_ptr<Queue> queue() {
        return std::make_unique<Queue>();
    }
}
