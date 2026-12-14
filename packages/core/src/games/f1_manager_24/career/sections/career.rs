//! The career at a glance: the player, the date, the team's balance and the board's confidence.

use super::{Builder, Domain, Kind, Section, Spec, TEAMS};
use crate::Result;
use crate::games::f1_manager_24::career::db::Db;

pub(super) const DOMAIN: Domain = Domain {
    sections: &[Section::of("career", "Career", "CAREER", career)],
    after: &[],
};

fn career(_: &Db, _: &str) -> Result<Spec> {
    Ok(Spec {
        row_id: "1",
        row_label: "'Career'".into(),
        locked: "0",
        from: "FROM Player p JOIN Player_State ps \
               LEFT JOIN Board_Confidence bc ON bc.Season = ps.CurrentSeason \
               LEFT JOIN Finance_TeamBalance f ON f.TeamID = p.TeamID"
            .into(),
        fields: Builder::new()
            .proven()
            .edit("first", "First name", Kind::Text, "p", "Player", "FirstName")
            .edit("last", "Last name", Kind::Text, "p", "Player", "LastName")
            .show("team", "Team", Kind::Choice, "p.TeamID")
            .choose(TEAMS)
            .show("day", "Date", Kind::Day, "ps.Day")
            .show("season", "Season", Kind::Int, "ps.CurrentSeason")
            .edit(
                "balance",
                "Team balance",
                Kind::Money,
                "f",
                "Finance_TeamBalance",
                "Balance",
            )
            .edit(
                "board",
                "Board confidence",
                Kind::Int,
                "bc",
                "Board_Confidence",
                "Confidence",
            )
            .fields,
        ..Spec::default()
    })
}
