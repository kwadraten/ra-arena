#include "model.hpp"
#include "production.hpp"
#include "combat.hpp"

namespace meridian {
vector<string> decide(const Value& v) {
    static Memory memory;
    Turn step(memory, v);
    step.deploy();
    step.place();
    step.production();
    step.specials();
    step.combat();
    return std::move(step.orders);
}
}

int main() {
    return ra_arena::run(meridian::decide, {"Meridian", "1.0.0"});
}
