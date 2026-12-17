#ifndef INSTAR_LUAU_NATIVE_FRONTEND
#define INSTAR_LUAU_NATIVE_FRONTEND

#include "Luau/Frontend.h"
#include "host.hpp"
#include "index.hpp"
#include "rust/cxx.h"

#include <cstddef>
#include <cstdint>
#include <memory>
#include <optional>
#include <set>
#include <stdexcept>
#include <string>
#include <string_view>
#include <unordered_map>
#include <vector>

namespace instar::luau {
    struct Diagnostic;
    struct Flag;
    struct NativeHover;
    struct NativeCompletion;
    struct NativeSignature;
    struct SourceLocation;
    struct Highlight;
    struct Occurrence;
    struct NativeHint;
    struct HintSelector;
    struct Position;
    struct Import;
    struct Exports;

    struct Interrupted : std::runtime_error {
        Interrupted() : std::runtime_error("Analysis interrupted.") {}
    };

    class Frontend {
    public:
        Frontend(const Context &context, rust::Slice<const Flag> settings, const Luau::FrontendOptions &options);
        ~Frontend();

        rust::Vec<Diagnostic> check(rust::Str module);
        void queue(rust::Str module);
        std::size_t checks() const;
        void invalidate(rust::Str module);
        void refresh();
        void clear();
        void environment(const std::string &name);
        const Instances *hierarchy(const std::string &name);
        rust::Vec<NativeHover> hover(rust::Str module, std::uint32_t line, std::uint32_t column);

        rust::Vec<NativeCompletion>
        completion(rust::Str module, std::uint32_t line, std::uint32_t column, bool should_defer);

        rust::Vec<NativeCompletion>
        completion_detail(rust::Str module, std::uint32_t line, std::uint32_t column, std::size_t index);

        rust::Vec<NativeSignature> signatures(rust::Str module, std::uint32_t line, std::uint32_t column);

        rust::Vec<SourceLocation>
        definitions(rust::Str module, std::uint32_t line, std::uint32_t column, bool should_resolve_types);

        rust::Vec<Occurrence>
        occurrences(rust::Str module, std::uint32_t line, std::uint32_t column, bool include_related);

        rust::Vec<SourceLocation>
        callers(rust::Slice<const rust::String> candidates, rust::Str module, std::uint32_t line, std::uint32_t column);

        rust::Vec<Occurrence>
        references(rust::Slice<const rust::String> candidates, rust::Slice<const Occurrence> declarations);

        rust::Vec<Highlight> highlights(rust::Str module);

        rust::Vec<Occurrence> rename(
            rust::Str module, std::uint32_t line, std::uint32_t column, rust::Str name,
            rust::Slice<const rust::String> candidates
        );

        rust::Vec<NativeHint> hints_range(rust::Str module, Position start, Position end, bool is_expanded);
        rust::Vec<NativeHint> hint_subjects(rust::Slice<const HintSelector> selectors);
        rust::Vec<Import> imports(rust::Str module);
        Exports discover(rust::Str module);
        Exports exports(rust::Str module);
        rust::String require_path(rust::Str module, rust::Str target);
        std::shared_ptr<Luau::FrontendCancellationToken> cancellation() const;

    private:
        void initialize();
        rust::Vec<Diagnostic> analyze(rust::Str module, std::vector<std::string> &names, bool should_diagnose);
        const std::string &semantic_text(const std::string &name);
        void dirty(const std::string &name);
        void trace(const std::string &module, rust::Vec<Import> *imports);

        std::set<std::string> dependents(
            rust::Slice<const rust::String> candidates, const std::set<std::string> &roots,
            const std::vector<std::string_view> &properties
        );

        std::vector<std::string> prepare(rust::Str module, bool needs_internal_types = true);
        const Index &indexed(const std::string &name);

        std::optional<Declaration> lookup(
            const Luau::Module &module, const Luau::SourceModule &source, Luau::Position position,
            bool should_resolve_types
        );

        rust::Vec<NativeCompletion> complete(
            rust::Str module, std::uint32_t line, std::uint32_t column, std::optional<std::size_t> selected,
            bool should_defer
        );

        const Context &callbacks;
        Flags flags;
        Host host;
        Luau::FrontendOptions options;
        std::unique_ptr<Luau::Frontend> frontend;
        std::unordered_map<std::string, rust::Vec<Diagnostic>> environments;
        std::unordered_map<std::string, Index> indexes;
        std::unordered_map<std::string, std::set<std::string, std::less<>>> keys;
        std::string text_module;
        std::string text_source;
    };

    std::unique_ptr<Frontend> create(const Context &host, bool should_retain_types);
}

#endif
