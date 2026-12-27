#ifndef INSTAR_VIEW
#define INSTAR_VIEW

#include "Luau/AutocompleteTypes.h"
#include "Luau/ConfigResolver.h"
#include "Luau/FileResolver.h"
#include "Luau/FragmentAutocomplete.h"
#include "aliases.hpp"
#include "fragment.hpp"
#include "rust/cxx.h"
#include "source.hpp"
#include "subject.hpp"
#include "tree.hpp"
#include "world.hpp"

#include <cstdint>
#include <memory>
#include <optional>
#include <string>
#include <unordered_set>
#include <utility>
#include <vector>

namespace instar {
    enum class Aspect : std::uint8_t;
    struct Declaration;
    struct Description;
    struct Field;
    struct Hint;
    struct Place;
    struct Point;
    struct Signature;
    struct Suggestions;

    class View final : private Luau::FileResolver, private Luau::ConfigResolver {
    public:
        View(std::shared_ptr<World> world, Reflections reflections, std::unordered_set<std::shared_ptr<Tree>> trees);

        Description describe(const Place &place, const std::shared_ptr<Source> &source) const;

        Suggestions suggest(const Place &place, const std::shared_ptr<Source> &source) const;

        Description detail(const Place &place, const std::shared_ptr<Source> &source, rust::Str label) const;

        rust::Vec<Signature> signatures(const Place &place, const std::shared_ptr<Source> &source) const;

        rust::Vec<Hint> hints(rust::Str module) const;

        rust::Vec<Field> fields(rust::Str module) const;

        rust::Vec<Declaration>
        origins(rust::Str module, rust::Slice<const Point> points, Aspect aspect, rust::Str member) const;

    private:
        std::optional<Scene> scene(const Place &place, const std::shared_ptr<Source> &source, bool is_whole) const;

        std::optional<Fragment>
        check(const Place &place, const Luau::ModulePtr &stale, const Source &source, Luau::Position end) const;

        Luau::FragmentAutocompleteResult complete(const Place &place, const std::shared_ptr<Source> &source) const;

        std::optional<Luau::AutocompleteEntryMap>
        strings(const std::string &module, const Luau::ExternType *receiver, const std::string &tag) const;

        std::optional<Luau::SourceCode> readSource(const Luau::ModuleName &name) override;

        std::optional<Luau::ModuleInfo> resolveModule(
            const Luau::ModuleInfo *context, Luau::AstExpr *expression, const Luau::TypeCheckLimits &limits
        ) override;

        const Luau::Config &getConfig(const Luau::ModuleName &name, const Luau::TypeCheckLimits &limits) const override;

        void describe_type(Description &result, Luau::TypeId type, const Luau::ScopePtr &scope) const;
        void describe_member(Description &result, const std::optional<Member> &member) const;

        std::shared_ptr<World> world;
        Reflections reflections;

        std::unordered_set<std::shared_ptr<Tree>> trees;

        Aliases aliases;
        Luau::Config configuration;

        mutable Luau::Frontend frontend;

        mutable std::vector<std::pair<Luau::Position, Luau::ModuleName>> imports;
    };
}

#endif
