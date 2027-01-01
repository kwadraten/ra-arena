//! Resolve workbook files by lobby slot. Never use the in-game AI level:
//! the engine is normalized to Normal after the DLL has captured the lobby.
use super::*;
use crate::config::policy_books;
use reload::Listener;

#[derive(Clone, Copy)]
pub(super) struct Active<'a> {
    pub cfg: &'a Config,
    pub listener: &'a Listener,
    pub nations: &'a profiles::Countries,
}

#[derive(Default)]
struct Set {
    cfg: Config,
    listener: Listener,
}

#[derive(Default)]
pub(super) struct Difficulties {
    owners: HashMap<u32, usize>,
    sets: [Option<Set>; 3],
}

impl World {
    pub(super) fn books(&self, owner: u32) -> Active<'_> {
        let nations = &self.catalog.countries;
        match self.difficulties.owners.get(&owner).and_then(|&i| self.difficulties.sets[i].as_ref()) {
            Some(set) => Active { cfg: &set.cfg, listener: &set.listener, nations },
            None => Active { cfg: &self.cfg, listener: &self.listener, nations },
        }
    }
    pub(crate) fn bind_lobby(&mut self, game: &Path, state: &GameState) -> Vec<String> {
        let mut messages = Vec::new();
        for h in state.houses.iter().filter(|h| controlled(h) && !h.current_player) {
            let ptr = h.self_;
            if self.difficulties.owners.contains_key(&ptr) { continue }
            let Some(i) = policy_books::lobby_tier(&self.cfg.spawn, h.array_index) else { continue };
            self.difficulties.owners.insert(ptr, i);
            let tier = policy_books::TIERS[i];
            let set = self.difficulties.sets[i].get_or_insert_with(Set::default);
            set.listener.tier = Some(tier);
            messages.push(format!("books h={} country={} level={tier}", h.array_index, h.faction));
        }
        if let Some(s) = self.refresh_levels(game, true) { messages.push(s); }
        messages
    }
    pub(super) fn refresh_levels(&mut self, game: &Path, tasks_due: bool) -> Option<String> {
        let mut reports = Vec::new();
        for set in self.difficulties.sets.iter_mut().flatten() {
            let l = &mut set.listener;
            let cfg = &mut set.cfg;
            l.model_rev = self.listener.model_rev;
            let old = l.revisions();
            let mode = l.resolve(game, "ModeSelect.xlsx");
            let dev = l.resolve(game, "DevMode.xlsx");
            let m = l.update_modes(&mode, cfg);
            let d = l.update_development(&dev, cfg);
            l.update_policy(game, cfg);
            l.poll_special(game, cfg, tasks_due);
            l.update_defense(game, cfg);
            l.update_units(game, cfg, &self.catalog.countries);
            if old != l.revisions() || m.is_some() || d.is_some() {
                reports.push(format!("{} {} {} {}", l.tier.unwrap(), l.sources(),
                    [m,d].into_iter().flatten().collect::<Vec<_>>().join(" "),l.status()));
            }
        }
        (!reports.is_empty()).then(|| reports.join(" | "))
    }
}
impl View<'_> {
    pub(super) fn psychic_control(&self) -> bool {
        self.w.psychic_country(&self.h.faction) || yes(get(self.task_settings(),"Settings","PsychicControl"))
    }
    pub(super) fn assign_mutants(&self) -> bool {
        self.h.faction=="YuriCountry" || yes(get(self.task_settings(),"Settings","AssignMutants"))
    }
}
