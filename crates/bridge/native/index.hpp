#ifndef INSTAR_LUAU_NATIVE_INDEX
#define INSTAR_LUAU_NATIVE_INDEX

#include "Luau/Frontend.h"
#include "Luau/Module.h"
#include "instar-bridge/src/bridge.rs.h"

#include <cstdint>
#include <optional>
#include <set>
#include <string>
#include <unordered_set>
#include <vector>

namespace instar::luau {
    class Host;

    class TypeArgumentVisitor : public Luau::AstVisitor {
    public:
        bool visit(Luau::AstExprCall *node) override;
    };

    class BindingVisitor : public TypeArgumentVisitor {
    public:
        using TypeArgumentVisitor::visit;
        virtual bool visit(Luau::AstNode *node) override = 0;
        bool visit(Luau::AstStatFor *node) override;
        bool visit(Luau::AstStatForIn *node) override;
        bool visit(Luau::AstExprFunction *node) override;

    private:
        virtual void binding(Luau::AstLocal *local) = 0;
    };

    struct Declaration {
        std::string identity;
        Luau::Location location;
    };

    enum class BindingKind : std::uint8_t { Local, Type, Property, Global };

    struct Entry {
        Luau::Location location;
        Declaration declaration;
        OccurrenceRole role;
        bool is_type_namespace = false;
        BindingKind kind;
        std::string name;
        bool is_editable = true;
    };

    struct BuiltinLocation {
        Luau::Location location;
        bool is_library = false;
    };

    struct Index {
        Index(Luau::Frontend &frontend, const Luau::Module &module, const Luau::SourceModule &source);

        std::vector<Entry> entries;
        std::unordered_set<std::string> names;
        std::unordered_set<std::string> properties;
        std::vector<BuiltinLocation> builtins;
    };

    std::set<std::string, std::less<>> property_names(const Luau::SourceModule &source);
    Index index(Luau::Frontend &frontend, const Luau::Module &module, const Luau::SourceModule &source);
    const Entry *at(const std::vector<Entry> &entries, Luau::Position position);
    bool is_same_declaration(const Host &host, const Declaration &left, const Declaration &right);
    std::optional<Declaration> definition(Luau::TypeId type, unsigned depth = 0);
    std::optional<Declaration> property_declaration(Luau::TypeId type, const std::string &name);
    Luau::TypeId local_type(const Luau::Module &module, Luau::AstLocal *local);

    std::optional<Declaration> alias_declaration(
        Luau::Frontend &frontend, const Luau::Module &module, Luau::Position position, const std::string &name,
        std::optional<Luau::AstName> prefix = std::nullopt
    );

    std::optional<Declaration>
    annotation_declaration(Luau::Frontend &frontend, const Luau::Module &module, Luau::AstType *annotation);
}

#endif
