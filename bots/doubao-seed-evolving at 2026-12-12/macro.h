#ifndef VOLK_MACRO_H
#define VOLK_MACRO_H

#include "util.h"

namespace volk {

// Handles MCV deploy, building placement, build orders and unit production.
// Writes orders into book; combat module may also add orders afterwards.
void run_macro(Brain& b, OrderBook& book);

// True while the MCV still exists as a mobile unit (no construction yard yet).
bool opening_phase(const Brain& b);

}  // namespace volk

#endif
