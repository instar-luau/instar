#ifndef INSTAR_ENUMERATIONS
#define INSTAR_ENUMERATIONS

#include "Luau/GlobalTypes.h"
#include "rust/cxx.h"

namespace instar {
    struct Enumeration;

    void declare(Luau::GlobalTypes &globals, rust::Slice<const Enumeration> enumerations);
}

#endif
