#ifndef INSTAR_SIDES
#define INSTAR_SIDES

#include "Luau/Error.h"
#include "Luau/Module.h"

#include <cstdint>
#include <string>

namespace instar {
    enum class Runtime : std::uint8_t;

    constexpr const char *CLIENT = "instar.client";
    constexpr const char *SERVER = "instar.server";

    Luau::ErrorVec review_sides(const Luau::SourceModule &source, const Luau::Module &module, Runtime runtime);

    Luau::TypeError
    reject_side(std::string subject, const char *side, Luau::Location location, const Luau::ModuleName &module);
}

#endif
