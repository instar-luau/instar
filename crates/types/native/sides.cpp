#include "sides.hpp"

#include "Luau/Ast.h"
#include "Luau/Type.h"
#include "instar-types/src/bridge.rs.h"
#include "subject.hpp"

#include <string>
#include <utility>

namespace instar {
    namespace {
        class Reviewer final : public Luau::AstVisitor {
        public:
            using Luau::AstVisitor::visit;

            Reviewer(const Luau::Module &module, const char *other) : module(module), other(other) {}

            bool visit(Luau::AstExprIndexName *node) override {
                review(*node->expr, node->index.value, node->indexLocation);

                return true;
            }

            bool visit(Luau::AstExprIndexExpr *node) override {
                if (const auto *key = node->index->as<Luau::AstExprConstantString>()) {
                    review(*node->expr, {key->value.data, key->value.size}, key->location);
                }

                return true;
            }

            Luau::ErrorVec errors;

        private:
            void review(const Luau::AstExpr &receiver, const std::string &name, Luau::Location location) {
                const auto *type = module.astTypes.find(&receiver);

                if (!type) {
                    return;
                }

                if (const auto *external = Luau::get<Luau::ExternType>(Luau::follow(*type));
                    external && Luau::hasTag(*type, other)) {
                    errors.push_back(reject_side("`" + external->name + "`", other, location, module.name));

                    return;
                }

                const auto member = find_member(*type, name);

                if (member && Luau::hasTag(*member->property, other)) {
                    errors.push_back(reject_side("`" + name + "`", other, location, module.name));
                }
            }

            const Luau::Module &module;
            const char *other;
        };
    }

    Luau::ErrorVec review_sides(const Luau::SourceModule &source, const Luau::Module &module, Runtime runtime) {
        if (runtime == Runtime::Shared) {
            return {};
        }

        Reviewer reviewer(module, runtime == Runtime::Client ? SERVER : CLIENT);
        source.root->visit(&reviewer);

        return std::move(reviewer.errors);
    }

    Luau::TypeError
    reject_side(std::string subject, const char *side, Luau::Location location, const Luau::ModuleName &module) {
        const auto *reason = side == CLIENT ? " only works on clients, but this code runs on the server."
                                            : " only works on the server, but this code runs on clients.";

        return {location, module, Luau::GenericError{std::move(subject) + reason}};
    }
}
