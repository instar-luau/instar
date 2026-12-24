#ifndef INSTAR_LIBRARY
#define INSTAR_LIBRARY

#include "Luau/Frontend.h"
#include "Luau/Module.h"
#include "rust/cxx.h"

#include <string>

namespace instar {
    Luau::ModulePtr
    load_library(Luau::Frontend &frontend, const std::string &package, const std::string &name, rust::Str text);

    void name_library(const Luau::Module &module, const Luau::Scope &scope, const std::string &name);
}

#endif
