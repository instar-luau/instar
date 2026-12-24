#include "flags.hpp"

#include "Luau/Common.h"
#include "Luau/ExperimentalFlags.h"
#include "instar-types/src/bridge.rs.h"

#include <cstring>
#include <stdexcept>
#include <string>
#include <utility>
#include <vector>

namespace instar {
    namespace {
        template <typename Value> using Defaults = std::vector<std::pair<Luau::FValue<Value> *, Value>>;

        const Defaults<bool> &booleans() {
            static const Defaults<bool> defaults = [] {
                Defaults<bool> found;

                for (auto *flag = Luau::FValue<bool>::list; flag; flag = flag->next) {
                    const bool is_released =
                        std::strncmp(flag->name, "Luau", 4) == 0 && !Luau::isAnalysisFlagExperimental(flag->name);

                    flag->value = flag->value || is_released;
                    found.emplace_back(flag, flag->value);
                }

                return found;
            }();

            return defaults;
        }

        const Defaults<int> &integers() {
            static const Defaults<int> defaults = [] {
                Defaults<int> found;

                for (auto *flag = Luau::FValue<int>::list; flag; flag = flag->next) {
                    found.emplace_back(flag, flag->value);
                }

                return found;
            }();

            return defaults;
        }

        template <typename Value> void restore(const Defaults<Value> &defaults) {
            for (const auto &[flag, value] : defaults) {
                flag->value = value;
            }
        }

        template <typename Value> bool change(const Defaults<Value> &defaults, const std::string &name, Value value) {
            for (const auto &[flag, initial] : defaults) {
                if (name == flag->name) {
                    flag->value = value;

                    return true;
                }
            }

            return false;
        }
    }

    void reset_flags() {
        booleans();
        integers();
    }

    void set_flags(rust::Slice<const Setting> settings) {
        restore(booleans());
        restore(integers());

        for (const auto &setting : settings) {
            const std::string name(setting.name);

            const bool is_known = setting.is_boolean ? change(booleans(), name, setting.value != 0)
                                                     : change(integers(), name, setting.value);

            if (!is_known) {
                throw std::invalid_argument(
                    "Luau has no " + std::string(setting.is_boolean ? "boolean" : "integer") + " flag `" + name + "`."
                );
            }
        }
    }
}
