#ifndef INSTAR_FINDING
#define INSTAR_FINDING

#include "Luau/Error.h"
#include "Luau/FileResolver.h"
#include "rust/cxx.h"

#include <string>

namespace instar {
    struct Report;

    Report report(const Luau::TypeError &error, const std::string &path, Luau::FileResolver &files);
}

#endif
