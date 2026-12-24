#ifndef INSTAR_ALIASES
#define INSTAR_ALIASES

#include "Luau/Module.h"
#include "Luau/Type.h"

#include <string>
#include <unordered_map>

namespace instar {
    class Aliases {
    public:
        void add(const Luau::Module &module);

        const Luau::TableType *find_declared(const Luau::TableType &table) const;

    private:
        std::unordered_multimap<std::string, const Luau::TableType *> tables;
    };
}

#endif
