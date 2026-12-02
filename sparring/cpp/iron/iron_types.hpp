#ifndef RA_SPARRING_IRON_TYPES_HPP
#define RA_SPARRING_IRON_TYPES_HPP

#include "ra_opening.hpp"
#include "ra_field.hpp"
#include "ra_knowledge.hpp"

#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <string>
#include <unordered_map>
#include <unordered_set>
#include <vector>

namespace ra_iron {
using namespace ra_sparring;

using Bucket = std::vector<const Value*>;
using ActionIndex = std::unordered_map<SV, Bucket>;

enum Mode {
    Advance,
    Harass,
    Screen,
    Engage,
    Withdraw,
    Kite,
    Hold,
    Scout,
    Siege,
    Sortie,
    Capture,
    RepairBldg,
    Board
};

struct Memory {
    int seen = -1;
    int sent = -100;
    int stalled = 0;
    int lane = 0;
    int hp = 100;
    int hitTick = -100;
    int retreatUntilTick = -100;
    int rearmUntilFrame = -10000;
    int rearmDist = 0;
    int siteKey = -1;
    int siteProgressFrame = 0;
    int bestSiteDist = 999999;
    Mode mode = Advance;
    Point last{};
    Point destination{};
    std::string unitType;
    TargetLock target;
    Point unreachable{-1, -1};
    int retryTick = -100;
    bool moving = false;
};

struct Bid {
    int priority = 0;
    const Value* action = nullptr;
    const Value* actor = nullptr;
    const Value* target = nullptr;
    Point destination{};
    Mode mode = Advance;
    int price = 0;
    bool hold = false;
    bool mcvMove = false;
    bool isSortie = false;
    bool isEngineerBuy = false;
    int claimSiteKey = -1;
    bool followRoute = false;
    int tie = 0;
};

struct EnemyBldg {
    Point p{};
    std::string type;
    int seenFrame = 0;
};

enum class SiteOwner { Neutral, Enemy, Own };

struct SiteInfo {
    Point p{};
    std::string type;
    SiteOwner owner = SiteOwner::Neutral;
    int seenFrame = 0;
    int retryUntilFrame = 0;
    int risk = 0;
};

struct OreBin {
    int sumX = 0;
    int sumY = 0;
    int count = 0;
    int gems = 0;
    int lastSeenFrame = 0;
};

struct InflightStrike {
    int dmg = 0;
    int untilFrame = 0;
    int launchedFrame = 0;
    bool isBldg = false;
    bool counted = false;
};

inline int clock_frame(const Value& view, int tick) {
    return std::max(num(view, "frame"), tick * 16);
}

inline int cell_key(Point p) { return p.y * 512 + p.x; }
inline bool valid_cell(Point p) { return p.x >= 0 && p.x < 512 && p.y >= 0 && p.y < 512; }
inline int sector(Point p) {
    return std::clamp(p.y / 8, 0, 63) * 64 + std::clamp(p.x / 8, 0, 63);
}
inline int manhattan(Point a, Point b) { return std::abs(a.x - b.x) + std::abs(a.y - b.y); }
inline double distance(Point a, Point b) { return std::sqrt(static_cast<double>(dist2(a, b))); }

inline int armor(const Value& v) {
    return static_cast<int>(target_class(text(v, "type"), text(v, "category")));
}

inline const Facts& spec(const Value& v) {
    return text(v, "category") == "building" && !is_known_building(text(v, "type"))
        ? unknown_building_facts()
        : facts(text(v, "type"));
}

inline bool civilian(const Value& v) {
    return one_of(spec(v).role, {"miner", "economy", "mcv", "agent", "spy"}) || text(v, "mode") == "repair";
}

inline int hp(const Value& v) { return std::clamp(num(v, "health", 100), 1, 100); }
inline float reach(const Value& v) { return static_cast<float>(spec(v).range); }
inline int value(const Value& v) { return spec(v).cost; }

inline bool ground_cell(const Value& cell) {
    return land_cell(cell);
}

inline std::uint32_t hash_id(SV s) {
    std::uint32_t h = 2166136261u;
    for (auto c : s) h = (h ^ static_cast<unsigned char>(c)) * 16777619u;
    return h;
}

inline bool fighting(const Value& v) {
    return !civilian(v) && reach(v) > 0;
}

inline float matchup(const Value& actor, const Value& target) {
    const SV actorType = text(actor, "type");
    if (actorType == "SUB" && !naval_unit(target) && !shipyard(text(target, "type"))) return 0.f;
    return static_cast<float>(spec(actor).vs[armor(target)]);
}

inline bool can_hit(const Value& actor, const Value& target) {
    return matchup(actor, target) > 0.f;
}

inline double unit_max_hp(const Value& v) {
    const int tableHp = ra_sparring::hp(text(v, "type"));
    if (tableHp > 0) return static_cast<double>(tableHp);
    const auto& s = spec(v);
    if (s.maxHp > 0) return static_cast<double>(s.maxHp);
    return text(v, "category") == "building" ? 600.0 : 300.0;
}

inline const Value* find_action(const ActionIndex& actions, SV unitId, SV kind, SV targetId = {}) {
    const auto it = actions.find(unitId);
    if (it == actions.end()) return nullptr;
    for (const auto* a : it->second) {
        if (text(*a, "kind") != kind) continue;
        if (!targetId.empty() && text(*a, "target") != targetId) continue;
        return a;
    }
    return nullptr;
}

inline Point choose_land_waypoint(Point here, Point wanted, const Value* threat,
                                  const std::unordered_set<int>& walk, int jitter) {
    Point chosen = here;
    int top = -1000000;
    for (int dy = -7; dy <= 7; ++dy) {
        for (int dx = -7; dx <= 7; ++dx) {
            const int d = dx * dx + dy * dy;
            if (d < 5 || d > 64) continue;
            const Point p{here.x + dx, here.y + dy};
            if (!valid_cell(p) || !walk.contains(cell_key(p))) continue;
            int score = -4 * manhattan(p, wanted) + (jitter ? ((p.y * 61 + p.x * 37 + jitter) & 15) : 0);
            if (threat) score += 6 * std::min(16, manhattan(p, point(*threat)));
            if (score > top) { top = score; chosen = p; }
        }
    }
    return chosen;
}

} // namespace ra_iron

#endif
