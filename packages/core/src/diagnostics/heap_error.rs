//! The first fatal memory error of a game process: its engine asked a heap for memory, got none and stops itself.

const HEAP_ERROR: &str = "[crash] Ne heap error 0x";
/// Windows would not give the game more memory (the engine's code for an error of Windows it has no code for).
const NO_MEMORY: u32 = 0x58;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeapError {
    pub code: u32,
    pub heap: String,
    /// The size the game asked Windows for.
    pub bytes: Option<u64>,
    /// The first exception the same thread ended with. Other threads fail too once the PC has no memory left.
    pub exception: Option<u32>,
    thread: u32,
}

impl HeapError {
    pub(super) fn parse(line: &str) -> Option<Self> {
        let (_, rest) = line.split_once(HEAP_ERROR)?;
        let (code, rest) = rest.split_once(" (fatal) on thread ")?;
        let (thread, message) = rest.split_once(": ")?;
        let (message, heap) = message.rsplit_once("; heap ").unwrap_or((message, ""));
        let bytes = message
            .split_once("allocSize = ")
            .and_then(|(_, n)| n.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok());
        Some(Self {
            code: u32::from_str_radix(code, 16).ok()?,
            heap: heap.split('\'').nth(1).unwrap_or_default().to_owned(),
            bytes,
            exception: None,
            thread: thread.trim().parse().ok()?,
        })
    }

    /// Takes the code of an exception that reached the top-level filter when it is this thread's first.
    pub(super) fn exception(&mut self, line: &str, code: Option<u32>) {
        if self.exception.is_none() && thread(line) == Some(self.thread) {
            self.exception = code;
        }
    }

    pub(super) fn sentence(&self) -> String {
        let heap = if self.heap.is_empty() {
            "one of its memory heaps".to_owned()
        } else {
            format!("its memory heap {}", self.heap)
        };
        match self.bytes {
            Some(bytes) if self.code == NO_MEMORY => format!(
                "Windows had no {} left to give F1 25 for {heap} (heap error {:#x})",
                size(bytes),
                self.code
            ),
            _ => format!("F1 25 had a fatal error in {heap} (heap error {:#x})", self.code),
        }
    }
}

fn thread(line: &str) -> Option<u32> {
    let (before, _) = line.split_once("] [crash] ")?;
    before.rsplit('[').next()?.trim().parse().ok()
}

fn size(bytes: u64) -> String {
    match bytes >> 20 {
        0 => format!("{} KB", bytes.div_ceil(1024)),
        mb => format!("{mb} MB"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAVE: &str = "2026-12-25 23:21:17.659 [21104] [crash] Ne heap error 0x58 (fatal) on thread 21104: FATAL ERROR : \
                        allocateAligned / useAddressSpace(block = 0x34023070, allocSize = 14680080) failed.Out of \
                        physical memory or Virtual memory problem; heap 000001FE04E35B70 'SAVE_TEMP', capacity 52428800";

    #[test]
    fn a_failed_allocation_names_its_heap_and_size() {
        let e = HeapError::parse(SAVE).unwrap();
        assert_eq!(
            (e.code, e.heap.as_str(), e.bytes),
            (0x58, "SAVE_TEMP", Some(14_680_080))
        );
        assert_eq!(
            e.sentence(),
            "Windows had no 14 MB left to give F1 25 for its memory heap SAVE_TEMP (heap error 0x58)"
        );
        let small = HeapError::parse(&SAVE.replace("14680080", "65552")).unwrap();
        assert!(small.sentence().contains("no 65 KB left"), "{}", small.sentence());
    }

    #[test]
    fn a_full_heap_is_not_called_windows_memory() {
        let full = "2026-12-12 01:14:55.100 [7] [crash] Ne heap error 0xc (fatal) on thread 7: Requested size 1963, Free \
                    Memory 73712, Largest Free Block 1728; heap 000000006CB5F0B0 'RACE', capacity 20971520";
        assert_eq!(
            HeapError::parse(full).unwrap().sentence(),
            "F1 25 had a fatal error in its memory heap RACE (heap error 0xc)"
        );
        let nameless =
            HeapError::parse("[7] [crash] Ne heap error 0xc (fatal) on thread 7: Requested size 1").unwrap();
        assert!(
            nameless.sentence().contains("one of its memory heaps"),
            "{}",
            nameless.sentence()
        );
    }

    #[test]
    fn only_a_fatal_error_counts() {
        assert_eq!(HeapError::parse(&SAVE.replace("(fatal)", "(not fatal)")), None);
        assert_eq!(
            HeapError::parse(
                "[21104] [crash] Ne heap error 0x58 (useAddressSpace: the commit of a heap block failed) in 'SAVE_TEMP'"
            ),
            None
        );
    }

    #[test]
    fn only_the_same_threads_first_exception_belongs_to_it() {
        let mut e = HeapError::parse(SAVE).unwrap();
        e.exception(
            "[18808] [crash] unhandled exception (0x20474343)",
            Some(0x2047_4343),
        );
        assert_eq!(e.exception, None);
        e.exception(
            "[21104] [crash] unhandled ACCESS_VIOLATION (0xc0000005)",
            Some(0xc000_0005),
        );
        e.exception(
            "[21104] [crash] unhandled STACK_OVERFLOW (0xc00000fd)",
            Some(0xc000_00fd),
        );
        assert_eq!(e.exception, Some(0xc000_0005));
        let mut padded = HeapError::parse(&SAVE.replace("21104", "7")).unwrap();
        padded.exception(
            "[    7] [crash] unhandled ACCESS_VIOLATION (0xc0000005)",
            Some(0xc000_0005),
        );
        assert_eq!(padded.exception, Some(0xc000_0005));
    }
}
