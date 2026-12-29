//! The gate the core writes at `<data>/render/gate` (a 64-byte little-endian record, every 250 ms and on every
//! change), and the rules for when the launcher may render.

use std::io::Read;
use std::path::Path;

pub const SIZE: usize = 64;
pub const MAGIC: [u8; 8] = [0x53, 0x57, 0x47, 0x41, 0x54, 0x45, 0x00, 0x01];

/// Flag bits.
pub const VIEW_KNOWN: u32 = 1;
/// A menu, cutscene or replay: the only state a render may run in.
pub const COVERABLE: u32 = 1 << 1;
/// Not a reason to render: online the car keeps driving under the pause menu, and the core can't tell a public
/// lobby from offline play.
pub const PAUSED: u32 = 1 << 2;
pub const ONLINE: u32 = 1 << 3;

pub const GIB: u64 = 1 << 30;
/// The record must be younger than this. It is the only sign that the game is alive: the record's pid is a
/// Windows pid under Proton, so it is never checked.
pub const MAX_AGE_MS: u64 = 500;
/// How long the coverable state must have held.
pub const HOLD_MS: u32 = 5000;
pub const GPU_START: u64 = 5 * GIB / 2;
pub const GPU_KEEP: u64 = GIB;
pub const RAM_START: u64 = 6 * GIB;
pub const RAM_KEEP: u64 = 3 * GIB;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Gate {
    pub pid: u32,
    pub seq: u32,
    pub written_ms: u64,
    pub flags: u32,
    pub held_ms: u32,
    pub gpu_budget: u64,
    pub gpu_usage: u64,
    pub vendor: u32,
    pub device: u32,
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from(u32_at(b, at)) | (u64::from(u32_at(b, at + 4)) << 32)
}

impl Gate {
    pub fn parse(b: &[u8]) -> Option<Self> {
        if b.len() != SIZE || b[..8] != MAGIC {
            return None;
        }
        Some(Self {
            pid: u32_at(b, 8),
            seq: u32_at(b, 12),
            written_ms: u64_at(b, 16),
            flags: u32_at(b, 24),
            held_ms: u32_at(b, 28),
            gpu_budget: u64_at(b, 32),
            gpu_usage: u64_at(b, 40),
            vendor: u32_at(b, 48),
            device: u32_at(b, 52),
        })
    }

    pub fn read(path: &Path) -> Option<Self> {
        let mut bytes = Vec::with_capacity(SIZE + 1);
        std::fs::File::open(path)
            .ok()?
            .take(SIZE as u64 + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        Self::parse(&bytes)
    }

    pub fn to_bytes(&self) -> [u8; SIZE] {
        let mut b = [0u8; SIZE];
        b[..8].copy_from_slice(&MAGIC);
        b[8..12].copy_from_slice(&self.pid.to_le_bytes());
        b[12..16].copy_from_slice(&self.seq.to_le_bytes());
        b[16..24].copy_from_slice(&self.written_ms.to_le_bytes());
        b[24..28].copy_from_slice(&self.flags.to_le_bytes());
        b[28..32].copy_from_slice(&self.held_ms.to_le_bytes());
        b[32..40].copy_from_slice(&self.gpu_budget.to_le_bytes());
        b[40..48].copy_from_slice(&self.gpu_usage.to_le_bytes());
        b[48..52].copy_from_slice(&self.vendor.to_le_bytes());
        b[52..56].copy_from_slice(&self.device.to_le_bytes());
        b
    }

    /// GPU budget less usage, `None` when the core has no number (budget 0).
    pub fn gpu_headroom(&self) -> Option<u64> {
        (self.gpu_budget > 0).then(|| self.gpu_budget.saturating_sub(self.gpu_usage))
    }
}

/// What the launcher knows at one check.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Inputs {
    pub gate: Option<Gate>,
    /// Wall time, unix milliseconds.
    pub now_ms: u64,
    pub gpu_free: Option<u64>,
    pub ram_free: Option<u64>,
}

/// Starting a render needs more room than going on with one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Start,
    Continue,
}

/// Why rendering may not run now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    NoGate,
    Stale,
    ViewUnknown,
    Online,
    Driving,
    NotHeld,
    GpuUnknown,
    GpuLow,
    RamUnknown,
    RamLow,
}

impl Block {
    pub fn text(self) -> &'static str {
        match self {
            Block::NoGate => "no gate from the game",
            Block::Stale => "the gate is stale",
            Block::ViewUnknown => "the game's view is unknown",
            Block::Online => "online session",
            Block::Driving => "the player is driving",
            Block::NotHeld => "menu, cutscene or replay not held for 5 s",
            Block::GpuUnknown => "gpu memory unknown",
            Block::GpuLow => "low gpu memory",
            Block::RamUnknown => "available memory unknown",
            Block::RamLow => "low memory",
        }
    }
}

/// Whether rendering may start or go on, by the contract's rules.
pub fn check(inputs: &Inputs, phase: Phase) -> Result<(), Block> {
    let gate = inputs.gate.as_ref().ok_or(Block::NoGate)?;
    let fresh = if gate.written_ms > inputs.now_ms {
        gate.written_ms - inputs.now_ms < MAX_AGE_MS
    } else {
        inputs.now_ms - gate.written_ms < MAX_AGE_MS
    };
    if !fresh {
        return Err(Block::Stale);
    }
    if gate.flags & VIEW_KNOWN == 0 {
        return Err(Block::ViewUnknown);
    }
    if gate.flags & ONLINE != 0 {
        return Err(Block::Online);
    }
    if gate.flags & COVERABLE == 0 {
        return Err(Block::Driving);
    }
    if gate.held_ms < HOLD_MS {
        return Err(Block::NotHeld);
    }
    let (gpu_need, ram_need) = match phase {
        Phase::Start => (GPU_START, RAM_START),
        Phase::Continue => (GPU_KEEP, RAM_KEEP),
    };
    let gpu = inputs.gpu_free.ok_or(Block::GpuUnknown)?;
    if gpu < gpu_need {
        return Err(Block::GpuLow);
    }
    let ram = inputs.ram_free.ok_or(Block::RamUnknown)?;
    if ram < ram_need {
        return Err(Block::RamLow);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open() -> Inputs {
        let gate = Gate {
            pid: 4242,
            seq: 9,
            written_ms: 1_000_000,
            flags: VIEW_KNOWN | COVERABLE,
            held_ms: 6000,
            gpu_budget: 10 * GIB,
            gpu_usage: 4 * GIB,
            vendor: 0x10de,
            device: 0x2684,
        };
        Inputs {
            gate: Some(gate),
            now_ms: 1_000_120,
            gpu_free: gate.gpu_headroom(),
            ram_free: Some(16 * GIB),
        }
    }

    fn with(f: impl FnOnce(&mut Inputs)) -> Inputs {
        let mut i = open();
        f(&mut i);
        i
    }

    fn gate(f: impl FnOnce(&mut Gate)) -> Inputs {
        with(|i| f(i.gate.as_mut().unwrap()))
    }

    #[test]
    fn a_record_reads_back_field_by_field() {
        let g = open().gate.unwrap();
        let bytes = g.to_bytes();
        assert_eq!(&bytes[..8], b"SWGATE\x00\x01");
        assert_eq!(u32_at(&bytes, 8), 4242);
        assert_eq!(u64_at(&bytes, 16), 1_000_000);
        assert_eq!(u32_at(&bytes, 24), 3);
        assert_eq!(u32_at(&bytes, 48), 0x10de);
        assert_eq!(&bytes[56..], &[0u8; 8]);
        assert_eq!(Gate::parse(&bytes), Some(g));
    }

    #[test]
    fn a_short_long_or_foreign_record_is_no_gate() {
        let bytes = open().gate.unwrap().to_bytes();
        assert_eq!(Gate::parse(&bytes[..63]), None);
        let mut long = bytes.to_vec();
        long.push(0);
        assert_eq!(Gate::parse(&long), None);
        let mut other = bytes;
        other[7] = 2;
        assert_eq!(Gate::parse(&other), None);
    }

    #[test]
    fn a_record_on_disk_reads() {
        let dir = crate::testing::TempDir::new("gate");
        let path = dir.path().join("gate");
        assert_eq!(Gate::read(&path), None);
        let g = open().gate.unwrap();
        std::fs::write(&path, g.to_bytes()).unwrap();
        assert_eq!(Gate::read(&path), Some(g));
        std::fs::write(&path, [0u8; 200]).unwrap();
        assert_eq!(Gate::read(&path), None);
    }

    #[test]
    fn an_open_gate_lets_a_render_start_and_go_on() {
        assert_eq!(check(&open(), Phase::Start), Ok(()));
        assert_eq!(check(&open(), Phase::Continue), Ok(()));
        let paused_in_a_menu = gate(|g| g.flags = VIEW_KNOWN | COVERABLE | PAUSED);
        assert_eq!(check(&paused_in_a_menu, Phase::Start), Ok(()));
    }

    #[test]
    fn the_record_must_be_under_500_ms_old() {
        assert_eq!(
            check(&with(|i| i.gate = None), Phase::Continue),
            Err(Block::NoGate)
        );
        assert_eq!(check(&with(|i| i.now_ms = 1_000_499), Phase::Continue), Ok(()));
        assert_eq!(
            check(&with(|i| i.now_ms = 1_000_500), Phase::Continue),
            Err(Block::Stale)
        );
        assert_eq!(check(&with(|i| i.now_ms = 999_900), Phase::Continue), Ok(()));
        assert_eq!(
            check(&with(|i| i.now_ms = 990_000), Phase::Continue),
            Err(Block::Stale)
        );
    }

    #[test]
    fn driving_unknown_online_or_a_short_hold_blocks() {
        let cases = [
            (gate(|g| g.flags = COVERABLE), Block::ViewUnknown),
            (gate(|g| g.flags = VIEW_KNOWN), Block::Driving),
            (gate(|g| g.flags = VIEW_KNOWN | PAUSED), Block::Driving),
            (gate(|g| g.flags = VIEW_KNOWN | COVERABLE | ONLINE), Block::Online),
            (gate(|g| g.flags = VIEW_KNOWN | PAUSED | ONLINE), Block::Online),
            (gate(|g| g.held_ms = 4999), Block::NotHeld),
        ];
        for (inputs, block) in cases {
            assert_eq!(check(&inputs, Phase::Start), Err(block));
            assert_eq!(check(&inputs, Phase::Continue), Err(block));
        }
        assert_eq!(check(&gate(|g| g.held_ms = 5000), Phase::Start), Ok(()));
    }

    #[test]
    fn gpu_headroom_needs_2_5_gib_to_start_and_1_gib_to_go_on() {
        let free = |n: u64| with(|i| i.gpu_free = Some(n));
        assert_eq!(check(&free(GPU_START), Phase::Start), Ok(()));
        assert_eq!(check(&free(GPU_START - 1), Phase::Start), Err(Block::GpuLow));
        assert_eq!(check(&free(GPU_START - 1), Phase::Continue), Ok(()));
        assert_eq!(check(&free(GIB), Phase::Continue), Ok(()));
        assert_eq!(check(&free(GIB - 1), Phase::Continue), Err(Block::GpuLow));
        assert_eq!(
            check(&with(|i| i.gpu_free = None), Phase::Continue),
            Err(Block::GpuUnknown)
        );
    }

    #[test]
    fn a_zero_budget_is_no_gpu_number() {
        let g = Gate {
            gpu_budget: 0,
            gpu_usage: 5,
            ..Gate::default()
        };
        assert_eq!(g.gpu_headroom(), None);
        let over = Gate {
            gpu_budget: 4,
            gpu_usage: 9,
            ..Gate::default()
        };
        assert_eq!(over.gpu_headroom(), Some(0));
    }

    #[test]
    fn ram_needs_6_gib_to_start_and_3_gib_to_go_on() {
        let free = |n: u64| with(|i| i.ram_free = Some(n));
        assert_eq!(check(&free(RAM_START), Phase::Start), Ok(()));
        assert_eq!(check(&free(RAM_START - 1), Phase::Start), Err(Block::RamLow));
        assert_eq!(check(&free(RAM_KEEP), Phase::Continue), Ok(()));
        assert_eq!(check(&free(RAM_KEEP - 1), Phase::Continue), Err(Block::RamLow));
        assert_eq!(
            check(&with(|i| i.ram_free = None), Phase::Start),
            Err(Block::RamUnknown)
        );
    }
}
