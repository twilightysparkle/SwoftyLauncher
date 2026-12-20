use super::Diagnosis;
use super::evidence::Evidence;
use super::wording::list;

const FAILED: &str = "LoadLibrary failed, error ";
const CORE_DLL: &str = "swofty_core.dll";

/// ERROR_SYSTEM_INTEGRITY_POLICY_VIOLATION and ERROR_ACCESS_DISABLED_BY_POLICY, the codes LoadLibrary returns when
/// Smart App Control or an App Control policy refuses a file.
const POLICY_BLOCKS: [u32; 2] = [4551, 1260];

/// The DLLs the loader could not load because Windows blocked them, by file name, in log order.
pub(super) fn blocked_dlls(loader: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for line in loader.lines() {
        let Some(at) = line.find(FAILED) else { continue };
        let code = line[at + FAILED.len()..]
            .split(|c: char| !c.is_ascii_digit())
            .next()
            .and_then(|n| n.parse::<u32>().ok());
        if !code.is_some_and(|c| POLICY_BLOCKS.contains(&c)) {
            continue;
        }
        let Some(rest) = line[..at].split_once("addon ").map(|(_, r)| r) else {
            continue;
        };
        let Some((name, _)) = rest.split_once(':') else {
            continue;
        };
        let name = name.trim();
        if !name.is_empty() && !found.iter().any(|n| n.eq_ignore_ascii_case(name)) {
            found.push(name.to_owned());
        }
    }
    found
}

pub fn dll_blocked(e: &Evidence) -> Option<Diagnosis> {
    let dlls = blocked_dlls(&e.loader);
    if dlls.is_empty() {
        return None;
    }
    let core = dlls.iter().any(|d| d.eq_ignore_ascii_case(CORE_DLL));
    let mut owners: Vec<String> = Vec::new();
    for dll in dlls.iter().filter(|d| !d.eq_ignore_ascii_case(CORE_DLL)) {
        let who = e.plugins.get(&dll.to_ascii_lowercase()).map_or_else(
            || dll.clone(),
            |id| format!("{} ({dll})", super::wording::name(e, id)),
        );
        owners.push(who);
    }
    let blocked = if core {
        "Swofty's core file swofty_core.dll".to_owned()
    } else {
        format!("the add-on file {}", list(&owners))
    };
    let mut what = format!(
        "Windows blocked {blocked} from loading (error 4551). Smart App Control, or an App Control policy, blocks \
         DLLs that are not signed."
    );
    if core {
        what.push_str(" Without the core file, no mods could load at all, so this run was plain F1 25.");
        if !owners.is_empty() {
            what.push_str(&format!(" It also blocked {}.", list(&owners)));
        }
    } else {
        what.push_str(" The add-on did not run, so what it changes was missing from this run.");
    }
    Some(Diagnosis {
        id: "dll_blocked",
        title: "Windows blocked a Swofty file from loading".to_owned(),
        what,
        steps: vec![
            "Turn off Smart App Control: open Windows Security, App & browser control, Smart App Control settings, \
             and choose Off."
                .to_owned(),
            "On a work or school PC, an App Control policy from your organisation does this instead. Ask whoever \
             manages the PC to allow F1 25's folder."
                .to_owned(),
            "Press Play again.".to_owned(),
        ],
    })
}
