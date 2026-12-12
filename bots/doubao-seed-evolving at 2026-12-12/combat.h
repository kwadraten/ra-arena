#ifndef VOLK_COMBAT_H
#define VOLK_COMBAT_H

#include "util.h"

namespace volk {

// Updates remembered enemy contacts from the current observation.
void update_intel(Brain& b);

// Scouting, engagement, attack waves and base defense. Macro runs first.
void run_combat(Brain& b, OrderBook& book);

// Keeps harvesters working via engine-provided harvest candidates.
void run_harvesters(Brain& b, OrderBook& book);

}  // namespace volk

#endif
