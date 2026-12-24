#include "finding.hpp"

#include "instar-types/src/bridge.rs.h"

namespace instar {
    Report report(const Luau::TypeError &error, const std::string &path, Luau::FileResolver &files) {
        const auto &[begin, end] = error.location;

        return {path,
            begin.line,
            begin.column,
            end.line,
            end.column,
            error.code(),
            Luau::toString(error, Luau::TypeErrorToStringOptions{&files})};
    }
}
