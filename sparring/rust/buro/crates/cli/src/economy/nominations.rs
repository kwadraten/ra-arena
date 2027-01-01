//! The faction's purchases for one decision. The same list answers admission
//! and priority questions from the scheduler. A permit alone does not ask for
//! anything, and neither kind of entry implies a legal offer or a purchase.

#[derive(Default)]
pub(super) struct Procurement {
    bids: Vec<Bid>,
}

struct Bid {
    code: String,
    priority: Option<u8>,
    rank: i32,
}

impl Procurement {
    /// Leave another skill free to request this product.
    pub(super) fn admit(&mut self, code: &str, rank: i32) {
        self.include(code, None, rank);
    }

    /// Nominate this product and state its value when funds are short.
    pub(super) fn ask(&mut self, code: &str, priority: u8, rank: i32) {
        self.include(code, Some(priority), rank);
    }

    /// Keep the first position, the most urgent request and the highest rank.
    fn include(&mut self, code: &str, priority: Option<u8>, rank: i32) {
        if let Some(bid) = self.bids.iter_mut().find(|b| b.code == code) {
            bid.priority = bid.priority.max(priority);
            bid.rank = bid.rank.max(rank);
        } else {
            self.bids.push(Bid {
                code: code.to_owned(),
                priority,
                rank,
            });
        }
    }

    pub(super) fn requests(&self) -> Vec<(u8, String)> {
        self.bids
            .iter()
            .filter_map(|b| Some((b.priority?, b.code.clone())))
            .collect()
    }

    pub(super) fn keeps(&self, code: &str) -> bool {
        self.weight(code).is_some()
    }

    pub(super) fn weight(&self, code: &str) -> Option<i32> {
        self.bids.iter().find(|b| b.code == code).map(|b| b.rank)
    }
}

#[cfg(test)]
mod tests {
    use super::Procurement;

    #[test]
    fn permits_do_not_purchase_and_repeated_requests_share_one_entry() {
        let mut p = Procurement::default();
        p.admit("Engineer", 8);
        assert!(p.keeps("Engineer"));
        assert!(p.requests().is_empty());
        p.ask("Boat", 205, 21);
        p.ask("Engineer", 201, 5);
        p.ask("Boat", 239, 12);
        p.admit("Boat", 10);
        assert_eq!(
            p.requests(),
            [(201, "Engineer".to_owned()), (239, "Boat".to_owned())]
        );
        assert_eq!(p.weight("Engineer"), Some(8));
        assert_eq!(p.weight("Boat"), Some(21));
        assert_eq!(p.weight("Plane"), None);
        assert!(!p.keeps("Plane"));
        assert!(!Procurement::default().keeps("Boat"), "a fresh decision");
    }
}
