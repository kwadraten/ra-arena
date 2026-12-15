// Mixed match-info JSON / VIEW5 fixture. The slow opening exercises
// scheduler skips only in realtime mode. Each sent observation gets a reply.
#include "ra_arena_bot.hpp"
#include <chrono>
#include <thread>

int main() {
    using namespace ra_arena;
    return run([](const Value& view) -> std::vector<std::string> {
        if (view["tick"].integer() == 0)
            std::this_thread::sleep_for(std::chrono::milliseconds(450));
        return {};
    }, {.match_info = true, .match_chunks = true, .binary_visuals = true});
}
