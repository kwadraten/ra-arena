#include "ra_opening.hpp"
#include "ra_knowledge.hpp"

#include <array>
#include <cmath>
#include <cstdint>
#include <unordered_map>

namespace {
using namespace ra_sparring;

using Bucket = std::vector<const Value*>;
using ActionIndex = std::unordered_map<SV, Bucket>;

enum Mode { Advance, Harass, Screen, Engage, Withdraw };
struct Memory {
    int seen = -1, sent = -100, stalled = 0, lane = 0;
    Mode mode = Advance;
    Point last{}, destination{};
    bool moving = false;
};
struct Bid {
    int priority;
    const Value* action = nullptr;
    const Value* actor = nullptr;
    const Value* target = nullptr;
    Point destination{};
    Mode mode = Advance;
    int price = 0;
    bool hold = false;
    bool mcvMove = false;
};

int armor(const Value& v) {
    const auto c = text(v, "category"), t = text(v, "type");
    if (c == "aircraft" || one_of(t, {"JUMPJET", "DISK", "ZEP", "SCHP"})) return 3;
    if (c == "infantry") return 0;
    if (c == "building") return 2;
    return 1;
}
const Facts& spec(const Value& v) {
    return text(v, "category") == "building" && !is_known_building(text(v, "type"))
        ? unknown_building_facts() : facts(text(v, "type"));
}
bool civilian(const Value& v) {
    return one_of(spec(v).role, {"miner", "economy", "mcv", "agent", "spy"}) || text(v, "mode") == "repair";
}
int hp(const Value& v) { return num(v, "health", 100); }
float reach(const Value& v) { return static_cast<float>(spec(v).range); }
int value(const Value& v) { return spec(v).cost; }
bool ground(const Value& cell) {
    // VERA's LandType 2/3/4: water, rock, wall. Engine remains authoritative.
    const int kind = num(cell, "kind");
    return kind != 2 && kind != 3 && kind != 4 && text(cell, "object").empty();
}
int manhattan(Point a, Point b) { return std::abs(a.x - b.x) + std::abs(a.y - b.y); }
std::uint32_t hash(SV s) {
    std::uint32_t h = 2166136261u;
    for (auto c : s) h = (h ^ static_cast<unsigned char>(c)) * 16777619u;
    return h;
}

class Iron {
    std::unordered_map<std::string, Memory> memory_;
    std::array<int, 4096> visits_{};  // 8x8-cell sectors; own exploration only.
    Point focus_{};
    int focusTick_ = -10000, sweep_ = 0, lastMcvMove_ = -100;

    static int sector(Point p) { return (p.y / 8) * 64 + p.x / 8; }
    static float matchup(const Value& actor, const Value& target) {
        return static_cast<float>(spec(actor).vs[armor(target)]);
    }

    static bool fighting(const Value& v) {
        return !civilian(v) && reach(v) > 0;
    }

    void production(const Value& view, std::vector<Bid>& bids, Point home, int pressure, int air) {
        const auto& f = opening_family(view);
        const auto& units = view["units"];
        const auto& buildings = view["buildings"];
        const auto& economy = view["economy"];
        const int credits = num(economy, "credits", 10000);
        const auto have = [&](SV t) { return count_type(buildings, t); };
        const int yards = have(f.yard), refs = have(f.refinery), factories = have(f.factory);
        const int miners = count_type(units, f.miner), tanks = count_type(units, f.tank);
        const bool lowPower = num(economy, "powerOutput", 10000) < num(economy, "powerDrain") + 25;
        const bool core = yards && refs && factories && have(f.barracks) && have(f.power);
        std::unordered_set<SV> congested;
        bool canDeploy = false;
        for (const auto& row : view["production"].array()) {
            const auto state = text(row, "state"), lane = text(row, "category");
            if (one_of(state, {"queued", "ready", "paused"}) || num(row, "queued") > 0 ||
                (state == "building" && (one_of(lane, {"building", "defense"}) || num(row, "progress") < 75)))
                congested.insert(lane);
        }
        for (const auto& a : view["actions"].array()) {
            const auto kind = text(a, "kind"), lane = text(a, "category"), t = text(a, "type");
            const auto* b = kind == "repair" ? object(buildings, text(a, "unit")) : nullptr;
            const auto* deployer = kind == "deploy" && !yards ? object(units, text(a, "unit")) : nullptr;
            int score = 0, price = 0;
            if (kind == "deploy" && !yards && (t == f.mcv || (deployer && text(*deployer, "type") == f.mcv))) {
                score = 2000;
                canDeploy = true;
            }
            else if (b && hp(*b) < 70 && credits >= 400)
                score = (text(*b, "type") == f.yard && pressure ? 1040 : 375) - hp(*b);
            else if (kind == "place") {
                // Stay close to support but leave clearance around the yard.
                const int d = dist2(home, point(a));
                score = 1200 - std::min(180, std::abs(d - 38) * 2) - (d < 9 ? 240 : 0);
            } else if (kind == "resume" && credits >= 100) score = 790;
            else if (kind == "produce" && !congested.contains(lane)) {
                if (lane == "building") {
                    if (t == f.power && (!have(t) || lowPower)) score = 1070;
                    else if (t == f.refinery && !refs) score = 1050;
                    else if (t == f.barracks && !have(t)) score = 1010;
                    else if (t == f.factory && !factories) score = 1000;
                    else if (core && t == f.refinery && refs < 2 && credits >= 2900) score = 750;
                    else if (core && t == f.factory && factories < 3 && credits >= 5200) score = 640;
                    else if (core && (t == f.radar || (f.radar == "GAAIRC" && t == "AMRADR")) &&
                             !have(f.radar) && !have("AMRADR") && credits >= 3100) score = 540;
                    else if (core && t == f.tech && !have(t) && credits >= 5300) score = 450;
                } else if (lane == "vehicle") {
                    if (t == f.mcv && !yards && !count_type(units, t)) score = 1100;
                    else if (t == f.miner && refs && miners < std::min(5, refs + 1) && (miners < 1 || !pressure)) score = miners ? 840 : 1080;
                    else if (t == f.aa && air && count_type(units, t) < (air + 2) / 2) score = 880;
                    else if (t == f.tank) score = pressure ? 815 : 700;
                    else if (t == f.artillery && tanks >= 5 && count_type(units, t) * 4 < tanks) score = 725;
                    else if (t == f.heavy && tanks >= 6 && credits > 2700 && count_type(units, t) * 3 < tanks) score = 740;
                } else if (lane == "infantry" && t == f.rifle && (core || pressure || credits >= 2900) &&
                           count_type(units, t) < std::min(22, 4 + tanks)) score = pressure ? 700 : 490;
                else if (lane == "defense" && core && !lowPower) {
                    if (air && one_of(t, {"NAFLAK", "NASAM", "YAAIR"}) && have(t) < std::min(3, (air + 1) / 2)) score = 800;
                    else if (pressure && one_of(t, {"NALASR", "GAPILL", "YAGGUN"}) && have(t) < 2) score = 710;
                }
                price = std::max(value(a), 100);
                if (score < 1000 && credits < price + (core ? 100 : 950)) score = 0;
            }
            if (score) bids.push_back({score, &a, nullptr, nullptr, {}, Advance, price});
        }
        const int tick = num(view, "tick");
        if (!yards && !canDeploy && tick - lastMcvMove_ >= 8 && count_type(units, f.mcv)) {
            std::unordered_set<int> open;
            for (const auto& cell : view["terrain"].array()) if (ground(cell)) {
                const auto p = point(cell);
                open.insert(p.y * 512 + p.x);
            }
            const Value* best = nullptr;
            int high = -10000;
            for (const auto& a : view["actions"].array()) {
                if (text(a, "kind") != "move") continue;
                const auto* u = object(units, text(a, "unit"));
                if (!u || text(*u, "type") != f.mcv) continue;
                const auto p = point(a);
                if (p.x <= 0 || p.y <= 0 || p.x >= 511 || p.y >= 511 || p == point(*u)) continue;
                int clearance = 0;
                for (int dy = -1; dy <= 1; ++dy) for (int dx = -1; dx <= 1; ++dx)
                    clearance += open.contains((p.y + dy) * 512 + p.x + dx);
                const int score = 30 * clearance - manhattan(point(*u), p) + ((p.x * 5 + p.y * 3 + tick) & 7);
                if (score > high) { high = score; best = &a; }
            }
            if (best) bids.push_back({1850, best, nullptr, nullptr, {}, Advance, 0, false, true});
        }
    }

    static bool dispatch(const Bid& bid, Orders& orders, const ActionIndex& actions) {
        if (bid.action) return orders.offer(*bid.action);
        const auto& u = *bid.actor;
        auto it = actions.find(text(u, "id"));
        const Bucket* candidates = it == actions.end() ? nullptr : &it->second;
        if (bid.target) {
            const auto enemy = text(*bid.target, "id");
            if (candidates) for (const auto* a : *candidates)
                if (text(*a, "kind") == "attack" && text(*a, "target") == enemy && orders.offer(*a)) return true;
            if (orders.request("attack_move_target", u, enemy)) return true;
        } else if (bid.hold) {
            return orders.request("guard", u);
        }
        const bool retreat = bid.mode == Withdraw;
        if (!retreat && orders.request("attack_move", u, bid.destination)) return true;
        if (orders.request("move", u, bid.destination)) return true;
        const Value* pick = nullptr;
        int d = dist2(point(u), bid.destination);
        if (candidates) for (const auto* a : *candidates) {
            if (!one_of(text(*a, "kind"), {"move", "attack_move"}) || (retreat && text(*a, "kind") != "move")) continue;
            const int ad = dist2(point(*a), bid.destination);
            if (ad < d) { d = ad; pick = a; }
        }
        return pick && orders.offer(*pick);
    }

public:
    void plan(const Value& view, Orders& orders) {
        const int tick = num(view, "tick");
        const auto& buildings = view["buildings"];
        const auto& enemies = view["enemies"].array();
        const auto& terrain = view["terrain"].array();
        const auto& f = opening_family(view);
        const auto anchor = [&](SV t) -> const Value* {
            for (const auto& b : buildings.array()) if (text(b, "type") == t) return &b;
            return nullptr;
        };
        const auto* base = anchor(f.yard);
        if (!base) base = anchor(f.factory);
        if (!base) base = anchor(f.refinery);
        const Point home = base ? point(*base) : rally(view);
        Bucket army, intruders, assets;
        if (base) assets.push_back(base);
        for (const auto& b : buildings.array())
            if (&b != base && one_of(text(b, "type"), {f.refinery, f.factory})) assets.push_back(&b);
        int air = 0;
        const Value* focus = nullptr;
        int focusScore = -100000;
        for (const auto& e : enemies) {
            air += armor(e) == 3;
            int d = dist2(home, point(e));
            for (auto* asset : assets) d = std::min(d, dist2(point(*asset), point(e)));
            if (d <= 361 && fighting(e)) intruders.push_back(&e);
            int score = (armor(e) == 2 ? 1000 : civilian(e) ? 520 : 0) - manhattan(home, point(e)) * 3;
            if (score > focusScore && dist2(home, point(e)) > 225) { focusScore = score; focus = &e; }
        }
        if (focus) { focus_ = point(*focus); focusTick_ = tick; }
        if (tick - focusTick_ > 48 && tick > 0 && tick % 32 == 0) sweep_ = (sweep_ + 1) % 8;
        for (const auto& u : view["units"].array()) {
            if (!fighting(u) || !one_of(text(u, "category"), {"vehicle", "infantry", "aircraft"})) continue;
            const auto id = text(u, "id");
            auto [it, added] = memory_.try_emplace(std::string(id));
            auto& mem = it->second;
            if (added) {
                const auto h = hash(id);
                const auto role = spec(u).role;
                mem.lane = role == "artillery" ? 2 : role == "flanker" ? (h % 2u ? 0 : 4) : static_cast<int>(h % 5u);
            }
            mem.stalled = mem.seen >= 0 && mem.moving && mem.last == point(u) ? std::min(30, mem.stalled + 1) : 0;
            mem.seen = tick; mem.last = point(u);
            visits_[sector(mem.last)] = tick + 1;
            army.push_back(&u);
        }
        std::erase_if(memory_, [tick](const auto& p) { return p.second.seen != tick; });
        auto defenseDistance = [&](const Value& u) {
            int d = dist2(home, point(u));
            if (!intruders.empty()) {
                d = 1000000;
                for (auto* e : intruders) d = std::min(d, dist2(point(*e), point(u)));
            }
            return d;
        };
        std::vector<std::pair<int, const Value*>> defenders;
        for (auto* u : army) {
            if (hp(*u) < 32) continue;
            if (!intruders.empty() && std::none_of(intruders.begin(), intruders.end(), [&](const auto* e) { return matchup(*u, *e) > 0; })) continue;
            const auto& mem = memory_.at(std::string(text(*u, "id")));
            defenders.emplace_back(defenseDistance(*u) - 55 * (mem.mode == Screen) - 4 * hp(*u), u);
        }
        std::stable_sort(defenders.begin(), defenders.end(), [](const auto& a, const auto& b) { return a.first < b.first; });
        const int reserve = !intruders.empty() ? std::min<int>(army.size(), std::max<int>(2, 2 * intruders.size() + 1)) : static_cast<int>(army.size() / 5);
        std::unordered_set<const Value*> screen;
        for (int i = 0; i < reserve && i < static_cast<int>(defenders.size()); ++i) screen.insert(defenders[i].second);

        constexpr std::array<Point, 8> dirs{{{1,0},{1,1},{0,1},{-1,1},{-1,0},{-1,-1},{0,-1},{1,-1}}};
        int direction = sweep_;
        if (tick - focusTick_ <= 48) {
            int high = -100000;
            for (int i = 0; i < 8; ++i) {
                const auto v = dirs[i];
                const int dot = ((focus_.x-home.x)*v.x + (focus_.y-home.y)*v.y) * (v.x && v.y ? 7 : 10);
                if (dot > high) { high = dot; direction = i; }
            }
        }
        std::array<Point, 3> goals{home, home, home};
        std::array<int, 3> best{-1000000, -1000000, -1000000};
        std::unordered_set<int> walk;
        walk.reserve(terrain.size());
        for (const auto& cell : terrain) {
            if (!ground(cell)) continue;
            const auto p = point(cell);
            walk.insert(p.y * 512 + p.x);
            if (dist2(home, p) < 16) continue;
            for (int lane = 0; lane < 3; ++lane) {
                const auto v = dirs[(direction + lane + 7) % 8];
                const int dx = p.x - home.x, dy = p.y - home.y;
                const int visited = visits_[sector(p)];
                const int score = 4 * (dx*v.x + dy*v.y) - 5 * std::abs(dx*v.y - dy*v.x) -
                    (visited ? std::max(0, 38 - (tick + 1 - visited) * 2) : 0);
                if (score > best[lane]) { best[lane] = score; goals[lane] = p; }
            }
        }
        auto waypoint = [&](Point here, Point wanted, const Value* threat, int jitter) {
            Point chosen = here;
            int top = -1000000;
            for (int dy = -7; dy <= 7; ++dy) for (int dx = -7; dx <= 7; ++dx) {
                const int d = dx*dx + dy*dy;
                if (d < 5 || d > 64) continue;
                const Point p{here.x + dx, here.y + dy};
                if (p.x < 0 || p.y < 0 || p.x > 511 || p.y > 511 || !walk.contains(p.y * 512 + p.x)) continue;
                int score = -4 * manhattan(p, wanted) + (jitter ? ((p.y * 61 + p.x * 37 + jitter) & 15) : 0);
                if (threat) score += 6 * std::min(16, manhattan(p, point(*threat)));
                if (score > top) { top = score; chosen = p; }
            }
            return chosen;
        };

        std::vector<Bid> bids;
        production(view, bids, home, static_cast<int>(intruders.size()), air);
        ActionIndex actions;
        for (const auto& a : view["actions"].array()) {
            const auto kind = text(a, "kind");
            if (one_of(kind, {"attack", "move", "attack_move"})) actions[text(a, "unit")].push_back(&a);
        }
        for (auto* u : army) {
            auto& mem = memory_.at(std::string(text(*u, "id")));
            const bool guard = screen.contains(u);
            const Point here = point(*u);
            const Value* threat = nullptr;
            const Value* target = nullptr;
            float friendly = 0.f, hostile = 0.f, hd = 100000.f, targetScore = -100000.f;
            int localEnemies = 0;
            for (const auto& e : enemies) {
                const float d2 = static_cast<float>(dist2(here, point(e)));
                const float r = reach(e) + 3.f;
                const float danger = matchup(e, *u);
                if (fighting(e) && danger > 0 && d2 <= r*r) {
                    hostile += (0.6f + hp(e)/180.f) * std::min(1.8f, danger) * (1.f + std::min(2.f, value(e)/1200.f));
                    if (d2 < hd) { hd = d2; threat = &e; }
                }
                if (d2 <= 144) ++localEnemies;
                const float fit = matchup(*u, e);
                if (fit <= 0) continue;
                const float myRange = reach(*u);
                if (guard && !intruders.empty() && d2 > 64 && std::find(intruders.begin(), intruders.end(), &e) == intruders.end()) continue;
                if (d2 > 625 || (d2 > 169 && !guard && armor(e) != 2 && !civilian(e))) continue;
                if (guard && intruders.empty() && d2 > (myRange+4)*(myRange+4)) continue;
                float score = 15 * fit - std::sqrt(d2)*3 + (100-hp(e))/6.f + (d2 <= myRange*myRange ? 28.f : 0.f);
                if (!guard && (mem.lane < 2 || mem.lane > 3)) score += civilian(e) ? 27.f : armor(e) == 2 ? 11.f : 0.f;
                if (guard && std::find(intruders.begin(), intruders.end(), &e) != intruders.end()) score += 40.f;
                if (score > targetScore) { targetScore = score; target = &e; }
            }
            if (threat) for (const auto* ally : army) {
                const float fit = matchup(*ally, *threat);
                if (fit > 0 && dist2(point(*ally), here) <= 64)
                    friendly += (0.6f + hp(*ally)/180.f) * std::min(1.8f, fit) * (1.f + std::min(2.f, value(*ally)/1200.f));
            }
            Bid bid{390, nullptr, u};
            const bool critical = hp(*u) <= 30 && threat;
            const bool outmatched = threat && hostile > friendly * (mem.mode == Withdraw ? 1.04f : 1.28f) &&
                (!guard || hp(*u) < 60 || hostile > friendly * 2.f);
            if (critical || outmatched || (mem.mode == Withdraw && hp(*u) <= 38 && dist2(here, home) > 100)) {
                bid.mode = Withdraw;
                bid.priority = critical ? 1370 : 1015;
                bid.destination = waypoint(here, home, threat, mem.stalled > 3 ? tick/3 : 0);
            } else if (target) {
                bid.mode = guard ? Screen : (civilian(*target) && mem.lane != 2 && mem.lane != 3 ? Harass : Engage);
                bid.target = target;
                bid.destination = point(*target);
                bid.priority = guard ? 1090 : localEnemies > 0 ? 955 : 690;
            } else if (guard) {
                bid.mode = Screen;
                const Point goal = !intruders.empty() ? point(*intruders.front()) : home;
                bid.destination = waypoint(here, goal, nullptr, 0);
                bid.hold = dist2(here, goal) <= 49 || bid.destination == here;
                bid.priority = intruders.empty() ? 510 : 870;
            } else {
                bid.mode = mem.lane == 2 || mem.lane == 3 ? Advance : Harass;
                const int lane = mem.lane < 2 ? 0 : mem.lane < 4 ? 1 : 2;
                const int varied = mem.stalled > 4 ? (lane + 1 + ((tick / 8) & 1)) % 3 : lane;
                Point goal = goals[varied];
                if (dist2(here, goal) < 12) goal = goals[(varied + 1 + ((tick / 8) & 1)) % 3];
                bid.destination = waypoint(here, goal, nullptr, mem.stalled > 3 ? tick/3 : 0);
                bid.priority = 580;
            }
            if (bid.destination == here && !bid.target && !bid.hold) continue;
            const bool changed = mem.mode != bid.mode || dist2(mem.destination, bid.destination) > 25;
            const int cooldown = bid.target ? 5 : bid.hold ? 24 : mem.stalled > 3 ? 4 : 8;
            if (tick - mem.sent < (changed ? (critical ? 1 : 3) : cooldown)) continue;
            bid.priority += std::min(25, tick - mem.sent);
            bids.push_back(bid);
        }
        std::stable_sort(bids.begin(), bids.end(), [](const Bid& a, const Bid& b) { return a.priority > b.priority; });
        int budget = num(view["economy"], "credits", 10000);
        for (const auto& bid : bids) {
            if (!orders.remaining()) break;
            if (bid.price > budget || !dispatch(bid, orders, actions)) continue;
            budget -= bid.price;
            if (bid.mcvMove) lastMcvMove_ = tick;
            if (bid.actor) {
                auto& mem = memory_.at(std::string(text(*bid.actor, "id")));
                mem.mode = bid.mode; mem.sent = tick; mem.destination = bid.destination;
                mem.moving = !bid.target && !bid.hold;
            }
        }
    }
};
}

int main() {
    Iron iron;
    return ra_arena::run([&](const ra_arena::Value& view) {
        ra_sparring::Orders orders(view);
        iron.plan(view, orders);
        return orders.take();
    }, {"Iron", "0.1.0"});
}
