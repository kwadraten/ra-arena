#include "bot.hpp"

namespace citadel {
namespace {

struct Wallet {
    const World& w;
    Orders& o;
    std::array<Text,6> used{};
    int spent=0,slots=0;
    explicit Wallet(const World& v,Orders& orders) : w(v),o(orders) {
        for (const auto& p : w.production) if (p.state=="building" || p.state=="paused")
            spent+=w.price(p.type)*std::clamp(100-p.progress,0,100)/100;
    }
    int free() const { return std::max(0,w.credits-spent); }
    bool buy(Text t,int priority,int reserve=0) {
        const auto* offer=w.offer(t);
        if (!offer || slots==int(used.size()) || w.lane(offer->category) ||
            std::find(used.begin(),used.begin()+slots,offer->category)!=used.begin()+slots ||
            free()<w.price(t)+reserve || !o.candidate(*offer,priority,w.price(t))) return false;
        used[slots++]=offer->category;
        spent+=w.price(t);
        return true;
    }
};

bool sailingThreat(const Object& e) {
    return isShip(e) && (isCombat(e) || e.type=="DRED" || e.type=="BSUB");
}

int crewAtHome(const World& w) {
    int n=0;
    for (const auto& u : w.units) if (isEngineer(u.type) && w.map.connected(w.home,u.p,Domain::Land) &&
                                    dist(w.home,u.p)<=25) ++n;
    return n;
}

struct Isthmus {
    Cell coast, wet;
    const Object* well=nullptr;
    float score=-1e9f;
};

Isthmus landing(const World& w,const Object& ferry,bool allowEnemy,int landComponent) {
    Isthmus best;
    const auto check=[&](const Object& well,bool hostile) {
        if (well.type!="CAOILD" || !well.p.valid()) return;
        const int group=w.map.component(well.p,Domain::Land);
        if (!group || (landComponent && landComponent==group)) return;
        const auto sea=w.map.nearby(well.p,Domain::Water,11,ferry.p);
        if (!sea.valid()) return;
        Cell coast;
        float bestEdge=-1e9f;
        const int size=6;
        for (int y=-size;y<=size;++y) for (int x=-size;x<=size;++x) {
            const Cell c{sea.x+x,sea.y+y};
            if (w.map.component(c,Domain::Land,0)!=group || w.map.blocked(c) || w.map.occupied(c) ||
                !w.map.passable(c,Domain::Land)) continue;
            bool coastal=false;
            for (const Cell q : {Cell{c.x+1,c.y},Cell{c.x-1,c.y},Cell{c.x,c.y+1},Cell{c.x,c.y-1}})
                coastal|=w.map.passable(q,Domain::Water) && w.map.connected(q,sea,Domain::Water);
            if (!coastal || dist(c,well.p)>14) continue;
            const float threat=w.threat(c,6);
            const float score=-1.9f*dist(c,well.p) - .38f*dist(c,ferry.p) - 19.f*threat;
            if (score>bestEdge) { bestEdge=score; coast=c; }
        }
        if (!coast.valid() || w.threat(coast,7)>1.7f || w.threat(sea,8,Domain::Water)>2.6f) return;
        int adjacent=0;
        for (const auto& n : w.neutrals)
            if (n.type=="CAOILD" && w.map.component(n.p,Domain::Land)==group && dist(n.p,well.p)<=17) ++adjacent;
        const float score=44.f - .9f*dist(ferry.p,coast) + bestEdge*.35f + std::min(4,adjacent)*5.5f -
                          (hostile?17.f:0.f) + (w.state.ferryObjective==well.p ? 11.f : 0.f);
        if (score>best.score) best={coast,sea,&well,score};
    };
    for (const auto& n : w.neutrals) check(n,false);
    if (allowEnemy) for (const auto& e : w.enemies) if (dist(e.p,w.home)<62) check(e,true);
    return best;
}

Cell shoreDock(const World& w,const Object& ship,Cell harbor,int group) {
    Cell p;
    float best=-1e9f;
    for (int dy=-15;dy<=15;++dy) for (int dx=-15;dx<=15;++dx) {
        const Cell q{harbor.x+dx,harbor.y+dy};
        if (!w.map.passable(q,Domain::Land) || w.map.blocked(q) || w.map.occupied(q)) continue;
        if (group && w.map.component(q,Domain::Land,0)!=group) continue;
        bool touch=false;
        for (auto a : {Cell{q.x+1,q.y},Cell{q.x-1,q.y},Cell{q.x,q.y+1},Cell{q.x,q.y-1}})
            touch|=w.map.passable(a,Domain::Water) && w.map.connected(a,harbor,Domain::Water);
        if (!touch) continue;
        float score=-.73f*dist(ship.p,q)-.55f*dist(w.home,q)-12.f*w.threat(q,6);
        for (const auto& u : w.units) if (isEngineer(u.type) && w.map.connected(u.p,q,Domain::Land))
            score-=.12f*dist(u.p,q);
        if (score>best) { best=score; p=q; }
    }
    return p;
}

const Action* onActor(const World& w,const Object& actor,Text kind,Text target={}) {
    const auto [first,last]=w.actorActions.equal_range(actor.id);
    for (auto i=first;i!=last;++i) if (i->second->kind==kind && (target.empty() || i->second->target==target)) return i->second;
    return nullptr;
}

bool navigating(const World& w,const Object& u,Cell target,int grace=390) {
    const auto& m=w.memory(u);
    return (m.order=="march" || m.order=="move" || m.order=="attack_march") &&
           w.frame-m.issued<grace && w.frame-m.lastMoved<154 && dist(target,m.destination)<=3;
}

struct LandingMemory {
    int boardStep=-100000, lastUnload=-100000, lastEmpty=-100000, tracked=-1;
    int builtAt=-100000;
    int lastCrew=0, boarded=0;
    Cell coast,dock;
    int refresh=-100000;
};

} // namespace

bool wealthOpening(const World& w,Orders& orders) {
    if (w.mode!=Mode::Wealth || w.frame>=7320 || !w.has("GACNST")) return false;
    const int oil=w.count("CAOILD");
    if (oil>=2 && w.count("DEST")>=2 && w.has("GAAIRC")) return false;
    // With a long delay finding a valid port, keep the independent air opening
    // and let the main economy recover the build lane.
    if (!w.has("GAYARD") && w.frame>3650 && w.state.portFailures>=2) return false;
    Wallet p(w,orders);
    const bool power=w.has("GAPOWR"), barracks=w.has("GAPILE"), yard=w.has("GAYARD"), radar=w.has("GAAIRC");
    const int ship=w.count("LCRF"), destroyers=w.count("DEST"), scout=w.count("JUMPJET"), seal=w.count("GHOST");
    const int homeCrew=crewAtHome(w);
    const int totalCrew=w.count("ENGINEER");
    bool contested=false,approaching=false,oilSeen=false;
    int air=0, aa=0, dedicatedSiege=0, enemyCaptured=0;
    for (const auto& e : w.enemies) {
        const auto t=e.type;
        contested|=sailingThreat(e);
        approaching|=(t=="LCRF" || t=="SAPC" || t=="YHVR" || isEngineer(t)) && dist(w.rally,e.p)<=30;
        enemyCaptured+=(t=="CAOILD");
        air+=t=="BEAG" || t=="ZEP" || t=="ORCA" || t=="DISK";
        aa+=strength(e,Domain::Air)>1.0f;
        dedicatedSiege+=t=="DRED" || t=="BSUB" || t=="CARRIER";
    }
    for (const auto& n : w.neutrals) oilSeen|=n.type=="CAOILD";
    if (!power) p.buy("GAPOWR",941);
    else if (!barracks) p.buy("GAPILE",928);
    else if (!yard && !w.queued("GAYARD") && (w.state.portGap<=12 ||
        (w.frame>=1540 && !w.state.portWater.valid() && w.state.portFailures==0)))
        p.buy("GAYARD",921,1000);
    else if (!yard && w.state.portWater.valid() && w.state.portGap>12 && w.count("GAPOWR")<2 && !w.queued("GAYARD"))
        p.buy("GAPOWR",896,1050);
    else if (!radar && (yard || w.state.portGap>12 || w.frame>=1400)) p.buy("GAAIRC",866,1550);
    else if (w.power<25) p.buy("GAPOWR",872,200);

    const bool sailing=ship || w.queued("LCRF");
    const bool race=enemyCaptured<=2 && (oilSeen || w.frame<5100 || oil==0);
    if (yard && !sailing && race && (!contested || destroyers>=1 || w.navalThreat<1.4f))
        p.buy("LCRF",897,1200);
    if (yard && destroyers<1) p.buy("DEST",889,800);
    if (yard && radar && (dedicatedSiege>=1 || (air>=2 && w.frame>=4900)) && !w.has("AEGIS")) p.buy("AEGIS",887,100);
    if (yard && destroyers<2 && (contested || oil>=1 || w.frame>3780) && (sailing || w.frame>=6200))
        p.buy("DEST",825,oil>=1?680:1300);
    if (radar && air>=1 && !w.has("NASAM") && w.power>=50 && (w.airThreat>.75f || air>=2))
        p.buy("NASAM",900,100);

    if (!ship && w.frame<4400 && w.state.portWater.valid() && homeCrew) {
        Object portGuide;
        portGuide.p=w.state.portWater;
        const Cell dock=shoreDock(w,portGuide,w.state.portWater,w.map.component(w.home,Domain::Land));
        if (dock.valid()) for (const auto& e : w.units) {
            if (!isEngineer(e.type) || !w.map.connected(e.p,dock,Domain::Land) || dist(e.p,dock)<3 ||
                !w.map.connected(w.home,e.p,Domain::Land) || navigating(w,e,dock)) continue;
            const auto& mem=w.memory(e);
            if (mem.order!="capture" || w.frame-mem.issued>=600) orders.march(e,dock,788,false,152);
        }
    }
    const bool going=yard || w.queued("GAYARD") || w.state.portGap<=12 || (w.frame>=1230 && w.frame<3700);
    if (going && race && w.frame>=920 && totalCrew<(oil==0?2:3) && homeCrew<2 &&
        (w.frame<4250 || (sailing && oilSeen)) && p.buy("ENGINEER",867,sailing?455:1150)) return true;
    if (radar && scout<1 && aa<2 && p.buy("JUMPJET",846,oil?385:950)) return true;
    if (radar && seal<1 && (oilSeen || w.enemyBaseKnown || w.frame>=2950) &&
        (sailing || destroyers>=1 || w.frame>4300) &&
        (oil>=1 || p.free()>=w.price("GHOST")+(approaching?1050:1380)) && p.buy("GHOST",834,oil?430:1100)) return true;
    if (air>=1 && w.count("GGI")<2 && p.buy("GGI",869,180)) return true;
    if (!w.has("ADOG") && w.frame<1790 && !scout && !going) p.buy("ADOG",798,950);
    return true;
}

bool wealthFerry(const World& w,Orders& o,const Object& ferry,Cell harbor) {
    if (w.mode!=Mode::Wealth || !harbor.valid() || !ferry.p.valid()) return false;
    static LandingMemory trip;
    const int birth=w.memory(ferry).birth;
    if (trip.tracked!=ferry.track || trip.builtAt!=birth || w.frame<trip.lastEmpty) {
        trip={};
        trip.tracked=ferry.track;
        trip.builtAt=birth;
    }
    const int ownIsland=w.map.component(w.home,Domain::Land);
    const int homeCrew=crewAtHome(w);
    const auto* unload=onActor(w,ferry,"unload");
    if (w.frame-trip.boardStep<245 && homeCrew<trip.lastCrew && w.frame-trip.lastUnload>=190) {
        trip.boarded+=trip.lastCrew-homeCrew;
        trip.lastCrew=homeCrew;
    }
    if (ferry.occupants>=0) trip.boarded=ferry.occupants;
    if (unload) trip.boarded=std::max(1,trip.boarded);
    if (!unload && w.frame-trip.lastUnload>=160 && w.frame-trip.lastUnload<500 && ferry.occupants<=0)
        trip.boarded=0;
    if (w.frame-trip.lastUnload<225) return true;

    const auto target=landing(w,ferry,w.count("CAOILD")<=2 && w.frame>4200,ownIsland);
    if (target.well) {
        w.state.ferryObjective=target.well->p;
        trip.coast=target.coast;
    } else if (trip.coast.valid() && w.map.visible(trip.coast) && w.threat(trip.coast,8)>1.7f) {
        trip.coast={};
    }

    const bool loaded=trip.boarded>0 || unload || ferry.occupants>0;
    if ((w.frame-trip.refresh>400 && w.frame-trip.boardStep>260) || !trip.dock.valid()) {
        if (!loaded || dist(ferry.p,w.home)<21) trip.dock=shoreDock(w,ferry,harbor,ownIsland);
        trip.refresh=w.frame;
    }
    const bool holdForCrew=loaded && trip.boarded<2 && homeCrew>=1 && dist(ferry.p,trip.dock)<=4 &&
        w.frame-trip.boardStep<=155 && w.frame<3290;
    if (loaded && !holdForCrew) {
        if (trip.coast.valid()) {
            const int here=w.map.component(ferry.p,Domain::Land,0);
            const int coast=w.map.component(trip.coast,Domain::Land,0);
            if (unload && coast && here==coast && dist(ferry.p,trip.coast)<=4 && w.frame-trip.lastUnload>=200) {
                if (o.candidate(*unload,901,0,195)) trip.lastUnload=w.frame;
                return true;
            }
            if (!navigating(w,ferry,trip.coast)) o.march(ferry,trip.coast,777,false,126);
            return true;
        }
        const auto& mem=w.memory(ferry);
        if (mem.destination.valid() && navigating(w,ferry,mem.destination,530) && dist(mem.destination,ferry.p)>4)
            return true;
        auto p=w.map.probe(ferry.p,w.rally,Domain::Water,mem.destination,ferry.track+w.frame/760);
        if (!p.valid()) p=w.map.explore(ferry.p,w.rally,Domain::Water,ferry.track+w.frame/960);
        if (p.valid()) o.march(ferry,p,710,false,142);
        return true;
    }

    if (!trip.dock.valid()) return false;
    int waiting=0;
    for (const auto& e : w.units) {
        if (!isEngineer(e.type) || !w.map.connected(e.p,trip.dock,Domain::Land) || dist(e.p,w.home)>33) continue;
        const auto& m=w.memory(e);
        if ((m.order=="capture" || m.order=="engineer_repair") && w.frame-m.issued<880 &&
            (w.frame-m.lastMoved<190 || w.frame-m.issued<160)) continue;
        if (++waiting>3) break;
        // The host can omit board while its accepted mission is underway.
        // In that interval a new walk order would cancel the embark mission.
        if (m.order=="board" && w.frame-m.issued<260 &&
            (w.frame-m.lastMoved<170 || w.frame-m.issued<112)) continue;
        const auto* board=onActor(w,e,"board",ferry.id);
        if (board && dist(ferry.p,trip.dock)<=5 && (dist(e.p,trip.dock)<=12 || !loaded)) {
            if (m.order=="board" && w.frame-m.issued<245) continue;
            if (o.candidate(*board,852,0,158)) { trip.boardStep=w.frame; trip.lastCrew=homeCrew; }
        } else if (dist(e.p,trip.dock)>=3 && !navigating(w,e,trip.dock)) {
            const Cell meet=w.map.nearby(between(trip.dock,e.p,.10),Domain::Land,3,e.p);
            if (meet.valid()) o.march(e,meet,748,false,144);
        }
    }
    if (waiting && dist(ferry.p,trip.dock)>2 && !navigating(w,ferry,trip.dock) &&
        w.frame-trip.boardStep>225)
        o.march(ferry,trip.dock,749,false,122);
    if (!waiting) trip.lastEmpty=w.frame;
    return homeCrew>0 || w.queued("ENGINEER") || loaded || target.well || w.frame<5500;
}

} // namespace citadel
