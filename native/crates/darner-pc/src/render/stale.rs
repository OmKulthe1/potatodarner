//! Textures of ours that nobody writes any more (`docs/PC_RENDER.md`, "Textures nobody writes").
//!
//! A texture the game draws into has memory from the first time something is done with it until the engine gives it up, and it gives up few: what the map,
//! a photograph, a scope or a lamp in some room once needed stays. A player's card had 1268 MiB of them after five minutes and 1794 after an hour and a
//! half. The log says how many are old, of which sizes, and how much of that is surely no part of the picture any more ([`over_with`]).
//!
//! In some starts the engine makes the pictures of a frame twice while it loads, draws one frame into the first set and keeps it: 250 MiB at 2560x1440,
//! 500 at 3840x2160. (Found by Baphomet's agent.)
//!
//! When there is not enough of the card's memory for everybody, Windows puts away what counts least, and what was ever drawn into counts more than all the
//! rest by itself: so the textures of the files went, which the picture is made of, and the forgotten ones stayed. What is surely over with counts least
//! instead. Nothing of it is lost, and it counts as before from the moment something is done with it again.
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

/// Nobody wrote it for so many frames: two minutes at thirty a second (halved to 60 s on small-VRAM cards under pressure).
pub(super) const OLD: u32 = 3600;
/// A picture of the frame's size that is none of the frame's is over with sooner (halved on small-VRAM cards under pressure).
pub(super) const OLD_PICTURE: u32 = 1200;

pub(super) fn old_for(small_short: bool) -> u32 {
    if small_short { OLD / 2 } else { OLD }
}

pub(super) fn old_picture_for(small_short: bool) -> u32 {
    if small_short { OLD_PICTURE / 2 } else { OLD_PICTURE }
}
/// After so many frames they are looked for again (more often while the card is short of memory).
const EVERY: u32 = 600;
const EVERY_SHORT: u32 = 60;
/// Written lately: within so many.
const LATELY: u32 = 600;
/// A size so many were written in lately is one of the frame's pictures, from this width on; what is square is as a rule a map of shadows or of the world.
const PICTURES: usize = 8;
/// Covers half-res 720p targets (428x240 at 2/3 scale) while ignoring tiny shadow/atlas tiles.
const WIDE: u64 = 384;

/// Frames since the start.
static NOW: AtomicU32 = AtomicU32::new(0);

fn due(now: u32, short: bool) -> bool {
    now.is_multiple_of(if short { EVERY_SHORT } else { EVERY })
}

/// A frame ended. Its number, when it is time to look for old ones.
pub(super) fn frame() -> Option<u32> {
    let now = NOW.fetch_add(1, Relaxed) + 1;
    due(now, super::card::short()).then_some(now)
}

/// A size as the one it is counted with: the second set of pictures is rounded up to 32, 3840x2176 beside a frame of 3840x2160.
fn rounded(size: [u64; 2]) -> [u64; 2] {
    size.map(|n| n.next_multiple_of(32))
}

/// When something was last done with a texture.
pub(super) struct Used {
    last: AtomicU32,
    /// It counts least.
    least: AtomicBool,
}

impl Used {
    pub(super) fn now() -> Used {
        Used { last: AtomicU32::new(NOW.load(Relaxed)), least: AtomicBool::new(false) }
    }

    /// Something is written into it, or copied out of it. `true`: it counted least until now.
    #[inline]
    pub(super) fn again(&self) -> bool {
        let now = NOW.load(Relaxed);
        if self.last.load(Relaxed) != now {
            self.last.store(now, Relaxed);
        }
        self.least.load(Relaxed) && self.least.swap(false, Relaxed)
    }

    pub(super) fn last(&self) -> u32 {
        self.last.load(Relaxed)
    }

    pub(super) fn is_least(&self) -> bool {
        self.least.load(Relaxed)
    }

    /// It counts least from here on. `false`: it does so already.
    pub(super) fn goes_first(&self) -> bool {
        !self.least.swap(true, Relaxed)
    }

    #[cfg(test)]
    pub(super) fn was(&self, frame: u32) {
        self.last.store(frame, Relaxed);
    }
}

pub(super) fn is_old_for(last: u32, now: u32, old: u32) -> bool {
    now.saturating_sub(last) >= old
}

pub(super) fn is_old(last: u32, now: u32) -> bool {
    is_old_for(last, now, old_for(super::card::small_vram() && super::card::short()))
}

/// A texture: where the engine has it in its memory (0: nobody knows), how much it takes there, its size, and when it was last written.
#[derive(Clone, Copy, Debug)]
pub(super) struct Lies {
    pub(super) at: u64,
    pub(super) bytes: u64,
    pub(super) size: [u64; 2],
    pub(super) last: u32,
}

/// Which of these are no part of the picture any more:
///
/// * nobody wrote it for [`OLD`], and another was written since in the same memory of the engine's, so on the console nothing of it is left;
/// * nobody wrote it for [`OLD_PICTURE`], it is as large as the pictures a frame is made of ([`rounded`]), and is none of them. (One that is still shown, behind a
///   menu, is read once a frame.)
///
/// All others may be read without being written: maps of shadows and of the world are.
pub(super) fn over_with(all: &[Lies], now: u32) -> Vec<bool> {
    let small_short = super::card::small_vram() && super::card::short();
    over_with_limits(all, now, old_for(small_short), old_picture_for(small_short), small_short)
}

fn over_with_limits(all: &[Lies], now: u32, old: u32, old_picture: u32, demote_oversized: bool) -> Vec<bool> {
    let mut sizes: Vec<([u64; 2], usize)> = Vec::new();
    for l in all.iter().filter(|l| l.size[0] >= WIDE && l.size[0] != l.size[1] && now.saturating_sub(l.last) < LATELY) {
        match sizes.iter_mut().find(|(size, _)| *size == rounded(l.size)) {
            Some((_, n)) => *n += 1,
            None => sizes.push((rounded(l.size), 1)),
        }
    }
    let active_max_area = if demote_oversized {
        sizes.iter().filter(|&(_, n)| *n >= PICTURES).map(|&(s, _)| s[0].saturating_mul(s[1])).max()
    } else {
        None
    };
    let picture = |l: &Lies| {
        if l.size[0] == l.size[1] {
            return false;
        }
        let r = rounded(l.size);
        sizes.iter().any(|&(size, n)| size == r && n >= PICTURES)
            || active_max_area.is_some_and(|area| l.size[0] >= WIDE && l.size[0].saturating_mul(l.size[1]) >= area.saturating_mul(2))
    };
    let over = |l: &Lies| l.at != 0 && all.iter().any(|o| o.last > l.last && o.at != 0 && o.at < l.at.saturating_add(l.bytes) && l.at < o.at.saturating_add(o.bytes));
    all.iter().map(|l| (now.saturating_sub(l.last) >= old_picture && picture(l)) || (is_old_for(l.last, now, old) && over(l))).collect()
}

/// These count least when the card has not enough for everybody, or as much as others that are drawn into.
pub(super) fn count(these: &[&ID3D12Resource], least: bool) {
    let Some(one) = these.first() else { return };
    let how = vec![if least { D3D12_RESIDENCY_PRIORITY_MINIMUM } else { D3D12_RESIDENCY_PRIORITY_HIGH }; these.len()];
    let all: Vec<Option<ID3D12Pageable>> = these.iter().map(|r| r.cast().ok()).collect();
    let mut device: Option<ID3D12Device1> = None;
    // SAFETY: live textures with memory of their own; both lists live for the call. (If it fails they count as they did.)
    unsafe {
        if one.GetDevice(&mut device).is_ok()
            && let Some(device) = device
        {
            let _ = device.SetResidencyPriority(all.len() as u32, all.as_ptr(), how.as_ptr());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW_IS: u32 = 10 * OLD;

    fn lies(at: u64, size: [u64; 2], ago: u32) -> Lies {
        Lies { at, bytes: size[0] * size[1] * 4, size, last: NOW_IS - ago }
    }

    #[test]
    fn checks_more_often_when_short_and_catches_half_res_720p_targets() {
        assert!(!due(60, false) && due(60, true) && due(600, false));
        let half_720p = [428, 240];
        let mut all = vec![lies(0, half_720p, 1); PICTURES];
        all.push(lies(0, half_720p, OLD_PICTURE));
        assert_eq!(over_with(&all, NOW_IS)[PICTURES], true);
    }

    #[test]
    fn what_another_was_written_over_is_over_with() {
        let map = [1024, 1024];
        let all = [
            lies(0x1000_0000, map, OLD),
            // Written later, into the end of it.
            lies(0x1000_0000 + (4 << 20) - 0x1000, map, 5),
            // Behind both: nobody wrote there since.
            lies(0x1100_0000, map, 5 * OLD),
            // Written over by one that is old by now as well: that one is the last there and may be read.
            lies(0x1200_0000, map, 3 * OLD),
            lies(0x1200_0000, map, 2 * OLD),
            // Not old enough, and one whose place nobody knows.
            lies(0x1000_0000, map, OLD - 1),
            lies(0, map, 5 * OLD),
        ];
        assert_eq!(over_with(&all, NOW_IS), [true, false, false, true, false, false, false]);
    }

    #[test]
    fn an_old_picture_as_large_as_the_frames_is_over_with() {
        let (frame, other, map) = ([2560, 1440], [1920, 1080], [2048, 2048]);
        let mut all: Vec<Lies> = (0..PICTURES as u64).flat_map(|i| [lies(0, frame, 1), lies(0, map, 1), lies(0x10_0000 * i, [64, 32], 1)]).collect();
        // (Of the other size too few are written for it to be one of the frame's.)
        all.extend((1..PICTURES).map(|_| lies(0, other, 1)));
        let n = all.len();
        all.extend([lies(0, frame, OLD_PICTURE), lies(0, frame, OLD_PICTURE - 1), lies(0, map, 9 * OLD), lies(0, other, 9 * OLD), lies(0, [64, 32], 9 * OLD)]);
        let found = over_with(&all, NOW_IS);
        assert!(!found[..n].contains(&true));
        assert_eq!(found[n..], [true, false, false, false, false]);
    }

    #[test]
    fn the_second_set_is_a_little_larger_than_the_frame() {
        for (frame, set, other) in [([3840, 2160], [3840, 2176], [3840, 2208]), ([1920, 1080], [1920, 1088], [1920, 1024]), ([2560, 1440], [2560, 1440], [2560, 1472])] {
            let mut all = vec![lies(0, frame, 1); PICTURES];
            all.extend([lies(0, set, OLD_PICTURE), lies(0, set, 1), lies(0, other, OLD_PICTURE)]);
            assert_eq!(over_with(&all, NOW_IS)[PICTURES..], [true, false, false], "{frame:?}");
        }
    }

    #[test]
    fn it_counts_as_before_once_something_is_done_with_it() {
        let used = Used::now();
        assert!(!used.again() && !used.is_least());
        assert!(used.goes_first() && !used.goes_first() && used.is_least());
        assert!(used.again() && !used.again() && !used.is_least());
    }

    #[test]
    fn small_vram_short_halves_stale_demotion_windows() {
        assert_eq!((old_for(false), old_picture_for(false)), (OLD, OLD_PICTURE));
        assert_eq!((old_for(true), old_picture_for(true)), (OLD / 2, OLD_PICTURE / 2));
        let half_720p = [428, 240];
        let mut all = vec![lies(0, half_720p, 1); PICTURES];
        all.push(lies(0, half_720p, OLD_PICTURE / 2));
        assert!(!over_with_limits(&all, NOW_IS, OLD, OLD_PICTURE, false)[PICTURES]);
        assert!(over_with_limits(&all, NOW_IS, OLD / 2, OLD_PICTURE / 2, true)[PICTURES]);
        // Oversized unused 4K non-square targets (e.g. 4x 3840x2160 left behind on a 720p display) demote when `demote_oversized` is set, while square maps stay.
        let mut mixed = vec![lies(0, [1280, 720], 1); PICTURES];
        mixed.push(lies(0, [3840, 2160], OLD_PICTURE / 2));
        mixed.push(lies(0, [3840, 2160], 1));
        mixed.push(lies(0, [2048, 2048], OLD_PICTURE / 2));
        assert_eq!(&over_with_limits(&mixed, NOW_IS, OLD, OLD_PICTURE, false)[PICTURES..], &[false, false, false]);
        assert_eq!(&over_with_limits(&mixed, NOW_IS, OLD / 2, OLD_PICTURE / 2, true)[PICTURES..], &[true, false, false]);
    }
}
