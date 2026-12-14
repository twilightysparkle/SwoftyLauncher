//! The list every AI team works down, in order: hire staff over a rating, develop car parts to a rating, upgrade and
//! refurbish buildings, and wait at a step until the ones above it are done.

use super::{Builder, Choices, Domain, Kind, Label, Section, Spec};
use crate::Result;
use crate::games::f1_manager_24::career::db::Db;

pub(super) const DOMAIN: Domain = Domain {
    sections: &[Section::of("ai", "AI priorities", "TEAMS", priorities)],
    after: &[],
};

const PARTS: &str = "Teams_PriorityList_Setting_DevelopCarPartData";
const BUILDINGS: &str = "Teams_PriorityList_Setting_DevelopBuildingData";
const STAFF: &str = "Teams_PriorityList_Setting_DevelopStaffData";

const SPEEDS: Choices = Choices::of(
    "SELECT Value, Name FROM Parts_Enum_DevSpeeds ORDER BY Value",
    Label::Plain,
);
const BUILDING_TYPES: Choices = Choices::of(
    "SELECT Type, Name FROM Building_Enum_Types ORDER BY Type",
    Label::Plain,
);
const STAFF_TYPES: Choices = Choices::of(
    "SELECT StaffType, Name FROM Staff_Enum_StaffType ORDER BY StaffType",
    Label::Spaced,
);

fn priorities(_: &Db, _: &str) -> Result<Spec> {
    let fields = Builder::new()
        .proven()
        .show(
            "task",
            "Task",
            Kind::Text,
            "CASE p.FeatureTypes WHEN 1 THEN 'Develop a car part' WHEN 2 THEN 'Upgrade a building' \
             WHEN 3 THEN 'Refurbish a building' WHEN 4 THEN 'Hire staff' WHEN 5 THEN 'Wait for the steps above' \
             ELSE p.FeatureTypes END",
        )
        .show(
            "then",
            "Then",
            Kind::Text,
            "CASE p.NodeExecutionBehaviour WHEN 2 THEN 'Waits until done' ELSE 'Moves on' END",
        )
        .edit("part_goal", "Part rating goal", Kind::Int, "cp", PARTS, "AverageValue")
        .edit("speed", "Development speed", Kind::Int, "cp", PARTS, "Speed")
        .choose(SPEEDS)
        .edit("building", "Building", Kind::Int, "bd", BUILDINGS, "BuildingType")
        .choose(BUILDING_TYPES)
        .edit("level", "Building level", Kind::Int, "bd", BUILDINGS, "Level")
        .edit("refurbish", "Refurbish below", Kind::Percent, "bd", BUILDINGS, "DegrationThreshold")
        .edit("role", "Staff role", Kind::Int, "sd", STAFF, "StaffType")
        .choose(STAFF_TYPES)
        .edit("staff_goal", "Staff rating goal", Kind::Int, "sd", STAFF, "MinAverage")
        .fields;
    Ok(Spec {
        row_id: "p.Value",
        row_label: "'Step ' || p.Value".into(),
        locked: "0",
        from: "FROM Teams_PriorityList p \
               LEFT JOIN Teams_PriorityList_Setting_DevelopCarPartData cp ON cp.Value = p.DevelopCarPartSettingsID \
               LEFT JOIN Teams_PriorityList_Setting_DevelopBuildingData bd ON bd.Value = p.DevelopBuildingSettingsID \
               LEFT JOIN Teams_PriorityList_Setting_DevelopStaffData sd ON sd.Value = p.DevelopStaffSettingsID \
               ORDER BY p.Value"
            .into(),
        fields,
        ..Spec::default()
    })
}
