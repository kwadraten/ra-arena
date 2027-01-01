#pragma once

// Engine-independent timing/decision model. Every duration is a simulation
// frame, so pausing/changing game speed cannot change a decision.
#include <algorithm>
#include <cmath>
#include <deque>
#include <limits>
#include <vector>

namespace nxsell {

constexpr double Never = std::numeric_limits<double>::infinity();
constexpr int UnknownCycleFrames = 30; // only when no positive ROF is available

struct Observation {
    bool ready = false;
    int span = 0, cycle = UnknownCycleFrames, hits = 0;
    double netRate = 0, healRate = 0, grossRate = 0;
};

struct Shot {
    double after = 0;
    double damage = 0;
    int repeat = 0; // 0 = an already airborne projectile, otherwise ROF
};

struct History {
    struct Sample { int frame, hp; };
    std::deque<Sample> samples;
    int firstHit = -1, lastHit = -1, hits = 0;
    int firstHitHP = 0;
    int healed = 0;
    int retainedFrames = 450;

    void reset(int frame, int hp) {
        const int keep = retainedFrames;
        *this = History{};
        retainedFrames = keep;
        samples.push_back({frame, hp});
    }
    void observe(int frame, int hp) {
        if (samples.empty() || frame < samples.back().frame) { reset(frame, hp); return; }
        if (frame == samples.back().frame) return;
        int delta = hp - samples.back().hp;
        if (delta < 0) {
            if (firstHit < 0) { firstHit = frame; firstHitHP = hp; }
            lastHit = frame;
        }
        samples.push_back({frame, hp});
        while (samples.size() > 1 && frame - samples.front().frame > retainedFrames) samples.pop_front();
        // Recompute within the rolling window. Positive changes are repair or
        // other healing; the net slope below already includes them exactly once.
        hits = 0; healed = 0;
        int first = -1;
        for (std::size_t i = 1; i < samples.size(); ++i) {
            int change = samples[i].hp - samples[i - 1].hp;
            if (change < 0) {
                ++hits;
                if (first < 0) { first = samples[i].frame; firstHitHP = samples[i].hp; }
            } else if (first >= 0) healed += change;
        }
        firstHit = first;
    }
    Observation estimate(int frame, int hp, int referenceCycle = UnknownCycleFrames) const {
        Observation result;
        result.cycle = std::max(1, referenceCycle);
        result.hits = hits;
        result.span = firstHit >= 0 ? std::max(0, frame - firstHit) : 0;
        // Several shells from ONE salvo may land on different frames. Until
        // two reload cycles have elapsed, their slope cannot establish a
        // sustained rate or discredit the independently known weapon schedule.
        if (hits < 2 || firstHit < 0 || result.span / result.cycle < 2
            || lastHit - firstHit < result.cycle || samples.empty()) return result;
        const int wholeCycles = result.span / result.cycle;
        const int anchorFrame = frame - wholeCycles * result.cycle;
        std::size_t anchor = 0;
        for (std::size_t i = 0; i < samples.size() && samples[i].frame <= anchorFrame; ++i) anchor = i;
        if (samples[anchor].frame > anchorFrame || samples[anchor].frame < firstHit) return result;
        result.span = frame - samples[anchor].frame;
        if (result.span < 2 * result.cycle) return result;
        int gain = 0, loss = 0;
        for (std::size_t i = anchor + 1; i < samples.size(); ++i) {
            int change = samples[i].hp - samples[i - 1].hp;
            if (change > 0) gain += change;
            else loss -= change;
        }
        result.netRate = std::max(0.0, double(samples[anchor].hp - hp) / result.span);
        result.healRate = double(gain) / result.span;
        result.grossRate = double(loss) / result.span;
        result.ready = true;
        return result;
    }
    double netRate(int frame, int hp, int referenceCycle = UnknownCycleFrames) const {
        return estimate(frame, hp, referenceCycle).netRate;
    }
    double healRate(int frame, int referenceCycle = UnknownCycleFrames) const {
        return samples.empty() ? 0.0 : estimate(frame, samples.back().hp, referenceCycle).healRate;
    }
};

struct Input {
    int hp = 0, maxHP = 0, sellFrames = 0;
    int attackers = 0, damageSamples = 0;
    bool hasRecentDamage = false;
    bool allShotsKnown = false;
    bool observedRateReady = false;
    int observationSpan = 0, referenceCycle = UnknownCycleFrames;
    double netDamagePerFrame = 0;
    double healingPerFrame = 0;
    std::vector<Shot> shots;
    std::vector<Shot> spawnedShots; // Current sortie after shared AA interception.
};

inline void applyObservedHistory(Input& in, const History& history, int frame, int referenceCycle,
                                 double scheduledRate, bool healingActive = true) {
    const Observation observed = history.estimate(frame, in.hp, referenceCycle);
    in.damageSamples = observed.hits;
    in.observedRateReady = observed.ready;
    in.observationSpan = observed.span;
    in.referenceCycle = observed.cycle;
    in.netDamagePerFrame = healingActive ? observed.netRate : observed.grossRate;
    in.healingPerFrame = healingActive ? observed.healRate : 0;
    // A mature whole-cycle rate can reveal splash or extension damage missing
    // from the weapon model. A first volley's short spike never can.
    if (in.allShotsKnown && observed.ready && in.attackers > 0
        && in.netDamagePerFrame > scheduledRate * 1.5) in.allShotsKnown = false;
}

struct Decision {
    bool sell = false;
    bool late = false; // best effort; completion is not guaranteed
    double deathFrames = Never;
    double sellingDeathFrames = Never; // selling stops the repair wrench
    int safetyFrames = 0;
    const char* model = "insufficient-evidence";
};

inline double simulate(int hp, int maxHP, double healing, std::vector<Shot> shots, int horizon) {
    double remaining = hp;
    double time = 0;
    for (int step = 0; step < 32768; ++step) {
        double next = Never;
        for (const Shot& shot : shots) if (shot.damage > 0) next = std::min(next, shot.after);
        if (!std::isfinite(next) || next > horizon) return Never;
        next = std::max(time, next);
        remaining = std::min(double(maxHP), remaining + std::max(0.0, healing) * (next - time));
        for (Shot& shot : shots) {
            if (shot.damage <= 0 || shot.after > next + 0.0001) continue;
            remaining -= shot.damage;
            if (shot.repeat > 0) shot.after += shot.repeat;
            else shot.damage = 0;
        }
        if (remaining <= 0) return next;
        time = next;
    }
    return Never;
}

inline Decision predict(const Input& in) {
    Decision result;
    if(in.hp>0 && in.maxHP>0 && in.sellFrames>0 && !in.spawnedShots.empty()) {
        // A committed, un-interceptable lethal sortie is evidence even at full
        // health. Sell immediately, before the first impact destroys that proof
        // (or the building); never manufacture repeated future sorties.
        result.deathFrames=simulate(in.hp,in.maxHP,in.healingPerFrame,in.spawnedShots,3600);
        result.sellingDeathFrames=simulate(in.hp,in.maxHP,0,in.spawnedShots,3600);
        if(std::isfinite(result.deathFrames)) {
            result.sell=true; result.late=result.sellingDeathFrames<=in.sellFrames;
            result.model="spawned-salvo"; return result;
        }
    }
    result=Decision{};
    if (in.hp <= 0 || in.hp >= in.maxHP || in.sellFrames <= 0 || !in.hasRecentDamage) return result;
    // Enough time for timing quantisation and re-evaluation; this is a margin
    // around measured animation duration, never a hard-coded sell animation.
    // Covers animation/trajectory quantisation and ordinary damage-model error;
    // controller polling is now on the game's main loop, once per logic frame.
    result.safetyFrames = std::max(12, (in.sellFrames + 7) / 8);
    const int horizon = std::min(3600, std::max(600, in.sellFrames + result.safetyFrames + 120));
    if (in.allShotsKnown && !in.shots.empty()) {
        // A first real hit plus a known next shot is sufficient for a building
        // which will die to the second salvo. Do not wait for two damage ticks.
        result.deathFrames = simulate(in.hp, in.maxHP, in.healingPerFrame, in.shots, horizon);
        result.sellingDeathFrames = simulate(in.hp, in.maxHP, 0, in.shots, horizon);
        if (!std::isfinite(result.deathFrames) && in.attackers > 0) {
            // A bounded simulation missing a death is not proof of indefinite
            // survival. A small positive net loss may take thousands of frames
            // to kill while stopping repair would kill during this sale.
            double recurrentRate = 0;
            for (const Shot& shot : in.shots) if (shot.repeat > 0)
                recurrentRate += shot.damage / shot.repeat;
            if (recurrentRate > in.healingPerFrame)
                result.deathFrames = in.hp / (recurrentRate - in.healingPerFrame);
        }
        result.model = "weapon-schedule";
    } else {
        if (in.attackers > 0 && in.observedRateReady && in.damageSamples >= 2 && in.netDamagePerFrame > 0) {
            // This is NET loss (repair included), so never subtract healing again.
            result.deathFrames = double(in.hp) / in.netDamagePerFrame;
            // Mission_Selling turns repair OFF before running its animation.
            // Restore observed healing only for that hypothetical selling window;
            // the ordinary current-state death estimate remains the net slope.
            result.sellingDeathFrames = double(in.hp) / (in.netDamagePerFrame + in.healingPerFrame);
            result.model = "observed-net-loss";
        }
        // Finite projectiles may still kill after every shooter has stopped or
        // died. Do not extrapolate their damage into an endless stream.
        std::vector<Shot> incoming;
        for (const Shot& shot : in.shots) if (shot.repeat == 0) incoming.push_back(shot);
        double airborne = simulate(in.hp, in.maxHP, in.healingPerFrame, incoming, horizon);
        double airborneSelling = simulate(in.hp, in.maxHP, 0, incoming, horizon);
        if (airborne < result.deathFrames) {
            result.deathFrames = airborne;
            result.sellingDeathFrames = airborneSelling;
            result.model = "airborne";
        }
    }
    // Do not sell a building that its ongoing repairs can sustain. Once it is
    // losing the fight, use the NO-repair survival window to time the sale.
    if (std::isfinite(result.deathFrames)
        && result.sellingDeathFrames <= in.sellFrames + result.safetyFrames) {
        result.sell = true;
        result.late = result.sellingDeathFrames <= in.sellFrames;
    }
    return result;
}

// Construction frame data comes from the live art definition. The engine runs
// Start..Start+Count-1, then the selling mission refunds/removes the building.
inline int animationFrames(int count, int rate, double buildupMinutes) {
    double ticks = (count > 0 && rate >= 0)
        ? double(std::max(0, count - 1)) * rate
        : std::max(0.0, buildupMinutes) * 900.0;
    if (!std::isfinite(ticks) || ticks > 36000) return 0; // unknown/corrupt animation
    return int(std::ceil(ticks)) + 5; // mission state 0 -> 1 -> 2 and final update
}

// Low ballistic arc to a stationary aim point. Ordinary RA2 cannon shells
// keep horizontal velocity while gravity changes Z. Unsupported/unreachable
// trajectories return Never, so callers can use observed loss instead.
inline double ballisticFlight(double horizontal, double height, double speed, double gravity) {
    if (horizontal <= 0 || speed <= 0 || gravity <= 0) return Never;
    double speed2 = speed * speed;
    double discriminant = speed2 * speed2 - gravity * (gravity * horizontal * horizontal + 2 * height * speed2);
    // Native speed is rounded to an integer near the minimum launch speed.
    // A slightly negative discriminant there still denotes the 45-degree arc.
    if (discriminant < -0.05 * speed2 * speed2) return Never;
    double tangent = (speed2 - std::sqrt(std::max(0.0, discriminant))) / (gravity * horizontal);
    return horizontal * std::sqrt(1 + tangent * tangent) / speed;
}

} // namespace nxsell
