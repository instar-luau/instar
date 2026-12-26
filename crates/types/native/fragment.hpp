#ifndef INSTAR_FRAGMENT
#define INSTAR_FRAGMENT

#include "Luau/Ast.h"
#include "Luau/Frontend.h"
#include "Luau/Location.h"
#include "Luau/Module.h"
#include "Luau/Scope.h"
#include "source.hpp"

#include <optional>
#include <string_view>
#include <vector>

namespace instar {
    struct Region {
        std::string_view text;
        Luau::Position changed;
        Luau::Position cursor;
        Luau::Position end;
    };

    struct Fragment {
        Luau::ModulePtr module;
        Luau::ScopePtr root;
        Luau::ScopePtr scope;
        std::vector<Luau::AstNode *> ancestry;
    };

    Luau::AstExprCall *find_call(const std::vector<Luau::AstNode *> &ancestry, Luau::Position position);

    Luau::Position find_end(const std::vector<Luau::AstNode *> &ancestry, Luau::Position cursor);

    std::optional<Fragment>
    check_fragment(Luau::Frontend &frontend, const Luau::ModulePtr &stale, const Source &source, const Region &region);
}

#endif
