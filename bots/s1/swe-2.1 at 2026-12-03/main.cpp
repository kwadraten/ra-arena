#include "ra_arena_bot.hpp"

#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <limits>
#include <map>
#include <optional>
#include <set>
#include <string>
#include <string_view>
#include <unordered_map>
#include <unordered_set>
#include <utility>
#include <vector>

using ra_arena::Value;

namespace {

struct Pt {
    int x = 0, y = 0;
    Pt operator-(const Pt& o) const { return {x-o.x,y-o.y}; }
    Pt operator+(const Pt& o) const { return {x+o.x,y+o.y}; }
    bool operator==(const Pt& o) const = default;
    bool operator<(const Pt& o) const { return y == o.y ? x < o.x : y < o.y; }
};
int dist2(Pt a, Pt b) { int dx = a.x-b.x, dy = a.y-b.y; return dx*dx+dy*dy; }
double dist(Pt a, Pt b) { return std::sqrt(double(dist2(a,b))); }
Pt toward(Pt a, Pt b, double f) {
    return {int(std::lround(a.x + (b.x-a.x)*f)), int(std::lround(a.y + (b.y-a.y)*f))};
}

struct Obj {
    std::string id, type, category, mode, owner;
    Pt p;
    int health = 100, cargo = 0, occupants = 0, capacity = 0, veterancy = 0;
    std::unordered_set<std::string> caps;
};
struct Act {
    std::string id, kind, unit, type, category, target;
    Pt p{-1,-1};
};
struct Prod {
    std::string category, type, state;
    int progress = 0, queued = 0;
};

std::string sv(std::string_view x) { return std::string(x); }
Obj read_obj(const Value& v) {
    Obj o;
    o.id = sv(v["id"].string()); o.type = sv(v["type"].string());
    o.category = sv(v["category"].string()); o.mode = sv(v["mode"].string());
    o.owner = sv(v["owner"].string());
    o.p = {int(v["x"].integer()), int(v["y"].integer())};
    o.health = int(v["health"].integer(100));
    o.cargo = int(v["cargo"].integer(0));
    o.occupants = int(v["occupants"].integer(0));
    o.capacity = int(v["capacity"].integer(0));
    o.veterancy = int(v["veterancy"].integer(0));
    for (const Value& c : v["capabilities"].array()) o.caps.insert(sv(c.string()));
    return o;
}
Act read_act(const Value& v) {
    Act a;
    a.id = sv(v["id"].string()); a.kind = sv(v["kind"].string());
    a.unit = sv(v["unit"].string()); a.type = sv(v["type"].string());
    a.category = sv(v["category"].string()); a.target = sv(v["target"].string());
    a.p = {int(v["x"].integer(-1)), int(v["y"].integer(-1))};
    return a;
}
Prod read_prod(const Value& v) {
    return {sv(v["category"].string()), sv(v["type"].string()), sv(v["state"].string()),
            int(v["progress"].integer()), int(v["queued"].integer())};
}

bool is_mcv(const std::string& t) { return t=="SMCV" || t=="AMCV" || t=="PCV"; }
bool is_harvester(const std::string& t) { return t=="HARV" || t=="CMIN" || t=="SMIN"; }
bool is_engineer(const std::string& t) { return t=="ENGINEER" || t=="SENGINEER" || t=="YENGINEER"; }
bool is_scout_inf(const std::string& t) { return t=="DOG" || t=="ADOG" || t=="E2" || t=="E1"; }
bool is_combat_vehicle(const std::string& t) {
    return t=="HTNK" || t=="APOC" || t=="TTNK" || t=="HTK" || t=="DRON" || t=="V3" ||
           t=="MTNK" || t=="MGTK" || t=="SREF" || t=="FV" || t=="TNKD" || t=="LTNK" || t=="YTNK";
}
bool is_combat_inf(const std::string& t) {
    return t=="E2" || t=="FLAKT" || t=="SHK" || t=="DESO" || t=="INIT" || t=="BRUTE" ||
           t=="E1" || t=="GGI" || t=="TANY" || t=="BORIS" || t=="SNIPE" || t=="YURI" || t=="YURIPR";
}
bool is_aircraft(const std::string& t) {
    return t=="ZEP" || t=="ORCA" || t=="DISK" || t=="HIND" || t=="SCHP" || t=="SHAD" || t=="BEAG" || t=="JUMPJET";
}
bool is_combat_unit(const Obj& o) {
    if (o.category == "vehicle" || o.category == "aircraft" || o.category == "naval")
        return is_combat_vehicle(o.type) || is_aircraft(o.type);
    if (o.category == "infantry") return is_combat_inf(o.type);
    return false;
}
bool is_enemy_threat(const Obj& o) {
    if (o.category == "building") {
        return o.type=="NATESLA" || o.type=="NALASR" || o.type=="GAPILL" || o.type=="NASAM" ||
               o.type=="NAFLAK" || o.type=="GTGCAN" || o.type=="YAGGUN" || o.type=="GAGUN" || o.type=="ATESLA" || o.type=="YAPSYT";
    }
    return is_combat_vehicle(o.type) || is_combat_inf(o.type) || is_aircraft(o.type);
}

bool ends(std::string_view s, std::string_view z) { return s.size()>=z.size() && s.substr(s.size()-z.size())==z; }
bool is_power(const std::string& t) { return ends(t,"POWR") || t=="NANRCT"; }
bool is_refinery(const std::string& t) { return ends(t,"REFN"); }
bool is_barracks(const std::string& t) { return t=="NAHAND" || t=="GAPILE" || t=="YABRCK"; }
bool is_factory(const std::string& t) { return ends(t,"WEAP"); }
bool is_radar(const std::string& t) { return t=="NARADR" || t=="GAAIRC" || t=="NAPSIS"; }
bool is_conyard(const std::string& t) { return ends(t,"CNST"); }
bool is_tech(const std::string& t) { return ends(t,"TECH"); }

struct CellInfo {
    int8_t kind = -1;
    bool explored = false, visible = false, gems = false, object = false, overlay = false;
    int16_t lastSeen = -1000;
};

struct UnitMemory {
    Pt goal{-1000,-1000};
    Pt last{-1000,-1000};
    std::string mode;
    int issued = -1000, still = 0;
    bool active = false;
};

struct StaticEnemy {
    std::string type, category;
    Pt p;
    int tick = 0, health = 100;
};

struct BotState {
    bool initialized = false;
    int mapId = -1;
    Pt ownStart, enemyStart, center;
    std::array<CellInfo, 512*512> cells{};
    int maxX = 0, maxY = 0;
    std::unordered_map<std::string, UnitMemory> units;
    std::map<std::pair<int,int>, StaticEnemy> staticEnemies;
    std::map<std::pair<int,int>, Obj> neutrals;
    std::unordered_set<std::string> rallySet;
    std::unordered_map<std::string,int> repairUntil;
    Pt mcvGoal{-1,-1};
    int mcvLastMoveTick = -100;
    Pt lastMcv{-1,-1};
    int deployIssued = -1000;
    bool stopIssued = false;
    bool assault = false;
    int assaultTick = -100000;
    int wave = 0;
    int lastEnemySeen = -100000;
    int lastAttacked = -100000;
    int scoutPhase = 0;
    int productionLog = 0;
    int lastTick = -1;
};

CellInfo& cell(BotState& s, int x, int y) { return s.cells[size_t(y)*512+size_t(x)]; }
const CellInfo& cell(const BotState& s, int x, int y) { return s.cells[size_t(y)*512+size_t(x)]; }
bool valid(Pt p) { return p.x>=0 && p.y>=0 && p.x<512 && p.y<512; }

char explored_symbol(int kind, bool visible) {
    if (kind < 0) return 'f';
    if (!visible) return char('0' + kind);
    return char('g' + kind);
}

void observe_map(BotState& s, const Value& view) {
    int tick = int(view["tick"].integer());
    // exploredTerrain is the durable baseline. Rows are compact and available even in shrouded areas.
    for (const Value& row : view["exploredTerrain"].array()) {
        int y = int(row["y"].integer()), x0 = int(row["x"].integer());
        std::string cs = sv(row["cells"].string());
        for (size_t i=0;i<cs.size();++i) {
            char c = cs[i]; if (c=='f') continue;
            int k=-1; bool vis=false;
            if (c>='0' && c<='9') { k=c-'0'; vis=false; }
            else if (c=='a'||c=='b') { k=c-'a'+10; vis=false; }
            else if (c>='g' && c<='r') { k=c-'g'; vis=true; }
            if (k>=0) {
                int x=x0+int(i); if (!valid({x,y})) continue;
                auto& cinfo=cell(s,x,y);
                cinfo.kind=int8_t(k); cinfo.explored=true; cinfo.visible=vis;
                if (vis) cinfo.lastSeen=tick;
                s.maxX=std::max(s.maxX,x); s.maxY=std::max(s.maxY,y);
            }
        }
    }
    // current terrain carries dynamic resource/object/overlay data.
    for (const Value& t : view["terrain"].array()) {
        int x=int(t["x"].integer()), y=int(t["y"].integer());
        if (!valid({x,y})) continue;
        auto& cinfo=cell(s,x,y);
        cinfo.kind=int8_t(t["kind"].integer(cinfo.kind));
        cinfo.explored=true; cinfo.visible=true; cinfo.lastSeen=tick;
        cinfo.gems=t["gems"].boolean(false);
        cinfo.object=!t["object"].is_null(); cinfo.overlay=!t["overlay"].is_null();
        s.maxX=std::max(s.maxX,x); s.maxY=std::max(s.maxY,y);
    }
}

void identify(BotState& s, const Value& view, const std::vector<Obj>& units) {
    if (s.initialized) return;
    int rx=int(view["rally"][0].integer()), ry=int(view["rally"][1].integer());
    s.center={rx,ry};
    struct MapDef { Pt a,b,center; };
    static const MapDef defs[] = {
        {{39,82},{146,76},{100,100}},   // ice
        {{79,109},{89,61},{84,85}},     // hail-mary
        {{41,91},{91,41},{66,66}},      // egypt
        {{56,81},{82,54},{69,68}},      // dune
    };
    int best=0,bd=1<<30;
    for (int i=0;i<4;i++) {
        int d=dist2({rx,ry},defs[i].center);
        if (d<bd) {bd=d;best=i;}
    }
    s.mapId=best;
    Pt mcv=defs[best].a;
    for (const auto& u:units) if (is_mcv(u.type)) {mcv=u.p;break;}
    s.ownStart=mcv;
    s.enemyStart = dist2(mcv,defs[best].a) < dist2(mcv,defs[best].b) ? defs[best].b : defs[best].a;
    s.center = defs[best].center;
    s.initialized=true;
}

int count_building(const std::vector<Obj>& bs, const std::string& type) {
    int n=0; for (const auto& b:bs) if (b.type==type) ++n; return n;
}
int count_pred(const std::vector<Obj>& bs, bool(*f)(const std::string&)) {
    int n=0; for (const auto& b:bs) if (f(b.type)) ++n; return n;
}
int count_units(const std::vector<Obj>& us, bool(*f)(const std::string&)) {
    int n=0; for (const auto& u:us) if (f(u.type)) ++n; return n;
}
int queued_type(const std::vector<Prod>& ps, const std::string& type) {
    int n=0; for (const auto& p:ps) if (p.type==type) n += 1 + p.queued; return n;
}
bool queued_pred(const std::vector<Prod>& ps, bool(*f)(const std::string&)) {
    for (const auto& p:ps) if (f(p.type)) return true; return false;
}
const Prod* find_prod(const std::vector<Prod>& ps, const std::string& type) {
    for (const auto& p:ps) if (p.type==type) return &p; return nullptr;
}

struct Orders {
    std::vector<std::string> out;
    std::unordered_set<std::string> usedUnits, usedLanes;
    int cap=128, tick=0;
    bool full() const { return int(out.size())>=cap; }
    bool mark(const std::string& unit={}, const std::string& lane={}) {
        if (full()) return false;
        if (!unit.empty() && usedUnits.count(unit)) return false;
        if (!lane.empty() && usedLanes.count(lane)) return false;
        if (!unit.empty()) usedUnits.insert(unit);
        if (!lane.empty()) usedLanes.insert(lane);
        return true;
    }
    bool add(const Act& a, bool unit=true, bool lane=false) {
        if (a.id.empty() || a.id=="wait") return false;
        std::string l = lane ? a.category : "";
        std::string u = unit ? a.unit : "";
        // Actions such as place have neither field and are always distinct.
        if (full()) return false;
        if (!u.empty() && usedUnits.count(u)) return false;
        if (!l.empty() && usedLanes.count(l)) return false;
        out.push_back(a.id);
        if (!u.empty()) usedUnits.insert(u);
        if (!l.empty()) usedLanes.insert(l);
        return true;
    }
    bool request(const std::string& kind, const Obj& o, Pt p) {
        if (full() || usedUnits.count(o.id) || !o.caps.count(kind)) return false;
        out.push_back("r:"+std::to_string(tick)+":"+kind+":"+o.id+":"+std::to_string(p.x)+":"+std::to_string(p.y));
        usedUnits.insert(o.id); return true;
    }
    bool requestTarget(const std::string& kind, const Obj& o, const std::string& target) {
        if (full() || usedUnits.count(o.id) || !o.caps.count(kind)) return false;
        out.push_back("r:"+std::to_string(tick)+":"+kind+":"+o.id+":"+target);
        usedUnits.insert(o.id); return true;
    }
    bool requestSelf(const std::string& kind, const Obj& o) {
        if (full() || usedUnits.count(o.id) || !o.caps.count(kind)) return false;
        out.push_back("r:"+std::to_string(tick)+":"+kind+":"+o.id);
        usedUnits.insert(o.id); return true;
    }
};

std::unordered_map<std::string,std::vector<const Act*>> group_actions(const std::vector<Act>& actions) {
    std::unordered_map<std::string,std::vector<const Act*>> m;
    for (const auto& a:actions) m[a.kind].push_back(&a);
    return m;
}

// Coarse building costs used only for spending priorities.
int cost_of(const std::string& t) {
    static const std::unordered_map<std::string,int> c={
        {"NAPOWR",600},{"NAREFN",2000},{"NAHAND",500},{"NAWEAP",2000},{"NARADR",1000},
        {"NATECH",2000},{"NADEPT",800},{"NANRCT",1000},{"NAIRON",1500},{"NAMISL",5000},
        {"NATESLA",1200},{"NALASR",500},{"HARV",1400},{"HTNK",900},{"HTK",500},{"E2",100},
        {"DOG",200},{"ENGINEER",500},{"FLAKT",300},{"DESO",600},{"DRON",500},{"APOC",1750},{"TTNK",1500}
    };
    auto it=c.find(t); return it==c.end()?1000:it->second;
}

double ore_score(const BotState& s, Pt p, int radius=14) {
    double score=0;
    int r2=radius*radius;
    for (int dy=-radius;dy<=radius;dy++) for (int dx=-radius;dx<=radius;dx++) {
        if (dx*dx+dy*dy>r2) continue;
        Pt q{p.x+dx,p.y+dy}; if (!valid(q)) continue;
        const auto& c=cell(s,q.x,q.y);
        if (c.kind==5) score += (c.gems?2.2:1.0) * (1.0 - std::sqrt(double(dx*dx+dy*dy))/(radius+1));
    }
    return score;
}

double obstruction_penalty(const BotState& s, Pt p, int radius=5) {
    double bad=0;
    for (int dy=-radius;dy<=radius;dy++) for (int dx=-radius;dx<=radius;dx++) {
        Pt q{p.x+dx,p.y+dy}; if (!valid(q)) continue;
        const auto& c=cell(s,q.x,q.y);
        if (c.object || c.overlay) bad += 1;
    }
    return bad;
}

std::optional<Act> choose_place(const BotState& s, const std::vector<const Act*>& places) {
    if (places.empty()) return std::nullopt;
    const Act* best=nullptr; double bs=-1e100;
    for (const Act* a:places) {
        if (a->p.x<0) continue;
        double sc=0;
        if (a->type=="NAREFN") sc = 4.0*ore_score(s,a->p,15) - 0.25*dist2(a->p,s.enemyStart) - obstruction_penalty(s,a->p,4)*2;
        else if (a->type=="NAWEAP") sc = -0.10*dist2(a->p,toward(s.ownStart,s.enemyStart,0.35)) - obstruction_penalty(s,a->p,4);
        else if (is_power(a->type)) sc = -0.05*dist2(a->p,s.ownStart) - obstruction_penalty(s,a->p,4);
        else if (a->type=="NATESLA" || a->type=="NALASR") sc = -0.18*dist2(a->p,toward(s.ownStart,s.enemyStart,0.30));
        else sc = -0.03*dist2(a->p,s.ownStart) - 4.0*obstruction_penalty(s,a->p,4);
        // Production buildings need elbow room for both later large foundations and unit exits.
        if (a->type=="NAHAND" || a->type=="NAWEAP") {
            double nearest=1000;
            // ownStart is a useful proxy even before all building positions are remembered here;
            // explicit building positions are not stored in this helper, so reward edge-of-radius
            // candidates rather than gluing everything to the construction yard.
            nearest=dist(a->p,s.ownStart);
            sc += 2.5*std::min(nearest,8.0);
        }
        // The anchor itself being inside ore is bad for refineries: a small penalty.
        if (a->type=="NAREFN" && valid(a->p) && cell(s,a->p.x,a->p.y).kind==5) sc -= 10;
        if (sc>bs) {bs=sc;best=a;}
    }
    if (!best) return std::nullopt;
    return *best;
}

Pt clamp_map(const BotState& s, Pt p) {
    int mx=std::max(170,std::min(220,s.maxX+1)), my=std::max(170,std::min(220,s.maxY+1));
    return {std::clamp(p.x,1,mx-1),std::clamp(p.y,1,my-1)};
}

Pt rally_point(const BotState& s) {
    // A forward forming area far enough from the enemy to avoid accidentally engaging too early.
    return clamp_map(s,toward(s.ownStart,s.enemyStart,0.36));
}

bool currently_visible(const BotState& s, Pt p) {
    return valid(p) && cell(s,p.x,p.y).visible && cell(s,p.x,p.y).lastSeen>=0;
}
Pt movement_hop(const BotState& s, const Obj& u, Pt goal) {
    if (dist2(u.p,goal)<=81 || currently_visible(s,goal)) return goal;
    double d=std::max(1.0,dist(u.p,goal));
    double ux=(goal.x-u.p.x)/d, uy=(goal.y-u.p.y)/d;
    Pt best=u.p; double bestScore=-1e100;
    for (int step=8; step>=3; --step) {
        int cx=int(std::lround(u.p.x+ux*step)), cy=int(std::lround(u.p.y+uy*step));
        for (int dy=-1;dy<=1;dy++) for(int dx=-1;dx<=1;dx++) {
            Pt q{cx+dx,cy+dy}; if(!valid(q)||!currently_visible(s,q))continue;
            double score=(q.x-u.p.x)*ux+(q.y-u.p.y)*uy - 0.15*(std::abs(dx)+std::abs(dy));
            if(score>bestScore){bestScore=score;best=q;}
        }
        if(bestScore>-1e90)return best;
    }
    return goal;
}
bool move_ordered(BotState& s, Orders& ord, const Obj& u, Pt goal, bool attack) {
    const Pt strategicGoal=goal;
    Pt hopGoal=movement_hop(s,u,goal);
    UnitMemory& m=s.units[u.id];
    int tick=ord.tick;
    if (u.p.x!=m.last.x || u.p.y!=m.last.y) { m.still=0; m.last=u.p; }
    else if (tick>m.issued) m.still++;
    bool newGoal = (m.goal.x!=strategicGoal.x || m.goal.y!=strategicGoal.y || m.mode!=(attack?"a":"m"));
    // Reissue only if never ordered to this goal, or it has clearly sat still far away.
    if (!newGoal && (dist2(u.p,strategicGoal)<=12 || m.still<8)) return false;
    if (!newGoal && m.still<8) return false;
    std::string kind=attack?"attack_march":"march";
    if (!u.caps.count(kind)) kind=attack?"attack_move":"move";
    if (!u.caps.count(kind)) return false;
    if (ord.request(kind,u,hopGoal)) {
        m.goal=strategicGoal; m.mode=attack?"a":"m"; m.issued=tick; m.still=0; m.active=true;
        return true;
    }
    return false;
}

int enemy_score(const Obj& e, Pt from) {
    int v=10;
    const std::string& t=e.type;
    if (is_harvester(t)) v=180;
    else if (is_mcv(t)) v=220;
    else if (t=="NAREFN"||t=="GAREFN"||t=="YAREFN") v=170;
    else if (is_conyard(t)) v=160;
    else if (is_factory(t)) v=145;
    else if (is_power(t)) v=115;
    else if (is_barracks(t)) v=90;
    else if (is_tech(t)||is_radar(t)) v=100;
    else if (e.category=="infantry") v=35;
    else if (e.category=="vehicle") v=75;
    else if (e.category=="aircraft") v=80;
    else if (e.category=="building") v=55;
    v += (100-e.health)/3;
    v -= int(dist(from,e.p)*2);
    return v;
}

Pt deploy_anchor(const BotState& s) {
    // Distilled retail-map opening anchors.  They are only preferred search points;
    // the engine deploy proof remains authoritative.
    bool first = dist2(s.ownStart,{39,82})<dist2(s.ownStart,{146,76});
    if (s.mapId==0) return first?Pt{36,79}:Pt{143,70};
    // On the smaller maps the open buildable pocket is normally a few cells inward.
    return toward(s.ownStart,s.center,0.10);
}

std::vector<std::string> decide_impl(const Value& view) {
    static BotState s;
    const int tick=int(view["tick"].integer());
    if (s.lastTick >= 0 && tick <= s.lastTick) s = BotState{};
    s.lastTick = tick;
    std::vector<Obj> units, buildings, enemies, neutrals;
    for (const Value& v:view["units"].array()) units.push_back(read_obj(v));
    for (const Value& v:view["buildings"].array()) buildings.push_back(read_obj(v));
    for (const Value& v:view["enemies"].array()) enemies.push_back(read_obj(v));
    for (const Value& v:view["neutralBuildings"].array()) neutrals.push_back(read_obj(v));
    std::vector<Act> actions;
    for (const Value& v:view["actions"].array()) actions.push_back(read_act(v));
    std::vector<Prod> prod;
    for (const Value& v:view["production"].array()) prod.push_back(read_prod(v));

    observe_map(s,view);
    identify(s,view,units);
    Orders ord; ord.cap=int(view["maxOrdersPerStep"].integer(128)); ord.tick=tick;
    auto byKind=group_actions(actions);

    // Remember stationary enemy buildings and neutral capturable structures.
    for (const auto& e:enemies) {
        s.lastEnemySeen=tick;
        if (e.category=="building") s.staticEnemies[{e.p.x,e.p.y}]={e.type,e.category,e.p,tick,e.health};
    }
    for (const auto& n:neutrals) s.neutrals[{n.p.x,n.p.y}]=n;

    const Obj* mcv=nullptr; const Obj* conyard=nullptr;
    for (const auto& u:units) if (is_mcv(u.type)) {mcv=&u;break;}
    for (const auto& b:buildings) if (is_conyard(b.type)) {conyard=&b;break;}
    if (conyard) s.ownStart=conyard->p;

    // 1. Deploy the opening MCV. Spawn cells on the official maps are frequently crowded;
    // walk a few cells toward midfield until the engine offers deploy.
    if (mcv && !conyard) {
        bool same=(s.lastMcv==mcv->p);
        if (!same) {s.lastMcv=mcv->p;s.mcvLastMoveTick=tick;}
        const Act* deployAct=nullptr;
        for (const Act* a:byKind["deploy"]) if (a->unit==mcv->id) {deployAct=a;break;}
        if (deployAct) {
            // Deploy exactly once while stationary.  Repeating the order every decision
            // restarts the deployment animation; moving first likewise prevents it.
            if (same && tick-s.deployIssued>4) {
                if (ord.add(*deployAct)) s.deployIssued=tick;
            } else if (!same && !s.stopIssued && tick>s.deployIssued) {
                if (ord.requestSelf("stop",*mcv)) s.stopIssued=true;
            }
        } else if (tick-s.deployIssued>8 && tick-s.mcvLastMoveTick>=1) {
            // Remote march endpoints must be present in the small terrain proof sample, so
            // the opening uses explicit long-hop move candidates and walks toward a distilled
            // map/spawn anchor rather than random-walking around the crowded waypoint.
            Pt anchor=deploy_anchor(s);
            const Act* best=nullptr; double bs=1e100;
            for (const Act* a:byKind["move"]) if (a->unit==mcv->id) {
                double sc=dist2(a->p,anchor);
                sc -= 8.0*ore_score(s,a->p,8);
                sc -= 0.5*std::sqrt(double(dist2(a->p,mcv->p)));
                if (sc<bs){bs=sc;best=a;}
            }
            if (best && ord.add(*best)) {
                s.mcvLastMoveTick=tick;
                s.mcvGoal=best->p;
                s.stopIssued=false;
            }
        }
    }

    // 2. Place completed buildings. Refineries are strongly attracted to ore fields;
    // production buildings go slightly forward, power/tech remain compact.
    std::unordered_map<std::string,std::vector<const Act*>> placeByType;
    for (const Act* a:byKind["place"]) placeByType[a->type].push_back(a);
    for (auto& [type,vec]:placeByType) {
        if (auto choice=choose_place(s,vec)) ord.add(*choice,false,false);
    }

    // 3. Macro production. Iraq/Soviet: fast ore throughput, then relentless Rhino production.
    int credits=int(view["economy"]["credits"].integer(0));
    int powerOut=int(view["economy"]["powerOutput"].integer(0));
    int powerDrain=int(view["economy"]["powerDrain"].integer(0));
    int refs=count_pred(buildings,is_refinery), rax=count_pred(buildings,is_barracks);
    int facs=count_pred(buildings,is_factory), radars=count_pred(buildings,is_radar);
    int techs=count_pred(buildings,is_tech), powers=count_pred(buildings,is_power);
    int harvesters=count_units(units,is_harvester);
    bool buildingLaneUsed=false;
    auto building_exists_or_queued=[&](const std::string& t){return count_building(buildings,t)+queued_type(prod,t)>0;};
    auto want_building=[&]()->std::string{
        if (!conyard) return "";
        bool lowPower = powerOut < powerDrain + 30;
        if (powers==0 || (lowPower && queued_type(prod,"NAPOWR")==0)) return "NAPOWR";
        if (refs==0 && !building_exists_or_queued("NAREFN")) return "NAREFN";
        if (rax==0 && !building_exists_or_queued("NAHAND")) return "NAHAND";
        if (facs==0 && !building_exists_or_queued("NAWEAP")) return "NAWEAP";
        // The second refinery is the key economic breakpoint; take it before radar.
        if (refs+queued_type(prod,"NAREFN")<2) return "NAREFN";
        if (powerOut < powerDrain + 90 && queued_type(prod,"NAPOWR")==0) return "NAPOWR";
        if (radars==0 && refs>=3 && !building_exists_or_queued("NARADR")) return "NARADR";
        // Scale hard on these large official maps. Extra refineries both increase income
        // and arrive with miners in stock RA2 rules.
        int targetRefs = credits>6000?4:3;
        if (tick>900) targetRefs=4;
        if (refs+queued_type(prod,"NAREFN")<targetRefs) return "NAREFN";
        if (powerOut < powerDrain + 150 && queued_type(prod,"NAPOWR")==0) return "NAPOWR";
        // Multiple factories accelerate vehicle output once the mineral lines are saturated.
        if (facs+queued_type(prod,"NAWEAP")<2 && refs>=3 && harvesters>=4 && credits>1800) return "NAWEAP";
        if (techs==0 && refs>=3 && radars>0 && harvesters>=4 && credits>2600 && !building_exists_or_queued("NATECH")) return "NATECH";
        // If superweapons are enabled these candidates simply exist; otherwise they never appear.
        if (techs>0 && refs>=3 && credits>4500 && !building_exists_or_queued("NAIRON")) return "NAIRON";
        if (techs>0 && refs>=3 && credits>6500 && !building_exists_or_queued("NAMISL")) return "NAMISL";
        if (facs+queued_type(prod,"NAWEAP")<3 && refs>=4 && credits>3500) return "NAWEAP";
        return "";
    };
    auto lane_busy=[&](const std::string& lane){for(const auto&p:prod)if(p.category==lane)return true;return false;};
    std::string wb=want_building();
    if (!wb.empty() && !lane_busy("building")) {
        for (const Act* a:byKind["produce"]) {
            if (a->category=="building" && a->type==wb) {buildingLaneUsed=ord.add(*a,false,true);break;}
        }
    }

    // 4. Unit production. Independent infantry / vehicle lanes.
    // Infantry: early dogs and conscripts scout/buffer, engineers capture visible tech assets,
    // later flak troopers and Iraqi desolators support the tank line.
    auto total_queued_lane=[&](const std::string& lane){int n=0;for(auto&p:prod)if(p.category==lane)n+=1+p.queued;return n;};
    int infantryQueued=total_queued_lane("infantry");
    if (rax>0 && infantryQueued<2 && !lane_busy("infantry")) {
        std::string want;
        int dogs=count_units(units,[](const std::string&t){return t=="DOG";});
        int eng=count_units(units,is_engineer)+queued_type(prod,"SENGINEER");
        int e2=count_units(units,[](const std::string&t){return t=="E2";});
        int flak=count_units(units,[](const std::string&t){return t=="FLAKT";});
        int deso=count_units(units,[](const std::string&t){return t=="DESO";});
        int enemyAir=0, enemyInf=0;
        for(const auto&e:enemies){if(is_aircraft(e.type))enemyAir++;if(e.category=="infantry")enemyInf++;}
        if (tick<420 && dogs+queued_type(prod,"DOG")<2) want="DOG";
        else if (eng<2 && credits>900 && !s.neutrals.empty()) want="SENGINEER";
        else if (e2+queued_type(prod,"E2")<(tick<500?7:4)) want="E2";
        else if ((enemyAir>0||flak<2) && flak+queued_type(prod,"FLAKT")<4) want="FLAKT";
        else if ((enemyInf>=3||tick>1000) && deso+queued_type(prod,"DESO")<3) want="DESO";
        if (!want.empty()) for (const Act* a:byKind["produce"]) if (a->category=="infantry"&&a->type==want){ord.add(*a,false,true);break;}
    }

    int vehicleQueued=total_queued_lane("vehicle");
    if (facs>0 && vehicleQueued<2 && !lane_busy("vehicle")) {
        std::string want;
        int htks=count_units(units,[](const std::string&t){return t=="HTK";});
        int enemyAir=0;for(const auto&e:enemies)if(is_aircraft(e.type))enemyAir++;
        int harvTarget = tick<650 ? std::min(2,refs*2) : std::min(6,refs*2);
        bool needHarv = refs>0 && harvesters+queued_type(prod,"HARV") < harvTarget;
        if (needHarv) want="HARV";
        else if (enemyAir>0 && htks+queued_type(prod,"HTK")<3) want="HTK";
        else {
            want="HTNK";
            // Very late, a minority of apocalypses adds staying power without replacing the Rhino core.
            int tanks=count_units(units,[](const std::string&t){return t=="HTNK";});
            int apoc=count_units(units,[](const std::string&t){return t=="APOC";});
            if (techs>0 && tanks>=12 && apoc*4<tanks && credits>3000) want="APOC";
        }
        for (const Act* a:byKind["produce"]) if (a->category=="vehicle"&&a->type==want){ord.add(*a,false,true);break;}
    }

    // 5. War factory rally points, so reinforcements form a fist rather than queueing at home.
    Pt rp=rally_point(s);
    for (const auto& b:buildings) if (false && is_factory(b.type) && !s.rallySet.count(b.id)) {
        if (ord.request("set_rally",b,rp)) s.rallySet.insert(b.id);
    }

    // 6. Harvest control. Stock harvesters usually automate themselves; only restart miners
    // that are empty and stationary. Prefer gems, then dense nearby ore.
    std::unordered_set<std::string> harvesterIds;
    for (const auto& u:units) if (is_harvester(u.type)) harvesterIds.insert(u.id);
    std::unordered_map<std::string,std::vector<const Act*>> harvestActs;
    for (const Act* a:byKind["harvest"]) harvestActs[a->unit].push_back(a);
    for (const auto& u:units) {
        if (!is_harvester(u.type) || ord.usedUnits.count(u.id)) continue;
        auto it=harvestActs.find(u.id); if(it==harvestActs.end())continue;
        auto& mem=s.units[u.id];
        if (u.p.x!=mem.last.x||u.p.y!=mem.last.y){mem.last=u.p;mem.still=0;}else mem.still++;
        if (u.cargo>20 || mem.still<2 || (mem.mode=="h" && tick-mem.issued<18)) continue;
        const Act* best=nullptr; double bs=-1e9;
        Pt cd=s.center-s.ownStart;
        for(const Act* a:it->second){
            double sc=-dist(u.p,a->p);
            if(valid(a->p)&&cell(s,a->p.x,a->p.y).gems)sc+=8;
            // Mine inward/eastward first. Besides being nearer the advancing army, this
            // deliberately clears the ore cells that block large factory foundations.
            int vx=a->p.x-s.ownStart.x, vy=a->p.y-s.ownStart.y;
            sc += 0.055*(vx*cd.x+vy*cd.y)/std::max(1.0,dist(s.ownStart,s.center));
            if(sc>bs){bs=sc;best=a;}
        }
        if(best&&ord.add(*best)){mem.mode="h";mem.issued=tick;mem.goal=best->p;}
    }

    // 7. Engineers capture visible or remembered neutral technology structures.
    std::unordered_map<std::string,std::vector<const Act*>> captureActs;
    for (const Act* a:byKind["capture"]) captureActs[a->unit].push_back(a);
    for (const auto& u:units) {
        if (!is_engineer(u.type)||ord.usedUnits.count(u.id))continue;
        auto it=captureActs.find(u.id);
        if(it!=captureActs.end()&&!it->second.empty()){ord.add(*it->second.front());continue;}
        Pt best{-1,-1};double bd=1e9;
        for(const auto& [key,n]:s.neutrals){
            // Oils and airports are the useful economic/vision targets on retail maps.
            if(n.type!="CAOILD"&&n.type!="CAAIRP"&&n.type!="CAHOSP"&&n.type!="CAMACH")continue;
            double d=dist2(u.p,n.p);if(d<bd){bd=d;best=n.p;}
        }
        if(best.x>=0&&bd<3000)move_ordered(s,ord,u,best,false);
    }

    // 8. Build a picture of threat and assault state.
    Pt basePos=conyard?conyard->p:s.ownStart;
    int tanks=0, mobileCombat=0, infantryCombat=0;
    for(const auto&u:units){
        if(u.type=="HTNK"||u.type=="APOC"||u.type=="TTNK")tanks++;
        if(is_combat_unit(u)){mobileCombat++;if(u.category=="infantry")infantryCombat++;}
    }
    int closeThreat=0, threatValue=0; Pt threatC{0,0};
    for(const auto&e:enemies){
        if(!is_enemy_threat(e))continue;
        int d=dist2(e.p,basePos);
        if(d<500){closeThreat++;threatC=e.p;threatValue+=enemy_score(e,basePos);}
    }
    if(closeThreat)s.lastAttacked=tick;

    int threshold = credits>4000?5:6;
    if (tanks>=threshold && !s.assault) {s.assault=true;s.assaultTick=tick;s.wave++;}
    if ((tanks<=2 && s.assault) || (s.assault&&tick-s.assaultTick>1700)) s.assault=false;

    // 9. Direct fire at visible targets. Use engine attack candidates when available,
    // focusing harvesters/production instead of grinding static defenses.
    std::map<std::pair<std::string,std::string>,const Act*> attackAction;
    for(const Act*a:byKind["attack"]) attackAction[{a->unit,a->target}]=a;
    std::unordered_map<std::string,const Obj*> enemyById;
    for(const auto&e:enemies)enemyById[e.id]=&e;
    auto direct_attack=[&](const Obj&u,int maxDist=18)->bool{
        const Obj* best=nullptr;int bs=-100000;
        for(const auto&e:enemies){
            if(e.category=="building"&&!is_enemy_threat(e)&&dist(u.p,e.p)>14)continue;
            int sc=enemy_score(e,u.p)-int(dist(u.p,e.p)*4);
            // Do not chase cheap infantry across the map with tanks unless it threatens home.
            if(e.category=="infantry"&&dist(u.p,e.p)>10&&dist(e.p,basePos)>20)sc-=80;
            if(sc>bs){bs=sc;best=&e;}
        }
        if(!best||dist(u.p,best->p)>maxDist)return false;
        auto it=attackAction.find({u.id,best->id});
        if(it!=attackAction.end())return ord.add(*it->second);
        return ord.requestTarget("attack",u,best->id);
    };

    // 10. Assign every combat unit exactly once. Defense overrides the strategic wave.
    Pt assaultGoal=s.enemyStart;
    // If we have a remembered enemy base building, aim at its centroid rather than spawn exactly.
    if(!s.staticEnemies.empty()){
        long sx=0,sy=0;int n=0;int newest=tick-2500;
        for(const auto&[k,e]:s.staticEnemies)if(e.tick>=newest){sx+=e.p.x;sy+=e.p.y;n++;}
        if(n)assaultGoal={int(sx/n),int(sy/n)};
    }
    for(const auto&u:units){
        if(!is_combat_unit(u)||ord.usedUnits.count(u.id))continue;
        // Dogs are scouting assets, not part of the tank fist.
        if(u.type=="DOG"||u.type=="ADOG")continue;
        bool threatened=closeThreat && dist2(u.p,basePos)<1100;
        if(threatened){
            if(direct_attack(u,25))continue;
            move_ordered(s,ord,u,threatC,true);continue;
        }
        // Opportunistic fire when something comes into range while forming up.
        if(!s.assault && dist2(u.p,rp)<180) {
            bool anyNear=false;for(const auto&e:enemies)if(is_enemy_threat(e)&&dist(u.p,e.p)<10){anyNear=true;break;}
            if(anyNear&&direct_attack(u,12))continue;
        }
        Pt goal=s.assault?assaultGoal:rp;
        move_ordered(s,ord,u,goal,true);
    }

    // 11. Scouts: cheap units probe the enemy spawn, then fill black-map holes. Keeping a few
    // independent scouts matters because objects vanish from contacts once vision is lost.
    std::vector<const Obj*> scouts;
    for(const auto&u:units)if((u.type=="DOG"||u.type=="ADOG"||u.type=="E2")&&!ord.usedUnits.count(u.id))scouts.push_back(&u);
    int scoutIndex=0;
    for(const Obj* u:scouts){
        if(scoutIndex>=2)break;
        Pt goal=s.enemyStart;
        if(s.scoutPhase==1)goal=toward(s.ownStart,s.enemyStart,0.65);
        else if(s.scoutPhase==2)goal={s.enemyStart.x,s.ownStart.y};
        bool attack=u->type!="E2";
        if(move_ordered(s,ord,*u,goal,attack))scoutIndex++;
    }
    if(tick>500 && (tick+s.mapId*37)%600==0)s.scoutPhase=(s.scoutPhase+1)%3;

    // 12. Desolators deploy into infantry concentrations when the engine offers deploy.
    for(const Act*a:byKind["deploy"]){
        if(a->unit.empty()||ord.usedUnits.count(a->unit))continue;
        // At this point MCV deploy was already preferred; remaining deploys are infantry modes.
        bool enemiesNear=false;
        for(const auto&e:enemies)if(e.category=="infantry"&&dist2(e.p,{a->p.x,a->p.y})<100){enemiesNear=true;break;}
        if(enemiesNear)ord.add(*a);
    }

    // 13. Repair important damaged buildings once per damage episode. Never spam the toggle.
    std::unordered_map<std::string,const Act*> repairActs;
    for(const Act*a:byKind["repair"])if(!a->unit.empty())repairActs[a->unit]=a;
    for(const auto&b:buildings){
        if(b.health>=92){s.repairUntil.erase(b.id);continue;}
        bool important=is_conyard(b.type)||is_refinery(b.type)||is_factory(b.type);
        if(!important||b.health<35)continue;
        if((closeThreat||b.health<75)&&!s.repairUntil.count(b.id)){
            auto it=repairActs.find(b.id);
            if(it!=repairActs.end()&&ord.add(*it->second))s.repairUntil[b.id]=tick+100;
        }
    }

    // 14. Superweapons: fire at the densest remembered enemy economic/building cluster.
    for(const Value& swv:view["superweapons"].array()){
        std::string type=sv(swv["type"].string()),target=sv(swv["target"].string());
        if(target!="cell"||s.staticEnemies.empty())continue;
        Pt bestp=s.enemyStart;double bestv=-1;
        for(const auto&[k,e]:s.staticEnemies){
            Obj tmp; tmp.type=e.type; tmp.category=e.category; tmp.p=e.p; tmp.health=e.health; double v=enemy_score(tmp,e.p);
            for(const auto&[k2,e2]:s.staticEnemies)if(dist2(e.p,e2.p)<36)v+=20;
            if(v>bestv){bestv=v;bestp=e.p;}
        }
        ord.out.push_back("r:"+std::to_string(tick)+":superweapon:"+type+":"+std::to_string(bestp.x)+":"+std::to_string(bestp.y));
        break;
    }

    return ord.out;
}

std::vector<std::string> decide(const Value& view) {
    try { return decide_impl(view); }
    catch (...) { return {}; }
}

} // namespace

int main() {
    ra_arena::Options opt{"ironspear","0.1.0"};
    opt.binary_map_knowledge=true;
    return ra_arena::run(decide,opt);
}
