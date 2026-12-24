#ifndef INSTAR_SUBJECT
#define INSTAR_SUBJECT

#include "Luau/Ast.h"
#include "Luau/Module.h"
#include "aliases.hpp"

#include <optional>
#include <string>
#include <vector>

namespace instar {
    struct Scene {
        Luau::ModulePtr module;
        Luau::AstNode *root;

        std::vector<Luau::AstNode *> ancestry;

        Luau::ScopePtr scope(Luau::Position position) const;
        Luau::TypeId type(const Luau::AstExpr *expression) const;
        Luau::TypeId type(Luau::AstLocal *local) const;
    };

    struct Subject {
        Luau::Location location;
        Luau::TypeId type = nullptr;
        Luau::TypePackId pack = nullptr;

        Luau::TypeId receiver = nullptr;
        std::string name;

        const Luau::AstExpr *expression = nullptr;

        bool is_alias = false;
        std::vector<Luau::TypeId> types;
        std::vector<Luau::TypePackId> packs;
    };

    struct Member {
        const Luau::Property *property;
        Luau::TypeId owner;
    };

    struct Origin {
        std::string module;
        Luau::Location location;
    };

    std::optional<Subject> find_subject(const Scene &scene, Luau::Position position);

    std::optional<Member> find_member(Luau::TypeId type, const std::string &name, unsigned depth = 0);

    std::optional<Origin> find_origin(const Member &member, const Aliases &aliases);

    std::optional<Origin> find_origin(Luau::TypeId type, const Aliases &aliases);

    std::vector<Luau::TypeId> functions(Luau::TypeId type);
}

#endif
