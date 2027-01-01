#include "../sell_prediction.hpp"
#include <cassert>
#include <cmath>
#include <cstdio>

static nxsell::Input underAttack(int hp = 100) {
    nxsell::Input in;
    in.hp = hp; in.maxHP = 1000; in.sellFrames = 50;
    in.attackers = 1; in.damageSamples = 2; in.hasRecentDamage = true;
    in.observedRateReady = true; in.observationSpan = 130; in.referenceCycle = 65;
    return in;
}

int main() {
    using nxsell::predict;
    // Four tanks' first salvo reaches the building on adjacent frames. Two
    // impacts are NOT two firing cycles: a one-frame slope must not replace
    // the correct weapon schedule with a fictitious 58 HP/frame stream.
    {
        nxsell::History salvo;
        salvo.observe(0, 1000); salvo.observe(10, 942); salvo.observe(11, 884);
        auto firstVolley = underAttack(884);
        firstVolley.attackers = 4;
        firstVolley.allShotsKnown = true;
        firstVolley.shots = {{1,58,0},{2,58,0},{60,58,65},{61,58,65},{62,58,65},{63,58,65}};
        const double modeledRate = 4.0 * 58.0 / 65.0;
        nxsell::applyObservedHistory(firstVolley, salvo, 11, 65, modeledRate);
        assert(firstVolley.allShotsKnown && !firstVolley.observedRateReady);
        assert(firstVolley.netDamagePerFrame == 0 && firstVolley.observationSpan == 1);
        assert(!predict(firstVolley).sell);
        firstVolley.allShotsKnown = false; // e.g. one gun is briefly rotating
        assert(!predict(firstVolley).sell);

        // A single in-flight lethal shell remains actionable without a mature
        // regression. That finite threat is not an extrapolated firing rate.
        firstVolley.shots = {{5, 1000, 0}};
        assert(predict(firstVolley).sell);
    }
    {
        // Check every frame of three staggered salvos, including the tail of
        // the initial salvo. Whole-cycle endpoints avoid counting that tail
        // PLUS the next full salvo as one cycle's sustained output.
        nxsell::History salvo;
        int hp = 1000;
        for (int frame = 0; frame <= 143; ++frame) {
            if (frame >= 10 && (frame - 10) % 65 < 4) hp -= 58;
            salvo.observe(frame, hp);
            const auto observed = salvo.estimate(frame, hp, 65);
            if (frame < 140) assert(!observed.ready);
            else {
                assert(observed.ready);
                assert(std::abs(observed.netRate - 232.0 / 65.0) < 0.00001);
            }
        }
        assert(hp == 304);
        auto thirdVolley = underAttack(hp);
        thirdVolley.attackers = 4; thirdVolley.allShotsKnown = true;
        thirdVolley.shots = {{60,58,65},{61,58,65},{62,58,65},{63,58,65}};
        nxsell::applyObservedHistory(thirdVolley, salvo, 143, 65, 232.0 / 65.0);
        assert(thirdVolley.allShotsKnown && thirdVolley.observedRateReady);
        assert(!predict(thirdVolley).sell);
        thirdVolley.allShotsKnown = false;
        assert(!predict(thirdVolley).sell); // mature fallback is not the short spike

        salvo.reset(144, hp); // a different attacking group cannot inherit this rate
        nxsell::applyObservedHistory(thirdVolley, salvo, 144, 65, 232.0 / 65.0);
        assert(!thirdVolley.observedRateReady && !predict(thirdVolley).sell);
    }
    {
        // Genuine two-shot kill: maturity only gates the observed-rate path.
        // The known next shot must still prompt a sale after the first hit.
        nxsell::History twoShot;
        twoShot.observe(0, 1000); twoShot.observe(10, 400);
        auto threatened = underAttack(400);
        threatened.allShotsKnown = true; threatened.shots = {{60, 600, 65}};
        nxsell::applyObservedHistory(threatened, twoShot, 10, 65, 600.0 / 65.0);
        assert(!threatened.observedRateReady);
        assert(predict(threatened).sell && !predict(threatened).late);
    }
    {
        // A slow weapon in a mixed group controls the observation maturity;
        // a short fast-gun interval must not validate its first salvo's slope.
        nxsell::History mixed;
        mixed.observe(0, 1000); mixed.observe(10, 950); mixed.observe(11, 900);
        mixed.observe(80, 850);
        assert(!mixed.estimate(80, 850, 90).ready);
    }
    {
        // Letting time pass after only one staggered salvo does not turn that
        // salvo into evidence of repeated fire, even if a stale Target remains.
        nxsell::History isolated;
        int hp = 1000;
        for (int frame = 0; frame <= 150; ++frame) {
            if (frame >= 10 && frame <= 13) hp -= 58;
            isolated.observe(frame, hp);
        }
        assert(!isolated.estimate(150, hp, 65).ready);
    }
    assert(nxsell::animationFrames(25, 2, 0.06) == 53);
    assert(nxsell::animationFrames(25, 0, 0.06) == 5);
    assert(nxsell::animationFrames(0, 0, 0.06) == 59);
    assert(nxsell::animationFrames(100000, 100000, 0.06) == 0);
    assert(std::abs(nxsell::ballisticFlight(1000, 0, 100, 10) - std::sqrt(200.0)) < 0.00001);
    assert(!std::isfinite(nxsell::ballisticFlight(1000, 0, 20, 10)));

    // Average DPS would say 20f, but the next real tank volley is 65f
    // away. Wait, then trigger while the 50f sell animation still fits.
    auto in = underAttack();
    in.allShotsKnown = true;
    in.shots = {{65, 300, 65}};
    in.netDamagePerFrame = 5;
    assert(!predict(in).sell);
    in.shots[0].after = 56;
    auto decision = predict(in);
    assert(decision.sell && !decision.late && decision.deathFrames == 56);

    // A two-shot kill must be caught after the first real hit; unknown
    // damage with only one hit must never use a made-up sustained DPS.
    in.damageSamples = 1;
    assert(predict(in).sell);
    in.allShotsKnown = false;
    assert(!predict(in).sell);

    // Once shooters stop, finite, nonlethal shells do not become an endless
    // incoming stream. A lethal projectile still matters if its firer died.
    in.attackers = 0; in.damageSamples = 2;
    in.shots = {{20, 90, 0}};
    assert(!predict(in).sell);
    in.shots[0].damage = 100;
    decision = predict(in);
    assert(decision.sell && decision.late && decision.deathFrames == 20);
    in.shots.clear();
    assert(!predict(in).sell);

    // No old estimate can sell a full-health building or a building with
    // no observed attack. A missed window gets an explicitly late best effort.
    in = underAttack(); in.netDamagePerFrame = 10;
    assert(predict(in).sell && predict(in).late);
    in.hp = in.maxHP;
    assert(!predict(in).sell);
    in.hp = 100; in.hasRecentDamage = false;
    assert(!predict(in).sell);

    // HP samples already include repair. Current-state TTK is 160f, yet
    // selling stops repair, leaving only 53.33f: this is the last safe window.
    in = underAttack(160); in.netDamagePerFrame = 1; in.healingPerFrame = 2;
    decision = predict(in);
    assert(decision.sell && !decision.late && decision.deathFrames == 160);
    assert(std::abs(decision.sellingDeathFrames - 160.0 / 3.0) < 0.00001);
    in.netDamagePerFrame = 0;
    assert(!predict(in).sell); // repair balances or exceeds damage

    // The same repair rule applies to scheduled damage, with no double count.
    in = underAttack(160); in.allShotsKnown = true; in.healingPerFrame = 2;
    in.shots = {{1, 30, 10}};
    decision = predict(in);
    assert(decision.sell && !decision.late && decision.sellingDeathFrames == 51);
    in.healingPerFrame = 3;
    assert(!predict(in).sell);
    in = underAttack(); in.allShotsKnown = true; in.healingPerFrame = 1.99;
    in.shots = {{1, 2, 1}};
    decision = predict(in);
    assert(decision.sell && decision.deathFrames > 9000); // outside bounded simulation

    // Net slope uses complete inter-hit periods, excludes the unobserved
    // initial firing phase, and retains repair in the numerator exactly once.
    nxsell::History history;
    history.observe(0, 1000); history.observe(1, 900);
    assert(history.netRate(1, 900) == 0);
    history.observe(31, 930); history.observe(61, 830);
    assert(history.hits == 2);
    assert(std::abs(history.netRate(61, 830) - 70.0 / 60.0) < 0.00001);
    assert(std::abs(history.healRate(61) - 0.5) < 0.00001);
    history.reset(62, 830); // transfer, target change, or complete ceasefire
    assert(history.hits == 0 && history.netRate(62, 830) == 0);
    history.observe(700, 830);
    assert(history.hits == 0);
    history.observe(3, 1000); // new match/load with the frame counter rewound
    assert(history.hits == 0 && history.samples.front().frame == 3);

    std::puts("sell_prediction: timing, salvo, repair, ceasefire, evidence and history checks passed");
}
