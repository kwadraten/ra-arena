#pragma once

#include "ra_arena_bot.hpp"
#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <limits>
#include <map>
#include <numeric>
#include <set>
#include <string>
#include <string_view>
#include <tuple>
#include <unordered_map>
#include <unordered_set>
#include <utility>
#include <vector>

namespace tide {
using namespace std;
using ra_arena::Value;
using SV = string_view;
namespace req = ra_arena::request;

struct Pos {
    int x=-1, y=-1;
    bool valid() const { return unsigned(x)<512 && unsigned(y)<512; }
    int key() const { return 512*y+x; }
    bool operator==(const Pos&) const = default;
    Pos operator+(Pos r) const { return {x+r.x,y+r.y}; }
    Pos operator-(Pos r) const { return {x-r.x,y-r.y}; }
};
inline int d2(Pos a, Pos b) { int x=a.x-b.x, y=a.y-b.y; return x*x+y*y; }
inline double dist(Pos a, Pos b) { return sqrt(double(d2(a,b))); }
inline Pos lerp(Pos a,Pos b,double t) {
    return {a.x+int(round((b.x-a.x)*t)), a.y+int(round((b.y-a.y)*t))};
}
inline Pos toward(Pos a,Pos b,double n) { return lerp(a,b,n/max(1.0,dist(a,b))); }
inline Pos xy(const Value& v) { return {int(v["x"].integer(-1)),int(v["y"].integer(-1))}; }
inline bool oneOf(SV s,initializer_list<SV> list) { return find(list.begin(),list.end(),s)!=list.end(); }
inline bool mcv(SV t) { return oneOf(t,{"SMCV","AMCV","PCV"}); }
inline bool conyard(SV t) { return t.ends_with("CNST"); }
inline bool shipyard(SV t) { return t.ends_with("YARD"); }
inline bool miner(SV t) { return oneOf(t,{"CMIN","HARV","SMIN"}); }
inline bool engineer(SV t) { return t.ends_with("ENGINEER"); }
inline bool swimmer(SV t) { return oneOf(t,{"GHOST","TANY","TANYA"}); }
inline bool ferryType(SV t) { return oneOf(t,{"SAPC","LCRF","YHVR"}); }
inline bool plane(SV t) { return oneOf(t,{"ZEP","DISK","JUMPJET","ORCA","BEAG","SHAD","SCHP","HORNET","ASW","PDPLANE","SPYP"}); }

enum Mode { Battle, Meat, Naval, Mega };
struct Unit {
    const Value *raw=nullptr;
    // Borrowed strings, only valid for this decision. uid tracks a friendly unit between observations.
    SV id, type, cat, mission, target;
    Pos p, dest;
    int hp=100, uid=0, cargo=-1, occupants=-1, vet=0, still=0;
    bool moving=false, ready=true, range=false, canFire=false, deployed=false, building=false;
    bool cap(SV kind) const {
        for (const auto& s:(*raw)["capabilities"].array()) if (s.string()==kind) return true;
        return false;
    }
    const Value& operator[](SV k) const { return (*raw)[k]; }
    bool air() const { return cat=="aircraft" || plane(type); }
    bool sea() const { return cat=="naval" || shipyard(type) || oneOf(type,{"SUB","DRED","HYD","DEST","BSUB","CARRIER","AEGIS","SQD","DLPH","SAPC","LCRF","YHVR"}); }
    bool inf() const { return cat=="infantry"; }
};
struct Action {
    SV id, kind, unit, type, cat, target;
    Pos p;
};
struct Prod {
    SV cat,type,state;
    int progress,queued;
};
struct Cell {
    int kind=-1, pass=-1, ore=-1, height=-1, bridge=0, sampled=-1;
    bool visible=false, gems=false, blocked=false;
};

// All decisions use this projection. The grid stores only our own observations.
struct World {
    ra_arena::MatchCache cache;
    Mode mode=Battle;
    const Value* view=nullptr;
    int frame=0, tick=0, cash=0, power=0, drain=0, spare=0, limit=1;
    bool mapPresent=false;
    int spawn=-1, foe=-1;
    Pos home, goal, center, firstGuess; // home = original MCV, goal = estimated enemy base
    vector<Pos> starts;
    string country;
    bool found=false; // observed enemy base
    int siegeUntil=0, rushUntil=0;
    bool besieged() const { return frame<siegeUntil; }
    bool korea() const { return country=="Alliance" || enemyCount("BEAG")>0; }
    bool alliedFoe() const { return oneOf(country,{"Americans","Alliance","British","Germans","French"}) || enemyCount("GACNST"); }
    // The east yard has a short route to the opposite island's southern
    // landing lanes. Commit it to the interception instead of a ferry.
    bool forwardYard() const { return mode==Naval && spawn==2 && country=="Russians"; }
    Pos entrance() const {
        static constexpr Pos shore[]={{65,99},{104,67},{124,97},{101,132}};
        return mode==Naval && unsigned(spawn)<4 ? shore[spawn] : toward(home,firstGuess,8);
    }
    // Shore and resource scouting headings for the public start locations. Actual
    // construction / harvesting is selected only from this seat's candidates.
    Pos coast() const {
        constexpr Pos targets[]={{43,85},{87,69},{120,86},{106,155}};
        constexpr Pos islands[]={{116,87},{71,47},{44,74},{86,111}};
        if(mode==Mega && unsigned(spawn)<4) return islands[spawn];
        return mode==Naval && unsigned(spawn)<4 ? targets[spawn] : Pos{};
    }
    Pos resource() const {
        constexpr Pos pockets[]={{28,91},{96,26},{163,108},{79,150},{56,115},{112,166},{153,74},{119,92}};
        return mode==Battle && unsigned(spawn)<8 ? pockets[spawn] : Pos{};
    }
    vector<Unit> units, buildings, enemies, neutral;
    vector<Action> actions;
    vector<Prod> prod;
    vector<Pos> samples;
    vector<Cell> grid=vector<Cell>(512*512);
    unordered_map<SV,int> counts,hostiles;
    unordered_map<SV,const Unit*> objects;
    unordered_map<SV,vector<const Action*>> byActor;
    unordered_map<SV,const Action*> offers;
    vector<string> orders;
    unordered_set<SV> actors, lanes;
    bool superUsed=false;

    const Cell& cell(Pos p) const {
        static const Cell unknown;
        return p.valid() ? grid[p.key()] : unknown;
    }
    bool seen(Pos p) const { return cell(p).kind>=0; }
    bool visible(Pos p) const { return cell(p).visible; }
    bool sampled(Pos p) const { return cell(p).sampled==tick; }
    int count(SV t) const { auto i=counts.find(t); return i!=counts.end()?i->second:0; }
    int enemyCount(SV t) const { auto i=hostiles.find(t); return i!=hostiles.end()?i->second:0; }
    const Unit* get(SV id) const { auto i=objects.find(id); return i!=objects.end()?i->second:nullptr; }
    const Unit* own(SV type) const {
        for(const Unit& u:buildings) if(u.type==type) return &u;
        for(const Unit& u:units) if(u.type==type) return &u;
        return nullptr;
    }
    const Prod* queue(SV cat) const { for(const auto& q:prod) if(q.cat==cat) return &q; return nullptr; }
    bool busy(SV cat) const { return lanes.count(cat) || queue(cat); }
    int pending(SV type) const {
        int n=0;
        for(const auto& q:prod) if(q.type==type) n+=1+q.queued;
        return n;
    }
    bool offered(SV t) const { return offers.count(t); }
    bool free(const Unit& u) const { return int(orders.size())<limit && !actors.count(u.id); }
    const vector<const Action*>& forUnit(const Unit& u) const {
        static const vector<const Action*> none;
        auto i=byActor.find(u.id); return i!=byActor.end()?i->second:none;
    }
    const Action* candidate(const Unit& u,SV kind,SV target={}) const {
        for(const auto* a:forUnit(u)) if(a->kind==kind && (target.empty() || a->target==target)) return a;
        return nullptr;
    }

    // Only current candidates and typed, capability-checked requests may enter a batch.
    bool issue(const Action& a) {
        if(int(orders.size())>=limit || a.kind=="wait" || a.id.empty() || a.id.size()>96) return false;
        if(oneOf(a.kind,{"produce","place","hold","resume","cancel"})) {
            if(a.cat.empty() || !lanes.insert(a.cat).second) return false;
        } else if(a.unit.empty() || !actors.insert(a.unit).second) return false;
        orders.emplace_back(a.id); return true;
    }
    bool act(const Unit& u, SV kind, SV target={}) {
        if(!free(u)) return false;
        auto* a=candidate(u,kind,target);
        return a && issue(*a);
    }
    bool produce(SV t, bool enqueue=false) {
        auto it=offers.find(t);
        return it!=offers.end() && (enqueue || !busy(it->second->cat)) && issue(*it->second);
    }
    bool control(SV kind,SV type) {
        for(const auto& a:actions) if(a.kind==kind && a.type==type) return issue(a);
        return false;
    }
    bool request(const Unit& u, SV kind, string id) {
        if(!free(u) || !u.cap(kind) || id.size()>96) return false;
        actors.insert(u.id); orders.push_back(move(id)); return true;
    }
    bool march(const Unit& u, Pos p, bool attackMove=false) {
        if(!free(u) || !p.valid() || (!mapPresent && !sampled(p))) return false;
        if(attackMove && u.cap("attack_march")) return request(u,"attack_march",req::attack_march(tick,u.id,p.x,p.y));
        return request(u,"march",req::march(tick,u.id,p.x,p.y));
    }
    bool attack(const Unit& u,const Unit& e) { return act(u,"attack",e.id); }
    bool board(const Unit& u,const Unit& ship) {
        return act(u,"board",ship.id) || (ship["capacity"].integer()>0 && request(u,"board",req::board(tick,u.id,ship.id)));
    }
    bool stop(const Unit& u) { return request(u,"stop",req::stop(tick,u.id)); }
    bool fire(SV type,Pos p={}) {
        if(superUsed || int(orders.size())>=limit) return false;
        for(const auto& s:(*view)["superweapons"].array()) {
            if(s["type"].string()!=type) continue;
            SV target=s["target"].string();
            if(target=="cell" && p.valid()) orders.push_back(req::superweapon(tick,type,p.x,p.y));
            else if(target=="none") orders.push_back(req::superweapon(tick,type));
            else return false;
            return superUsed=true;
        }
        return false;
    }
    void update(const Value& v);
    void locate();
    void scout();
    void terrain();
private:
    struct Track { string type; Pos p; int uid, still; };
    unordered_map<string, Track> tracks;
    int nextUid=0;
};
}
