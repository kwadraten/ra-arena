//! Borrow a free engineer and IFV for one casualty. A submitted command
//! never proves boarding, healing or release. All IDs below are local tracks.
use super::*;

pub(super) struct Visit {
    car: Actor,
    rider: Actor,
    role: String,
    patient: Actor,
    started: u32,
    board: Option<u32>,
    seated: bool,
    last_fix: Option<(u32, i32)>,
    improved: bool,
    releasing: Option<u32>,
    unload: Option<u32>,
}

fn near_priority_job(t: &Turn, p: Cell) -> bool {
    t.w.bases.iter().any(|b| {
        b.hp.is_some_and(|hp| hp <= 35)
            && matches!(t.book.kind(b.code), Kind::ConYard | Kind::Factory)
            && p.d(b.pos) <= 144
    }) || t
        .intel
        .targets
        .iter()
        .any(|s| !s.enemy && t.book.kind(s.object.code) == Kind::Oil && s.center().d(p) < 144)
}

impl Manager {
    fn borrow(&self, t: &Turn, tasks: &Activity) -> Option<Visit> {
        if t.w.limit == 0 || t.ids.units.len() > 512 || t.ids.units.values().any(|&o| medic(t, o)) {
            return None;
        }
        let free = |k: &Actor| {
            !tasks.occupied.contains(k)
                && !tasks.riders.contains_key(k)
                && !self.rides.contains_key(k)
                && !self.rides.values().any(|m| m.rider == *k)
                && !self.cool.contains_key(k)
                && !self.healing.contains_key(k)
        };
        let casualties = t
            .ids
            .units
            .iter()
            .filter_map(|(&id, &u)| {
                let hp = u.hp?;
                if hp == 0 || hp >= 100 || !vehicle(t.book, u) || !free(&id) {
                    return None;
                }
                let s = t.book.profile(u);
                let urgent = self.risk.contains_key(&id);
                if hp > 60 && !urgent && s.veteran == 0 || !away_from_fire(t, u.pos) {
                    return None;
                }
                let gain = crate::valuation::strength(s, 100 - hp)
                    + 350 * i32::from(s.veteran)
                    + if urgent { 1500 } else { 0 };
                Some((gain, id, u.pos))
            })
            .collect::<Vec<_>>();
        if casualties.is_empty() {
            return None;
        }
        let mut best = None;
        let mut score = i32::MIN;
        // Enumerate actual host offers, not the cross product of triples.
        for a in list(t.w.view, "actions")
            .iter()
            .filter(|a| a["kind"] == "board")
            .take(64)
        {
            let Some(car) = t.w.units.iter().copied().find(|o| {
                o.id == text(a, "target")
                    && crate::knowledge::contains_code(crate::knowledge::CodeSet::Ifv, o.code)
            }) else {
                continue;
            };
            let Some(rider) = t.w.units.iter().copied().find(|o| o.id == text(a, "unit")) else {
                continue;
            };
            let (cid, rid) = (t.ids.id(car), t.ids.id(rider));
            let rs = t.book.profile(rider);
            if !t.book.has_role(rider.code, UnitRole::Engineer)
                || !free(&cid)
                || !free(&rid)
                || car.hp.is_some_and(|hp| hp <= 35)
                || car.pos.d(rider.pos) > 196
                || t.w.loaded(car)
                || !away_from_fire(t, car.pos)
                || !away_from_fire(t, rider.pos)
                || near_priority_job(t, rider.pos)
                || !t.book.profile(car).may_board(&rs)
                || t.book
                    .get(
                        car.code,
                        car.category,
                        num(car.raw, "veterancy").unwrap_or(0),
                        Some(rider.code),
                    )
                    .primary
                    .effect
                    != Effect::Repair
            {
                continue;
            }
            for &(value, patient, p) in &casualties {
                let d = car.pos.d(p);
                if patient == cid
                    || patient == rid
                    || d > 225
                    || t.intel.knowledge.avoid(car.pos, p)
                {
                    continue;
                }
                let gain = value - d - car.pos.d(rider.pos);
                if gain > score && gain > 0 {
                    score = gain;
                    best = Some(Visit {
                        car: cid,
                        rider: rid,
                        role: rider.code.to_owned(),
                        patient,
                        started: t.w.frame,
                        board: None,
                        seated: false,
                        last_fix: None,
                        improved: false,
                        releasing: None,
                        unload: None,
                    });
                }
            }
        }
        best
    }

    pub(super) fn field_plan<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        tasks: &mut Activity,
        out: &mut Plan<'a>,
    ) {
        let mut m = if let Some(active) = self.field.take() {
            active
        } else {
            let Some(new) = self.borrow(t, tasks) else {
                return;
            };
            tasks.events.push("field_claim");
            tasks.opportunities += 1;
            new
        };
        if m.plan(t, tasks, out) {
            self.field = Some(m);
        } else {
            self.cool.insert(m.car, t.w.frame.saturating_add(160));
        }
    }
}

fn interrupted(tasks: &mut Activity) -> bool {
    tasks.interrupted += 1;
    tasks.events.push("field_interrupted");
    false
}

impl Visit {
    fn plan<'a>(&mut self, t: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) -> bool {
        let w = t.w;
        let now = w.frame;
        let age = now.saturating_sub(self.started);
        let Some(car) = t.ids.get(self.car) else {
            return interrupted(tasks);
        };
        if tasks.occupied.contains(&self.car) || tasks.riders.contains_key(&self.car) {
            return interrupted(tasks);
        }
        if !self.seated {
            if self.board.is_some_and(|f| now.saturating_sub(f) <= 224)
                && medic(t, car)
                && t.ids.get(self.rider).is_none()
            {
                self.seated = true;
                tasks.verified += 1;
                tasks.events.push("repair_mode_observed");
            } else {
                let Some(r) = t.ids.get(self.rider) else {
                    return interrupted(tasks);
                };
                if age >= 224
                    || tasks.occupied.contains(&self.rider)
                    || t.w.loaded(car)
                    || tasks.occupied.contains(&self.patient)
                    || near_priority_job(t, r.pos)
                    || !away_from_fire(t, car.pos)
                    || t.ids
                        .get(self.patient)
                        .is_none_or(|o| o.hp.is_none_or(|h| h >= 100))
                {
                    return interrupted(tasks);
                }
                if self.board.is_none_or(|f| now.saturating_sub(f) >= 96) {
                    let Some(a) = w
                        .actions(r)
                        .find(|a| a["kind"] == "board" && a["target"] == car.id)
                    else {
                        return interrupted(tasks);
                    };
                    out.push((236, Intent::Offered(a)));
                }
                tasks.occupied.extend([self.car, self.rider]);
                return true;
            }
        }

        if !medic(t, car) {
            // Returning passengers get new aliases. Require the disappearance
            // of the repair mode and one newly tracked nearby engineer.
            if self.unload.is_some_and(|f| now.saturating_sub(f) <= 96) && !t.w.loaded(car) {
                let arrivals = t
                    .ids
                    .units
                    .iter()
                    .filter(|(id, o)| {
                        o.code == self.role
                            && o.pos.d(car.pos) <= 16
                            && !t.ids.previous.contains_key(id)
                    })
                    .count();
                if arrivals == 1 {
                    tasks.verified += 1;
                    tasks.events.push("field_return_observed");
                    return false;
                }
            }
            return interrupted(tasks);
        }
        if self.releasing.is_some_and(|f| now.saturating_sub(f) >= 320) || age >= 1280 {
            return interrupted(tasks);
        }
        tasks.occupied.insert(self.car);
        tasks.riders.insert(self.car, self.role.clone());
        let patient = t.ids.get(self.patient);
        if !self.improved
            && self
                .last_fix
                .is_some_and(|(_, hp)| patient.and_then(|o| o.hp).is_some_and(|h| h > hp))
        {
            self.improved = true;
            tasks.verified += 1;
            tasks.events.push("repair_hp_up");
        }
        if self.releasing.is_none()
            && age < 896
            && !near_priority_job(t, car.pos)
            && !tasks.occupied.contains(&self.patient)
            && let Some(u) = patient
            && u.hp.is_some_and(|hp| hp > 0 && hp < 100)
            && car.pos.d(u.pos) <= 400
            && away_from_fire(t, u.pos)
            && !t.intel.knowledge.avoid(car.pos, u.pos)
        {
            if self
                .last_fix
                .is_some_and(|(f, _)| now.saturating_sub(f) < 112)
            {
                tasks.occupied.insert(self.patient);
                return true;
            }
            if let Some(a) = w
                .actions(car)
                .find(|a| a["kind"] == "repair_vehicle" && a["target"] == u.id)
            {
                tasks.occupied.insert(self.patient);
                out.push((243, Intent::Offered(a)));
                return true;
            }
            // Transport offers can be truncated. Wait briefly without
            // immobilizing the casualty or inventing a repair command.
            if self.last_fix.map_or(age, |(f, _)| now.saturating_sub(f)) < 192 {
                return true;
            }
        }
        if self.releasing.is_none() {
            self.releasing = Some(now);
            tasks.events.push("field_release");
        }
        if away_from_fire(t, car.pos)
            && self.unload.is_none_or(|f| now.saturating_sub(f) >= 80)
            && let Some(a) = w.actions(car).find(|a| a["kind"] == "unload")
        {
            out.push((232, Intent::Offered(a)));
        }
        true
    }

    pub(super) fn submitted(&mut self, t: &Turn, orders: &[String]) {
        let Some(car) = t.ids.get(self.car) else {
            return;
        };
        let rider = t.ids.get(self.rider);
        let patient = t.ids.get(self.patient);
        for a in
            t.w.actions(car)
                .chain(rider.into_iter().flat_map(|r| t.w.actions(r)))
        {
            if !orders.iter().any(|o| a["id"] == *o) {
                continue;
            }
            match text(a, "kind") {
                "board" if rider.is_some_and(|r| a["unit"] == r.id) && a["target"] == car.id => {
                    self.board = Some(t.w.frame)
                }
                "unload" if a["unit"] == car.id && self.releasing.is_some() => {
                    self.unload = Some(t.w.frame)
                }
                "repair_vehicle"
                    if a["unit"] == car.id
                        && let Some(o) = patient
                        && a["target"] == o.id
                        && let Some(h) = o.hp =>
                {
                    self.last_fix = Some((t.w.frame, h))
                }
                _ => {}
            }
        }
    }
}
