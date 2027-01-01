//! Decode a house once at the public roster boundary. Both our strategic
//! directive and estimates about other visible players use these identities.
use super::Faction;
use crate::world::{World, list, text};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Country {
    America,
    Korea,
    France,
    Germany,
    Britain,
    Libya,
    Iraq,
    Cuba,
    Russia,
    Yuri,
    #[default]
    Unknown,
}
impl Country {
    pub(crate) fn faction(self) -> Option<Faction> {
        match self {
            Self::America | Self::Korea | Self::France | Self::Germany | Self::Britain => {
                Some(Faction::Alliance)
            }
            Self::Iraq | Self::Russia | Self::Cuba | Self::Libya => Some(Faction::Soviet),
            Self::Yuri => Some(Faction::Yuri),
            Self::Unknown => None,
        }
    }

    pub(crate) fn allied(self) -> bool {
        self.faction() == Some(Faction::Alliance)
    }

    pub(crate) fn soviet(self) -> bool {
        self.faction() == Some(Faction::Soviet)
    }

    /// A public roster row counts only while the other seat is alive.
    pub(crate) fn rival(p: &serde_json::Value) -> Option<Self> {
        (p["own"] == false && p["defeated"] != true).then(|| Self::from_house(text(p, "country")))
    }

    pub fn read(w: &World) -> Self {
        list(w.view, "players")
            .iter()
            .find(|p| p["own"] == true)
            .map(|p| Self::from_house(text(p, "country")))
            .unwrap_or_default()
    }

    pub(crate) fn from_house(name: &str) -> Self {
        match name {
            "Americans" => Self::America,
            "Alliance" => Self::Korea,
            "French" => Self::France,
            "Germans" => Self::Germany,
            "British" => Self::Britain,
            "Africans" => Self::Libya,
            "Arabs" => Self::Iraq,
            "Confederation" => Self::Cuba,
            "Russians" => Self::Russia,
            "YuriCountry" => Self::Yuri,
            _ => Self::Unknown,
        }
    }
    fn key(self) -> Option<&'static str> {
        match self {
            Self::America => Some("America"),
            Self::Korea => Some("Korea"),
            Self::France => Some("France"),
            Self::Germany => Some("Germany"),
            Self::Britain => Some("Britain"),
            Self::Libya => Some("Libya"),
            Self::Iraq => Some("Iraq"),
            Self::Cuba => Some("Cuba"),
            Self::Russia => Some("Russia"),
            Self::Yuri => Some("Yuri"),
            Self::Unknown => None,
        }
    }
    pub fn signature(self) -> Option<&'static str> {
        super::country_signature(self.key()?)
    }
}

fn soviet_rivals(players: &[serde_json::Value]) -> bool {
    players
        .iter()
        .filter_map(Country::rival)
        .any(Country::soviet)
}

impl World<'_> {
    pub(crate) fn faces_soviets(&self) -> bool {
        soviet_rivals(list(self.view, "players"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn conscripts_come_from_soviet_houses_only() {
        let foe = |country: &str| json!({"own": false, "human": false, "country": country});
        let own = json!({"own": true, "human": true, "country": "Arabs"});
        assert!(soviet_rivals(&[own.clone(), foe("Russians")]));
        assert!(!soviet_rivals(&[own.clone(), foe("Americans")]));
        assert!(!soviet_rivals(&[own.clone(), foe("YuriCountry")]));
        assert!(
            !soviet_rivals(std::slice::from_ref(&own)),
            "the own side does not count"
        );
        let mut gone = foe("Arabs");
        gone["defeated"] = json!(true);
        assert!(!soviet_rivals(&[own, gone, foe("French")]));
    }

    #[test]
    fn house_names_use_the_same_faction_slots_as_yards_crews_and_drops() {
        for (house, country, slot, yard) in [
            ("Americans", Country::America, 0, "GACNST"),
            ("Alliance", Country::Korea, 0, "GACNST"),
            ("French", Country::France, 0, "GACNST"),
            ("Germans", Country::Germany, 0, "GACNST"),
            ("British", Country::Britain, 0, "GACNST"),
            ("Africans", Country::Libya, 1, "NACNST"),
            ("Arabs", Country::Iraq, 1, "NACNST"),
            ("Confederation", Country::Cuba, 1, "NACNST"),
            ("Russians", Country::Russia, 1, "NACNST"),
            ("YuriCountry", Country::Yuri, 2, "YACNST"),
        ] {
            let observed = Country::from_house(house);
            assert_eq!(observed, country, "{house}");
            let faction = observed.faction().expect(house);
            assert_eq!(faction.slot(), slot, "{house}");
            assert_eq!(
                crate::knowledge::yard_links_for(faction).yard,
                yard,
                "{house}"
            );
        }
        for unconfirmed in ["", "unknown", "Iraq", "Americans "] {
            let missing = Country::from_house(unconfirmed);
            assert_eq!(missing, Country::Unknown, "{unconfirmed}");
            assert_eq!(missing.faction(), None, "{unconfirmed}");
        }
    }
}
