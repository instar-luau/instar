#include "writer.hpp"

#include "Luau/Type.h"
#include "Luau/TypePack.h"

#include <cstddef>
#include <utility>

namespace instar {
    namespace {
        constexpr std::size_t maximum_length = 16384;
    }

    Writer::Writer(Luau::ScopePtr scope) {
        options.scope = std::move(scope);
        options.functionTypeArguments = true;
        options.hideTableKind = true;
        options.hideTableAliasExpansions = true;
        options.ignoreSyntheticName = true;
        options.maxTypeLength = maximum_length;
        options.maxTableLength = 0;
    }

    rust::String Writer::type(Luau::TypeId type) {
        return rust::String::lossy(Luau::toStringDetailed(type, options).name);
    }

    rust::String Writer::definition(Luau::TypeId type) {
        type = Luau::follow(type);
        Luau::Type unnamed = type->clone();

        if (auto *table = Luau::get_if<Luau::TableType>(&unnamed.ty)) {
            table->name.reset();
            table->syntheticName.reset();
            type = &unnamed;
        } else if (auto *metatable = Luau::get_if<Luau::MetatableType>(&unnamed.ty)) {
            metatable->syntheticName.reset();
            type = &unnamed;
        }

        options.useLineBreaks = true;
        auto text = this->type(type);
        options.useLineBreaks = false;

        return text;
    }

    rust::String Writer::pack(Luau::TypePackId pack) {
        return rust::String::lossy(Luau::toStringDetailed(pack, options).name);
    }

    rust::String Writer::returns(Luau::TypePackId pack) {
        auto text = Luau::toStringDetailed(pack, options).name;
        const auto size = Luau::size(pack);

        const bool is_list = size > 1 || (size == 1 && !Luau::finite(pack));

        return rust::String::lossy(is_list ? "(" + text + ")" : text);
    }

    rust::String Writer::function(const Luau::FunctionType &function) {
        options.hideFunctionSelfArgument = function.hasSelf;
        options.useLineBreaks = true;
        auto text = Luau::toStringNamedFunction("", function, options);
        options.useLineBreaks = false;

        return rust::String::lossy(text);
    }

    rust::String signature(Luau::TypeId type) {
        Luau::ToStringOptions options;

        return rust::String::lossy(Luau::toStringDetailed(type, options).name);
    }
}
