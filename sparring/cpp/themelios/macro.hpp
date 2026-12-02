#ifndef RA_THEMELIOS_MACRO_HPP
#define RA_THEMELIOS_MACRO_HPP

#include "ra_field.hpp"

#include "aerospace.hpp"

#include <array>
#include <cmath>
#include <map>
#include <optional>
#include <unordered_map>

namespace themelios {
namespace macro_detail {
using namespace ra_sparring;

struct Faction {
    const Family& core;
    SV engineer, dog, aaInf, baseDefense, powerDefense, baseAA, techArmor;
};
inline constexpr Faction allied{allied_opening, "ENGINEER", "ADOG", "GGI", "GAPILL", "ATESLA", "NASAM", "MGTK"};
inline constexpr Faction soviet{soviet_opening, "SENGINEER", "DOG", "FLAKT", "NALASR", "TESLA", "NAFLAK", "APOC"};
inline constexpr Faction yuri{yuri_opening, "YENGINEER", "BRUTE", "", "YAGGUN", "YAPSYT", "YAGGUN", "MIND"};
inline constexpr std::array factions{&allied, &soviet, &yuri};

struct Site { double x{}, y{}; };
inline Site site(const Value& v) { return {double(num(v,"x")), double(num(v,"y"))}; }
inline double distance(Site a, Site b) {
    const double x = a.x-b.x, y = a.y-b.y;
    return std::sqrt(x*x+y*y);
}
inline Site toward(Site from, Site to, double cells) {
    const double d = distance(from,to);
    if (d == 0) return from;
    return {from.x+(to.x-from.x)*cells/d, from.y+(to.y-from.y)*cells/d};
}
inline int cell(int x,int y) { return x*1024+y; }
inline bool miner(SV t) { return one_of(t,{"CMIN","HARV","SMIN","SLAV"}); }
inline bool mcv(SV t) { return one_of(t,{"AMCV","SMCV","PCV"}); }
inline bool engineer(SV t) { return one_of(t,{"ENGINEER","SENGINEER","YENGINEER"}); }
inline bool is_air(const Value& e) {
    return text(e,"category")=="aircraft" || one_of(text(e,"type"),{"JUMPJET","COSMO","DISK","ZEP","SCHP","SHAD","HIND","ORCA","BEAG"});
}

// Iron's knowledge ratings (infantry, armor, building, air), not engine damage.
struct Weapon { SV type; int cost; double range; int inf, arm, bld, air; };
inline constexpr Weapon weapons[]{
    {"ADOG",200,1,2,0,0,0},{"DOG",200,1,2,0,0,0},{"BRUTE",500,1,1,1,0,0},
    {"E1",200,4,1,0,1,0},{"E2",100,4,1,0,1,0},{"INIT",200,5,1,0,1,0},
    {"GGI",400,8,1,2,1,2},{"FLAKT",300,5,1,0,0,1},{"SHK",500,5,1,2,0,0},
    {"DESO",600,6,2,1,0,0},{"SNIPE",600,14,2,0,0,0},{"VIRUS",700,11,2,0,0,0},
    {"YURI",800,7,2,1,0,0},{"YURIPR",1500,7,2,2,2,0},{"TANY",1500,6,2,0,2,0},
    {"GHOST",1000,5,2,0,2,0},{"BORIS",1500,7,2,1,2,0},{"CLEG",1500,5,1,2,1,0},
    {"MTNK",700,5,1,2,1,0},{"HTNK",900,5.75,1,2,1,0},{"LTNK",700,5,1,2,1,0},
    {"TNKD",900,5,1,2,0,0},{"TTNK",1200,4,1,2,1,0},{"DRON",500,2,0,2,0,0},
    {"FV",600,6,1,0,0,2},{"HTK",500,5,1,0,0,2},{"YTNK",600,6,2,1,0,2},
    {"MGTK",1000,7,1,2,1,0},{"APOC",1750,5.75,1,2,2,1},{"MIND",1750,6,2,2,0,0},
    {"V3",800,18,0,1,2,0},{"SREF",1200,10,1,1,2,0},{"TELE",1000,12,0,1,2,0},
    {"BFRT",2000,5,1,2,1,0},{"DTRUCK",1500,1,1,1,2,0},{"CAOS",1000,3,1,1,0,0},
    {"JUMPJET",600,5,2,1,1,1},{"ORCA",1200,6,0,2,1,0},{"BEAG",1200,6,0,2,1,0},
    {"DISK",1750,7,1,1,1,0},{"ZEP",2000,1.5,1,1,2,0},{"SCHP",1100,6,1,1,1,0},
    {"DEST",1000,8,1,1,1,0},{"SUB",1000,7,0,2,0,0},{"AEGIS",1200,12,0,0,0,2},
    {"HYD",600,6,1,1,0,1},{"BSUB",2000,20,1,2,2,0},{"DRED",2000,25,1,2,2,0},
    {"CARRIER",2000,25,1,2,2,0},
    {"GAPILL",500,5,2,0,0,0},{"NALASR",500,5.5,1,1,0,0},{"YAGGUN",1000,6,2,0,0,2},
    {"ATESLA",1500,8,0,2,0,0},{"TESLA",1500,7,2,2,0,0},{"YAPSYT",1500,7,2,2,0,0},
    {"GTGCAN",2000,15,0,2,2,0},{"NASAM",1000,12,0,0,0,2},{"NAFLAK",1000,12,0,0,0,2}
};
inline const Weapon* weapon(SV t) {
    const auto i=std::find_if(std::begin(weapons),std::end(weapons),[&](const Weapon& w){return w.type==t;});
    return i==std::end(weapons)?nullptr:i;
}

enum class Kind { other, yard, power, refinery, barracks, factory, radar, lab, repair, defense, dock, oil, auxiliary };
struct Building { SV type; Kind kind; int cost, power, w, h; };
inline constexpr Building structures[]{
    {"GACNST",Kind::yard,3000,0,4,4},{"NACNST",Kind::yard,3000,0,4,4},{"YACNST",Kind::yard,3000,0,4,4},
    {"GAPOWR",Kind::power,800,200,2,2},{"NAPOWR",Kind::power,600,150,3,2},{"YAPOWR",Kind::power,600,150,2,2},
    {"NANRCT",Kind::power,2000,2000,4,4},{"GAREFN",Kind::refinery,2000,-50,4,3},
    {"NAREFN",Kind::refinery,2000,-50,4,3},{"YAREFN",Kind::refinery,1750,0,2,2},
    {"GAPILE",Kind::barracks,500,-10,3,2},{"NAHAND",Kind::barracks,500,-10,2,2},{"YABRCK",Kind::barracks,500,-10,2,3},
    {"GAWEAP",Kind::factory,2000,-25,5,3},{"NAWEAP",Kind::factory,2000,-25,5,3},{"YAWEAP",Kind::factory,2000,-25,5,3},
    {"GAAIRC",Kind::radar,1000,-50,3,2},{"AMRADR",Kind::radar,1000,-50,3,2},
    {"NARADR",Kind::radar,1000,-50,2,2},{"NAPSIS",Kind::radar,1000,-50,2,2},
    {"GATECH",Kind::lab,2000,-100,3,2},{"NATECH",Kind::lab,2000,-100,3,3},{"YATECH",Kind::lab,2000,-100,3,2},
    {"GADEPT",Kind::repair,800,-25,3,3},{"NADEPT",Kind::repair,800,-20,4,3},
    {"YADEPT",Kind::repair,800,-25,3,3},{"YAGRND",Kind::repair,600,-50,3,3},
    {"GAPILL",Kind::defense,500,0,1,1},{"NALASR",Kind::defense,500,0,1,1},
    {"YAGGUN",Kind::defense,1000,-50,1,1},{"ATESLA",Kind::defense,1500,-75,1,1},
    {"TESLA",Kind::defense,1500,-75,1,1},{"YAPSYT",Kind::defense,1500,-100,1,1},
    {"GTGCAN",Kind::defense,2000,-100,2,2},{"NASAM",Kind::defense,1000,-50,1,1},
    {"NAFLAK",Kind::defense,1000,-50,1,1},{"NABNKR",Kind::defense,500,0,2,2},{"NATBNK",Kind::defense,400,0,2,2},
    {"GAYARD",Kind::dock,1000,-25,4,4},{"NAYARD",Kind::dock,1000,-20,4,4},{"YAYARD",Kind::dock,1000,-25,4,4},
    {"CAOILD",Kind::oil,0,0,2,2},{"CAAIRP",Kind::other,0,0,3,3},
    {"GAOREP",Kind::auxiliary,2500,-200,3,3},{"NAINDP",Kind::auxiliary,2500,-100,3,3},
    {"GAGAP",Kind::auxiliary,1500,-100,2,2},{"GAROBO",Kind::auxiliary,600,-100,2,2}
};
inline const Building& building(SV t) {
    static constexpr Building unknown{"",Kind::other,0,0,1,1};
    const auto i=std::find_if(std::begin(structures),std::end(structures),[&](const Building& b){return b.type==t;});
    return i==std::end(structures)?unknown:*i;
}
inline int price(SV t) {
    if (int price=building(t).cost) return price;
    if (const auto* w=weapon(t)) return w->cost;
    if (engineer(t)) return 500;
    if (mcv(t)) return 3000;
    if (one_of(t,{"LCRF","SAPC","YHVR"})) return 900;
    if (one_of(t,{"SHAD","HIND"})) return 1000;
    if (t=="SMIN") return 1750;
    if (miner(t)) return 1400;
    return 1000; // conservative debt estimate for unseen modded products
}
inline bool exit_kind(Kind k) { return k==Kind::factory || k==Kind::refinery; }
struct Rect { int x,y,r,b; Kind kind{}; };
inline Rect footprint(const Value& v) {
    const auto& f=building(text(v,"type"));
    int x=num(v,"x"),y=num(v,"y");
    return {x,y,x+f.w-1,y+f.h-1,f.kind};
}
inline bool overlaps(Rect a,Rect b) { return a.x<=b.r && a.r>=b.x && a.y<=b.b && a.b>=b.y; }
inline std::array<Rect,2> apron(Rect r) {
    return {{{r.r+1,r.y,r.r+3,r.b+3},{r.x,r.b+1,r.r,r.b+3}}};
}
struct Patch { Site at; int n; double bias; };
struct Threat { Site at; double range, arm, bld; };

struct Layout {
    std::vector<Rect> buildings, doors;
    std::unordered_map<int,bool> terrain;
    const std::vector<Threat>& threats;
    Layout(const Value& view,const std::vector<Threat>& fire,bool exits) : threats(fire) {
        for (SV field : {"buildings","neutralBuildings","enemies"}) {
            for (const auto& b : view[field].array()) {
                if (field=="enemies" && text(b,"category")!="building") continue;
                auto r=footprint(b);
                buildings.push_back(r);
                if (field=="buildings" && exit_kind(r.kind))
                    for (auto p:apron(r)) doors.push_back(p);
            }
        }
        if (!exits) return;
        // Only index terrain in the bounds of offered exit-bearing placements.
        Rect bounds{512,512,0,0};
        for (const auto& a:view["actions"].array()) {
            if (text(a,"kind")!="place" || !exit_kind(building(text(a,"type")).kind)) continue;
            auto r=footprint(a);
            bounds={std::min(bounds.x,r.x-1),std::min(bounds.y,r.y-1),
                    std::max(bounds.r,r.r+3),std::max(bounds.b,r.b+3)};
        }
        for (const auto& v:view["terrain"].array()) {
            int x=num(v,"x"),y=num(v,"y"),k=num(v,"kind");
            if (x>=bounds.x && x<=bounds.r && y>=bounds.y && y<=bounds.b)
                terrain[cell(x,y)]=k==2 || k==3 || k==4 || k==6 || !text(v,"object").empty();
        }
        for (auto r:buildings) if (overlaps(r,bounds))
            for (int x=r.x;x<=r.r;++x) for (int y=r.y;y<=r.b;++y) terrain[cell(x,y)]=true;
    }
    double obstruction(Rect r) const {
        double cost=0;
        for (int x=r.x;x<=r.r;++x) for (int y=r.y;y<=r.b;++y) {
            auto i=terrain.find(cell(x,y));
            cost+=i==terrain.end()?.01:double(i->second);
        }
        return cost;
    }
    double penalty(const Value& a) const {
        auto r=footprint(a);
        double p=0;
        for (auto d:doors) if (overlaps(r,d)) p+=1200;
        if (r.kind!=Kind::defense && r.kind!=Kind::dock) {
            const Site mid{(r.x+r.r)*.5,(r.y+r.b)*.5};
            for (const auto& e:threats) if (e.bld>0)
                p+=std::max(0.,e.range+5-distance(mid,e.at))*e.bld*20;
            for (auto b:buildings) if (b.kind!=Kind::defense && b.kind!=Kind::dock) {
                const int gap=std::max({b.x-r.r-1,r.x-b.r-1,b.y-r.b-1,r.y-b.b-1});
                p+=gap<1?180:gap<2?18:0;
            }
        }
        if (exit_kind(r.kind)) {
            for (auto d:apron(r)) p+=100*obstruction(d);
            p+=12*(obstruction({r.x-1,r.y-1,r.r,r.y-1})+obstruction({r.x-1,r.y,r.x-1,r.b}));
        }
        return p;
    }
};
} // namespace macro_detail

struct Macro {
    void plan(const ra_arena::Value& view, ra_sparring::Orders& orders,
              const ra_sparring::ArmsPlan& arms, const ra_sparring::Field& field, const MacroHints& hints = {});

private:
    using Site=macro_detail::Site;
    struct Ore { int x,y; bool gems; };
    const macro_detail::Faction* family_{};
    std::optional<Site> home_, enemyCore_, nearestOre_, expansion_;
    std::unordered_map<int,Ore> knownOre_;
    std::vector<macro_detail::Patch> patches_;
    std::string primaryFactoryId_;
    int lastFrame_=-1, surveyAt_=-1, lastOre_=-10000, tankPeak_=0, tankOrders_=0;
    int lastMcvMove_=-100;
    int recoveryAt_=-1, recoveryTarget_=0, recoveryCooldown_=0;
    int armorUntil_=0, droneUntil_=0, airUntil_=0, raidUntil_=0, armorHigh_=0, nextEngineer_=0;
    bool settled_=false, cannonSeen_=false, desoSeen_=false, beagSeen_=false, mindSeen_=false, oilSeen_=false;

    void survey(const ra_arena::Value& view, const ra_sparring::Field& field, int frame,
                const std::vector<macro_detail::Threat>& threats);
};

inline void Macro::survey(const ra_arena::Value& view,const ra_sparring::Field& field,int frame,
                          const std::vector<macro_detail::Threat>& threats) {
    using namespace macro_detail;
    if (!home_) return;
    const Point homePt{static_cast<int>(std::lround(home_->x)), static_cast<int>(std::lround(home_->y))};
    for (Point p : field.ore_near(homePt, 48)) {
        knownOre_.insert_or_assign(cell(p.x, p.y), Ore{p.x, p.y, field.resource(p) == 2});
    }
    for (const auto& v:view["terrain"].array()) {
        const int x=num(v,"x"), y=num(v,"y"), k=cell(x,y);
        if (num(v,"kind")==5 && distance(*home_,{double(x),double(y)})<=96)
            knownOre_.insert_or_assign(k,Ore{x,y,v["gems"].boolean()});
        else if (!knownOre_.empty()) knownOre_.erase(k);
    }
    for (const auto& a:view["actions"].array()) {
        if (text(a,"kind")=="harvest" && a["x"].is_number() && a["y"].is_number() && distance(*home_,site(a))<=96) {
            const int x=num(a,"x"), y=num(a,"y");
            knownOre_.try_emplace(cell(x,y),Ore{x,y,false});
        }
    }
    if (!knownOre_.empty()) lastOre_=frame;
    if (frame<surveyAt_ && !(patches_.empty() && !knownOre_.empty())) return;
    surveyAt_=frame+100;
    struct Bin { int x{},y{},n{},gems{}; };
    std::map<int,Bin> bins;
    for (const auto& [key,o]:knownOre_) {
        auto& b=bins[cell(o.x/8,o.y/8)];
        const int w=o.gems?2:1;
        b.x+=o.x*w; b.y+=o.y*w; ++b.n; b.gems+=w-1;
    }
    patches_.clear(); nearestOre_.reset(); expansion_.reset();
    double nearScore=1e9, expansionScore=-1e9;
    for (const auto& [key,b]:bins) {
        const Site at{double(b.x)/(b.n+b.gems), double(b.y)/(b.n+b.gems)};
        const double dx=at.x-home_->x,dy=at.y-home_->y;
        const double len=std::max(1.,dx*dx+dy*dy),d=distance(*home_,at);
        bool exposed=false;
        for (const auto& e:threats) if (e.arm>0) {
            const double t=std::clamp(((e.at.x-home_->x)*dx+(e.at.y-home_->y)*dy)/len,0.,1.);
            if (distance({home_->x+t*dx,home_->y+t*dy},e.at)<=e.range+3) {exposed=true;break;}
        }
        const double bias=(exposed?40.:0.)-8.*b.gems/b.n;
        patches_.push_back({at,b.n,bias});
        if (const double p=d+bias-std::min(b.n,16)*.25;p<nearScore) {nearScore=p;nearestOre_=at;}
        double route=40;
        for (const auto& ref:view["buildings"].array())
            if (text(ref,"type")==family_->core.refinery) route=std::min(route,distance(site(ref),at));
        for (const auto& ref:view["units"].array())
            if (family_==&yuri && text(ref,"type")=="SMIN") route=std::min(route,distance(site(ref),at));
        const double value=std::min(route,24.)-d*.55+std::min(b.n,24)*.35-bias;
        if (!exposed && route>=9 && value>expansionScore) {expansionScore=value;expansion_=at;}
    }
}

inline void Macro::plan(const ra_arena::Value& view,ra_sparring::Orders& orders,
                        const ra_sparring::ArmsPlan& arms,const ra_sparring::Field& field,const MacroHints& hints) {
    using namespace macro_detail;
    if (!orders.remaining()) return;
    const int frame=num(view,"frame",num(view,"tick"));
    if (frame<lastFrame_) *this=Macro{};
    lastFrame_=frame;
    const auto& buildings=view["buildings"].array();
    const auto& units=view["units"].array();
    const auto& actions=view["actions"].array();
    const auto& enemies=view["enemies"].array();
    const auto& production=view["production"].array();
    const auto& eco=view["economy"];
    const int cash=num(eco,"credits");
    const int output=num(eco,"powerOutput"), drain=num(eco,"powerDrain");
    std::unordered_map<SV,int> owned, queued, lanes, producers;
    std::unordered_map<SV,const Value*> offered, ownBuilding;
    std::unordered_set<SV> combatOffers, mcvIds;
    int installed=0, army=0, oils=0, totalMiners=0;
    for (const auto& b:buildings) {
        const SV t=text(b,"type"), id=text(b,"id");
        ++owned[t]; ownBuilding[id]=&b;
        const auto& i=building(t);
        if (i.power>0) installed+=i.power*std::clamp(num(b,"health",100),0,100)/100;
        if (i.kind==Kind::oil) ++oils;
        if (i.kind==Kind::barracks) ++producers["infantry"];
        if (i.kind==Kind::factory) ++producers["vehicle"];
        if (i.kind==Kind::dock) ++producers["naval"];
        if (one_of(t,{"AMRADR","GAAIRC"})) ++producers["aircraft"];
    }
    for (const auto& u:units) {
        const SV t=text(u,"type");
        ++owned[t];
        if (miner(t) && t!="SLAV") ++totalMiners;
        if (weapon(t)) ++army;
        if (mcv(t)) mcvIds.insert(text(u,"id"));
    }
    auto count=[](const auto& table,SV key) {auto i=table.find(key);return i==table.end()?0:i->second;};
    auto have=[&](SV t){return count(owned,t);};
    auto inLane=[&](SV t){return count(queued,t);};
    auto stock=[&](SV t){return have(t)+inLane(t);};
    if (!family_) {
        // Starting MCV/yard identifies the seat; captured factories never switch it.
        for (auto* f:factions) if (have(f->core.yard) || have(f->core.mcv)) {family_=f;break;}
        if (!family_) for (auto* f:factions)
            if (have(f->core.factory) || have(f->core.refinery) || have(f->core.barracks)) {family_=f;break;}
        if (!family_) return;
    }
    const auto& f=*family_;
    const auto& c=f.core;
    const bool alliedSeat=family_==&allied, yuriSeat=family_==&yuri;
    const Value* yard=nullptr;
    for (const auto& b:buildings) if (building(text(b,"type")).kind==Kind::yard) {
        if (!yard) yard=&b;
        if (text(b,"type")==c.yard) {yard=&b;break;}
    }
    const int tick=num(view,"tick");
    if (!yard && !mcvIds.empty() && tick-lastMcvMove_>=8) {
        const bool deployable=std::any_of(actions.begin(),actions.end(),[&](const Value& a){
            return text(a,"kind")=="deploy" && mcvIds.contains(text(a,"unit"));
        });
        if (!deployable) {
            if (const auto* move=mcv_reposition(view,c.mcv);move && orders.offer(*move)) lastMcvMove_=tick;
        }
    }
    const auto rp=rally(view);
    const Site rallySite{double(rp.x),double(rp.y)};
    if (!home_) {
        for (const auto& u:units) if (mcv(text(u,"type"))) {home_=site(u);break;}
        if (!home_ && !buildings.empty()) home_=site(buildings.front());
    }
    if (yard && !settled_) {
        const auto p=site(*yard);
        home_=Site{p.x+1,p.y+1}; settled_=true; surveyAt_=-1;
    }
    const Site home=home_.value_or(rallySite);
    double debt=0, constructionDebt=0;
    bool pausedVehicle=false, queuedMcv=false;
    for (const auto& q:production) {
        const SV type=text(q,"type"), lane=text(q,"category"), state=text(q,"state");
        const int tail=std::max(0,num(q,"queued"));
        const int n=tail+(state!="queued");
        queued[type]+=n; lanes[lane]+=n;
        const double active=one_of(state,{"ready","queued"})?0.:1.-std::clamp(num(q,"progress"),0,100)/100.;
        debt+=price(type)*(active+tail);
        if (lane=="building" && active>0) constructionDebt=std::max(constructionDebt,price(type)*active+200);
        pausedVehicle|=lane=="vehicle" && state=="paused";
        queuedMcv|=mcv(type) && n>0;
    }
    bool exits=false, anyPlacement=false, mcvOffered=false;
    for (const auto& a:actions) {
        const SV k=text(a,"kind"), t=text(a,"type");
        if (k=="produce") {
            offered[t]=&a;
            if (weapon(t) && building(t).kind!=Kind::defense) combatOffers.insert(text(a,"category"));
            cannonSeen_|=t=="GTGCAN";
            desoSeen_|=t=="DESO";
            beagSeen_|=t=="BEAG";
            mcvOffered|=mcv(t);
        } else if (k=="place") {
            anyPlacement=true;
            exits|=exit_kind(building(t).kind);
        }
    }
    auto can=[&](SV t){return !t.empty() && offered.contains(t);};
    SV radar=c.radar;
    if (alliedSeat && (have("AMRADR") || inLane("AMRADR") || can("AMRADR"))) radar="AMRADR";
    const int radarCount=have(c.radar)+(alliedSeat?have("AMRADR"):0);
    const int radarQueued=inLane(c.radar)+(alliedSeat?inLane("AMRADR"):0);
    const int power=(output==0 && installed>drain?installed:output)-drain;
    int infantry=0, armor=0, air=0, enemyAA=0, threatNear=0, infantryNear=0, intruders=0, specialists=0, control=0;
    int enemyBuildings=0, poweredDefense=0;
    std::vector<Threat> threats;
    Site groundSum{}, intruderSum{};
    int groundN=0;
    double coreDistance=1e9;
    for (const auto& e:enemies) {
        const SV t=text(e,"type"), cat=text(e,"category");
        const auto p=site(e);
        const double d=distance(home,p);
        const bool flying=is_air(e);
        const auto kind=building(t).kind;
        if (kind==Kind::yard || kind==Kind::factory || kind==Kind::barracks) {
            if (d<coreDistance) {coreDistance=d; enemyCore_=p;}
        }
        if (cat=="building") ++enemyBuildings;
        if (kind==Kind::defense && building(t).power<0) ++poweredDefense;
        if (one_of(t,{"TNKD","TTNK"})) ++specialists;
        if (one_of(t,{"YURI","YURIPR","MIND","YAPSYT"})) ++control;
        if (d<32 && one_of(t,{"DRON","HTNK","MTNK","LTNK"})) armorUntil_=frame+640;
        if (d<32 && t=="DRON") droneUntil_=frame+480;
        if (d<=22 && (engineer(t) || t=="SPY")) {++intruders;intruderSum.x+=p.x;intruderSum.y+=p.y;}
        if (miner(t) || engineer(t) || t=="SPY" || mcv(t)) continue;
        if (flying) ++air;
        else if (cat=="infantry") {++infantry; if (d<26) ++infantryNear;}
        else if (cat=="vehicle" || cat=="naval") ++armor;
        if (const auto* w=weapon(t)) {
            threats.push_back({p,w->range,double(w->arm),double(w->bld)});
            if (w->air) ++enemyAA;
        } else if (cat=="vehicle" || flying) threats.push_back({p,5,1,0});
        if (cat!="building" && d<24) {
            ++threatNear;
            if (!flying) {++groundN;groundSum.x+=p.x;groundSum.y+=p.y;}
        }
    }
    if (air) airUntil_=frame+480;
    const int airThreat=std::max(air,int(frame<airUntil_));
    if (intruders || infantryNear>=2) raidUntil_=frame+1800;
    mindSeen_|=control>0;
    armorHigh_=std::max(armorHigh_,specialists);
    const bool invasion=threatNear>=2, armorRush=frame<armorUntil_ && have(c.tank)<4;
    const bool drone=frame<droneUntil_;
    survey(view,field,frame,threats);
    const Point homePt{static_cast<int>(std::lround(home.x)), static_cast<int>(std::lround(home.y))};
    bool isFrance = cannonSeen_ || have("GTGCAN") > 0 || can("GTGCAN");
    bool isIraq = desoSeen_ || have("DESO") > 0 || can("DESO");
    bool isKorea = beagSeen_ || have("BEAG") > 0 || can("BEAG");
    for (const auto& p : view["players"].array()) {
        if (!p["own"].boolean()) continue;
        const SV ct = text(p, "country");
        isFrance |= one_of(ct, {"French", "France"});
        isIraq |= one_of(ct, {"Arabs", "Iraq"});
        isKorea |= one_of(ct, {"Alliance", "Korea"});
    }
    const auto& necks = field.necks(homePt, 24);
    int safeOil=0, safeSites=0;
    for (const auto& b:view["neutralBuildings"].array()) {
        const SV t=text(b,"type");
        if (!one_of(t,{"CAOILD","CAAIRP"})) continue;
        const Site p=site(b);
        if (distance(home,p)>32) continue;
        const bool exposed=std::any_of(threats.begin(),threats.end(),[&](const Threat& e){return distance(p,e.at)<e.range+5;});
        if (!exposed) {++safeSites; if (t=="CAOILD") ++safeOil;}
    }
    oilSeen_|=oils>0 || safeOil>0;
    const bool oreKnown = !knownOre_.empty() || !field.ore_near(homePt, 48).empty();
    const bool surveyedNoOre = !oreKnown && oilSeen_ && view["terrain"].array().size() >= 1200 &&
        frame >= 1000 && frame - lastOre_ >= 1000;
    const bool oilOnly = surveyedNoOre && totalMiners == 0 && !have("YAREFN");
    const bool noOreEco = oilOnly || surveyedNoOre;
    const int refs=have(c.refinery)+(yuriSeat?have("SMIN"):0);
    const int miners=yuriSeat?refs:have(c.miner);
    const int economyMiners=noOreEco?std::max(miners,oils+2):miners;
    const int tanks=have(c.tank), hulls=tanks+have(f.techArmor)+have(c.artillery);
    const int factories=have(c.factory), rax=have(c.barracks);
    tankPeak_=std::max(tankPeak_,tanks);
    const bool firstWave=tankPeak_>=2 || tankOrders_>=3;
    const bool income=totalMiners>0 || have("YAREFN") || oils>0;
    const bool recoveryPossible=!mcvIds.empty() || queuedMcv || mcvOffered;
    const int productionAssets=count(producers,"infantry")+count(producers,"vehicle")+count(producers,"aircraft")+count(producers,"naval");
    const bool desperate=(!yard && !recoveryPossible) || (productionAssets>0 && productionAssets<=2 && !income &&
                    !safeSites && threatNear>=12 && threatNear>3*std::max(4,army));
    const bool lastStand=!yard || desperate;
    if (noOreEco || miners>=recoveryTarget_) recoveryAt_=-1;
    if (recoveryAt_>=0 && frame-recoveryAt_>3500) {recoveryAt_=-1;recoveryCooldown_=frame+2000;}
    if (!lastStand && factories && !noOreEco && recoveryAt_<0 && frame>=recoveryCooldown_ &&
          ((pausedVehicle && miners<4 && (cash<1400 || miners<2)) || (miners<2 && cash<1400))) {
        recoveryAt_=frame; recoveryTarget_=std::max(2,miners+1);
    }
    const bool recovering=recoveryAt_>=0 && factories>0 && !lastStand;

    struct Need { double priority; int floor; bool emergency; };
    std::unordered_map<SV,Need> needs;
    SV savingFor{};
    int savings=0;
    auto want=[&](SV t,double priority,int floor=0,bool emergency=false){
        if (t.empty()) return;
        const auto i=needs.find(t);
        if (i==needs.end() || priority>i->second.priority) needs[t]={priority,std::max(floor,price(t)),emergency};
    };
    // Savings may target only a current offer. Prerequisites and country rules belong to the engine.
    auto save=[&](SV t,int priority,int reserve=0,bool emergency=false) {
        want(t,priority,reserve,emergency);
        if (can(t) && !inLane(t) && savings==0 && (!invasion || emergency)) {
            savingFor=t; savings=std::max(price(t),reserve);
        }
    };
    const Site enemyAxis=enemyCore_.value_or(rallySite);
    Site guard=toward(home,nearestOre_.value_or(enemyAxis),nearestOre_?8.:9.);
    std::optional<Site> airAsset;
    if (!lastStand) {
        const int powerCount=have(c.power)+(family_==&soviet?have("NANRCT"):0);
        const bool armorSpecial=armorHigh_>=2;
        const bool techForced=armorSpecial && miners>=3;
        const bool longMap=distance(home,rallySite)*2>=56 && (!enemyCore_ || distance(home,*enemyCore_)>=56);
        const bool airOpening=alliedSeat && longMap && refs>0 && rax>0;
        const int incomingRef=inLane(c.refinery)+(yuriSeat?inLane(c.miner):0);
        const bool contested=safeOil+oils>=3 && frame<10500;
        const bool oilBacked=oils>=2 && frame<6000 && miners>0 && refs>0;
        if (!powerCount || power<0) save(c.power,148,0,true);
        if (!rax && (powerCount || can(c.barracks))) {
            if ((contested || oilOnly) && (!refs || !factories)) save(c.barracks,151);
            else if (!factories) want(c.barracks,129);
            else want(c.barracks,125);
        }
        if (!refs && !incomingRef) save(c.refinery,133);
        if (!factories && (refs || oilOnly)) save(c.factory,131);
        if (!oilOnly && !noOreEco && factories && refs==1 && !incomingRef && !invasion && !armorRush && !recovering &&
            !(oilBacked && tanks<4 && !expansion_) && (firstWave || (miners>=2 && expansion_) || miners>=4 || frame>=5500))
            save(c.refinery,(expansion_ || miners>=3 || frame>=5500)?124:118);
        const int minerCap=yuriSeat?std::min(5,refs+int(expansion_.has_value())):refs*5/2;
        if (!noOreEco && refs>=2 && refs<3 && expansion_ && miners>=minerCap-1 && hulls>=4 &&
            !incomingRef && !invasion && !armorRush && !recovering) want(c.refinery,120);
        if (!noOreEco && factories && !inLane(c.miner)) {
            if ((!yuriSeat && !miners) || (recovering && (!yuriSeat || expansion_ || !refs)))
                save(c.miner,130,0,true);
            else if (refs && miners+incomingRef<minerCap && (!invasion || miners<2) && (!armorRush || miners<2))
                want(c.miner,miners<2?130:112,0,miners<2);
        }
        const bool specialistRadar = (isFrance || isIraq || isKorea) && firstWave &&
            (economyMiners >= 2 || noOreEco) && !recovering && !invasion;
        if (factories && refs && rax && !radarCount && !radarQueued &&
            ((firstWave && economyMiners>=3 && (!recovering || techForced) && (!invasion || techForced)) ||
             specialistRadar ||
             (airOpening && miners>=2 && tanks>=2 && !invasion && !recovering) ||
             (noOreEco && oils>0 && hulls>=2 && !invasion))) {
            if (power+building(radar).power>=0) save(radar,(airOpening || isKorea)?127:120,0,techForced);
            else save(c.power,126);
        }
        if (isKorea && alliedSeat && radarCount == 1 && !radarQueued && factories && !invasion && !recovering &&
            !hints.sortieBleeding && stock("BEAG") >= 3 &&
            (hints.sortieFlankTargets > 0 || hints.sortieHasKills || hints.sortieReadyTargets) &&
            ((refs >= 2 && economyMiners >= 4) || (noOreEco && oils >= 2) || cash >= 2800)) {
            if (power + building(radar).power >= 20) want(radar, 118, 1600);
            else want(c.power, 119);
        }
        const bool franceTechReady = isFrance && hulls >= 3 &&
            ((refs >= 2 && economyMiners >= 3) || (noOreEco && oils >= 1) || cash >= 3400);
        if (radarCount && factories && !have(c.tech) && !invasion && !recovering &&
            ((hulls>=4 && ((refs>=2 && economyMiners>=4) || (noOreEco && oils>=1))) || franceTechReady)) {
            if (power>=100) save(c.tech,125);
            else save(c.power,126);
        }
        if (factories && !have(c.depot) && (drone || have(c.tech) || (invasion && cash>=3000))) want(c.depot,drone?116:99);
        const bool counterMode=(specialists>=2 || air>=2) && radarCount && firstWave && !recovering &&
             stock(f.aaInf)<4 && have(f.powerDefense)==0 && have("GTGCAN")==0 && have("ORCA")+have("BEAG")<2;
        int tankCap=miners>=4?11:miners>=3?7:5;
        if (have(c.tech) && economyMiners>=3) tankCap=std::min(tankCap,3);
        if (counterMode) tankCap=std::min(tankCap,2);
        if (!recovering && cash>=3500 && !counterMode && !have(c.tech)) tankCap=12+std::min(12,(cash-2500)/800);
        if (factories && stock(c.tank)<tankCap)
            want(c.tank,armorRush && specialists<2?121:oilBacked && tanks<4?116:recovering?98:104,0,armorRush || invasion);
        if (armorRush && stock("SHK")<2 && family_==&soviet) want("SHK",118,0,true);
        if (factories && stock(c.aa)<(airThreat?std::min(4,airThreat+1):yuriSeat && infantry>=3?1:0)) want(c.aa,115,0,airThreat>0);
        if (factories && have(c.tech) && stock(f.techArmor)<(cash>=3500?12:economyMiners>=5?10:economyMiners>=4?7:3))
            want(f.techArmor,stock(f.techArmor)<=stock(c.artillery)?122:116,0,invasion);
        const int artCap = have(c.tech) ? std::min(9, hulls)
            : (isIraq && have("DESO") > 0 && hulls >= 3) ? std::min(3, std::max(2, hulls / 2))
            : hulls >= 4 ? 2 : 1;
        if (radarCount && tanks+have(f.techArmor)>=2 && stock(c.artillery)<artCap)
            want(c.artillery,have(c.tech)?119:(isIraq && have("DESO")>0)?112:92);
        if (poweredDefense>=2 && hulls>=2 && economyMiners>=3 && !invasion && stock(c.artillery)<std::min(5,hulls))
            want(c.artillery,120);
        if (alliedSeat && radarCount) {
            const bool koreaBeag = can("BEAG") && !hints.sortieBleeding && hints.sortiePadRoom > 0 &&
                (armorSpecial || hints.sortieFlankTargets > 0 || hints.sortieReadyTargets || hints.sortieHasKills ||
                 (!invasion && firstWave && stock("BEAG") < 2));
            const int sortieCap = can("BEAG") ? std::min(radarCount * 4, radarCount >= 2 ? 8 : 4) : 4;
            if ((koreaBeag || armorSpecial || (!hints.sortieBleeding && hints.sortiePadRoom > 0 &&
                 (hints.sortieReadyTargets || hints.sortieHasKills))) &&
                stock("ORCA")+stock("BEAG")<sortieCap) {
                if (can("BEAG")) {
                    const int prio = armorSpecial ? 120 : stock("BEAG") < 2 ? 117 : stock("BEAG") < 4 ? 114 : 110;
                    want("BEAG",prio,0,techForced);
                } else {
                    const int prio = armorSpecial ? 114 : 109;
                    want("ORCA",prio,0,techForced);
                }
            }
            const int wantFly=mindSeen_?5:(airOpening || (isKorea && hints.sortieFlankTargets > 0))?5:economyMiners>=2?3:1;
            const int maxAA = isKorea ? 3 : 2;
            if (!invasion && (!recovering || mindSeen_) && (enemyAA<maxAA || mindSeen_) && stock("JUMPJET")<wantFly)
                want("JUMPJET",(airOpening || (isKorea && hints.sortieFlankTargets > 0))?124:113);
        }
        if (have(c.tech) && !invasion && !recovering && economyMiners>=3 && stock(yuriSeat?"DISK":"SCHP")<(frame>=6500 && cash>=3500 ? 4 : 2)) {
            if (yuriSeat) want("DISK",114);
            else if (family_==&soviet) want("SCHP",114);
        }
        if (rax) {
            if (alliedSeat || !f.aaInf.empty()) {
                const bool preempt=alliedSeat && firstWave && miners>=3 && !recovering;
                const int aaNeed=(airThreat || (alliedSeat && (preempt || armorSpecial)))?
                    std::min(8,std::max(airThreat==1?2:3,2*std::max(airThreat,alliedSeat?specialists:0))):0;
                if (stock(f.aaInf)<std::max(aaNeed,counterMode && alliedSeat?5:0))
                    want(f.aaInf,airThreat?134:112,0,airThreat>0 || specialists>=2);
            }
            if (isFrance && (have("GTGCAN") > 0 || have(c.tech) > 0) && !recovering && stock("GGI") < 2) {
                want("GGI", 115);
            }
            if (isIraq && can("DESO") && !recovering) {
                int desoCap = 0;
                if (!necks.empty() || infantry >= 1 || armor >= 2 || threatNear > 0 || firstWave) {
                    desoCap = 1;
                    if (necks.size() >= 2 || infantry >= 3 || (firstWave && (economyMiners >= 3 || noOreEco)))
                        desoCap = 2;
                    if ((infantry >= 5 || (necks.size() >= 2 && cash >= 2200)) && (economyMiners >= 3 || noOreEco))
                        desoCap = 3;
                }
                if (stock("DESO") < desoCap) {
                    const double prio = infantryNear >= 2 ? 133 : stock("DESO") == 0 ? 123 : 115;
                    want("DESO", prio, 0, infantryNear >= 3);
                }
            }
            const bool suppressRifleForDeso = isIraq && stock("DESO") > 0 && !drone && frame >= raidUntil_;
            if (!suppressRifleForDeso && hulls>=2 && !recovering &&
                stock(c.rifle)<(specialists>=2?std::min(8,2*specialists):std::min(4,hulls)))
                want(c.rifle,specialists>=2?108:97);
            if ((drone || frame<raidUntil_) && stock(c.rifle)<std::max(drone?3:2,std::min(8,(infantryNear+1)/2)))
                want(c.rifle,145,0,true);
            if (!yuriSeat && (!recovering || control || intruders) && !counterMode) {
                const int dogWant=control || mindSeen_?std::min(5,std::max(3,control*2)):
                    infantryNear>=3?std::min(5,infantryNear):longMap?2:1;
                if (stock(f.dog)<dogWant && (!income || refs || !can(c.refinery) || safeSites))
                    want(f.dog,control || intruders?132:infantryNear>=3?110:stock(f.dog)?98:127,0,control || intruders);
            }
            const bool raid=enemyCore_ && distance(home,*enemyCore_)<34 && frame<4800 && !invasion;
            const bool longScout=longMap && frame<2600 && have(f.dog)>0;
            const int engWant=std::min(contested && frame<3200?3:factories?2:1,std::max(safeSites,int(raid || longScout)));
            if (stock(f.engineer)<engWant && frame>=nextEngineer_ && (safeSites || cash>=1300)) {
                if (safeOil && oils==0 && !income) save(f.engineer,139,0,true);
                else want(f.engineer,safeSites?128:124);
            }
            if (!recovering && !invasion && hints.garrisonNeed > 0 && refs && frame < 9500 &&
                inLane(c.rifle) < hints.garrisonNeed) {
                want(c.rifle, (frame < 6500 || factories > 0) ? 114 : 106, 650);
            }
            if (!recovering && !invasion && hints.wantLiftEngineer && stock(f.engineer) < 2 &&
                frame >= nextEngineer_ && cash >= 600) {
                want(f.engineer, 125);
            }
        }
        int homeCover=0;
        for (const auto& b:buildings) {
            const auto* w=weapon(text(b,"type"));
            if (w && w->inf && distance(home,site(b))<=w->range+3) ++homeCover;
        }
        const bool raidAlert=frame<raidUntil_ && homeCover<std::min(3,std::max(1,(infantryNear+4)/5));
        if (rax && (raidAlert || (drone && !stock(f.baseDefense)) ||
            (firstWave && !recovering && infantryNear>=3 && homeCover<2))) {
            if (power+building(f.baseDefense).power>=0) want(f.baseDefense,raidAlert?146:128,0,true);
            else want(c.power,147,0,true);
            if (intruders) guard=toward(home,{intruderSum.x/intruders,intruderSum.y/intruders},4.);
            else if (groundN) guard=toward(home,{groundSum.x/groundN,groundSum.y/groundN},raidAlert?4.:9.);
        }
        // An isolated owned derrick is worth one screen, but not inside enemy production.
        if (oils && rax && !raidAlert && !recovering && have(f.baseDefense)<3) {
            double value=-1.;
            for (const auto& b:buildings) {
                if (text(b,"type")!="CAOILD") continue;
                const auto at=site(b);
                if (enemyCore_ && distance(at,*enemyCore_)<24) continue;
                if (std::any_of(buildings.begin(),buildings.end(),[&](const Value& d){
                    return building(text(d,"type")).kind==Kind::defense && distance(at,site(d))<8.;})) continue;
                for (const auto& e:threats) {
                    const double d=distance(at,e.at);
                    if (d>=17. || (e.bld==0 && e.arm==0)) continue;
                    const double score=22.-d+e.arm*3.;
                    if (score<=value) continue;
                    const bool tower=e.arm>=2 && radarCount && stock(f.powerDefense)<3 &&
                        power+building(f.powerDefense).power>=0 && can(f.powerDefense);
                    const SV defense=tower?f.powerDefense:f.baseDefense;
                    if (power+building(defense).power>=0 && can(defense)) {
                        want(defense,120);
                        guard=toward(at,e.at,4.);
                        value=score;
                    }
                }
            }
        }
        // Protect threatened assets, not merely the global count of turrets.
        if ((air>=2 || (air>=1 && have("GTGCAN")>0)) && powerCount && (air>have(c.aa) || yuriSeat || have("GTGCAN")>0)) {
            double worst=-1;
            for (const auto& b:buildings) {
                const SV bt = text(b, "type");
                const auto k=building(bt).kind;
                if (k!=Kind::power && k!=Kind::yard && k!=Kind::refinery && k!=Kind::factory && bt!="GTGCAN") continue;
                const Site at=site(b);
                int attackers=0;
                for (const auto& e:enemies) if (is_air(e) && distance(at,site(e))<=17) ++attackers;
                if (!attackers) continue;
                bool covered=false;
                for (const auto& aa:buildings) if (const auto* w=weapon(text(aa,"type"));w && w->air && distance(at,site(aa))<=w->range-2) {covered=true;break;}
                if (covered) continue;
                const double score=attackers + (bt=="GTGCAN"?1.5:0.0) - distance(at,home)*.025;
                if (score>worst) {worst=score;airAsset=at;}
            }
            if (airAsset) {
                if (power+building(f.baseAA).power>=0) want(f.baseAA,138,0,true);
                else want(c.power,140,0,true);
            }
        }
        // Keep active France Grand Cannons powered and deliberately build forward cannon coverage.
        if (alliedSeat && isFrance && have("GTGCAN") > 0 && power < 65 && !inLane(c.power)) {
            want(c.power, power < 25 ? 142 : 132, 0, power < 25);
        }
        if (alliedSeat && isFrance && can("GTGCAN") && !recovering) {
            const bool ecoReady = noOreEco ? (oils >= 1 || cash >= 2600)
                : ((refs >= 2 && economyMiners >= 3) || cash >= 3200);
            const int cannonGoal = (ecoReady && (necks.size() >= 2 || armor >= 3 || enemyBuildings >= 2 || cash >= 4200))
                ? 2 : ((ecoReady || armorSpecial || invasion) ? 1 : 0);
            if (stock("GTGCAN") < cannonGoal) {
                const int required = -building("GTGCAN").power + 35;
                if (power >= required) {
                    if (stock("GTGCAN") == 0) save("GTGCAN", (armorSpecial || invasion) ? 126 : 122, 0, invasion || armorSpecial);
                    else want("GTGCAN", 119, 2200, false);
                } else if (!invasion || armorSpecial || stock("GTGCAN") == 0) {
                    save(c.power, 127, 0, invasion || armorSpecial);
                }
            }
        }
        if (radarCount && factories && firstWave && (armorSpecial || (cash>=4500 && have(c.tech))) && !recovering) {
            const SV tower=alliedSeat && cannonSeen_ && !have("GTGCAN") && can("GTGCAN")?"GTGCAN":f.powerDefense;
            if (stock(tower)<(tower=="GTGCAN"?1:armorSpecial?2:3)) {
                const int required=-building(tower).power+(tower=="GTGCAN"?30:15);
                if (power>=required) {
                    if (tower=="GTGCAN" && armorSpecial) save(tower,120);
                    else want(tower,armorSpecial?121:113,0,invasion);
                } else if (!invasion || armorSpecial) want(c.power,123);
            }
        }
        if (factories>=1 && factories<3 && !recovering && !invasion && power>=40 &&
            ((factories==1 && have(c.tech) && economyMiners>=5) || cash>=3800)) want(c.factory,123,2500);
        if (rax==1 && factories && cash>=3200 && !recovering && !invasion && power>=20) want(c.barracks,118,2000);
        // Counters from country uniques or captured producers, without promoting foreign tech.
        if (firstWave && !recovering && cash>=1300) for (const auto& [t,a]:offered) {
            const SV lane=text(*a,"category");
            if (needs.contains(t) || stock(t)>=2 || !one_of(lane,{"vehicle","infantry","aircraft"}) ||
                one_of(t,{c.rifle,c.tank,c.aa,f.dog,f.aaInf,c.artillery,c.heavy,f.techArmor,"JUMPJET","ORCA","BEAG"})) continue;
            const auto* w=weapon(t);
            const int n=infantry+armor+air+std::min(enemyBuildings,2);
            if (w && n>=2) {
                const double fit=double(w->inf*infantry+w->arm*armor+w->air*air+w->bld*std::min(enemyBuildings,2))/n;
                if (fit>=1.3) want(t,98+fit*5,w->cost+300);
            }
        }
    }

    if (!lastStand && !recovering) {
        if (hints.wantFerry && !invasion &&
            stock("LCRF") + stock("SAPC") + stock("YHVR") == 0) {
            for (SV ft : {"LCRF", "SAPC", "YHVR"}) {
                if (can(ft)) { want(ft, 120, price(ft) + 400); break; }
            }
        }
        if (!hints.wantTransport.empty() && factories && !invasion && cash >= 1500 &&
            stock(hints.wantTransport) < 1) {
            want(hints.wantTransport, 108, price(hints.wantTransport) + 400);
        }
        if ((have("GAYARD") + have("NAYARD") + have("YAYARD")) > 0 && airThreat >= 2 && power >= 0) {
            if (can("AEGIS") && stock("AEGIS") < 2) want("AEGIS", 126, 0, true);
            else if (can("HYD") && stock("HYD") < 2) want("HYD", 126, 0, true);
        }
        for (const auto& [t, a] : offered) {
            const int combined = arms.production(*a, factories && (refs || oils));
            if (combined && (shipyard(t) || text(*a, "category") == "naval" || !needs.contains(t)))
                want(t, 98 + combined, price(t) + 900);
        }
    }

    struct Bid { const Value* action; double score; int cost, funds; };
    std::vector<Bid> bids;
    const std::optional<Layout> layout=anyPlacement?std::optional<Layout>(std::in_place,view,threats,exits):std::nullopt;
    bool recoveryOffer=can(c.miner) && !totalMiners && cash<price(c.miner) && recovering;
    int cheapestCombat=0;
    for (const auto& [t,a]:offered) {
        if (!weapon(t) || !combatOffers.contains(text(*a,"category")) || building(t).kind==Kind::defense) continue;
        cheapestCombat=cheapestCombat?std::min(cheapestCombat,price(t)):price(t);
    }
    for (const auto& a:actions) {
        const SV k=text(a,"kind"), t=text(a,"type"), lane=text(a,"category");
        if (k=="deploy" && !yard && mcvIds.contains(text(a,"unit"))) {
            bids.push_back({&a,220,0,0});
        } else if (k=="place" && layout && !desperate) {
            const auto spacing=field.placement(a);
            if (!spacing) continue;
            const Site p{site(a).x+1,site(a).y+1};
            const double d=distance(home,p);
            const auto kind=building(t).kind;
            double s=140-d*1.5;
            if (kind==Kind::refinery) {
                if (refs && expansion_) s-=5*distance(p,*expansion_);
                else if (!patches_.empty()) {
                    double best=48.;
                    for (const auto& patch:patches_) best=std::min(best,distance(p,patch.at)+patch.bias);
                    s-=4*best;
                }
            } else if (kind==Kind::factory) s=145-d*4-(!factories && d>9?d*4:0);
            else if (kind==Kind::radar || kind==Kind::lab || kind==Kind::repair || kind==Kind::auxiliary) s=145-d*3;
            else if (kind==Kind::barracks) {
                const Site forward=toward(home,enemyAxis,1.);
                s+=2*((p.x-home.x)*(forward.x-home.x)+(p.y-home.y)*(forward.y-home.y));
            } else if (kind==Kind::defense) {
                if (t == "GTGCAN") {
                    std::vector<Site> ownCannons;
                    for (const auto& ob : buildings) if (text(ob, "type") == "GTGCAN") ownCannons.push_back(site(ob));
                    const Point ap = point(a);
                    if (!necks.empty()) {
                        Point chosen = necks.front();
                        double bestNeck = 1e9;
                        for (Point n : necks) {
                            const Site ns{double(n.x), double(n.y)};
                            const bool covered = std::any_of(ownCannons.begin(), ownCannons.end(), [&](Site oc) {
                                return distance(oc, ns) <= 11.0;
                            });
                            const double rank = distance(ns, enemyAxis) + (covered ? 18.0 : 0.0);
                            if (rank < bestNeck) { bestNeck = rank; chosen = n; }
                        }
                        const Site cs{double(chosen.x), double(chosen.y)};
                        const double mouth = distance(p, cs);
                        s = 220.0 - distance(p, enemyAxis) * 4.5 - mouth * 2.5
                            + (mouth >= 4.0 && mouth <= 11.0 ? 28.0 : -24.0 - std::abs(mouth - 7.5) * 2.5)
                            + (field.screened(ap, chosen) ? 16.0 : 0.0)
                            + std::min(12.0, field.tree_edge(ap) * 2.0)
                            - field.hazard(ap, Travel::Land) * 0.08;
                    } else {
                        const Site target = toward(home, enemyAxis, 10.5);
                        s = 190.0 - distance(p, target) * 3.5 - distance(p, enemyAxis) * 2.0
                            + (d < 5.0 ? -20.0 : 0.0)
                            + std::min(10.0, field.tree_edge(ap) * 1.5)
                            - field.hazard(ap, Travel::Land) * 0.08;
                    }
                    for (Site oc : ownCannons) if (distance(p, oc) < 6.0) s -= 35.0;
                } else {
                    const Site target=t==f.baseAA && airAsset?*airAsset:guard;
                    s=145-distance(p,target)*(t==f.baseAA && airAsset?4.:3.);
                }
            }
            s-=layout->penalty(a)+*spacing;
            if (kind==Kind::dock) s+=arms.dock_placement(point(a));
            bids.push_back({&a,210+9*s/(100+std::abs(s)),0,0});
        } else if (k=="produce") {
            const int cost=price(t);
            const int laneCount=count(lanes,lane);
            if (lastStand) {
                if (!yard && mcv(t) && mcvIds.empty() && !queuedMcv && laneCount<3 && cash>=cost)
                    bids.push_back({&a,200+(t==c.mcv?1.:0.),cost,cost});
                else if (const auto* w=weapon(t); w && building(t).kind!=Kind::defense && laneCount<(cash>=3000?3:1) && cash>=cost) {
                    const double fit=w->inf*std::min(6,infantry)+w->arm*std::min(6,armor)+w->air*std::min(6,airThreat)+w->bld*2.;
                    bids.push_back({&a,160+fit-std::min(6.,cost/500.)-stock(t)*.1,cost,cost});
                }
                continue;
            }
            auto it=needs.find(t);
            if (it==needs.end()) continue;
            const bool rich=(lane=="vehicle" || lane=="infantry") && cash>=3000 && !recovering;
            const int cap=rich?4:lane=="vehicle"?2:1;
            if (laneCount>=cap || (inLane(t) && t!=c.tank && !(rich && building(t).kind!=Kind::defense && weapon(t) && inLane(t)<3))) continue;
            const auto& n=it->second;
            int funds=n.floor;
            if (!n.emergency && !miner(t) && t!=savingFor) funds=std::max(funds,savings?cost+savings:0);
            if (lane=="vehicle" && !miner(t) && !n.emergency) funds=std::max(funds,int(constructionDebt));
            else if ((lane=="infantry" || lane=="aircraft") && !n.emergency && constructionDebt>0) funds=std::max(funds,600);
            if (cash>=funds) bids.push_back({&a,n.priority,cost,funds});
        } else if (k=="cancel" || k=="resume") {
            const bool combat=weapon(t) && building(t).kind!=Kind::defense;
            const bool luxury=one_of(lane,{"building","defense"}) &&
                (building(t).kind==Kind::lab || building(t).kind==Kind::radar || building(t).kind==Kind::repair || building(t).kind==Kind::auxiliary);
            if (k=="cancel") {
                if (lastStand && !mcv(t) && (!combat || one_of(lane,{"building","defense"}))) bids.push_back({&a,205,0,0});
                else if ((recovering || invasion) && cash<1200 && luxury && !(t==radar && armorHigh_>=2 && miners>=3)) {
                    const bool paused=std::any_of(production.begin(),production.end(),[&](const Value& q){
                        return text(q,"type")==t && text(q,"category")==lane && text(q,"state")=="paused";});
                    if (paused) bids.push_back({&a,155,0,0});
                } else if (recovering && !yuriSeat && miners<2 && pausedVehicle && lane=="vehicle" && combat && cash<1450 && !inLane(c.miner))
                    bids.push_back({&a,154,0,0});
            } else if ((lastStand && (combat || mcv(t))) || (!lastStand && cash>=200 &&
                       (!(recovering || invasion) || !luxury) && !(recovering && lane=="vehicle" && combat && miners<2))) {
                bids.push_back({&a,lastStand?(mcv(t)?204.:190.):miner(t)?156.:combat?136.:143.,0,0});
            }
        } else if (k=="sell" && buildings.size()>1) {
            auto i=ownBuilding.find(text(a,"unit"));
            if (i==ownBuilding.end()) continue;
            const Value& b=*i->second;
            const SV bt=text(b,"type");
            const auto& bi=building(bt);
            if (&b==yard || bi.kind==Kind::oil || bt=="CAAIRP") continue;
            SV producer{};
            if (bi.kind==Kind::factory) producer="vehicle";
            if (bi.kind==Kind::barracks) producer="infantry";
            if (bi.kind==Kind::dock) producer="naval";
            if (one_of(bt,{"GAAIRC","AMRADR"})) producer="aircraft";
            const bool keep=(!producer.empty() && count(producers,producer)<=1) ||
                (bi.kind==Kind::refinery && (totalMiners>0 || bt=="YAREFN")) || (bi.power>0 && power<bi.power) ||
                (bi.kind==Kind::defense && (have(bt)<=1 || bt=="GTGCAN" || (weapon(bt) && weapon(bt)->air && airThreat)));
            const bool aux=bi.kind==Kind::other || bi.kind==Kind::auxiliary ||
                ((bi.kind==Kind::repair || bi.kind==Kind::lab || bi.kind==Kind::radar) && have(bt)>1);
            const bool doomed=num(b,"health",100)<=20 && std::any_of(threats.begin(),threats.end(),[&](const Threat& e){
                return e.bld>0 && distance(site(b),e.at)<=e.range+2;});
            const bool sale=(!keep && ((power<0 && bi.power<0 && aux) ||
                 (recoveryOffer && ((aux && bi.cost>0) || (bi.kind==Kind::defense && have(bt)>2))) ||
                 (desperate && !income && cash<std::max(500,cheapestCombat) && (aux || count(producers,producer)>1 || bi.kind==Kind::defense)))) || doomed;
            if (sale) bids.push_back({&a,doomed?166.:power<0 && bi.power<0?168.:aux?141.:138.,0,0});
        } else if (k=="repair" && cash>=250) {
            auto i=ownBuilding.find(text(a,"unit"));
            if (i==ownBuilding.end()) continue;
            const Value& b=*i->second;
            const SV bt=text(b,"type");
            const auto& bi=building(bt);
            const int hp=num(b,"health",100);
            if (hp>85) continue;
            if (lastStand && bi.kind!=Kind::yard && bi.kind!=Kind::factory && bi.kind!=Kind::oil) continue;
            const bool doomed=hp<=20 && std::any_of(threats.begin(),threats.end(),[&](const Threat& e){
                return e.bld>0 && distance(site(b),e.at)<=e.range+2;});
            if (doomed) continue;
            const double bonus=(bi.kind==Kind::yard || bt=="GTGCAN")?14.:(bi.kind==Kind::factory || bi.kind==Kind::refinery ||
                bi.kind==Kind::defense || bi.kind==Kind::oil || bi.kind==Kind::dock)?9.:3.;
            bids.push_back({&a,128.+bonus+(100-hp)*.25,0,0});
        }
    }
    std::stable_sort(bids.begin(),bids.end(),[](const Bid& a,const Bid& b){return a.score>b.score;});
    double remainingCash=cash;
    // Normal mining keeps overlapping lanes alive; cash-poor/oil-only queues
    // use the stricter remaining-debt ledger. Never count unconfirmed refunds.
    if (oilOnly && !lastStand) remainingCash-=debt;
    bool sold=false, deployed=false;
    for (const auto& b:bids) {
        if (!orders.remaining()) break;
        if (b.cost && remainingCash<b.funds) continue;
        const SV k=text(*b.action,"kind"), t=text(*b.action,"type");
        if (k=="repair" && orders.remaining()<=2 && !(num(view,"maxOrdersPerStep",1)==1 && tick%4==0)) continue;
        if ((k=="sell" && sold) || (k=="deploy" && deployed)) continue;
        if (!orders.offer(*b.action)) continue;
        sold|=k=="sell";
        deployed|=k=="deploy";
        remainingCash-=b.cost;
        if (k=="produce" && t==c.tank) ++tankOrders_;
        if (k=="produce" && t==f.engineer) nextEngineer_=frame+(cash>3500?220:720);
    }
    if (orders.remaining()>3 && !lastStand && (threatNear>0 || airThreat>0) && rax>1) {
        const Value* homeRax=nullptr;
        double bestD=1e9;
        for (const auto& b:buildings) {
            if (building(text(b,"type")).kind!=Kind::barracks || !has_cap(b,"primary_factory")) continue;
            const double d=distance(home,site(b));
            if (d<bestD) {bestD=d; homeRax=&b;}
        }
        if (homeRax && text(*homeRax,"id")!=primaryFactoryId_ && !orders.busy(text(*homeRax,"id"))) {
            if (orders.request("primary_factory",*homeRax)) primaryFactoryId_=std::string(text(*homeRax,"id"));
        }
    }
}
} // namespace themelios

#endif
