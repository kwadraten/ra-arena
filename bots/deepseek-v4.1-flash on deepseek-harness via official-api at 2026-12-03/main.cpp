// main.cpp -- RA Arena C++ bot entry point (Iraq / Soviet).
#include "ra_arena_bot.hpp"
#include "bot_logic.hpp"

int main() {
    return ra_arena::run(
        [](const ra_arena::Value& view) {
            return rhino::decide(view).orders;
        },
        {"rhino", "0.1.0"});
}
