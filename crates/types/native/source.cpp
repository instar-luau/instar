#include "source.hpp"

#include "Luau/Frontend.h"
#include "Luau/Parser.h"
#include "flags.hpp"

#include <algorithm>
#include <string>
#include <string_view>
#include <utility>

namespace instar {
    namespace {
        class Requires final : public Luau::AstVisitor {
        public:
            using Luau::AstVisitor::visit;

            explicit Requires(std::vector<Call> &calls) : calls(calls) {}

            bool visit(Luau::AstExprTypeAssertion *) override {
                return false;
            }

            bool visit(Luau::AstExprCall *call) override {
                const auto *callee = call->func->as<Luau::AstExprGlobal>();

                if (callee && callee->name == "require" && call->args.size > 0) {
                    calls.push_back({call, 0});
                }

                return true;
            }

            bool visit(Luau::AstType *) override {
                return true;
            }

            bool visit(Luau::AstTypePack *) override {
                return true;
            }

        private:
            std::vector<Call> &calls;
        };

        void blank(std::string &text) {
            std::size_t start = 0;

            if (text.compare(0, 3, "\xef\xbb\xbf") == 0) {
                text.replace(0, 3, "   ");
                start = 3;
            }

            if (text.compare(start, 2, "#!") == 0) {
                const auto end = std::min(text.find('\n', start), text.size());
                text.replace(start, end - start, end - start, ' ');
            }
        }

        void locate(std::vector<Call> &calls, std::string_view text) {
            std::size_t start = 0;
            unsigned int line = 0;

            const auto position = [](const Call &call) { return call.expression->args.data[0]->location.begin; };

            std::sort(calls.begin(), calls.end(), [&](const Call &left, const Call &right) {
                return position(left) < position(right);
            });

            for (auto &call : calls) {
                for (; line < position(call).line; ++line) {
                    start = text.find('\n', start) + 1;
                }

                call.argument = start + position(call).column;
            }
        }
    }

    std::shared_ptr<Source> parse(rust::Str input, bool is_definition) {
        reset_flags();

        std::string adjusted;
        std::string_view text(input.data(), input.size());

        if (text.compare(0, 2, "#!") == 0 || text.compare(0, 3, "\xef\xbb\xbf") == 0) {
            adjusted = text;
            blank(adjusted);
            text = adjusted;
        }

        Luau::ParseOptions options;
        options.allowDeclarationSyntax = is_definition;
        options.captureComments = true;

        auto source = std::make_shared<Source>();
        auto &module = source->module;
        auto parsed = Luau::Parser::parse(text.data(), text.size(), *module.names, *module.allocator, options);

        if (parsed.root) {
            module.root = parsed.root;
            module.mode = Luau::parseMode(parsed.hotcomments);
        } else {
            module.root =
                module.allocator->alloc<Luau::AstStatBlock>(Luau::Location{}, Luau::AstArray<Luau::AstStat *>{});

            module.mode = Luau::Mode::NoCheck;
        }

        module.parseErrors = std::move(parsed.errors);
        module.hotcomments = std::move(parsed.hotcomments);
        module.commentLocations = std::move(parsed.commentLocations);

        Requires visitor(source->calls);
        module.root->visit(&visitor);
        locate(source->calls, text);
        source->text = std::move(adjusted);

        return source;
    }
}
