//! A reason for every response examined, even when no production plan survives.
//! No trace entry participates in nomination, allocation or actuation.
use super::*;

struct Evidence {
    target: String,
    code: String,
    cell: [i32; 2],
    hp: Option<i32>,
    drones: usize,
    status: &'static str,
    outcomes: Vec<(&'static str, Option<String>, &'static str)>,
}

/// Uninstrumented turns pay one empty pointer, with no extra scan.
#[derive(Default)]
pub(super) struct Audit(Option<Box<Evidence>>);

impl Audit {
    pub(super) fn begin(&mut self, foe: Target, drones: usize) {
        let cell = foe.center();
        self.0 = Some(Box::new(Evidence {
            target: foe.object.id.to_owned(),
            code: foe.object.code.to_owned(),
            cell: [cell.0, cell.1],
            hp: foe.object.hp,
            drones,
            status: "priced",
            outcomes: Vec::new(),
        }));
    }

    pub(super) fn stop(&mut self, status: &'static str) {
        if let Some(entry) = self.0.as_mut() {
            entry.status = status;
        }
    }

    pub(super) fn note(&mut self, unit: &'static str, via: Option<&str>, reason: &'static str) {
        if let Some(entry) = self.0.as_mut() {
            entry.outcomes.push((unit, via.map(str::to_owned), reason));
        }
    }

    pub(super) fn quote(
        &mut self,
        unit: &'static str,
        via: Option<&str>,
        result: &Result<effect::Estimate, &'static str>,
    ) {
        match result {
            Ok(_) => self.note(unit, via, "quoted"),
            Err(reason) => self.note(unit, via, reason),
        }
    }
}

impl Routes {
    pub(in crate::economy::schedule) fn record(&self, scheduled: Option<Value>) -> Option<Value> {
        let Some(e) = &self.audit.0 else {
            return scheduled;
        };
        let mut output = scheduled.unwrap_or_else(|| json!({"rejected":[],"offers":[],"picks":[]}));
        let bids = self
            .bids
            .iter()
            .map(|b| json!([b.start, b.unit, b.effect.lag, b.effect.value]))
            .collect::<Vec<_>>();
        output["counterAudit"] = json!({
            "target":e.target,"type":e.code,"cell":e.cell,"hp":e.hp,
            "status":e.status, "availableDrones":e.drones,
            "outcomes":e.outcomes,"bids":bids,"injuryCost":self.loss
        });
        Some(output)
    }
}
