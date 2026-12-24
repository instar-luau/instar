#ifndef INSTAR_WORLD
#define INSTAR_WORLD

#include "Luau/Frontend.h"
#include "catalog.hpp"

#include <memory>
#include <mutex>
#include <set>
#include <string>
#include <unordered_map>
#include <vector>

namespace instar {
    struct Reflection {
        std::shared_ptr<const Catalog> catalog;
        std::shared_ptr<const std::vector<std::string>> palette;
    };

    using Reflections = std::unordered_map<std::string, Reflection>;

    struct World {
        World(Luau::FileResolver *files, Luau::ConfigResolver *settings)
            : frontend(Luau::SolverMode::New, files, settings) {}

        Luau::Frontend frontend;

        std::vector<Luau::ModulePtr> libraries;

        std::set<std::string> globals;

        std::mutex mutex;
    };
}

#endif
