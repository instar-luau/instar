#ifndef INSTAR_SOURCE
#define INSTAR_SOURCE

#include "Luau/Ast.h"
#include "Luau/Module.h"
#include "rust/cxx.h"

#include <cstddef>
#include <memory>
#include <string>
#include <vector>

namespace instar {
    struct Call {
        const Luau::AstExprCall *expression;

        std::size_t argument;
    };

    struct Source {
        Luau::SourceModule module;

        std::vector<Call> calls;

        std::string text;
    };

    std::shared_ptr<Source> parse(rust::Str text, bool is_definition);
}

#endif
