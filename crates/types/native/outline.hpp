#ifndef INSTAR_OUTLINE
#define INSTAR_OUTLINE

#include "Luau/Ast.h"
#include "Luau/Module.h"
#include "Luau/Type.h"

#include <vector>

namespace instar {
    using Members = Luau::ExternType::Props;

    Members members(Luau::TypeId type, unsigned depth = 0);

    void
    outline(Luau::Module &module, const std::vector<Luau::AstNode *> &ancestry, const Luau::BuiltinTypes &builtins);
}

#endif
