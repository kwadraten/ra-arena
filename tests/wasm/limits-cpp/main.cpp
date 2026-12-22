// Windows AppContainer fixture. Starting credits select the test, never a real strategy.
#include "ra_arena_bot.hpp"
#include <chrono>
#include <memory>
#include <thread>
#define NOMINMAX
#include <windows.h>

using namespace std::chrono_literals;

static unsigned long long process_time() {
    FILETIME creation, exit, kernel, user;
    if (!GetProcessTimes(GetCurrentProcess(), &creation, &exit, &kernel, &user))
        std::exit(3);
    return (static_cast<unsigned long long>(kernel.dwHighDateTime) << 32) + kernel.dwLowDateTime
         + (static_cast<unsigned long long>(user.dwHighDateTime) << 32) + user.dwLowDateTime;
}

static void burn_cpu() {
    auto end = process_time() + 2500000; // 250 ms of process CPU, in 100 ns units.
    while (process_time() < end) {}
}

int main() {
    std::string line;
    if (!std::getline(std::cin, line) || line != "BOOT") return 2;
    std::cout << R"({"type":"ready","protocolVersion":2})" << std::endl;
    std::unique_ptr<unsigned char[]> memory;
    while (std::getline(std::cin, line)) {
        const auto view = ra_arena::detail::parser(line).run();
        const auto tick = view["tick"].integer();
        const auto credits = view["economy"]["credits"].integer();
        const bool gap = credits == 7000 || credits == 8000;
        const bool partner = view["units"][0]["type"].string() == "SMCV";
        if (gap && partner && tick == 0) std::this_thread::sleep_for(1200ms);
        if (credits == 2000) burn_cpu();
        if (credits == 3000) {
            std::cout << R"({"type":"error","category":"runtime_error","message":"trap"})" << std::endl;
            return 0;
        }
        if (credits == 4000 && tick == 0) memory.reset(new unsigned char[32 << 20]());
        if (credits == 5000 || (credits == 8000 && !partner && tick == 1)) {
            std::cout << R"({"type":"act","unexpected":true})" << std::endl;
            continue;
        }
        if (credits == 9000 && tick == 0) {
            std::unique_ptr<unsigned char[]> allocation(new (std::nothrow) unsigned char[300 << 20]);
            if (allocation) return 4;
        }
        std::cout << R"({"type":"act","tick":)" << tick;
        if (tick == 0 && view["units"].array().size() >= 3) {
            // Exercise the referee's batch limit with three independent orders.
            std::cout << R"(,"actionIds":[)";
            for (int i = 0; i < 3; ++i) {
                if (i) std::cout << ',';
                std::cout << '"' << ra_arena::request::attack_march(0, view["units"][i]["id"].string(), 93, 106) << '"';
            }
            std::cout << "]}";
        } else {
            std::cout << R"(,"actionId":"wait"})";
        }
        std::cout << std::endl;
        if (gap && !partner && tick == 0) {
            std::this_thread::sleep_for(100ms);
            burn_cpu();
        }
    }
}
