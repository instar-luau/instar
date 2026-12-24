#ifndef INSTAR_MONITOR
#define INSTAR_MONITOR

#include "Luau/Cancellation.h"

#include <atomic>
#include <cstddef>
#include <memory>

namespace instar {
    class Monitor {
    public:
        void cancel() const {
            token->cancel();
        }

        bool is_cancelled() const {
            return token->requested();
        }

        std::size_t completed() const {
            return done.load(std::memory_order_relaxed);
        }

        std::size_t total() const {
            return count.load(std::memory_order_relaxed);
        }

        void advance(std::size_t completed, std::size_t total) const {
            count.store(total, std::memory_order_relaxed);
            done.store(completed, std::memory_order_relaxed);
        }

        std::shared_ptr<Luau::FrontendCancellationToken> cancellation() const {
            return token;
        }

    private:
        std::shared_ptr<Luau::FrontendCancellationToken> token = std::make_shared<Luau::FrontendCancellationToken>();
        mutable std::atomic<std::size_t> done = 0;
        mutable std::atomic<std::size_t> count = 0;
    };

    inline std::shared_ptr<Monitor> monitor() {
        return std::make_shared<Monitor>();
    }
}

#endif
