#include "exports.hpp"

#include "Luau/TypePack.h"
#include "frontend.hpp"
#include "host.hpp"
#include "index.hpp"
#include "types.hpp"

#include <algorithm>
#include <map>
#include <optional>
#include <set>
#include <unordered_map>
#include <unordered_set>
#include <utility>

namespace instar::luau {
    namespace {
        using Members = std::map<std::string, bool>;
        using Types = std::map<std::string, std::pair<std::string, std::string>>;

        class ContextUse final : public TypeArgumentVisitor {
        public:
            bool visit(Luau::AstExprGlobal *node) override {
                if (node->name == "script" || node->name == "game" || node->name == "workspace" ||
                    node->name == "require") {
                    contextual = true;
                }

                return false;
            }

            bool visit(Luau::AstNode *) override {
                return !contextual;
            }

            bool visit(Luau::AstType *) override {
                return !contextual;
            }

            bool visit(Luau::AstTypePack *) override {
                return !contextual;
            }

            bool contextual = false;
        };

        class Surface final : public Luau::AstVisitor {
        public:
            std::optional<Exports> collect(Luau::AstStatBlock &root, PresentationBudget &budget) {
                const auto body = root.body;
                const auto *last = body.size ? body.data[body.size - 1]->as<Luau::AstStatReturn>() : nullptr;

                const auto *value = last && last->list.size ? last->list.data[0] : nullptr;
                const auto *table = value ? value->as<Luau::AstExprTable>() : nullptr;

                if (last && last->list.size > 1) {
                    return std::nullopt;
                }

                if (value && !table && !value->is<Luau::AstExprFunction>()) {
                    const auto *local = value->as<Luau::AstExprLocal>();

                    if (!local || local->local->annotation) {
                        return std::nullopt;
                    }

                    target = local->local;
                }

                for (auto *statement : body) {
                    budget.check();

                    if (statement == last) {
                        break;
                    }

                    if (const auto *declaration = statement->as<Luau::AstStatLocal>()) {
                        if (declaration->isExported) {
                            return std::nullopt;
                        }

                        if (declaration->vars.size == 1 && declaration->values.size == 1) {
                            const auto *binding = declaration->vars.data[0];
                            const auto *initial = declaration->values.data[0];

                            if (binding == target) {
                                table = initial->as<Luau::AstExprTable>();

                                if (!table) {
                                    return std::nullopt;
                                }
                            } else if (!binding->annotation) {
                                locals.emplace(binding, classify(initial));
                            }
                        }
                    } else if (const auto *function = statement->as<Luau::AstStatLocalFunction>()) {
                        if (function->name->isExported) {
                            return std::nullopt;
                        }

                        locals.emplace(function->name, ExportKind::Function);
                    } else if (const auto *alias = statement->as<Luau::AstStatTypeAlias>(); alias && alias->exported) {
                        if (alias->generics.size || alias->genericPacks.size) {
                            return std::nullopt;
                        }

                        result.types.push_back({alias->name.value, {}, {}});
                    } else if (statement->is<Luau::AstStatTypeFunction>() || statement->is<Luau::AstStatClass>() ||
                               statement->is<Luau::AstStatDeclareExternType>()) {
                        return std::nullopt;
                    }

                    top = statement;
                    statement->visit(this);

                    if (!valid) {
                        return std::nullopt;
                    }
                }

                if (!table) {
                    if (target) {
                        return std::nullopt;
                    }

                    return std::move(result);
                }

                for (const auto &item : table->items) {
                    if (!item.key) {
                        continue;
                    }

                    const auto *key = item.key->as<Luau::AstExprConstantString>();

                    if (!key || !fields.emplace(std::string(key->value.data, key->value.size), item.value).second) {
                        return std::nullopt;
                    }
                }

                for (const auto &[name, expression] : fields) {
                    auto kind = classify(expression);

                    if (const auto *reference = expression->as<Luau::AstExprLocal>()) {
                        if (const auto found = locals.find(reference->local); found != locals.end()) {
                            kind = found->second;
                        }
                    }

                    result.members.push_back({name, kind});
                }

                return std::move(result);
            }

        private:
            static ExportKind classify(const Luau::AstExpr *field) {
                if (field->is<Luau::AstExprFunction>()) {
                    return ExportKind::Function;
                }

                if (field->is<Luau::AstExprTable>() || field->is<Luau::AstExprConstantString>() ||
                    field->is<Luau::AstExprConstantNumber>() || field->is<Luau::AstExprConstantBool>() ||
                    field->is<Luau::AstExprConstantNil>()) {
                    return ExportKind::Value;
                }

                return ExportKind::Unresolved;
            }

            bool visit(Luau::AstExprFunction *node) override {
                if (target && target->location.begin < node->location.begin && !nested) {
                    nested = true;
                    node->body->visit(this);
                    nested = false;

                    return false;
                }

                return nested;
            }

            bool visit(Luau::AstStatReturn *) override {
                valid = valid && nested;

                return valid;
            }

            bool visit(Luau::AstExprLocal *node) override {
                if (node->local == target) {
                    valid = false;
                }

                return false;
            }

            bool visit(Luau::AstExprIndexName *node) override {
                return !matches(node->expr);
            }

            bool visit(Luau::AstStatAssign *node) override {
                for (size_t index = 0; index < node->vars.size; ++index) {
                    auto *variable = node->vars.data[index];

                    if (const auto *local = variable->as<Luau::AstExprLocal>()) {
                        locals.erase(local->local);
                    }

                    assign(
                        node,
                        variable->as<Luau::AstExprIndexName>(),
                        index < node->values.size ? node->values.data[index] : nullptr
                    );
                }

                return valid;
            }

            bool visit(Luau::AstStatFunction *node) override {
                assign(node, node->name->as<Luau::AstExprIndexName>(), node->func);

                return valid;
            }

            bool matches(const Luau::AstExpr *expression) const {
                const auto *local = expression->as<Luau::AstExprLocal>();

                return local && local->local == target;
            }

            void
            assign(const Luau::AstStat *statement, const Luau::AstExprIndexName *property, const Luau::AstExpr *value) {
                if (property && matches(property->expr)) {
                    valid = valid && statement == top && value && fields.emplace(property->index.value, value).second;
                }
            }

            const Luau::AstLocal *target = nullptr;
            const Luau::AstStat *top = nullptr;
            bool valid = true;
            bool nested = false;
            std::map<std::string, const Luau::AstExpr *> fields;
            std::unordered_map<const Luau::AstLocal *, ExportKind> locals;
            Exports result;
        };

        void intersect(Members &left, const Members &right) {
            for (auto iterator = left.begin(); iterator != left.end();) {
                const auto found = right.find(iterator->first);

                if (found == right.end()) {
                    iterator = left.erase(iterator);
                } else {
                    iterator->second = iterator->second && found->second;
                    ++iterator;
                }
            }
        }

        Members members(Luau::TypeId type, PresentationBudget &budget, std::unordered_set<Luau::TypeId> &active) {
            budget.check();
            type = Luau::follow(type);

            if (!active.insert(type).second) {
                return {};
            }

            Members result;

            if (const auto *table = Luau::get<Luau::TableType>(type)) {
                for (const auto &[name, property] : table->props) {
                    budget.check();

                    if (property.readTy) {
                        bool has_receiver = true;
                        result.emplace(name, is_callable(*property.readTy, budget, has_receiver));
                    }
                }
            } else if (const auto *external = Luau::get<Luau::ExternType>(type)) {
                if (external->parent) {
                    result = members(*external->parent, budget, active);
                }

                for (const auto &[name, property] : external->props) {
                    budget.check();

                    if (property.readTy) {
                        bool has_receiver = true;
                        result.insert_or_assign(name, is_callable(*property.readTy, budget, has_receiver));
                    }
                }
            } else if (const auto *metatable = Luau::get<Luau::MetatableType>(type)) {
                result = members(metatable->table, budget, active);
                const auto *table = Luau::get<Luau::TableType>(Luau::follow(metatable->metatable));

                if (table) {
                    const auto found = table->props.find("__index");

                    if (found != table->props.end()) {
                        if (const auto index = found->second.readTy) {
                            const auto inherited = members(*index, budget, active);
                            result.insert(inherited.begin(), inherited.end());
                        }
                    }
                }
            } else if (const auto *intersection = Luau::get<Luau::IntersectionType>(type)) {
                for (const auto part : intersection->parts) {
                    for (const auto &[name, is_function] : members(part, budget, active)) {
                        const auto [iterator, inserted] = result.emplace(name, is_function);

                        if (!inserted) {
                            iterator->second = iterator->second && is_function;
                        }
                    }
                }
            } else if (const auto *union_type = Luau::get<Luau::UnionType>(type)) {
                std::optional<Members> common;

                for (const auto option : union_type->options) {
                    auto candidate = members(option, budget, active);

                    if (common) {
                        intersect(*common, candidate);
                    } else {
                        common = std::move(candidate);
                    }
                }

                result = common.value_or(Members{});
            }

            active.erase(type);

            return result;
        }

        Types types(const Luau::Module &module, PresentationBudget &budget) {
            Types result;

            for (const auto &[name, binding] : module.exportedTypeBindings) {
                budget.check();
                Printer printer(budget, nullptr, true);
                std::string parameters;
                std::string arguments;

                const auto append = [&](const std::string &parameter, const std::string &default_value) {
                    if (!parameters.empty()) {
                        parameters += ", ";
                        arguments += ", ";
                    }

                    parameters += parameter;
                    arguments += parameter;

                    if (!default_value.empty()) {
                        parameters += " = " + default_value;
                    }
                };

                for (const auto &parameter : binding.typeParams) {
                    const auto parameter_name = printer.type(parameter.ty);
                    append(parameter_name, parameter.defaultValue ? printer.type(*parameter.defaultValue, true) : "");
                }

                for (const auto &parameter : binding.typePackParams) {
                    const auto parameter_name = printer.pack(parameter.tp);
                    std::string default_value;

                    if (parameter.defaultValue) {
                        const auto value = Luau::follow(*parameter.defaultValue);

                        if (const auto *pack = Luau::get<Luau::TypePack>(value);
                            pack && pack->head.empty() && !pack->tail) {
                            default_value = "()";
                        } else {
                            default_value = printer.pack(value, true);

                            if (Luau::get<Luau::TypePack>(value)) {
                                default_value.insert(default_value.begin(), '(');
                                default_value += ')';
                            }
                        }
                    }

                    append(parameter_name, default_value);
                }

                if (printer.is_complete) {
                    if (!parameters.empty()) {
                        parameters.insert(parameters.begin(), '<');
                        parameters += '>';
                        arguments.insert(arguments.begin(), '<');
                        arguments += '>';
                    }

                    result.emplace(name, std::pair{std::move(parameters), std::move(arguments)});
                }
            }

            return result;
        }
    }

    Exports Frontend::discover(rust::Str module) {
        PresentationBudget budget{options.cancellationToken};
        budget.check();
        const auto names = host.modules(std::string(module));

        if (std::any_of(names.begin(), names.end(), [&](const auto &name) { return frontend->isDirty(name); })) {
            frontend->parseModules({names.front()});
            const auto *source = frontend->getSourceModule(names.front());

            if (source && source->root && source->parseErrors.empty()) {
                if (auto result = Surface{}.collect(*source->root, budget)) {
                    result->dependencies.push_back(std::string(module));

                    return std::move(*result);
                }

                if (names.size() > 1) {
                    ContextUse usage;
                    source->root->visit(&usage);

                    if (!usage.contextual) {
                        return exports(names.front());
                    }
                }
            }
        }

        return exports(module);
    }

    Exports exports(
        Luau::Frontend &frontend, const Host &host, const std::vector<std::string> &names, PresentationBudget &budget
    ) {
        Exports result;
        std::optional<Members> common;
        std::optional<Types> aliases;

        for (const auto &name : names) {
            budget.check();
            const auto module = frontend.moduleResolver.getModule(name);
            Members candidate;

            if (module && module->returnType) {
                if (const auto returned = Luau::first(module->returnType)) {
                    std::unordered_set<Luau::TypeId> active;
                    candidate = members(*returned, budget, active);
                }
            }

            if (common) {
                intersect(*common, candidate);
            } else {
                common = std::move(candidate);
            }

            auto candidate_types = module ? types(*module, budget) : Types{};

            if (aliases) {
                for (auto iterator = aliases->begin(); iterator != aliases->end();) {
                    const auto found = candidate_types.find(iterator->first);

                    if (found == candidate_types.end() || found->second != iterator->second) {
                        iterator = aliases->erase(iterator);
                    } else {
                        ++iterator;
                    }
                }
            } else {
                aliases = std::move(candidate_types);
            }
        }

        if (common) {
            for (const auto &[name, is_function] : *common) {
                result.members.push_back({name, is_function ? ExportKind::Function : ExportKind::Value});
            }
        }

        if (aliases) {
            for (const auto &[name, signature] : *aliases) {
                result.types.push_back({name, signature.first, signature.second});
            }
        }

        auto pending = names;
        std::unordered_set<std::string> visited;
        std::set<std::string> dependencies;

        while (!pending.empty()) {
            budget.check();
            auto name = std::move(pending.back());
            pending.pop_back();

            if (!visited.insert(name).second) {
                continue;
            }

            dependencies.insert(host.getHumanReadableModuleName(name));
            const auto found = frontend.sourceNodes.find(name);

            if (found != frontend.sourceNodes.end()) {
                pending.insert(pending.end(), found->second->requireSet.begin(), found->second->requireSet.end());
            }
        }

        for (const auto &dependency : dependencies) {
            result.dependencies.push_back(dependency);
        }

        return result;
    }
}
