/// The redesign's build number. The redesign's branch sets it and tags its release `v<version>-design.<n>`, with
/// the package version left at the normal release it is built on, so addons, rooms and the server see the same
/// launcher version on both lines.
pub const DESIGN_BUILD: Option<u64> = None;
