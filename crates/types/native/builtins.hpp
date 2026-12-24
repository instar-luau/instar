#ifndef INSTAR_BUILTINS
#define INSTAR_BUILTINS

#include "rust/cxx.h"

namespace instar {
    struct Builtin;

    rust::Vec<Builtin> builtins();
}

#endif
