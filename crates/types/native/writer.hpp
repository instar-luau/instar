#ifndef INSTAR_WRITER
#define INSTAR_WRITER

#include "Luau/Scope.h"
#include "Luau/ToString.h"
#include "rust/cxx.h"

#include <string>

namespace instar {
    class Writer {
    public:
        explicit Writer(Luau::ScopePtr scope);

        rust::String type(Luau::TypeId type);

        rust::String definition(Luau::TypeId type);

        rust::String pack(Luau::TypePackId pack);

        rust::String returns(Luau::TypePackId pack);

        rust::String function(const Luau::FunctionType &function);

    private:
        Luau::ToStringOptions options;
    };

    rust::String signature(Luau::TypeId type);
}

#endif
