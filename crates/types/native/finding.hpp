#ifndef INSTAR_FINDING
#define INSTAR_FINDING

#include "Luau/Error.h"
#include "Luau/FileResolver.h"
#include "Luau/LinterConfig.h"
#include "rust/cxx.h"

#include <string>

namespace instar {
    struct Report;

    Report report(const Luau::TypeError &error, const std::string &path, Luau::FileResolver &files);
    Report report(const Luau::LintWarning &warning, const std::string &path);
}

#endif
