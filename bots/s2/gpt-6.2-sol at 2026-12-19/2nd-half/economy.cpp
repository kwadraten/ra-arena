#include "bot.hpp"

namespace citadel {
namespace {

struct Inventory {
    int power=0, refinery=0, miner=0, barracks=0, factory=0, radar=0, lab=0, yard=0, oil=0;
    int tanks=0, mirage=0, prism=0, robot=0, ifv=0, ggi=0, gi=0, dog=0, engineer=0;
    int destroyer=0, carrier=0, aegis=0, dolphin=0, marine=0, jet=0, rocket=0, cannon=0, sam=0, pill=0;
    int neutralOil=0, remoteOil=0, ferry=0, groundAirTargets=0, intruders=0, aaThreat=0, subs=0, missiles=0, enemyFleet=0;
    int enemyArmor=0, enemyInfantry=0, enemyPsy=0, enemyCannon=0;
    float army=0;
    bool canSail=false, islandEnemy=false, korean=false, raidCoast=false;

    explicit Inventory(const World& w) {
        for (const auto& b : w.buildings) {
            const auto t=b.type;
            power += t=="GAPOWR";
            refinery += t.ends_with("REFN");
            barracks += t=="GAPILE";
            factory += t=="GAWEAP";
            radar += t=="GAAIRC";
            lab += t=="GATECH";
            yard += t=="GAYARD";
            oil += t=="CAOILD";
            cannon += t=="GTGCAN";
            sam += t=="NASAM";
            pill += t=="GAPILL";
        }
        for (const auto& u : w.units) {
            const auto t=u.type;
            miner += isHarvester(t);
            tanks += t=="MTNK" || t=="HTNK" || t=="LTNK";
            mirage += t=="MGTK";
            prism += t=="SREF";
            robot += t=="ROBO";
            ifv += t=="FV";
            ggi += t=="GGI";
            gi += t=="E1";
            dog += t=="ADOG" || t=="DOG";
            engineer += isEngineer(t);
            destroyer += t=="DEST";
            carrier += t=="CARRIER";
            aegis += t=="AEGIS";
            dolphin += t=="DLPH";
            ferry += t=="LCRF";
            marine += t=="GHOST" || t=="TANY";
            jet += t=="ORCA";
            rocket += t=="JUMPJET";
            if (domain(u)==Domain::Land && isCombat(u)) army += strength(u);
        }
        for (const auto& e : w.enemies) {
            const auto t=e.type;
            const int range=dist(w.home,e.p);
            enemyArmor += e.category=="vehicle" && !isHarvester(t) && !isMcv(t);
            enemyInfantry += e.category=="infantry";
            enemyCannon += t=="GTGCAN" || t=="TESLA" || t=="ATESLA";
            aaThreat += strength(e,Domain::Air)>=.4f;
            enemyFleet += isShip(e) && isCombat(e);
            groundAirTargets += isAir(e) && isCombat(e) && t!="ASW" && t!="HORNET";
            intruders += range<=12 && e.category=="infantry" && (t!="SLAV");
            subs += t=="SUB" || t=="BSUB" || t=="DLPH" || t=="SQD";
            missiles += t=="DRED" || t=="BSUB" || t=="CARRIER";
            enemyPsy += t=="YURI" || t=="YURIPR" || t=="YTNK" || t=="MIND" || t=="YAPSYT";
        }
        if (w.mode==Mode::Naval || w.mode==Mode::Wealth) {
            auto remember=[&](int current,int& remembered,int& stamp,int horizon) {
                if (current>=remembered || w.frame-stamp>=horizon) { remembered=current; stamp=w.frame; }
                return std::max(current,remembered);
            };
            subs=remember(subs,w.state.subEvidence,w.state.subEvidenceAt,1550);
            missiles=remember(missiles,w.state.siegeEvidence,w.state.siegeEvidenceAt,1160);
        }
        const bool rich=w.mode==Mode::Wealth;
        const bool depthCharge=rich && w.rules.info()["map"]["name"].string()=="XMP10S4.MAP";
        for (const auto& b : w.neutrals) {
            if (b.type!="CAOILD" || w.threat(b.p,7)>=(w.underAttack?1.3f:2.5f)) continue;
            const bool joined=w.map.connected(w.home,b.p,Domain::Land);
            if (joined && dist(w.home,b.p)<(rich?56:25)) ++neutralOil;
            if ((rich || w.mode==Mode::Naval) && !joined && w.map.nearby(b.p,Domain::Water,10).valid()) ++remoteOil;
        }
        korean=w.enemyCountry=="Alliance" || w.enemyCountry=="Korean" || w.enemyCount("BEAG")>0;
        raidCoast=w.mode==Mode::Naval && (w.enemyCountry=="Arabs" || w.enemyCountry=="Russians" ||
            w.enemyCountry=="Confederation" || w.enemyCountry=="Africans") && enemyInfantry<=7 && w.frame<11800;
        if (w.mode!=Mode::Meat && w.home.valid()) {
            const Cell shore=w.map.nearby(w.home,Domain::Water,16);
            canSail=shore.valid() && w.map.visible(shore);
            if (canSail && w.enemyBaseKnown && !w.map.connected(w.home,w.enemyBase,Domain::Land)) {
                const Cell away=w.map.nearby(w.enemyBase,Domain::Water,20,shore);
                islandEnemy=away.valid();
            }
            if (rich && canSail && w.rally.valid() && dist(w.home,w.rally)>=18) {
                const int length=dist(w.home,w.rally);
                int water=0, dry=0;
                for (int d=5;d<=std::min(length,30);d+=2) {
                    const Cell c=between(w.home,w.rally,double(d)/length);
                    water+=w.map.kind(c)==2;
                    dry+=w.map.passable(c,Domain::Land);
                }
                if ((!w.enemyBaseKnown || !w.map.connected(w.home,w.enemyBase,Domain::Land)) &&
                    (water>=5 || (water>=3 && dry<=5 && neutralOil==0 && w.frame>2150))) islandEnemy=true;
            }
        }
        // Depth Charge's observed starting land masses are independent. Do not
        // spend the finite opening bankroll on a tank army stranded ashore.
        islandEnemy |= depthCharge;
    }
};

class Plan {
    const World& w;
    Orders& o;
    std::array<Text,8> claimed{};
    int used=0, cash;
public:
    Plan(const World& view,Orders& orders) : w(view), o(orders), cash(w.credits) {
        // VERA usually debits build costs as work advances. Keep funds for
        // most outstanding progress without banking an entire extra army.
        for (const auto& q : w.production) {
            if (q.state!="building" && q.state!="paused") continue;
            cash -= w.price(q.type)*std::clamp(100-q.progress,0,100)*82/10000;
        }
        cash=std::max(0,cash);
    }
    int available() const { return cash; }
    bool busy(Text lane) const {
        return std::find(claimed.begin(),claimed.begin()+used,lane)!=claimed.begin()+used || w.lane(lane)!=nullptr;
    }
    bool buying(Text type) const { return w.queued(type)>0; }
    bool build(Text type,int priority,int reserve=0,bool urgent=false) {
        const auto* offer=w.offer(type);
        if (!offer || busy(offer->category) || used>=int(claimed.size())) return false;
        const int price=w.price(type);
        if ((urgent?std::max(cash,w.credits-125):cash)<price+reserve || w.credits<price) return false;
        if (!o.candidate(*offer,priority,price)) return false;
        cash=std::max(0,cash-price);
        claimed[used++]=offer->category;
        return true;
    }
};

int drain(Text t) {
    if (t=="GAPILE") return 10;
    if (t=="GAWEAP" || t=="GAYARD") return 25;
    if (t=="GAREFN" || t=="GAAIRC" || t=="NASAM") return 50;
    if (t=="GATECH" || t=="GTGCAN" || t=="GASPYSAT" || t=="GAOREP" || t=="GAROBO") return 100;
    if (t=="GAWEAT" || t=="GACSPH") return 200;
    return 0;
}

bool structure(const World& w,Plan& p,Text type,int priority,int reserve=0,int futureDrain=0) {
    if (p.busy("building") || !w.offer(type)) return false;
    const int want=drain(type)+futureDrain;
    if (want>w.power) {
        const int safety=w.power<0 ? 0 : std::max(0,reserve-450);
        return p.build("GAPOWR",std::max(priority,800),safety,w.power<0);
    }
    return p.build(type,priority,reserve);
}

bool enoughOre(const World& w,const Inventory& s) {
    return w.map.ore.size()>=18 || s.miner==0 || w.frame<4600;
}

void chooseStructures(const World& w,Plan& p,const Inventory& s,bool navalPlan,bool firstCannon) {
    if (p.busy("building")) return;
    const bool wealth=w.mode==Mode::Wealth, navy=w.mode==Mode::Naval, meat=w.mode==Mode::Meat;
    if (!s.power && w.offer("GAPOWR")) { p.build("GAPOWR",938,0,true); return; }
    if (w.power<0 && p.build("GAPOWR",918,0,true)) return;
    // A dog can reveal the coast before the first refinery is placed. This
    // avoids spending the opening on a factory while the deep-water port is
    // still in black shroud.
    if (navy && !s.barracks && !s.refinery && w.frame<1180 && structure(w,p,"GAPILE",908)) return;
    if (!wealth && !s.refinery && w.offer("GAREFN")) { structure(w,p,"GAREFN",898); return; }

    const bool retryPort=w.state.portFailures==0 || int(w.buildings.size())>w.state.portBuildCount ||
        (w.state.portMoved && w.frame-w.state.portRelocateFrame<2100 && w.frame-w.state.portFailureFrame>720);
    const bool portKnown=w.state.portGap<=12;
    const bool portObstacle=navalPlan && !s.yard && (w.state.portFailures>0 || (s.barracks && w.state.portGap>12));
    if (navy && s.factory && !s.yard && !w.has("GAROBO") && w.navalThreat<1.4f &&
        structure(w,p,"GAROBO",864,400)) return;
    if (navy && !s.yard && retryPort && (portKnown ||
        (w.state.portFailures==0 && w.frame>5500 && (s.canSail || w.state.portWater.valid())))) {
        if (structure(w,p,"GAYARD",909)) return;
    }
    if (!s.barracks && structure(w,p,"GAPILE",882)) return;
    if (meat && s.refinery<2 && w.frame<5050 && w.landThreat<3.2f &&
        structure(w,p,"GAREFN",885,400)) return;
    if (navy && !s.factory && !s.yard && !portKnown && w.frame>=3010 && w.frame<4100 &&
        !w.state.portWater.valid() && w.navalThreat<1.3f &&
        structure(w,p,"GAWEAP",859,1000)) return;
    if (navalPlan && !s.yard && retryPort && (portKnown || (w.mode==Mode::Battle && s.canSail)) &&
        structure(w,p,"GAYARD",855,wealth?450:350)) return;
    if (wealth && navalPlan && !s.radar && structure(w,p,"GAAIRC",872,450)) return;
    if (portObstacle) {
        if (w.state.portGap>12 && w.state.portWater.valid() && s.power<4 && p.available()>=1800 &&
            p.build("GAPOWR",823,500)) return;
        if (!s.radar && structure(w,p,"GAAIRC",858,450)) return;
        if (!s.factory && w.frame>6500 && (!wealth || s.oil>=2) && structure(w,p,"GAWEAP",796,850)) return;
        if (navy && s.refinery<2 && s.miner<=2 && structure(w,p,"GAREFN",788,950)) return;
        if (s.factory && !s.lab && !wealth && w.frame>8600 && structure(w,p,"GATECH",787,1350)) return;
        return;
    }
    if (firstCannon && s.cannon==0 && w.frame<9500) {
        if (!s.radar && structure(w,p,"GAAIRC",888,350)) return;
        if (s.radar && w.power<105 && p.build("GAPOWR",880,100)) return;
    }
    const bool groundOpen=!navy && !wealth && !navalPlan;
    if (w.mode==Mode::Battle && !s.radar && !firstCannon && !s.factory && s.aaThreat<2 &&
        (s.enemyArmor<4 || s.enemyInfantry>=5) && structure(w,p,"GAAIRC",850,1050)) return;
    if (groundOpen && s.refinery<2 && !s.factory &&
        (!firstCannon || s.cannon || p.buying("GTGCAN")) &&
        (w.landThreat<2.f || s.cannon || s.pill>=2) &&
        structure(w,p,"GAREFN",851,300)) return;
    if (!navy && !s.factory && (!navalPlan || (!s.yard && !wealth)) &&
        (!groundOpen || s.refinery>=2 || (w.landThreat>=1.9f && s.enemyArmor>=2) || w.frame>=6100) &&
        structure(w,p,"GAWEAP",882)) return;

    const bool airDanger=(s.groundAirTargets>=2 || w.airThreat>=.85f || (s.korean && w.frame>=4100));
    if (airDanger && s.sam==0 && (s.ifv<2 || w.airThreat>=2.f) && w.power<50 &&
        p.available()>=1250 && p.build("GAPOWR",831,300)) return;

    if (firstCannon && !s.cannon && !p.buying("GTGCAN") && p.available()>=1800) {
        if (!s.radar && structure(w,p,"GAAIRC",862,700)) return;
        if (s.radar && w.power<100 && p.build("GAPOWR",848,650)) return;
        // Let the defense and building lanes share the budget during the rush.
        if (s.radar && w.power>=100 && p.available()<4050) return;
    }

    const bool econExposed=w.landThreat>std::max(2.4f,s.army*.92f) || (navy && w.navalThreat>2.6f && s.destroyer<2);
    const int fleet=s.destroyer+s.carrier+s.dolphin;
    if (!wealth && s.refinery<2 && enoughOre(w,s) && (s.factory || s.yard) && (!firstCannon || s.cannon>0) &&
        (!econExposed || s.miner==0) && structure(w,p,"GAREFN",806,navy?850:750)) return;

    if (navy) {
        if (s.raidCoast && s.yard && !s.radar && w.frame>=2750 && w.navalThreat<2.4f &&
            structure(w,p,"GAAIRC",838,900)) return;
        if (s.refinery<2 && s.miner<=2 && s.destroyer>=1 && w.navalThreat<2.2f &&
            structure(w,p,"GAREFN",831,720)) return;
        if (!s.radar && (fleet>=2 || s.refinery>=2) && structure(w,p,"GAAIRC",821,750)) return;
        if (!s.factory && s.radar && (fleet>=2 || w.frame>6000) && structure(w,p,"GAWEAP",810,800)) return;
        if (s.factory && !w.has("GAROBO") && w.navalThreat<2.1f && (fleet>=2 || w.frame>6600) &&
            structure(w,p,"GAROBO",826,820)) return;
        if (!s.lab && s.factory && s.radar && (fleet>=3 || s.robot>=3 || w.frame>8500) &&
            (!econExposed || fleet>=4) && structure(w,p,"GATECH",824,550)) return;
        if (s.refinery<3 && s.miner<4 && s.lab && !econExposed && enoughOre(w,s) &&
            structure(w,p,"GAREFN",817,s.miner<=2 && s.oil>=1?640:1450)) return;
        if (s.yard<2 && s.lab && s.carrier>0 && fleet>=5 && s.miner>=3 && structure(w,p,"GAYARD",757,3000)) return;
        if (s.lab && fleet>=3 && w.frame>14000 && !w.has("GASPYSAT") &&
            structure(w,p,"GASPYSAT",758,w.frame>26000 && s.carrier>=1 && s.enemyFleet<=2?850:1700)) return;
        return;
    }

    if (wealth) {
        if (!s.radar && (s.oil>=2 || navalPlan || (s.oil>=1 && s.army>=4 && w.frame>11600)) &&
            (s.army>=3.0f || navalPlan) && structure(w,p,"GAAIRC",796,navalPlan?800:1550)) return;
        if (navalPlan && !s.factory && s.oil>=2 && s.destroyer>=3 && structure(w,p,"GAWEAP",784,1800)) return;
        if (!s.lab && s.radar && (s.oil>=3 || (s.islandEnemy && s.oil>=1)) &&
            (s.army>=5.0f || s.destroyer>=2) && structure(w,p,"GATECH",791,1500)) return;
        if (s.lab && s.oil>=4 && w.superweapons && s.army>=8 && w.frame>17400 && !w.has("GAWEAT") &&
            structure(w,p,"GAWEAT",767,1800,20)) return;
        return;
    }

    if (!s.radar && (s.tanks>=3 || s.refinery>=2 || s.enemyCannon || (meat && w.frame>8200)) &&
        structure(w,p,"GAAIRC",795,meat?1250:850)) return;
    if (!meat && s.factory && (s.enemyPsy>=2 || (s.islandEnemy && w.frame>6800)) && !w.has("GAROBO") &&
        structure(w,p,"GAROBO",803,650)) return;
    if (s.refinery<3 && s.miner<4 && s.army>=3.8f && !econExposed && enoughOre(w,s) &&
        structure(w,p,"GAREFN",797,950)) return;
    if (!meat && !s.lab && s.radar && (s.army>=4.0f || w.frame>9000) &&
        (s.miner>=2 || s.enemyCannon>0) && structure(w,p,"GATECH",818,800)) return;
    if (s.factory<2 && s.miner>=3 && s.army>=5.0f && (meat || s.lab || w.frame>12700) &&
        structure(w,p,"GAWEAP",756,1950)) return;
    if (s.refinery<4 && s.miner<6 && s.army>=7.0f && !econExposed && enoughOre(w,s) &&
        structure(w,p,"GAREFN",763,1450)) return;
    if (!meat && s.lab && s.miner>=4 && !w.has("GAOREP") && s.army>=6.0f &&
        structure(w,p,"GAOREP",773,1950)) return;
    if (!meat && s.lab && s.miner>=3 && !w.has("GASPYSAT") && w.frame>=10700 &&
        (!w.enemyBaseKnown || p.available()>4800) && structure(w,p,"GASPYSAT",774,1350)) return;
    if (!meat && s.lab && w.superweapons && s.miner>=3 && s.army>=7.5f && w.frame>12000) {
        if (!w.has("GAWEAT") && structure(w,p,"GAWEAT",784,2100,10)) return;
        if (!w.has("GACSPH") && s.prism>=2 && structure(w,p,"GACSPH",766,2250,10)) return;
    }
    if (s.factory<3 && s.miner>=4 && s.army>=11.0f && structure(w,p,"GAWEAP",745,3200)) return;
    if (s.radar && firstCannon && s.cannon==0 && w.power<100) p.build("GAPOWR",802,750);
}

void chooseDefense(const World& w,Plan& p,const Inventory& s,bool firstCannon) {
    if (p.busy("defense")) return;
    const bool landDefense=w.mode==Mode::Battle || w.mode==Mode::Meat;
    if (landDefense && s.barracks && w.frame<5900 && s.pill<1 &&
        p.build("GAPILL",868,550,w.underAttack)) return;
    if (firstCannon && s.cannon==0 && s.radar && w.power>=90 &&
        p.build("GTGCAN",902,320,w.underAttack)) return;
    if (s.intruders>=2 && s.pill<1 && (s.gi+s.ggi<4 || s.intruders>=4) &&
        p.build("GAPILL",864,150,w.underAttack)) return;
    const int desiredAA=(s.korean && w.frame>=4100 ? 1 : 0)+
        (s.groundAirTargets>=2 || w.airThreat>=.85f)+(s.groundAirTargets>=5);
    if (s.sam<desiredAA && w.power>=50 && (s.ggi+s.ifv<7 || w.airThreat>2.0f) &&
        p.build("NASAM",857,240,w.airThreat>.8f)) return;
    const bool pressure=w.landThreat>=2.75f && (w.landThreat>=s.army*.65f || s.enemyArmor>=5);
    const bool holdOil=w.mode==Mode::Wealth && s.oil>=2 && s.army>=5.0f && pressure;
    const int cap=w.mode==Mode::Meat && pressure ? 2 : 1;
    if ((firstCannon || pressure || holdOil) && s.cannon<cap && w.power>=100 &&
        (!s.islandEnemy || w.landThreat>=3.f) &&
        p.build("GTGCAN",firstCannon ? 859 : 837,w.mode==Mode::Wealth?1050:200,w.underAttack)) return;
    if ((s.intruders>=4 || (s.enemyInfantry>=9 && (s.cannon>0 || w.frame>4400))) && s.pill<2)
        { p.build("GAPILL",833,250,w.underAttack); return; }
    if (landDefense && s.barracks && w.frame>=3090 && w.frame<6500 && s.pill<2 &&
        (!firstCannon || s.cannon || p.buying("GTGCAN"))) p.build("GAPILL",791,980);
}

void chooseInfantry(const World& w,Plan& p,const Inventory& s,bool firstCannon) {
    if (!s.barracks || p.busy("infantry")) return;
    const bool wealth=w.mode==Mode::Wealth, navy=w.mode==Mode::Naval;
    const int escort=s.gi+s.ggi;
    const bool landOpening=w.mode==Mode::Battle || w.mode==Mode::Meat;
    bool engineerIncoming=false;
    for (const auto& e : w.enemies) if (isEngineer(e.type) && dist(e.p,w.home)<19) { engineerIncoming=true; break; }
    if (landOpening && s.dog<2 && (engineerIncoming || (s.enemyInfantry>=6 && w.frame<9400)) &&
        p.build("ADOG",864,engineerIncoming?50:270,engineerIncoming)) return;
    if (landOpening && s.enemyArmor>=std::max(4,s.enemyInfantry/2+1) && w.landThreat>=2.4f && s.ggi<std::min(8,2+s.enemyArmor/2) &&
        p.build("GGI",850,100,w.underAttack)) return;
    if ((s.intruders>0 || (!navy && !s.islandEnemy && s.enemyInfantry>=5 && s.enemyArmor<=s.enemyInfantry/2+1)) &&
        s.gi<std::min(9,std::max(s.intruders,2+s.enemyInfantry/3)) && p.build("E1",840,0,w.underAttack)) return;
    const bool sailingToOil=(wealth || navy) && s.remoteOil && (s.ferry || p.buying("LCRF"));
    const int desiredEng=std::max(sailingToOil?1:0,std::min(wealth?3:2,s.neutralOil));
    if (s.engineer<desiredEng && p.build("ENGINEER",wealth?855:822,wealth?350:500)) return;
    if (s.dog==0 && !w.enemyBaseKnown && w.frame<9500 && (!navy || s.neutralOil>0 || !s.yard || w.frame>3700) &&
        (!s.islandEnemy || s.rocket==0) &&
        p.build("ADOG",795,wealth?400:150)) return;
    if (wealth && s.radar && s.rocket<1 && (!w.enemyBaseKnown || s.aaThreat==0) &&
        p.build("JUMPJET",823,550)) return;
    if (wealth && s.radar && w.frame>=12400 && !w.enemyBaseKnown && !w.underAttack &&
        s.rocket<2 && s.aaThreat==0 && s.destroyer>=3 &&
        p.build("JUMPJET",812,s.carrier>0?620:210)) return;
    if (w.mode==Mode::Battle && s.radar && s.aaThreat<2 && s.rocket<(s.enemyInfantry>=8 && (s.factory || w.landThreat>=3.f)?4:2) &&
        p.build("JUMPJET",802,s.refinery<2?1020:520)) return;
    if (wealth && s.radar && w.enemyBaseKnown && s.aaThreat==0 && w.frame>5500 &&
        s.rocket<2 && (s.remoteOil==0 || w.frame>9800) && p.build("JUMPJET",768,w.frame>10900?400:1250)) return;
    if (wealth && !s.islandEnemy && s.oil==0 && s.engineer==0 && w.frame>1320 && w.frame<5700 && p.available()>2800 &&
        p.build("ENGINEER",789,1100)) return;
    if (!wealth && w.underAttack && s.engineer==0 && std::any_of(w.buildings.begin(),w.buildings.end(),
        [](const Object& b){ return b.hp<36 && (b.type=="GACNST" || b.type=="GTGCAN" || b.type=="GAYARD" || b.type=="GAREFN"); }) &&
        p.build("ENGINEER",855,0,true)) return;

    if (landOpening && !w.underAttack && s.engineer==0 && s.army>=4.5f && w.enemyBaseKnown && p.available()>=2200) {
        for (const auto& b : w.enemies) if ((b.type.ends_with("CNST") || b.type.ends_with("REFN")) &&
            dist(b.p,w.home)<=33 && w.map.connected(w.home,b.p,Domain::Land) && w.threat(b.p,6)<1.0f) {
            if (p.build("ENGINEER",785,1350)) return;
        }
    }
    const bool shoreInfantry=navy && s.enemyInfantry>=7 && s.robot>=1 && w.navalThreat<2.1f;
    const bool marineLimit=(wealth && s.oil==0 && w.frame<6800) || (navy && s.factory && !s.lab);
    const bool saveMarine=(wealth && s.oil==0 && (s.remoteOil>0 || w.frame<6500) && s.marine>0) ||
        (navy && s.factory && !s.lab);
    const int marineCap=(shoreInfantry || s.raidCoast) ? 2 : marineLimit ? 1 : (s.destroyer>=3 || !s.yard ? 3 : 2);
    const bool clearIsland=wealth && w.frame>=14200 && !w.underAttack &&
        s.marine==0 && s.carrier==0 && (w.enemyBaseKnown || s.destroyer>=2) && s.enemyFleet<=3 &&
        (!w.enemyBaseKnown || w.threat(w.enemyBase,10)<6.0f);
    const int marineReserve=clearIsland ? 0 : s.raidCoast ? 620 : shoreInfantry ? 650 : saveMarine ? 1750 : s.oil ? 450 : 950;
    if ((navy || s.islandEnemy || (wealth && s.yard)) && s.radar && s.marine<marineCap &&
        (s.raidCoast || s.destroyer>=2 || !w.enemies.empty() || !s.yard || wealth) &&
        p.build(s.lab && s.marine>0 ? "TANY" : "GHOST",790,marineReserve)) return;

    const int ggiTarget=std::clamp((s.enemyArmor+1)/2 + (s.groundAirTargets>0?2:0)+
        (w.mode==Mode::Meat?3:wealth?1:navy?1:2) +
        (landOpening && w.frame>5900 && s.enemyArmor>=2 ? 1 : 0),1,13);
    int reserve=wealth ? (s.oil<2 ? 1400 : 900) : navy ? 1450 : 870;
    if (landOpening && s.refinery>=2 && !s.factory && !w.underAttack && w.frame<8400) reserve+=790;
    if (firstCannon && s.cannon==0 && !p.buying("GTGCAN")) reserve+=1300;
    if ((w.landThreat>s.army && w.landThreat>2.0f) || (s.enemyInfantry>=9 && w.landThreat>=1.95f)) reserve=w.underAttack?150:550;
    if (w.airThreat>1.3f && s.ggi<4) reserve=300;
    if (s.ggi<ggiTarget && (!navy || w.landThreat>1.f || w.airThreat>0.f || s.ggi==0) &&
        (!wealth || s.tanks>=1 || w.underAttack) && p.build("GGI",768,reserve,w.underAttack)) return;
    if (s.enemyArmor>=2 && s.ggi<4 && s.cannon>0 && !wealth && !navy && p.build("GGI",808,220)) return;
    if (s.gi<std::min(6,1+s.enemyInfantry/2) && escort<18 && !navy && p.build("E1",734,reserve+200)) return;
    if (!navy && s.radar && s.marine<1 && s.islandEnemy) p.build(s.lab?"TANY":"GHOST",782,850);
}

void chooseVehicles(const World& w,Plan& p,const Inventory& s,bool firstCannon) {
    if (!s.factory || p.busy("vehicle")) return;
    const bool wealth=w.mode==Mode::Wealth, navy=w.mode==Mode::Naval, meat=w.mode==Mode::Meat;
    const bool urgent=(w.landThreat>s.army*.99f && w.landThreat>2.0f) || (s.enemyInfantry>=10 && w.landThreat>=2.7f);
    const int ground=s.tanks+s.prism+s.mirage+s.robot;
    if (!wealth && s.refinery && s.miner==0 && p.build("CMIN",895,0,true)) return;
    const int desiredMiners=std::clamp(s.refinery*2+(w.map.gems.size()>22),2,7);
    if (!wealth && s.refinery && enoughOre(w,s) && s.miner<desiredMiners && !urgent &&
        (ground>=2 || (navy && s.destroyer>=2)) && (s.miner<s.refinery+1 || p.available()>4200) &&
        p.build("CMIN",792,s.miner<2?650:1400)) return;

    int reserve=wealth ? (s.oil>=2 ? 550 : 1150) : 0;
    if (wealth && (w.frame>9700 || urgent)) reserve=0;
    if (firstCannon && s.cannon==0 && !p.buying("GTGCAN") && s.tanks>0 && !urgent) reserve=2150;
    if (!wealth && !navy && !w.underAttack && !urgent && ground>=4 && s.miner>=2) {
        if (s.refinery<3 && s.miner<4 && enoughOre(w,s)) reserve=std::max(reserve,1250);
        if (!meat && s.radar && !s.lab && !p.buying("GATECH")) reserve=std::max(reserve,1375);
    }
    if ((s.groundAirTargets>=1 || (s.korean && w.frame>=4000)) && s.ifv+s.sam*2<2+s.groundAirTargets/3 &&
        p.build("FV",813,navy?750:reserve,w.airThreat>1.0f)) return;
    if (navy || (wealth && s.islandEnemy && s.tanks>=2)) {
        int robotCap=s.lab?8:4;
        int robotReserve=s.lab?950:!s.yard&&w.frame>5700?1250:620;
        if (navy && s.yard && w.frame>=6600 && (s.enemyFleet>=3 || s.subs>=2)) {
            robotCap=s.missiles>=2?2:4;
            robotReserve=s.carrier>=2?1050:1650;
        }
        if (navy && w.has("GAROBO") && w.power>=0 && s.robot<robotCap &&
            (w.navalThreat<2.6f || s.destroyer>=2) && p.build("ROBO",802,robotReserve)) return;
        if (w.landThreat>s.army+.6f && s.ifv<2 && s.destroyer>=2) p.build("FV",765,1000,urgent);
        return;
    }
    if (!meat && w.has("GAROBO") && (s.enemyPsy>0 || s.islandEnemy) && s.robot<8 && w.power>=0 &&
        p.build("ROBO",798,reserve,urgent)) return;
    if (!meat && s.lab && (ground>=3 || w.frame>11500)) {
        const bool yuri=w.enemyCountry=="YuriCountry" || s.enemyPsy>0;
        if (yuri && w.has("GAROBO") && s.robot<std::min(12,3+s.enemyPsy*2) && p.build("ROBO",793,reserve,urgent)) return;
        if (s.prism<std::min(8,1+ground/3+s.enemyCannon/2+s.enemyPsy/2) &&
            (!urgent || s.prism<1) && p.build("SREF",802,reserve)) return;
        if (s.mirage<s.tanks/2 && (s.enemyArmor>1 || s.mirage<2) && p.build("MGTK",786,reserve,urgent)) return;
    }
    p.build("MTNK",urgent?844:773,reserve,urgent);
}

void chooseFleet(const World& w,Plan& p,const Inventory& s,bool navalPlan) {
    if (!s.yard || p.busy("naval") || !navalPlan) return;
    const int reserve=w.mode==Mode::Wealth && s.oil<2 && w.frame<9800 ? 650 : 0;
    if (w.mode==Mode::Naval && s.radar) {
        const int aas=s.groundAirTargets>=2?1:0;
        const int screen=std::min(4,(s.missiles+1)/2+aas);
        if (s.aegis<screen && (s.destroyer>=2 || (s.missiles>=1 && w.frame>=6300)) &&
            p.build("AEGIS",874,85,w.navalThreat>=1.4f)) return;
        if (s.lab && s.subs>=1 && s.dolphin<std::min(9,2*s.subs+1) &&
            w.navalThreat>=1.15f && p.build("DLPH",864,80)) return;
    }
    if (w.mode==Mode::Naval && s.lab && s.carrier==0 && w.offer("CARRIER") && w.navalThreat<2.65f) {
        p.build("CARRIER",876,0);
        return;
    }
    const bool siegeBank=w.mode==Mode::Naval && s.factory && s.radar && s.miner>=2 &&
        w.frame>6900 && w.navalThreat<1.45f && s.subs<=s.destroyer+1 && s.carrier==0;
    if (siegeBank && s.lab && s.destroyer+s.robot>=2 && p.build("CARRIER",856,150)) return;
    if (siegeBank && s.destroyer+s.robot>=2 && (!s.lab || p.available()<w.price("CARRIER")+200)) return;
    if (s.destroyer<2 && p.build("DEST",854,reserve,w.navalThreat>=1.1f)) return;
    if ((w.mode==Mode::Wealth || w.mode==Mode::Naval) && s.ferry==0 &&
        (s.remoteOil>=2 || (s.remoteOil && p.available()>=2350)) &&
        w.navalThreat<2.1f && p.build("LCRF",824,750)) return;
    if (s.lab && s.subs>=2 && s.dolphin<std::min(7,s.subs+1) && p.build("DLPH",821,reserve)) return;
    if (s.aegis<std::min(4,s.missiles+(s.groundAirTargets>=2)+(s.korean && w.frame>5000)) &&
        p.build("AEGIS",807,reserve)) return;
    if (w.mode==Mode::Naval && s.destroyer>=3 && s.carrier==0 &&
        w.navalThreat<s.destroyer*.72f && s.subs<s.destroyer+1 &&
        ((!s.lab && w.frame>5100) || (s.lab && p.available()<w.price("CARRIER")+150))) return;
    if (s.lab && s.destroyer>=2 && s.carrier<std::min(6,1+s.destroyer/4) &&
        (w.navalThreat<s.destroyer*1.7f || s.carrier==0) && p.build("CARRIER",823,reserve)) return;
    if (w.mode==Mode::Naval && s.lab && s.carrier==1 && w.frame>16500 && w.navalThreat<1.5f &&
        p.build("CARRIER",819,285)) return;
    // A cleared coast doesn't need a continuous destroyer queue. In the
    // finite-budget island mode it postpones scouts and inland finishers.
    if (w.mode==Mode::Wealth && w.frame>=12200 && s.destroyer>=3 && s.enemyFleet<=1 &&
        s.subs==0 && w.navalThreat<1.2f) return;
    if (w.mode==Mode::Wealth && s.oil<=1 && s.destroyer>=2 && w.navalThreat<1.4f &&
        (w.frame<6500 || (s.destroyer>=3 && (!w.enemyBaseKnown || s.marine==0)) || (s.remoteOil && p.available()<2100))) return;
    if (s.destroyer<5 || !s.lab || s.destroyer<s.carrier*3+3 || s.subs>0 || p.available()>=4600) {
        if (p.build("DEST",779,reserve,w.navalThreat>s.destroyer*1.25f)) return;
    }
    if (s.lab && s.dolphin<3 && s.destroyer>=4) p.build("DLPH",752,reserve+450);
}

} // namespace

void economy(const World& w, Orders& o) {
    if (landOpening(w,o)) return;
    if (wealthOpening(w,o)) return;
    Inventory s(w);
    Plan p(w,o);
    const bool navalPlan=w.mode==Mode::Naval || s.islandEnemy || (s.yard>0 && w.mode!=Mode::Meat);
    const bool firstCannon=(w.mode==Mode::Meat && (!s.korean || s.enemyArmor>=2) &&
        (s.cannon>0 || w.frame<11700 || w.landThreat>1.0f)) ||
        (w.mode==Mode::Battle && s.enemyArmor>=3 && (w.landThreat>=1.55f || w.enemyBaseKnown));
    if (w.frame>=64 && w.credits>=250) {
        for (const auto& a : w.actions)
            if (a.kind=="resume" && w.credits>=w.price(a.type)/2) o.candidate(a,891);
    }
    chooseDefense(w,p,s,firstCannon);
    chooseStructures(w,p,s,navalPlan,firstCannon);
    const bool bankGroundCore=(w.mode==Mode::Battle || w.mode==Mode::Meat) && s.barracks && s.refinery && s.miner>=1 &&
        w.frame>5450 && !s.factory && !p.buying("GAWEAP") && !p.buying("GAREFN") &&
        w.landThreat<1.4f && w.airThreat<1.f && (s.gi+s.ggi>=7 || s.cannon || (s.gi>=4 && s.pill>=2));
    const bool bankLab=w.mode==Mode::Naval && s.yard && s.factory && !s.lab && !p.buying("GATECH") &&
        w.frame>6500 && (s.destroyer>=2 || s.robot>=3) && s.miner>=1 && w.navalThreat<1.7f &&
        w.landThreat<2.f && w.airThreat<1.35f && s.intruders<=1 && s.enemyFleet<=2;
    if (!bankLab) chooseFleet(w,p,s,navalPlan);
    const bool bankCarrier=w.mode==Mode::Naval && s.yard && s.lab && s.carrier==0 && w.offer("CARRIER") && !p.buying("CARRIER") &&
        w.navalThreat<2.65f && w.landThreat<2.5f && w.airThreat<1.4f && s.intruders<=1;
    if (!bankCarrier && !bankLab) chooseVehicles(w,p,s,firstCannon);
    const bool airSweep=w.mode==Mode::Wealth && w.frame>17700 && !w.underAttack && s.enemyFleet<=2 && s.aaThreat==0;
    if (w.mode==Mode::Wealth && s.radar && s.islandEnemy && w.enemyBaseKnown && s.aaThreat<2 &&
        s.jet<3 && (s.oil>=2 || (w.frame>8200 && (s.remoteOil==0 || s.oil>=1 || s.marine==0 || airSweep))) &&
        (s.marine>=1 || s.destroyer>=1)) p.build("ORCA",807,s.oil>=2?520:w.frame>12500?0:420);
    if (!bankCarrier && !bankLab && !bankGroundCore) chooseInfantry(w,p,s,firstCannon);
    if (w.mode==Mode::Battle && s.radar && s.aaThreat<2 && s.enemyCannon>=1 &&
        s.jet<3 && s.army>=5.0f) p.build("ORCA",749,1950);
}

} // namespace citadel
