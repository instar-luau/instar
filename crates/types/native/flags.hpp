#ifndef INSTAR_FLAGS
#define INSTAR_FLAGS

#include "rust/cxx.h"

namespace instar {
    struct Setting;

    void reset_flags();
    void set_flags(rust::Slice<const Setting> settings);
}

#endif
