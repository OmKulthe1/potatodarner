//! How much of the card's memory the game may take, and what goes beside it when that is not enough (`docs/PC_RENDER.md`, "A limit for the card's
//! memory").
//!
//! Windows says what it gives us of the card. The player may want the game to stay under less ([`set_most`]). And with [`set_beside`] the textures of the
//! files go into ordinary memory where the card would come nearer than a tenth to that: the card reads them there over the bus, which is slow, but
//! what it draws into and its structures for rays keep their places. (Without it Windows chooses what goes, and brings it back late.)
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::{D3D12_CPU_PAGE_PROPERTY_NOT_AVAILABLE, D3D12_HEAP_PROPERTIES, D3D12_HEAP_TYPE_CUSTOM, D3D12_MEMORY_POOL_L0};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

/// Bytes the player lets the game have (0: what Windows gives).
static MOST: AtomicU64 = AtomicU64::new(0);
const BESIDE_AUTO: u8 = 0;
const BESIDE_OFF: u8 = 1;
const BESIDE_ON: u8 = 2;
static BESIDE: AtomicU8 = AtomicU8::new(BESIDE_AUTO);
/// So much stays free under the limit at the least on large cards.
const FREE: u64 = 512 << 20;
/// Floor on small cards (< 10 GiB budget) so a 3-4 GB card isn't forced to spill early.
const FREE_MIN: u64 = 192 << 20;
/// So much of the PC's memory, and of what Windows can promise of it, is left to others.
const OTHERS: u64 = 2 << 30;
/// Minimum free physical RAM required before spilling cold file textures to L0.
const PHYS_FLOOR: u64 = 256 << 20;
/// Emergency floor used only when Windows is actively evicting VRAM and plenty of pagefile commit remains,
/// since falling back to DEFAULT VRAM does not save commit charge and forces WDDM to evict hot targets.
const PHYS_FLOOR_STRAINED: u64 = 128 << 20;
const STRAINED_PAGE_MIN: u64 = 4 << 30;

/// The game is to stay under so many MiB of the card's memory; none: under what Windows gives it. Counts at once.
pub(crate) fn set_most(mib: Option<u64>) {
    let bytes = mib.unwrap_or(0) << 20;
    if MOST.swap(bytes, Relaxed) != bytes {
        tracing::info!("PC renderer: the card's memory: {}", mib.map_or("as much as Windows gives".into(), |mib| format!("{mib} MiB at the most")));
    }
}

/// Textures of the files go into ordinary memory when the card's comes near its limit. Counts at once.
pub(crate) fn set_beside(on: bool) {
    let want = if on { BESIDE_ON } else { BESIDE_OFF };
    if BESIDE.swap(want, Relaxed) != want {
        tracing::info!("PC renderer: textures go beside the card when its memory comes near the limit: {}", if on { "yes" } else { "no" });
    }
}

pub(crate) fn beside() -> bool {
    match BESIDE.load(Relaxed) {
        BESIDE_ON => true,
        BESIDE_OFF => false,
        _ => super::card::small_vram(),
    }
}

/// How much stays free under `room` before textures spill beside the card: 10%, at least 512 MiB on >= 10 GiB cards and at least 192 MiB below that.
pub(super) fn free_for(room: u64) -> u64 {
    let floor = if room >= super::card::LARGE_VRAM { FREE } else { FREE_MIN };
    (room / 10).max(floor)
}

/// Of so many bytes that there are, those the game may have.
pub(crate) fn of(bytes: u64) -> u64 {
    match MOST.load(Relaxed) {
        0 => bytes,
        most => bytes.min(most),
    }
}

/// What is left until textures go beside the card (below nought: what is over), with `used` bytes of a limit of `room`.
pub(super) fn left([used, room]: [u64; 2]) -> i64 {
    let line = room.saturating_sub(free_for(room));
    line as i64 - used as i64
}

/// Memory of the PC's own that only the card uses.
pub(super) fn ordinary() -> D3D12_HEAP_PROPERTIES {
    D3D12_HEAP_PROPERTIES {
        Type: D3D12_HEAP_TYPE_CUSTOM,
        CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_NOT_AVAILABLE,
        MemoryPoolPreference: D3D12_MEMORY_POOL_L0,
        ..Default::default()
    }
}

/// Whether `avail_phys` and `avail_page` have headroom for spilling `bytes` of cold file textures to L0.
fn ordinary_has_for(bytes: u64, avail_phys: u64, avail_page: u64) -> bool {
    ordinary_has_when(bytes, avail_phys, avail_page, false)
}

fn ordinary_has_when(bytes: u64, avail_phys: u64, avail_page: u64, vram_strayed: bool) -> bool {
    if vram_strayed && avail_phys >= PHYS_FLOOR_STRAINED && avail_page >= bytes.saturating_add(STRAINED_PAGE_MIN) {
        return true;
    }
    avail_phys >= PHYS_FLOOR && avail_page >= bytes.saturating_add(OTHERS)
}

/// Whether the PC has so many bytes of its memory for the card, with enough commit left for everybody else.
pub(super) fn ordinary_has(bytes: u64) -> bool {
    // SAFETY: a plain question with a structure that says how large it is.
    let said = unsafe {
        let mut all: MEMORYSTATUSEX = std::mem::zeroed();
        all.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        (GlobalMemoryStatusEx(&mut all) != 0).then_some(all)
    };
    let strained = super::strayed::bytes() >= (64 << 20);
    said.is_some_and(|all| ordinary_has_when(bytes, all.ullAvailPhys, all.ullAvailPageFile, strained))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tenth_stays_free_and_half_a_gigabyte_at_the_least() {
        const MIB: u64 = 1 << 20;
        const GIB: u64 = 1 << 30;
        assert_eq!(left([4 * GIB, 10 * GIB]), 5 * GIB as i64);
        assert_eq!(free_for(6 * GIB), 6 * GIB / 10);
        assert_eq!(free_for(4 * GIB), 4 * GIB / 10);
        assert_eq!(free_for(1500 * MIB), FREE_MIN);
        assert_eq!(left([4 * GIB, 4 * GIB]), -((4 * GIB / 10) as i64));
        assert_eq!(left([GIB, 0]), -(GIB as i64));
    }

    #[test]
    fn l0_spill_uses_commit_headroom_with_low_phys_floor() {
        const MIB: u64 = 1 << 20;
        const GIB: u64 = 1 << 30;
        // Observed in gameplay logs: phys dropped to 579 MiB while pagefile had 8.3 GiB free.
        assert!(ordinary_has_for(16 * MIB, 579 * MIB, 8304 * MIB));
        assert!(ordinary_has_for(2 * MIB, 1285 * MIB, 9260 * MIB));
        // Still blocks spill when physical RAM or commit is genuinely exhausted.
        assert!(!ordinary_has_for(16 * MIB, 128 * MIB, 8304 * MIB));
        assert!(!ordinary_has_for(16 * MIB, 4 * GIB, 2 * GIB));
        // When Windows is already evicting VRAM and pagefile commit has >= 4 GiB, allow spill down to 128 MiB free RAM.
        assert!(ordinary_has_when(16 * MIB, 171 * MIB, 9315 * MIB, true));
        assert!(!ordinary_has_when(16 * MIB, 171 * MIB, 9315 * MIB, false));
        assert!(!ordinary_has_when(16 * MIB, 96 * MIB, 9315 * MIB, true));
        assert!(!ordinary_has_when(16 * MIB, 171 * MIB, 2 * GIB, true));
    }
}
