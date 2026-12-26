#ifndef INSTAR_PROGRAM
#define INSTAR_PROGRAM

#include "Luau/Config.h"
#include "Luau/ConfigResolver.h"
#include "Luau/FileResolver.h"
#include "Luau/Frontend.h"
#include "monitor.hpp"
#include "queue.hpp"
#include "rust/cxx.h"
#include "sides.hpp"
#include "source.hpp"
#include "tree.hpp"
#include "view.hpp"
#include "world.hpp"

#include <cstddef>
#include <memory>
#include <optional>
#include <string>
#include <unordered_map>
#include <vector>

namespace instar {
    struct Environment;
    struct Module;
    struct Report;

    class Program final : private Luau::FileResolver, private Luau::ConfigResolver {
    public:
        explicit Program(bool retains_types);

        rust::Vec<Report> declare(const Environment &environment);

        void plant(rust::Str environment, rust::Str tree, rust::Slice<const Instance> instances);
        void insert(const Module &module, const std::shared_ptr<Source> &source);
        void remove(rust::Str name);

        void check(rust::Slice<const rust::String> names, const Queue &queue, const Monitor &monitor);

        bool is_outdated(rust::Str name) const;

        rust::Vec<Report> reports(rust::Slice<const rust::String> names);

        std::shared_ptr<View> view() const;

        void prune();

    private:
        struct Entry {
            std::string path;
            std::string label;
            Luau::Config configuration;

            std::vector<const char *> globals;

            std::shared_ptr<Tree> tree;
            std::size_t instance;

            Runtime runtime;
            Luau::ErrorVec absences;
            Luau::ErrorVec misuses;
        };

        std::optional<Luau::SourceCode> readSource(const Luau::ModuleName &name) override;
        std::string getHumanReadableModuleName(const Luau::ModuleName &name) const override;
        const Luau::Config &getConfig(const Luau::ModuleName &name, const Luau::TypeCheckLimits &limits) const override;

        void invalidate(const Luau::ModuleName &name);
        void detach(Luau::SourceNode &node);

        std::shared_ptr<World> world;
        Luau::Frontend &frontend;
        Reflections reflections;
        std::unordered_map<Luau::ModuleName, Entry> entries;
        std::unordered_map<std::string, std::shared_ptr<Tree>> trees;
        Luau::Config fallback;
    };

    std::unique_ptr<Program> program(bool retains_types);
}

#endif
