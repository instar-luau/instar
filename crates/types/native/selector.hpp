#ifndef INSTAR_SELECTOR
#define INSTAR_SELECTOR

#include <optional>
#include <string_view>
#include <vector>

namespace instar {
    using Alternatives = std::vector<std::vector<std::string_view>>;

    std::optional<Alternatives> read_selector(std::string_view text);
}

#endif
