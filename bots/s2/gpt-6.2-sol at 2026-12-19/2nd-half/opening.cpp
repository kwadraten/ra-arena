#include "bot.hpp"

namespace citadel {
namespace {

bool soviet(Text t) {
    return t=="Arabs" || t=="Africans" || t=="Confederation" || t=="Russians";
}

struct Open {
    const World& w;
    Orders& o;
    std::array<Text,6> used{};
    int n=0, cash;

    Open(const World& view,Orders& orders) : w(view),o(orders),cash(w.credits) {
        for (const auto& p : w.production) if (p.state=="building" || p.state=="paused")
            cash-=w.price(p.type)*std::clamp(100-p.progress,0,100)/100;
        cash=std::max(0,cash);
    }

    bool build(Text type,int priority,int left=0) {
        const Action* a=w.offer(type);
        if (!a || n>=int(used.size()) || w.lane(a->category) ||
            std::find(used.begin(),used.begin()+n,a->category)!=used.begin()+n ||
            cash < w.price(type)+left) return false;
        if (!o.candidate(*a,priority,w.price(type))) return false;
        cash-=w.price(type);
        used[n++]=a->category;
        return true;
    }
};

struct Pressure {
    int foot=0, nearby=0, tanks=0, engineer=0, air=0, nearAircraft=0;
    bool knownRush=false;
    explicit Pressure(const World& w) {
        for (const auto& e : w.enemies) {
            const int ds=dist(e.p,w.home);
            if (isAir(e)) { ++air; nearAircraft+=(ds<24); continue; }
            if (isEngineer(e.type)) { engineer+=(ds<18); continue; }
            if (e.category=="infantry" && e.type!="SLAV" && ds<30) {
                foot+=1;
                nearby+=ds<15;
            }
            if (e.category=="vehicle" && isCombat(e) && e.type!="DRON" && ds<23) tanks+=1;
        }
        knownRush=foot>=5 || nearby>=3;
    }
};

} // namespace

bool closeGroundStart(const World& w) {
    if (w.mode==Mode::Meat) return true;
    if (w.mode!=Mode::Battle) return false;
    if (w.enemyCountry=="Arabs") return true;
    int nearFoot=0;
    for (const auto& e : w.enemies)
        nearFoot+=e.category=="infantry" && isCombat(e) && dist(w.home,e.p)<=24;
    return nearFoot>=7 && w.frame<6200;
}

bool landOpening(const World& w, Orders& o) {
    if (!closeGroundStart(w) || w.frame>=6900 || !w.has("GACNST")) return false;
    const bool egypt=w.mode==Mode::Meat;
    const bool airCounter=!egypt && soviet(w.enemyCountry);
    const bool korean=w.enemyCountry=="Alliance" || w.enemyCount("BEAG")>0;
    const Pressure enemy(w);
    const int power=w.count("GAPOWR"), barracks=w.count("GAPILE"), refinery=w.count("GAREFN");
    const int pill=w.count("GAPILL"), cannon=w.count("GTGCAN"), sam=w.count("NASAM");
    const int gi=w.count("E1"), ggi=w.count("GGI"), dogs=w.count("ADOG"), tank=w.count("MTNK");
    const bool radar=w.has("GAAIRC"), factory=w.has("GAWEAP");
    const bool stable=gi+pill*2>=enemy.foot/2+5 && enemy.tanks<ggi+2;
    const bool danger=enemy.nearby>=6 || enemy.tanks>=3 || enemy.engineer>=2;
    const bool armorPlan=egypt && !korean && (w.enemyCountry=="Russians" || enemy.tanks>=2) &&
        (!enemy.knownRush || enemy.tanks>=2) && enemy.nearby<=6;
    if (factory && refinery>=2 && w.frame>=5550 && !danger) return false;
    Open p(w,o);

    // Barracks gets in front of the refinery queue; the other two lanes
    // can train and construct an overlapping defense while the mine builds.
    if (!power) p.build("GAPOWR",940);
    else if (!barracks) p.build("GAPILE",932);
    else if (!refinery) p.build("GAREFN",930);
    else if (w.power<0) p.build("GAPOWR",925,0);
    else if (armorPlan && !radar && w.frame<5000 && p.cash>=2050) p.build("GAAIRC",877,670);
    else if (armorPlan && radar && power<2 && !cannon && w.power<100 && p.cash>=2250)
        p.build("GAPOWR",875,1150);
    else if (armorPlan && !factory && (cannon || w.queued("GTGCAN") || (enemy.tanks>=2 && w.frame>4000)) &&
             p.cash>=2270) p.build("GAWEAP",873,270);
    else if (!egypt && !radar && w.frame>=1800 && (!danger || (airCounter && enemy.tanks<3 && enemy.air==0)))
        p.build("GAAIRC",865,550);
    else if (egypt && barracks<2 && !korean && enemy.foot>=8 && enemy.tanks<4 && w.frame>=2100 &&
             w.frame<4350 && p.cash>=2590 && !factory) p.build("GAPILE",864,1200);
    else if (refinery<2 && ((stable && enemy.nearby<6) || !enemy.knownRush || w.frame>4650) &&
             (w.count("CMIN")<=1 || w.frame>3800)) p.build("GAREFN",859,egypt?550:450);
    else if (!factory && w.frame>=2400 && (enemy.tanks>=2 || stable || enemy.foot<6 || w.frame>=4770))
        p.build("GAWEAP",853,enemy.tanks?300:880);
    else if (!radar && w.frame>=2380 && !danger && (enemy.foot<=7 || stable))
        p.build("GAAIRC",821,1900);
    else if (power<2 && w.power<100 && radar && (cannon || enemy.tanks>=3 || (egypt && !korean && stable)))
        p.build("GAPOWR",838,800);

    const int pillGoal=armorPlan ? (enemy.nearby>=4 ? 2 : 1) : egypt ? (enemy.tanks>=4 ? 2 : enemy.nearby>=6 || enemy.foot>=12 ? 4 : 2)
                            : (enemy.nearby>=5 ? 3 : enemy.foot>=5 || airCounter ? 2 : 1);
    const bool aa=enemy.nearAircraft>=1 || (egypt && korean && w.frame>=2940);
    if (aa && sam==0 && w.power>=50 && w.frame>=2230 && (gi>=3 || enemy.nearAircraft>0))
        p.build("NASAM",892,450);
    if (armorPlan && radar && w.power>=90 && !cannon && pill>=1 && w.frame<6500) p.build("GTGCAN",886,320);
    if (pill<pillGoal && (pill==0 || gi>=2 || enemy.knownRush) && (w.frame<6250 || enemy.nearby>=4))
        p.build("GAPILL",889,pill==0 ? 150 : 490);
    if (radar && w.power>=100 && !cannon && enemy.tanks>=3 && (stable || enemy.foot<7))
        p.build("GTGCAN",867,520);

    // Convert a won defense into mining and vehicles. In the midfield the
    // enemy's second wave beat infantry-only bases that kept spending each
    // unload before reaching the heavy-production threshold.
    const bool bankCore=w.frame>4240 && refinery>0 && !factory && !w.queued("GAWEAP") &&
        (gi+ggi>=8 || cannon || (gi>=5 && pill>=2)) && enemy.nearby<=2 && enemy.tanks<=1 &&
        enemy.engineer==0 && w.landThreat<1.3f;
    if (bankCore && !w.queued("GAREFN")) return true;

    const bool scouts=gi>=3 && dogs==0 && w.frame>=1200 && w.frame<2600 && enemy.foot<6;
    if (enemy.engineer && dogs<1) p.build("ADOG",911);
    if (scouts) p.build("ADOG",875,850);
    if (factory && w.count("CMIN")==0 && refinery && !w.queued("CMIN")) p.build("CMIN",904);
    if (factory && (enemy.tanks>=2 || gi>=6 || w.frame>=5600) && (tank<7 || enemy.tanks>=tank))
        p.build("MTNK",841,gi>=5 ? 170 : 750);

    if (!egypt && radar && gi>=4 && enemy.air==0 && w.enemyCount("FLAKT")<2 && !w.enemyCount("HTK") && !w.enemyCount("NAFLAK") &&
        w.count("JUMPJET")<(enemy.foot>=9 && w.frame<5110 ? 4 : enemy.foot>=6 ? 3 : airCounter&&w.frame>2570 ? 2 : 1) &&
        p.build("JUMPJET",853,w.landThreat>=2.5f?315:510)) return true;
    if ((enemy.tanks>=2 || (aa && sam==0)) && ggi<std::min(9,enemy.tanks+2) &&
        (enemy.foot<4 || gi>=5) && p.build("GGI",847,enemy.tanks>=3?180:350)) return true;
    const int openingCount=armorPlan?5:egypt?10:airCounter?9:6;
    const int goal=std::max(openingCount,std::min(24,(enemy.foot*2+2)/3+3));
    int reserve = (refinery<2 && w.frame<4000)?620 : factory ? 460 : 850;
    if (danger || (enemy.nearby>=3 && gi<8)) reserve = 80;
    if (gi<goal && (w.frame<4100 || enemy.foot>=4 || gi<5 || p.cash>=1450) &&
        p.build("E1",863,reserve)) return true;
    if ((stable || enemy.foot<5) && w.frame>=3050 && ggi<(egypt?3:2)) p.build("GGI",814,950);
    return true;
}

} // namespace citadel
