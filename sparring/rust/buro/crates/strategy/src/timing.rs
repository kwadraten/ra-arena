//! Strategic timing window detection and urgency scoring.
//! Identifies investment vacuums, power spikes, positional misalignments,
//! economic crossover pressure, and outage/relocation/depletion windows.

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum WindowKind {
    InvestmentVacuum,
    PowerSpike,
    PositionalMisalignment,
    EconomicCrossover,
    PowerOrRelocation,
    ResourceDepletion,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimingWindow {
    pub kind: WindowKind,
    pub closes_at_frame: u32,
    pub latest_departure_frame: u32,
    pub wait_cost_per_900: i64,
    pub urgency_bps: u32,
    pub gate_discount_bps: u32,
}

/// Both terms refer to the same deployable column. The trip of future
/// reinforcements belongs to the longer economic windows below.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Strike {
    pub approach_frames: u32,
    pub effect_frames: u32,
}

impl Strike {
    /// The defending force arrives at now + ttl. Pay for movement once
    /// and retain at least the existing engagement allowance on site.
    fn deadlines(self, now: u32, ttl: u32) -> Option<(u32, u32)> {
        const EXCHANGE: u32 = 160;
        let slack = ttl
            .checked_sub(self.approach_frames)?
            .checked_sub(self.effect_frames.max(EXCHANGE))?;
        Some((now.checked_add(ttl)?, now.checked_add(slack)?))
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct TimingInput {
    pub frame: u32,
    pub travel_frames: u32,
    pub strike: Option<Strike>,
    pub own_field: i64,
    pub own_income900: i64,
    pub own_capacity900: i64,
    pub own_tech_spike_value: i64,
    pub own_ore_remaining_frames: u32,
    pub enemy_field: i64,
    pub enemy_hidden: i64,
    pub enemy_income900: i64,
    pub enemy_capacity900: i64,
    pub enemy_tech_invested: i64,
    pub enemy_workers: usize,
    pub enemy_return_frames: u32,
    pub enemy_power_outage: bool,
    pub enemy_relocating: bool,
    pub enemy_has_counter_tech: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TimingReport {
    pub windows: Vec<TimingWindow>,
    pub net_growth_delta_900: i64,
    pub urgency_bps: u32,
    pub gate_discount_bps: u32,
    pub wait_cost_per_900: i64,
    pub earliest_close_frame: Option<u32>,
}

pub fn analyze(input: &TimingInput) -> TimingReport {
    let mut windows = Vec::new();
    let travel = input.travel_frames.min(3_600);

    // 1. Investment vacuum: enemy spent heavily on tech/workers while field army is still thin.
    if input.enemy_tech_invested >= 1_500
        && input.own_field >= (input.enemy_field + input.enemy_hidden) * 85 / 100
    {
        let pay_back_frames = 1_500_u32;
        let closes = input.frame.saturating_add(pay_back_frames);
        let latest = closes.saturating_sub(travel);
        let urgency = if input.frame >= latest { 8_200 } else { 6_400 };
        windows.push(TimingWindow {
            kind: WindowKind::InvestmentVacuum,
            closes_at_frame: closes,
            latest_departure_frame: latest,
            wait_cost_per_900: (input.enemy_tech_invested / 2).clamp(300, 4_000),
            urgency_bps: urgency,
            gate_discount_bps: 1_800,
        });
    }

    // 2. Tech / unit power spike: we have high-leverage units before enemy has counter tech.
    if input.own_tech_spike_value >= 1_200 && !input.enemy_has_counter_tech {
        let closes = input.frame.saturating_add(1_800);
        let latest = closes.saturating_sub(travel);
        windows.push(TimingWindow {
            kind: WindowKind::PowerSpike,
            closes_at_frame: closes,
            latest_departure_frame: latest,
            wait_cost_per_900: (input.own_tech_spike_value / 2).clamp(400, 4_500),
            urgency_bps: 7_200,
            gate_discount_bps: 1_500,
        });
    }

    // 3. Positional misalignment: enemy main force needs longer to return than we need to strike.
    if input.own_field >= 1_800
        && let Some((closes, latest)) = input
            .strike
            .and_then(|s| s.deadlines(input.frame, input.enemy_return_frames))
    {
        windows.push(TimingWindow {
            kind: WindowKind::PositionalMisalignment,
            closes_at_frame: closes,
            latest_departure_frame: latest,
            wait_cost_per_900: (input.enemy_field / 3).clamp(350, 5_000),
            urgency_bps: 7_800,
            gate_discount_bps: 2_200,
        });
    }

    // 4. Economic / effective power growth crossover: negative delta means waiting loses the game.
    let own_growth = input.own_income900.min(input.own_capacity900.max(600));
    let enemy_growth = input.enemy_income900.min(input.enemy_capacity900.max(600));
    let net_growth_delta_900 = own_growth - enemy_growth;
    if net_growth_delta_900 < -250 {
        let deficit = (-net_growth_delta_900).clamp(250, 8_000);
        let urgency = ((deficit * 10_000 / 2_500).clamp(4_500, 9_500)) as u32;
        let closes = input.frame.saturating_add(2_400);
        windows.push(TimingWindow {
            kind: WindowKind::EconomicCrossover,
            closes_at_frame: closes,
            latest_departure_frame: closes.saturating_sub(travel),
            wait_cost_per_900: deficit,
            urgency_bps: urgency,
            gate_discount_bps: 2_000,
        });
    }

    // 5. Power outage / base relocation window.
    let disruption = if input.enemy_power_outage {
        480
    } else if input.enemy_relocating {
        720
    } else {
        0
    };
    if let Some((closes, latest)) = input
        .strike
        .and_then(|s| s.deadlines(input.frame, disruption))
    {
        windows.push(TimingWindow {
            kind: WindowKind::PowerOrRelocation,
            closes_at_frame: closes,
            latest_departure_frame: latest,
            wait_cost_per_900: 1_800,
            urgency_bps: 8_800,
            gate_discount_bps: 2_500,
        });
    }

    // 6. Own resource depletion window: home ore running dry soon forces expansion or all-in.
    if input.own_ore_remaining_frames > 0 && input.own_ore_remaining_frames <= 2_400 {
        let closes = input.frame.saturating_add(input.own_ore_remaining_frames);
        windows.push(TimingWindow {
            kind: WindowKind::ResourceDepletion,
            closes_at_frame: closes,
            latest_departure_frame: closes.saturating_sub(travel),
            wait_cost_per_900: (input.own_income900 / 2).clamp(300, 3_500),
            urgency_bps: 6_800,
            gate_discount_bps: 1_200,
        });
    }

    windows.sort_by_key(|a| std::cmp::Reverse(a.urgency_bps));

    let urgency_bps = windows.iter().map(|w| w.urgency_bps).max().unwrap_or(0);
    let gate_discount_bps = windows
        .iter()
        .map(|w| w.gate_discount_bps)
        .max()
        .unwrap_or(0);
    let wait_cost_per_900 = windows
        .iter()
        .map(|w| w.wait_cost_per_900)
        .max()
        .unwrap_or(0);

    TimingReport {
        earliest_close_frame: windows.iter().map(|w| w.closes_at_frame).min(),
        windows,
        net_growth_delta_900,
        urgency_bps,
        gate_discount_bps,
        wait_cost_per_900,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_investment_vacuum_and_computes_departure_deadline() {
        let r = analyze(&TimingInput {
            frame: 3000,
            travel_frames: 400,
            own_field: 3600,
            enemy_field: 1500,
            enemy_hidden: 1000,
            enemy_tech_invested: 3000,
            ..Default::default()
        });
        assert_eq!(r.windows[0].kind, WindowKind::InvestmentVacuum);
        assert_eq!(r.windows[0].closes_at_frame, 4500);
        assert_eq!(r.windows[0].latest_departure_frame, 4100);
        assert!(r.gate_discount_bps > 0);
    }

    #[test]
    fn negative_economic_crossover_raises_high_urgency_and_wait_cost() {
        let r = analyze(&TimingInput {
            frame: 5000,
            travel_frames: 500,
            own_income900: 1200,
            own_capacity900: 1800,
            enemy_income900: 2600,
            enemy_capacity900: 2400,
            ..Default::default()
        });
        assert!(r.net_growth_delta_900 < 0);
        assert!(
            r.windows
                .iter()
                .any(|w| w.kind == WindowKind::EconomicCrossover)
        );
        assert!(r.urgency_bps >= 4500);
        assert!(r.wait_cost_per_900 >= 1000);
    }

    #[test]
    fn outage_and_positional_misalignment_produce_urgent_windows() {
        let r = analyze(&TimingInput {
            frame: 6000,
            travel_frames: 300,
            own_field: 4000,
            enemy_field: 4000,
            enemy_return_frames: 900,
            enemy_power_outage: true,
            strike: Some(Strike {
                approach_frames: 300,
                effect_frames: 100,
            }),
            ..Default::default()
        });
        assert!(r.windows.len() >= 2);
        assert_eq!(r.windows[0].kind, WindowKind::PowerOrRelocation);
        assert!(r.gate_discount_bps >= 2200);
    }

    #[test]
    fn return_is_an_absolute_deadline_and_the_column_pays_for_one_approach() {
        let window = |now, travel, response| {
            analyze(&TimingInput {
                frame: now,
                travel_frames: 900,
                own_field: 4000,
                strike: Some(Strike {
                    approach_frames: travel,
                    effect_frames: 120,
                }),
                enemy_return_frames: response,
                ..Default::default()
            })
            .windows
            .into_iter()
            .find(|w| w.kind == WindowKind::PositionalMisalignment)
        };
        // Contact after 600 frames, 160 frames for a useful exchange. At
        // 800 there are 40 frames to spare, not an overdue departure.
        let w = window(1200, 600, 800).unwrap();
        assert_eq!(w.closes_at_frame, 2000);
        assert_eq!(w.latest_departure_frame, 1240);
        assert_eq!(window(1216, 600, 784).unwrap().latest_departure_frame, 1240);
        assert!(window(1248, 600, 752).is_none());
        assert_eq!(window(1264, 200, 704).unwrap().latest_departure_frame, 1608);
    }

    #[test]
    fn an_expired_outage_or_move_cannot_waive_the_muster() {
        for (power, ttl) in [(true, 480), (false, 720)] {
            let window = |travel_frames| {
                analyze(&TimingInput {
                    frame: 700,
                    travel_frames: 1200,
                    enemy_power_outage: power,
                    strike: Some(Strike {
                        approach_frames: travel_frames,
                        effect_frames: 150,
                    }),
                    enemy_relocating: !power,
                    ..Default::default()
                })
            };
            let feasible = window(ttl - 161);
            assert_eq!(feasible.windows[0].latest_departure_frame, 701, "{power}");
            assert_eq!(feasible.earliest_close_frame, Some(700 + ttl));
            for delay in [ttl - 159, ttl, ttl + 1] {
                let missed = window(delay);
                assert!(missed.windows.is_empty(), "{power} {delay}");
                assert_eq!(missed.gate_discount_bps, 0);
            }
        }
    }

    #[test]
    fn deployment_and_siege_must_both_fit_before_reinforcement() {
        let field = |frame, strike| {
            analyze(&TimingInput {
                frame,
                strike,
                own_field: 3000,
                travel_frames: 10,
                enemy_return_frames: 600,
                ..Default::default()
            })
        };
        let heavy = |effect_frames| {
            Some(Strike {
                approach_frames: 200,
                effect_frames,
            })
        };
        assert_eq!(field(0, heavy(400)).windows[0].latest_departure_frame, 0);
        assert_eq!(field(96, heavy(350)).windows[0].latest_departure_frame, 146);
        for (name, frame, force) in [
            ("unfunded", 0, None),
            ("late", 0, heavy(401)),
            ("too costly", 0, heavy(u32::MAX)),
            ("clock wrap", u32::MAX - 5, heavy(200)),
        ] {
            assert!(field(frame, force).windows.is_empty(), "{name}");
        }
    }
}
