#ifndef OVERMIND_COMMON_HPP
#define OVERMIND_COMMON_HPP

#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <string>
#include <string_view>
#include <unordered_map>
#include <unordered_set>
#include <vector>

namespace overmind {

constexpr int kMapSize = 512;
constexpr int kMapCells = kMapSize * kMapSize;
constexpr double kPi = 3.14159265358979323846;

struct Pos {
    int x = -1;
    int y = -1;

    bool valid() const { return x >= 0 && x < kMapSize && y >= 0 && y < kMapSize; }
    bool operator==(const Pos& o) const { return x == o.x && y == o.y; }
    bool operator!=(const Pos& o) const { return !(*this == o); }
};

inline int dist2(Pos a, Pos b) {
    int dx = a.x - b.x;
    int dy = a.y - b.y;
    return dx * dx + dy * dy;
}

inline int dist2(int x1, int y1, int x2, int y2) {
    int dx = x1 - x2;
    int dy = y1 - y2;
    return dx * dx + dy * dy;
}

inline double dist(Pos a, Pos b) {
    return std::sqrt(static_cast<double>(dist2(a, b)));
}

inline int cheb(Pos a, Pos b) {
    return std::max(std::abs(a.x - b.x), std::abs(a.y - b.y));
}

// Capability bitmask for O(1) checks
enum CapBits : std::uint32_t {
    kCapNone             = 0,
    kCapStop             = 1u << 0,
    kCapScatter          = 1u << 1,
    kCapGuard            = 1u << 2,
    kCapGuardCell        = 1u << 3,
    kCapGuardTarget      = 1u << 4,
    kCapMove             = 1u << 5,
    kCapMarch            = 1u << 6,
    kCapMoveTarget       = 1u << 7,
    kCapAttackMove       = 1u << 8,
    kCapAttackMarch      = 1u << 9,
    kCapAttackMoveTarget = 1u << 10,
    kCapEnter            = 1u << 11,
    kCapGarrison         = 1u << 12,
    kCapRecycle          = 1u << 13,
    kCapSetRally         = 1u << 14,
    kCapPlantC4          = 1u << 15,
};

inline std::uint32_t cap_bit(std::string_view s) {
    if (s == "stop") return kCapStop;
    if (s == "scatter") return kCapScatter;
    if (s == "guard") return kCapGuard;
    if (s == "guard_cell") return kCapGuardCell;
    if (s == "guard_target") return kCapGuardTarget;
    if (s == "move") return kCapMove;
    if (s == "march") return kCapMarch;
    if (s == "move_target") return kCapMoveTarget;
    if (s == "attack_move") return kCapAttackMove;
    if (s == "attack_march") return kCapAttackMarch;
    if (s == "attack_move_target") return kCapAttackMoveTarget;
    if (s == "enter") return kCapEnter;
    if (s == "garrison") return kCapGarrison;
    if (s == "recycle") return kCapRecycle;
    if (s == "set_rally") return kCapSetRally;
    if (s == "plant_c4") return kCapPlantC4;
    return kCapNone;
}

enum class EnemyFaction { Unknown, Allied, Soviet, Yuri };

struct UnitInfo {
    std::string id;
    std::string type;
    std::string category;
    std::string mode;
    Pos pos;
    int health = 100;
    int cargo = -1;
    int veterancy = 0;
    std::uint32_t caps = 0;

    bool has_cap(std::uint32_t bit) const { return (caps & bit) != 0; }
};

struct BuildingInfo {
    std::string id;
    std::string type;
    std::string category;
    Pos pos;
    int health = 100;
    int occupants = -1;
    int capacity = -1;
    std::uint32_t caps = 0;

    bool has_cap(std::uint32_t bit) const { return (caps & bit) != 0; }
};

struct EnemyInfo {
    std::string id;
    std::string type;
    std::string category;
    std::string owner;
    Pos pos;
    int health = 100;
    int capacity = -1;
};

struct NeutralInfo {
    std::string id;
    std::string type;
    Pos pos;
    int health = 100;
    int occupants = -1;
    int capacity = -1;
};

struct ProdInfo {
    std::string category;
    std::string type;
    std::string state;  // building, paused, ready, queued
    int progress = 0;
    int queued = 0;
};

struct ActionInfo {
    std::string id;
    std::string kind;
    std::string unit;
    std::string type;
    std::string category;
    std::string target;
    Pos pos;
};

struct SWInfo {
    std::string type;
    std::string target;  // "cell" or "none"
};

// ---------------------------------------------------------------------------
// Unit & Building Classification Helpers
// ---------------------------------------------------------------------------

inline bool ends_with(std::string_view s, std::string_view suf) {
    return s.size() >= suf.size() && s.substr(s.size() - suf.size()) == suf;
}

inline bool is_mcv(std::string_view t) {
    return t == "PCV" || t == "AMCV" || t == "SMCV";
}

inline bool is_conyard(std::string_view t) {
    return t == "YACNST" || t == "GACNST" || t == "NACNST";
}

inline bool is_harvester(std::string_view t) {
    return t == "SMIN" || t == "HARV" || t == "CMIN";
}

inline bool is_refinery(std::string_view t) {
    return t == "YAREFN" || t == "NAREFN" || t == "GAREFN";
}

inline bool is_power_building(std::string_view t) {
    return t == "YAPOWR" || t == "NAPOWR" || t == "GAPOWR" || t == "NANRCT";
}

inline bool is_war_factory(std::string_view t) {
    return t == "YAWEAP" || t == "NAWEAP" || t == "GAWEAP";
}

inline bool is_barracks(std::string_view t) {
    return t == "YABRCK" || t == "NAHAND" || t == "GAPILE";
}

inline bool is_tech_building(std::string_view t) {
    return t == "YATECH" || t == "NATECH" || t == "GATECH" ||
           t == "NAPSIS" || t == "NARADR" || t == "GAAIRC" ||
           t == "NACLON" || t == "NAINDP" || t == "GAOREP";
}

inline bool is_superweapon_building(std::string_view t) {
    return t == "YAPPET" || t == "YAGNTC" ||
           t == "NAIRON" || t == "NAMISL" ||
           t == "GACSPH" || t == "GAWEAT";
}

inline bool is_defense_building(std::string_view t) {
    return t == "YAGGUN" || t == "YAPSYT" || t == "NATBNK" ||
           t == "NALASR" || t == "NAFLAK" || t == "TESLA" || t == "NABNKR" ||
           t == "GAPILL" || t == "NASAM" || t == "ATESLA" || t == "GTGCAN" ||
           t == "GAGAP";
}

inline bool is_aa_defense(std::string_view t) {
    return t == "YAGGUN" || t == "NAFLAK" || t == "NASAM";
}

inline bool is_aa_unit(std::string_view t) {
    return t == "YTNK" || t == "FV" || t == "HTK" || t == "APOC" ||
           t == "GGI" || t == "FLAKT" || t == "JUMPJET" || t == "SHAD";
}

inline bool is_air_unit(std::string_view t) {
    return t == "DISK" || t == "JUMPJET" || t == "BEAG" || t == "ORCA" ||
           t == "ZEP" || t == "SCHP" || t == "SHAD" || t == "V3ROCKET" ||
           t == "HORNET";
}

inline bool is_engineer(std::string_view t) {
    return t == "YENGINEER" || t == "ENGINEER" || t == "SENGINEER";
}

inline bool is_dog(std::string_view t) {
    return t == "DOG" || t == "ADOG";
}

inline bool is_infantry_type(std::string_view t) {
    return t == "INIT" || t == "BRUTE" || t == "YURI" || t == "VIRUS" ||
           t == "YURIPR" || t == "YENGINEER" || t == "SLAV" ||
           t == "E1" || t == "E2" || t == "GGI" || t == "ADOG" || t == "DOG" ||
           t == "DESO" || t == "FLAKT" || t == "SHK" || t == "IVAN" ||
           t == "BORIS" || t == "TANY" || t == "GHOST" || t == "CLEG" ||
           t == "SPY" || t == "ENGINEER" || t == "SENGINEER" || t == "JUMPJET";
}

inline bool is_mind_control_immune(std::string_view t, std::string_view cat) {
    if (cat == "building" || cat == "defense") return true;
    if (is_harvester(t) || is_dog(t)) return true;
    if (t == "DRON" || t == "YURI" || t == "YURIPR" || t == "SLAV" ||
        t == "TANY" || t == "BORIS" || t == "GHOST" || t == "ROBOT" ||
        t == "DISK" || t == "BEAG" || t == "ORCA" || t == "JUMPJET" ||
        t == "ZEP" || t == "SCHP" || t == "SHAD" || t == "V3ROCKET" ||
        t == "HORNET") {
        return true;
    }
    return false;
}

inline bool is_capturable_tech_neutral(std::string_view t) {
    return t == "CAOILD" || t == "CAAIRP" || t == "CAMACH" ||
           t == "CAHOSP" || t == "CAOUTP" || t == "CAPOWR";
}

inline bool is_yuri_native_unit(std::string_view t) {
    return t == "PCV" || t == "SMIN" || t == "SLAV" ||
           t == "INIT" || t == "BRUTE" || t == "YURI" || t == "VIRUS" ||
           t == "YURIPR" || t == "YENGINEER" ||
           t == "LTNK" || t == "YTNK" || t == "CAOS" ||
           t == "TELE" || t == "MIND" || t == "DISK";
}

inline bool is_wall_type(std::string_view t) {
    return t == "GAFWLL" || t == "GAWALL" || t == "NAWALL";
}

inline bool is_passable_ground_kind(int kind) {
    // 0: clear, 1: road/bridge, 5: ore/gems, 6: shore/rough passable
    return kind == 0 || kind == 1 || kind == 5 || kind == 6;
}

inline int unit_power_value(std::string_view t) {
    if (t == "APOC" || t == "BFRT" || t == "DISK" || t == "MIND" || t == "ZEP") return 18;
    if (t == "YURIPR" || t == "SREF" || t == "MGTK" || t == "SCHP" || t == "BEAG") return 14;
    if (t == "TELE" || t == "HTNK" || t == "V3" || t == "ORCA") return 10;
    if (t == "YURI" || t == "LTNK" || t == "YTNK" || t == "MTNK" || t == "FV" ||
        t == "HTK" || t == "DESO" || t == "VIRUS" || t == "JUMPJET" || t == "TANY" || t == "BORIS") return 7;
    if (t == "BRUTE" || t == "DRON" || t == "CAOS" || t == "GGI" || t == "SHK" || t == "FLAKT") return 5;
    if (t == "INIT" || t == "E1" || t == "E2" || t == "DOG" || t == "ADOG") return 2;
    return 3;
}

// ---------------------------------------------------------------------------
// Bulletproof OrderBook: prevents EVERY possible invalid_action forfeit
// ---------------------------------------------------------------------------
class OrderBook {
public:
    explicit OrderBook(int max_orders, std::int64_t tick)
        : max_orders_(std::clamp(max_orders, 1, 128)), tick_(tick) {}

    bool full() const {
        return static_cast<int>(orders_.size()) >= max_orders_ || bytes_ >= 14500;
    }

    bool unit_used(const std::string& uid) const {
        return used_units_.count(uid) > 0;
    }

    bool lane_used(const std::string& lane) const {
        return used_lanes_.count(lane) > 0;
    }

    bool place_cat_used(const std::string& cat) const {
        return used_place_cats_.count(cat) > 0;
    }

    bool sw_used() const { return sw_used_; }

    // Add a verbatim action ID from view["actions"]
    bool add_action(const ActionInfo& a) {
        if (full() || a.id.empty() || a.id == "wait") return false;
        if (a.kind == "place") {
            std::string cat = a.category.empty() ? a.type : a.category;
            if (used_place_cats_.count(cat)) return false;
            if (used_lanes_.count(cat)) return false;
            used_place_cats_.insert(cat);
            used_lanes_.insert(cat);
            return append_raw(a.id);
        }
        if (a.kind == "produce" || a.kind == "hold" || a.kind == "resume" || a.kind == "cancel") {
            if (a.category.empty() || used_lanes_.count(a.category)) return false;
            if (used_place_cats_.count(a.category)) return false;
            used_lanes_.insert(a.category);
            return append_raw(a.id);
        }
        if (a.kind == "sell_wall") {
            int key = a.pos.y * kMapSize + a.pos.x;
            if (used_walls_.count(key)) return false;
            used_walls_.insert(key);
            return append_raw(a.id);
        }
        if (!a.unit.empty()) {
            if (used_units_.count(a.unit)) return false;
            used_units_.insert(a.unit);
        }
        return append_raw(a.id);
    }

    // Add a parameterized r:<tick>:<kind>:<actor>[:<x>:<y>] order
    bool add_req_cell(std::string_view kind, const std::string& actor, Pos target) {
        if (full() || actor.empty() || !target.valid()) return false;
        if (used_units_.count(actor)) return false;
        std::string cmd = "r:" + std::to_string(tick_) + ":" + std::string(kind) + ":" +
                          actor + ":" + std::to_string(target.x) + ":" + std::to_string(target.y);
        if (!append_raw(cmd)) return false;
        used_units_.insert(actor);
        return true;
    }

    // Add a parameterized r:<tick>:<kind>:<actor>:<target_id> order
    bool add_req_target(std::string_view kind, const std::string& actor, const std::string& target_id) {
        if (full() || actor.empty() || target_id.empty()) return false;
        if (used_units_.count(actor)) return false;
        std::string cmd = "r:" + std::to_string(tick_) + ":" + std::string(kind) + ":" +
                          actor + ":" + target_id;
        if (!append_raw(cmd)) return false;
        used_units_.insert(actor);
        return true;
    }

    // Add a parameterized r:<tick>:<kind>:<actor> order (e.g., guard, scatter, stop)
    bool add_req_self(std::string_view kind, const std::string& actor) {
        if (full() || actor.empty()) return false;
        if (used_units_.count(actor)) return false;
        std::string cmd = "r:" + std::to_string(tick_) + ":" + std::string(kind) + ":" + actor;
        if (!append_raw(cmd)) return false;
        used_units_.insert(actor);
        return true;
    }

    // Add a superweapon request: r:<tick>:superweapon:<type>[:<x>:<y>]
    bool add_superweapon(const std::string& sw_type, const std::string& target_mode, Pos cell) {
        if (full() || sw_used_ || sw_type.empty()) return false;
        std::string cmd = "r:" + std::to_string(tick_) + ":superweapon:" + sw_type;
        if (target_mode == "cell") {
            if (!cell.valid()) return false;
            cmd += ":" + std::to_string(cell.x) + ":" + std::to_string(cell.y);
        }
        if (!append_raw(cmd)) return false;
        sw_used_ = true;
        return true;
    }

    std::vector<std::string> take() { return std::move(orders_); }
    std::size_t size() const { return orders_.size(); }

private:
    bool append_raw(const std::string& s) {
        if (static_cast<int>(orders_.size()) >= max_orders_) return false;
        std::size_t add_len = s.size() + 3;  // quotes + comma
        if (bytes_ + add_len > 14800) return false;
        bytes_ += add_len;
        orders_.push_back(s);
        return true;
    }

    int max_orders_ = 128;
    std::int64_t tick_ = 0;
    std::size_t bytes_ = 64;
    bool sw_used_ = false;
    std::vector<std::string> orders_;
    std::unordered_set<std::string> used_units_;
    std::unordered_set<std::string> used_lanes_;
    std::unordered_set<std::string> used_place_cats_;
    std::unordered_set<int> used_walls_;
};

}  // namespace overmind

#endif  // OVERMIND_COMMON_HPP
