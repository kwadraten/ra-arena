#pragma once
#include "ra_arena_bot.hpp"
#include <algorithm>
#include <array>
#include <cmath>
#include <initializer_list>
#include <map>
#include <set>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

namespace meridian {
using namespace std;
using ra_arena::Value;
using Key = string_view;
using List = vector<Value>;

struct Pt {
    int x = 0, y = 0;
    Pt operator+(Pt b) const { return {x + b.x, y + b.y}; }
    Pt operator-(Pt b) const { return {x - b.x, y - b.y}; }
    bool operator==(const Pt&) const = default;
    string arg() const { return to_string(x) + ":" + to_string(y); }
};
inline Pt pos(const Value& v) { return {int(v["x"].integer()), int(v["y"].integer())}; }
inline Key type(const Value& v) { return v["type"].string(); }
inline Key id(const Value& v) { return v["id"].string(); }
inline Key cat(const Value& v) { return v["category"].string(); }
inline Key kind(const Value& v) { return v["kind"].string(); }
inline int hp(const Value& v) { return int(v["health"].integer(100)); }
inline int norm2(Pt a) { return a.x * a.x + a.y * a.y; }
inline double dist(Pt a, Pt b) { return sqrt(norm2(a - b)); }
inline Pt toward(Pt a, Pt b, double steps) {
    double f = steps / max(0.1, dist(a, b));
    return {a.x + int(round((b.x - a.x) * f)), a.y + int(round((b.y - a.y) * f))};
}
inline bool can(const Value& v, Key k) {
    for (auto& s : v["capabilities"].array()) if (s.string() == k) return true;
    return false;
}
inline bool oneOf(Key s, initializer_list<Key> types) { return find(types.begin(), types.end(), s) != types.end(); }
inline bool eng(Key s) { return s.ends_with("ENGINEER"); }
inline bool miner(Key s) { return oneOf(s, {"CMIN", "HARV", "SMIN"}); }
inline bool dog(Key s) { return s == "ADOG" || s == "DOG"; }
inline bool mcv(Key s) { return s.ends_with("MCV") || s == "PCV"; }
inline bool rax(Key s) { return s.ends_with("HAND") || s == "GAPILE" || s == "YABRCK"; }
inline bool air(const Value& u) { return cat(u) == "aircraft" || oneOf(type(u), {"JUMPJET", "SCHP", "ZEP", "DISK", "ROBOJET"}); }
inline bool turret(Key s) { return oneOf(s, {"NALASR", "GAPILL", "YAGGUN", "TESLA", "ATESLA", "GTGCAN", "YAPSYT", "GAPRIS", "NABNKR"}); }
inline bool yard(Key s) { return s.ends_with("CNST"); }

struct Record {
    Pt p{}, destination{};
    int born = 0, last = -100, still = 0, issued = -100, role = 0, cargo = 0;
    string task;
};

// One memory per game. Persist friendly unit records, coordinates and timings.
// All action IDs and enemy references expire at the end of the current turn.
struct Memory {
    Pt home, foe, rally, stage;
    bool ice = false, dune = false, egypt = false, hail = false, troops = false, allied = false, yuri = false;
    int starting = 0, lastDeploy = -100, airTime = -500, charge = -1000;
    int drones = 0, lastYard = -1, conscripts = 0;
    bool forwardBase = false;
    int seenBase = -1, engineers = 0, scouts = 0, captured = -500;
    map<string, Record, less<>> units;
    vector<Pt> sweep;
    array<unsigned char, 256 * 256> explored{};
    bool known(Pt p) const {
        return p.x >= 0 && p.y >= 0 && p.x < 256 && p.y < 256 && explored[256 * p.y + p.x];
    }
    bool safe(Pt p) const {
        // Unknown cells are only used inside the interior of the isometric board.
        // A pathfinder may detour around a blocked cell. Off-map orders are illegal.
        if (known(p)) return true;
        int sum = p.x + p.y, spread = abs(p.x - p.y);
        if (ice) return sum >= 106 && sum <= 255 && spread <= 79;
        if (dune) return sum >= 98 && sum <= 163 && spread <= 37;
        if (egypt) return sum >= 110 && sum <= 147 && spread <= 59;
        return sum >= 100 && sum <= 230 && spread <= 65;
    }
    void init(const Value& v) {
        home = pos(v["units"][0]);
        for (auto& u : v["units"].array()) if (type(u) == "SMCV") home = pos(u);
        troops = v["units"].size() > 1;
        rally = {int(v["rally"][0].integer()), int(v["rally"][1].integer())};
        starting = int(v["economy"]["credits"].integer());
        for (auto& u : v["players"].array()) if (!u["own"].boolean()) {
            Key s = u["country"].string();
            allied = oneOf(s, {"Alliance", "French", "Germans", "British", "Americans"});
            yuri = s == "YuriCountry";
        }
        // Evaluation maps have distinct rally points and two published starts.
        Pt a, b;
        if (rally.x == 100) { ice = true; a = {39, 82}; b = {146, 76}; }
        else if (rally.x == 84) { hail = true; a = {79, 109}; b = {89, 61}; }
        else if (rally.x == 66) { egypt = true; a = {41, 91}; b = {91, 41}; }
        else { dune = true; a = {56, 81}; b = {82, 54}; }
        foe = dist(home, a) < dist(home, b) ? b : a;
        stage = toward(home, foe, 14);
        if (ice) stage = home.x < 80 ? Pt{63, 67} : Pt{125, 65};
        if (dune) stage = home.x < 80 ? Pt{62, 75} : Pt{76, 60};
        sweep.push_back(foe);
        static constexpr Pt directions[] = {
            {1, 0}, {0, 1}, {-1, 0}, {0, -1}, {-1, 1}, {1, 1}, {1, -1}, {-1, -1}
        };
        for (int radius : {8, 16, 24}) {
            for (Pt d : directions) {
                Pt p = toward(foe, foe + d, radius);
                if (safe(p)) sweep.push_back(p);
            }
        }
        if (hail) for (auto p : {Pt{79, 24}, Pt{86, 22}, Pt{89, 140}, Pt{83, 142}}) sweep.push_back(p);
        if (dune) for (auto p : {Pt{56, 67}, Pt{86, 73}, Pt{68, 55}, Pt{74, 85}, Pt{50, 49}, Pt{38, 66}, Pt{96, 66}}) sweep.push_back(p);
        if (ice) for (auto p : {Pt{92, 88}, Pt{76, 62}, Pt{87, 62}, Pt{64, 56}, Pt{125, 60}, Pt{95, 114}, Pt{131, 109}}) sweep.push_back(p);
    }
};

// The arrays, string views, and indexes below borrow only this observation.
struct Turn {
    Memory& mem;
    const Value& view;
    const List &army, &base, &enemy, &acts, &prod, &neutral;
    const int t, cap, cash, power;
    vector<string> orders;
    set<Key> used, lane;
    map<Key, int> count, hostile;
    map<Key, const Value*> obj, available;
    map<Key, vector<const Value*>> attacks, options;
    vector<const Value*> buildings;
    int airCount = 0, infantry = 0, armor = 0, nearInf = 0, nearAir = 0;
    double nearest = 999;
    const Value *danger = nullptr;
    Pt goal;
    Turn(Memory& m, const Value& v) : mem(m), view(v),
        army(v["units"].array()), base(v["buildings"].array()), enemy(v["enemies"].array()),
        acts(v["actions"].array()), prod(v["production"].array()), neutral(v["neutralBuildings"].array()),
        t(int(v["tick"].integer())), cap(int(v["maxOrdersPerStep"].integer())),
        cash(int(v["economy"]["credits"].integer())),
        power(int(v["economy"]["powerOutput"].integer() - v["economy"]["powerDrain"].integer())) {
        if (mem.sweep.empty()) mem.init(v);
        if (mem.ice && !mem.troops && !mem.forwardBase) {
            for (auto& b : base) if (type(b) == "NACNST") {
                mem.home = pos(b) + Pt{1, 1};
                // Cover the approach through the gems or the gap in the northern cliff.
                mem.stage = mem.foe.x > 100 ? Pt{98, 90} : Pt{87, 71};
                mem.forwardBase = true;
            }
        }
        for (auto& b : base) if (yard(type(b)) && dist(pos(b), mem.foe) < 14) mem.captured = t;
        goal = mem.foe;
        for (auto ls : {&army, &base, &enemy, &neutral}) for (auto& u : *ls) {
            obj[id(u)] = &u;
            if (ls == &army || ls == &base) ++count[type(u)];
        }
        for (auto& a : acts) {
            options[kind(a)].push_back(&a);
            if (kind(a) == "produce") available[type(a)] = &a;
            if (kind(a) == "attack") attacks[a["unit"].string()].push_back(&a);
        }
        observeMap();
        trackUnits();
        evaluateThreats();
    }

    void observeMap() {
        for (auto& row : view["exploredTerrain"].array()) {
            int x = int(row["x"].integer()), y = int(row["y"].integer());
            for (char c : row["cells"].string()) {
                if (c != 'f' && x >= 0 && x < 256 && y >= 0 && y < 256) mem.explored[y * 256 + x] = 1;
                ++x;
            }
        }
    }

    void trackUnits() {
        for (auto& u : army) {
            auto& r = mem.units[string(id(u))];
            if (r.last < 0) {
                r.born = t;
                if (type(u) == "E2") r.role = ++mem.conscripts;
                if (type(u) == "DRON") ++mem.drones;
                if (type(u) == "SENGINEER") r.role = ++mem.engineers;
                if (type(u) == "DOG") r.role = ++mem.scouts;
            }
            if (pos(u) == r.p && r.last == t - 1 && r.cargo == u["cargo"].integer()) ++r.still;
            else r.still = 0;
            r.p = pos(u); r.last = t; r.cargo = int(u["cargo"].integer());
        }
    }

    void evaluateThreats() {
        double priority = -1e9;
        for (auto& e : enemy) {
            Key s = type(e);
            ++hostile[s];
            if (air(e) && !oneOf(s, {"V3ROCKET", "SPYP", "BPLN"})) { ++airCount; mem.airTime = t; }
            if (cat(e) == "building") {
                buildings.push_back(&e);
                if (yard(s)) mem.lastYard = t;
                if (!s.starts_with("CA") && (yard(s) || dist(pos(e), mem.foe) < 16)) mem.seenBase = t;
                double value = yard(s) ? 80 : s.ends_with("WEAP") ? 55 : rax(s) ? 40 :
                             s.ends_with("REFN") ? 35 : turret(s) ? 30 : s.starts_with("CA") ? 0 : 20;
                value -= dist(pos(e), mem.foe) * 0.35;
                if (value > priority) { priority = value; goal = pos(e); }
            } else {
                if (cat(e) == "infantry" && !air(e) && s != "SLAV") ++infantry;
                if (cat(e) == "vehicle" && !air(e) && !miner(s)) ++armor;
                double d = dist(pos(e), mem.home);
                if (d < 22 && cat(e) == "infantry" && !air(e)) ++nearInf;
                if (d < 32 && air(e)) ++nearAir;
                if (d < nearest && !miner(s) && !air(e) && s != "SLAV") { nearest = d; danger = &e; }
                if (mcv(s)) { priority = 500; goal = pos(e); }
            }
        }
    }

    // Reserve each actor and production category only after accepting an order.
    bool issue(string s, Key actor = {}, Key row = {}) {
        if (int(orders.size()) >= cap || s.empty() || used.count(actor) || lane.count(row)) return false;
        orders.push_back(std::move(s));
        if (!actor.empty()) used.insert(actor);
        if (!row.empty()) lane.insert(row);
        return true;
    }
    bool take(const Value& a) {
        auto k = kind(a);
        bool control = oneOf(k, {"produce", "place", "cancel", "hold", "resume"});
        return issue(string(id(a)), a["unit"].string(), control ? cat(a) : Key{});
    }
    bool req(const Value& u, Key k, string arg = {}) {
        if (!can(u, k)) return false;
        return issue("r:" + to_string(t) + ":" + string(k) + ":" + string(id(u)) + (arg.empty() ? "" : ":" + arg), id(u));
    }
    Record& state(const Value& u) { return mem.units.find(id(u))->second; }
    bool make(Key s) {
        auto it = available.find(s);
        if (it == available.end()) return false;
        for (auto& p : prod) if (cat(*it->second) == cat(p)) return false;
        return take(*it->second);
    }
    void march(const Value& u, Pt p, bool aggressive = false, int period = 15) {
        auto& r = state(u);
        Key k = (aggressive && can(u, "attack_march")) ? "attack_march" : "march";
        if (r.task == k && dist(r.destination, p) < 2 && t - r.issued < period) return;
        if (p.x <= 0 || p.y <= 0 || p.x > 255 || p.y > 255) return;
        if (!mem.safe(p)) return;
        if (view["exploredTerrain"].is_null()) {
            bool sampled = false;
            for (auto& cell : view["terrain"].array()) if (pos(cell) == p) { sampled = true; break; }
            if (!sampled) return;
        }
        if (req(u, k, p.arg())) { r.task = k; r.destination = p; r.issued = t; }
    }

    void deploy();
    void place();
    void production();
    void combat();
    void capture(const Value& u, set<Key>& assigned);
    bool garrison(const Value& u);
    void drone(const Value& u);
    void engage(const Value& u, Pt destination, bool pushing, bool guard, bool cleanup);
    void specials();
};
}
