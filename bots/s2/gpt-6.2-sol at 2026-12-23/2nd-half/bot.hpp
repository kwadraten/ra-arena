#pragma once

#include "ra_arena_bot.hpp"

#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <initializer_list>
#include <memory>
#include <string>
#include <string_view>
#include <unordered_map>
#include <vector>

namespace bot {

using ra_arena::Value;
using Str = std::string_view;
namespace rq = ra_arena::request;

struct Pos {
    int x = -1, y = -1;
    bool valid() const { return x >= 0 && y >= 0 && x < 512 && y < 512; }
    friend bool operator==(Pos, Pos) = default;
};
inline int d2(Pos a, Pos b) { return (a.x-b.x)*(a.x-b.x) + (a.y-b.y)*(a.y-b.y); }
inline int cheb(Pos a, Pos b) { return std::max(std::abs(a.x-b.x), std::abs(a.y-b.y)); }
inline double dist(Pos a, Pos b) { return std::sqrt(double(d2(a,b))); }
inline Pos blend(Pos a, Pos b, int pct) {
    return {a.x + (b.x-a.x)*pct/100, a.y + (b.y-a.y)*pct/100};
}
inline bool one_of(Str a, std::initializer_list<Str> all) {
    for (auto b : all) if (a == b) return true;
    return false;
}
inline Pos pos(const Value& v) { return {int(v["x"].integer(-1)), int(v["y"].integer(-1))}; }

enum class Mode { Battle, Meat, Naval, Wealth };
enum class Move { Foot, Land, Water, Amphibious, Air };
enum class IfvRole { Empty, Guardian, Gun, Repair };

struct Obj {
    const Value* j = nullptr;
    Str id, type, category, mission, owner;
    Pos p, dest;
    int hp = 100, veteran = 0;
    bool deployed = false, moving = false, online = true, constructing = false;
    bool has(Str cap) const;
};

struct Ctx {
    const Value& v;
    const ra_arena::MatchCache& rules;
    std::vector<Obj> units, buildings, enemies, neutrals;
    Mode mode = Mode::Battle;
    int frame = 0, tick = 0, cash = 0, available = 0, power = 0, limit = 1;
    bool super = true, explored = false;
    Pos home, rally, enemyBase;
    Str enemyCountry;
    double ourForce = 0, enemyForce = 0, enemyNear = 0;
    int enemyAir = 0, enemyShips = 0;

    Ctx(const Value&, const ra_arena::MatchCache&);
    int count(Str type) const; // Includes own under-construction objects, not queue.
    int pending(Str type) const;
    bool busy(Str category) const;
    int price(Str type, int fallback) const;
    const Obj* own(Str id) const;
    const Obj* enemy(Str id) const;
    const Obj* neutral(Str id) const;
    const Value* offer(Str type) const;
private:
    std::unordered_map<Str, const Obj*> own_, hostile_, neutral_;
    std::unordered_map<Str, const Value*> offers_;
    std::unordered_map<Str, int> counts_, pending_;
};

Move mobility(const Obj&);
bool is_mcv(Str);
bool is_miner(Str);
bool is_engineer(Str);
bool is_building(const Obj&);
bool is_air(const Obj&);
bool is_ship(const Obj&);
bool is_combat(const Obj&);
bool is_armed_building(Str);
double strength(const Obj&); // Rough ground/naval threat units, scaled by health.
IfvRole ifv_role(const Obj&);

class Nav {
public:
    Nav();
    ~Nav();
    void update(const Ctx&);
    int kind(Pos) const; // -1 unknown; engine terrain enum otherwise
    int ore(Pos) const;
    bool visible(Pos) const;
    bool sampled(Pos) const;
    bool live_sample(Pos) const;
    bool occupied(Pos) const;
    bool blocked(Pos) const; // static blocker/observed footprint
    bool interior(Pos) const; // safe cell inside publicly known/inferred playable boundary
    bool goal_ok(Pos) const;
    void avoid_goal(Pos, int untilFrame) const;
    bool traversable(Pos, Move, bool unknown = false) const;
    // Octile cost in tenths of a cell, penalized through unknowns; -1 if disconnected.
    int route(Pos from, Pos to, Move m) const;
    Pos snap(Pos goal, Pos from, Move m, int radius = 8, bool unknown = false) const;
    Pos waypoint(Pos from, Pos goal, Move m, int stride = 14) const;
    Pos water_sidestep(Pos from, Pos goal, int salt) const;
    Pos scout(Pos from, Move m, Pos bias, int salt = 0) const;
    Pos ore_near(Pos from, int radius = 32) const;
    const std::vector<Pos>& ore_cells() const;
    Pos center() const;
private:
    struct Impl;
    std::unique_ptr<Impl> p_;
};

class Book {
public:
    Book(const Ctx&, const Nav&);
    // Propose this tick's candidate. Higher score wins same channel. Cost is optional
    // extra cash committed by a produce order. Category/actor checks are automatic.
    void add(const Value& a, int priority, int cost = 0);
    void produce(Str type, int priority, int cost = 0);
    // Parameterized commands; capability/target validation is done here.
    void march(const Obj&, Pos, bool attack, int priority);
    void cell(const Obj&, Str verb, Pos, int priority);
    void target(const Obj&, Str verb, const Obj& target, int priority);
    void self(const Obj&, Str verb, int priority);
    void keep(const Obj&, int priority); // Preserve the current mission over lower-priority proposals.
    void superweapon(Str type, Pos, int priority);
    std::vector<std::string> finish();
private:
    struct Proposal { std::string id; Str actor, lane, kind; Pos p; int score, cost; };
    const Ctx& c_;
    const Nav& n_;
    std::vector<Proposal> all_;
};

// Priority bands: 1100+ MCV / exceptional saves, 950-1099 placements and urgent micro,
// 800-949 critical production/capture/favorable attack, 550-799 routine combat/production,
// 200-549 scouting, support and routine formation. Independent channels may all be accepted.
void economy(const Ctx&, const Nav&, Book&);
void tactics(const Ctx&, const Nav&, Book&);
void support(const Ctx&, const Nav&, Book&);
void landing(const Ctx&, const Nav&, Book&);
void mechanize(const Ctx&, const Nav&, Book&);
void raids(const Ctx&, const Nav&, Book&);
void coast(const Ctx&, const Nav&, Book&);
void fortress(const Ctx&, const Nav&, Book&);
void airlift(const Ctx&, const Nav&, Book&);

} // namespace bot
