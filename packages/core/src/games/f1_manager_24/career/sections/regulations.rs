//! The season's regulation values, each within the range the game allows.

use super::{Builder, Domain, Kind, Section, Spec};
use crate::Result;
use crate::games::f1_manager_24::career::db::Db;

pub(super) const DOMAIN: Domain = Domain {
    sections: &[Section::of("regulations", "Regulations", "SEASON", regulations)],
    after: &[],
};

fn regulations(_: &Db, _: &str) -> Result<Spec> {
    Ok(Spec {
        row_id: "e.ChangeID",
        row_label: "char(30) || e.Name".into(),
        locked: "0",
        from: "FROM Regulations_Enum_Changes e ORDER BY e.ChangeID".into(),
        fields: Builder::new()
            .proven()
            .edit(
                "value",
                "Value",
                Kind::Int,
                "e",
                "Regulations_Enum_Changes",
                "CurrentValue",
            )
            .show("previous", "Previous", Kind::Int, "e.PreviousValue")
            .show("min", "Lowest", Kind::Int, "e.MinValue")
            .show("max", "Highest", Kind::Int, "e.MaxValue")
            .fields,
        ..Spec::default()
    })
}
