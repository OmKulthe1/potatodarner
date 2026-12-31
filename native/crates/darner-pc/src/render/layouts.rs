//! The layouts of our textures in the list being recorded, and the barriers between its commands (`docs/PC_RENDER.md`, "Barriers").
//!
//! The rule that keeps lists independent of each other: every texture is at **home** (`COMMON`) when a list begins and when it ends. Home
//! is good for reading and copying on any queue, so only three things leave it: what shaders write, targets, and depth.
//!
//! * What shaders write is what the engine says: its barriers, and its note of the first state it wants a texture in in a segment
//!   ([`Tracker::state`]). That is remembered over the ends of our lists ([`Tracker::enter`]).
//! * A target is one as long as it is bound ([`Tracker::bind`]): the next draw into something else, a dispatch or a copy takes it back to
//!   what the engine said of it. So the engine's own barriers for its targets are not needed, and neither is its book-keeping of them.
//!
//! What a barrier waits for is everything in front of it: the engine's own lists do that too where it counts (its caches are flushed whole),
//! and it is right for every case. It costs this card 1 us, and no less with fewer stages. What does count is that a texture's barrier says
//! exactly what is done in the layout it is written in ([`Layout::uses`]): "anything by anybody" on both sides took 2.6 us instead of a half
//! (measured in `barriers_cost.rs`), and there are some hundred in a frame.
use std::sync::Arc;

use windows::Win32::Graphics::Direct3D12::*;

use super::decode::Part;
use super::fast::Map;
use super::textures::Tex;

/// A layout a texture of ours can have.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub(crate) enum Layout {
    Home,
    /// Shaders write it.
    Written,
    Target,
    Depth,
    /// Depth that is tested against and may be read by shaders at the same time.
    DepthRead,
}

impl Layout {
    fn api(self) -> D3D12_BARRIER_LAYOUT {
        match self {
            Layout::Home => D3D12_BARRIER_LAYOUT_COMMON,
            Layout::Written => D3D12_BARRIER_LAYOUT_UNORDERED_ACCESS,
            Layout::Target => D3D12_BARRIER_LAYOUT_RENDER_TARGET,
            Layout::Depth => D3D12_BARRIER_LAYOUT_DEPTH_STENCIL_WRITE,
            Layout::DepthRead => D3D12_BARRIER_LAYOUT_DIRECT_QUEUE_GENERIC_READ,
        }
    }

    /// Who does something with a texture in this layout, and what.
    fn uses(self) -> (D3D12_BARRIER_SYNC, D3D12_BARRIER_ACCESS) {
        match self {
            // (Read by anybody, and copied from and into.)
            Layout::Home => (D3D12_BARRIER_SYNC_ALL, D3D12_BARRIER_ACCESS_COMMON),
            Layout::Written => (
                D3D12_BARRIER_SYNC(D3D12_BARRIER_SYNC_ALL_SHADING.0 | D3D12_BARRIER_SYNC_CLEAR_UNORDERED_ACCESS_VIEW.0),
                D3D12_BARRIER_ACCESS_UNORDERED_ACCESS,
            ),
            Layout::Target => (D3D12_BARRIER_SYNC_RENDER_TARGET, D3D12_BARRIER_ACCESS_RENDER_TARGET),
            Layout::Depth => (D3D12_BARRIER_SYNC_DEPTH_STENCIL, D3D12_BARRIER_ACCESS_DEPTH_STENCIL_WRITE),
            Layout::DepthRead => (
                D3D12_BARRIER_SYNC(D3D12_BARRIER_SYNC_DEPTH_STENCIL.0 | D3D12_BARRIER_SYNC_ALL_SHADING.0),
                D3D12_BARRIER_ACCESS(D3D12_BARRIER_ACCESS_DEPTH_STENCIL_READ.0 | D3D12_BARRIER_ACCESS_SHADER_RESOURCE.0),
            ),
        }
    }
}

/// A part of a texture: levels, slices and planes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Range {
    pub(crate) mips: [u32; 2],
    pub(crate) slices: [u32; 2],
    pub(crate) planes: [u32; 2],
}

/// `[mips, slices, planes]` of a texture.
fn shape(tex: &Tex) -> [u32; 3] {
    [tex.title.mips.max(1), tex.title.slices(), tex.planes.max(1)]
}

impl Range {
    pub(crate) fn whole(tex: &Tex) -> Range {
        let [m, s, p] = shape(tex);
        Range { mips: [0, m], slices: [0, s], planes: [0, p] }
    }

    /// The engine's short form of a part (`+0x4dbe170`): first level, plane and slice; their numbers; the texture's levels, or everything.
    pub(crate) fn of_engine(words: [u16; 3], tex: &Tex) -> Range {
        if words[2] >= 0xf000 {
            return Range::whole(tex);
        }
        let [first, count, _] = words.map(u32::from);
        Range { mips: [first & 0xf, count & 0xf], slices: [first >> 5, count >> 5], planes: [first >> 4 & 1, 1 + (count >> 4 & 1)] }.within(tex)
    }

    /// A barrier's `D3D12_BARRIER_SUBRESOURCE_RANGE`.
    pub(crate) fn of_barrier(sub: [u32; 6], tex: &Tex) -> Range {
        let [mips, slices, _] = shape(tex);
        if sub[1] != 0 {
            return Range { mips: [sub[0], sub[1]], slices: [sub[2], sub[3]], planes: [sub[4], sub[5]] }.within(tex);
        }
        if sub[0] == u32::MAX {
            return Range::whole(tex);
        }
        Range::one(sub[0], mips, slices).within(tex)
    }

    /// The subresource of number `n`.
    pub(crate) fn one(n: u32, mips: u32, slices: u32) -> Range {
        Range { mips: [n % mips, 1], slices: [n / mips % slices, 1], planes: [n / (mips * slices), 1] }
    }

    /// What a target view names, of plane `plane`.
    pub(crate) fn of_part(part: &Part, plane: u32) -> Range {
        Range { mips: [part.first_mip, part.mips], slices: [part.first_slice, part.slices], planes: [plane, 1] }
    }

    fn within(self, tex: &Tex) -> Range {
        let cut = |[first, count]: [u32; 2], of: u32| {
            let first = first.min(of);
            [first, count.min(of - first)]
        };
        let [m, s, p] = shape(tex);
        Range { mips: cut(self.mips, m), slices: cut(self.slices, s), planes: cut(self.planes, p) }
    }

    /// The numbers of its subresources in a texture of `mips` levels and `slices` slices.
    fn each(self, mips: u32, slices: u32) -> impl Iterator<Item = usize> {
        let run = |[first, count]: [u32; 2]| first..first + count;
        run(self.planes).flat_map(move |p| run(self.slices).flat_map(move |s| run(self.mips).map(move |m| (m + mips * (s + slices * p)) as usize)))
    }

    fn api(self) -> D3D12_BARRIER_SUBRESOURCE_RANGE {
        D3D12_BARRIER_SUBRESOURCE_RANGE {
            IndexOrFirstMipLevel: self.mips[0],
            NumMipLevels: self.mips[1],
            FirstArraySlice: self.slices[0],
            NumArraySlices: self.slices[1],
            FirstPlane: self.planes[0],
            NumPlanes: self.planes[1],
        }
    }
}

struct State {
    tex: Arc<Tex>,
    /// Of each subresource: the layout it has, and the one the engine said.
    now: Box<[Layout]>,
    want: Box<[Layout]>,
    /// Raw pointers of lazily created twins that were actually handed over into `Layout::Written`.
    handed_twins: [usize; 2],
    /// The list being recorded may write it.
    wrote: bool,
}

/// A bound target: the texture, its part and the layout it must have.
#[derive(Clone)]
pub(crate) struct Bound {
    pub(crate) tex: Arc<Tex>,
    pub(crate) range: Range,
    pub(crate) layout: Layout,
}

impl Bound {
    /// For people.
    pub(crate) fn says(&self) -> String {
        format!("tex{}:{:?}", self.tex.id, self.layout)
    }
}

/// One texture barrier to come. Of a depth texture whose twins shaders write ([`Tex::twins`]), [`Layout::Written`] is the twins': the texture
/// itself is at home meanwhile, and the texels go to the other side when that one is next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Change {
    resource: usize,
    /// What shaders write in place of each of its planes (0: the texture has none such).
    twins: [usize; 2],
    /// The levels and slices there are.
    of: [u32; 2],
    from: Layout,
    to: Layout,
    /// `None`: all of it.
    range: Option<Range>,
}

/// The texture barriers to come. Those of one batch go into one call, in no order; what changes a part a second time waits for the next.
#[derive(Default)]
struct Pending {
    changes: Vec<Change>,
    /// Where the last batch begins, and those before it.
    batch: usize,
    before: Vec<usize>,
}

impl Pending {
    /// `true`: two changes of a part took each other back, but what was written between must still be seen.
    fn push(&mut self, c: Change) -> bool {
        if let Some(i) = self.changes[self.batch..].iter().position(|o| o.resource == c.resource && o.meets(&c)) {
            let i = self.batch + i;
            if self.changes[i].range == c.range {
                debug_assert_eq!(self.changes[i].to, c.from);
                self.changes[i].to = c.to;
                for p in 0..2 {
                    if c.twins[p] != 0 {
                        self.changes[i].twins[p] = c.twins[p];
                    }
                }
                if self.changes[i].from == c.to {
                    let mid = c.from;
                    self.changes.swap_remove(i);
                    return cancels_write(mid);
                }
                return false;
            }
            self.before.push(self.batch);
            self.batch = self.changes.len();
        }
        self.changes.push(c);
        false
    }
}

/// Returns whether cancelling a `A -> mid -> A` layout pair still requires a memory barrier.
/// Only `DepthRead` is strictly read-only; all other layouts (including `Home`, where copies can write) stay conservative.
fn cancels_write(mid: Layout) -> bool {
    mid != Layout::DepthRead
}

/// One texture barrier.
fn barrier(resource: usize, from: Layout, to: Layout, range: Option<Range>) -> D3D12_TEXTURE_BARRIER {
    let ((before, wrote), (after, does)) = (from.uses(), to.uses());
    D3D12_TEXTURE_BARRIER {
        SyncBefore: before,
        SyncAfter: after,
        AccessBefore: wrote,
        AccessAfter: does,
        LayoutBefore: from.api(),
        LayoutAfter: to.api(),
        // SAFETY: the texture's own pointer, which its state keeps alive; it is only lent (nothing counts it).
        pResource: unsafe { std::mem::transmute::<usize, std::mem::ManuallyDrop<Option<ID3D12Resource>>>(resource) },
        Subresources: range.map_or(D3D12_BARRIER_SUBRESOURCE_RANGE { IndexOrFirstMipLevel: u32::MAX, ..Default::default() }, Range::api),
        Flags: D3D12_TEXTURE_BARRIER_FLAG_NONE,
    }
}

/// One call's barriers: everything written so far is seen (`memory`), and these layouts change.
fn put(list: &ID3D12GraphicsCommandList7, memory: bool, textures: &[D3D12_TEXTURE_BARRIER]) -> bool {
    if !memory && textures.is_empty() {
        return false;
    }
    let all = D3D12_GLOBAL_BARRIER {
        SyncBefore: D3D12_BARRIER_SYNC_ALL,
        SyncAfter: D3D12_BARRIER_SYNC_ALL,
        AccessBefore: D3D12_BARRIER_ACCESS_COMMON,
        AccessAfter: D3D12_BARRIER_ACCESS_COMMON,
    };
    let group = |kind, n, anonymous| D3D12_BARRIER_GROUP { Type: kind, NumBarriers: n, Anonymous: anonymous };
    let global = group(D3D12_BARRIER_TYPE_GLOBAL, 1, D3D12_BARRIER_GROUP_0 { pGlobalBarriers: &all });
    let texture = group(D3D12_BARRIER_TYPE_TEXTURE, textures.len() as u32, D3D12_BARRIER_GROUP_0 { pTextureBarriers: textures.as_ptr() });
    let groups = [global, texture];
    // SAFETY: the arrays live for the call, the textures in the tracker's states.
    unsafe {
        match (memory, !textures.is_empty()) {
            (true, true) => list.Barrier(&groups),
            (true, false) => list.Barrier(&groups[..1]),
            (false, true) => list.Barrier(&groups[1..]),
            (false, false) => unreachable!(),
        }
    }
    true
}

/// Copies the parts of a texture whose twins take over, or give back.
fn hand_over(list: &ID3D12GraphicsCommandList7, c: &Change) {
    let [mips, slices] = c.of;
    for i in c.parts().each(mips, slices) {
        let (plane, of_plane) = (i as u32 / (mips * slices), i as u32 % (mips * slices));
        let twin_ptr = c.twins[plane as usize];
        if twin_ptr == 0 {
            continue;
        }
        let place = |resource: usize, part: u32| D3D12_TEXTURE_COPY_LOCATION {
            // SAFETY: as in [`barrier`].
            pResource: unsafe { std::mem::transmute::<usize, std::mem::ManuallyDrop<Option<ID3D12Resource>>>(resource) },
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: part },
        };
        // (A twin has the one plane it stands for.)
        let (own, twin) = (place(c.resource, i as u32), place(twin_ptr, of_plane));
        let (to, from) = if c.to == Layout::Written { (twin, own) } else { (own, twin) };
        // SAFETY: a plane and a texture of the same shape and family, both at home.
        unsafe { list.CopyTextureRegion(&to, 0, 0, 0, &from, None) };
    }
}

impl Change {
    /// It hands the texels to the twins or back.
    fn hands_over(&self) -> bool {
        if (self.from == Layout::Written) == (self.to == Layout::Written) {
            return false;
        }
        let p = self.parts().planes;
        (p[0]..p[0] + p[1]).any(|plane| self.twins[plane as usize] != 0)
    }

    /// The part it is of, of a texture with twins.
    fn parts(&self) -> Range {
        let planes = match self.twins {
            [0, 0] => [0, 0],
            [_, 0] => [0, 1],
            [0, _] => [1, 1],
            [_, _] => [0, 2],
        };
        self.range.unwrap_or(Range { mips: [0, self.of[0]], slices: [0, self.of[1]], planes })
    }

    /// The barriers of the twins for its part.
    fn of_twins(&self, from: Layout, to: Layout) -> impl Iterator<Item = D3D12_TEXTURE_BARRIER> {
        let (twins, of, parts) = (self.twins, self.range, self.parts());
        (parts.planes[0]..parts.planes[0] + parts.planes[1])
            .filter(move |&plane| twins[plane as usize] != 0)
            .map(move |plane| barrier(twins[plane as usize], from, to, of.map(|r| Range { planes: [0, 1], ..r })))
    }

    /// Whether the two have a subresource in common (of the same texture).
    fn meets(&self, other: &Change) -> bool {
        let (Some(a), Some(b)) = (self.range, other.range) else { return true };
        let runs = [(a.mips, b.mips), (a.slices, b.slices), (a.planes, b.planes)];
        runs.iter().all(|(x, y)| x[0] < y[0] + y[1] && y[0] < x[0] + x[1])
    }
}

/// Since the start (one recorder's).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Counts {
    pub(crate) emitted: u64,
    pub(crate) textures: u64,
    pub(crate) entered: u64,
    /// Parts of depth textures copied to what shaders write, or back.
    pub(crate) handed: u64,
}

/// See the module. One for each context.
#[derive(Default)]
pub(crate) struct Tracker {
    states: Map<u32, State>,
    bound: Vec<Bound>,
    /// The bound targets are in their layouts.
    settled: bool,
    pending: Pending,
    /// Texture IDs whose `want` asked for `Written` while at least one plane's lazy twin did not exist yet.
    waiting_twins: Vec<u32>,
    /// What was written before must be seen by what comes.
    memory: bool,
    /// `leave()` asked for a closing `SYNC_ALL` barrier that `emit()` has not flushed yet.
    left_pending: bool,
    /// `leave()` + `emit()` just flushed `SYNC_ALL` at the end of the previous list on this queue.
    left_synced: bool,
    /// Scratch lists of barriers and batch coalescing, kept between emits to avoid per-batch heap allocs.
    before: Vec<D3D12_TEXTURE_BARRIER>,
    after: Vec<D3D12_TEXTURE_BARRIER>,
    batch: Vec<Change>,
    scratch: Vec<Change>,
    pub(crate) counts: Counts,
}

/// Merges contiguous non-overlapping subresource changes sharing `(resource, twins, from, to)` inside a single barrier batch.
fn coalesce_changes(changes: &mut Vec<Change>, out: &mut Vec<Change>) {
    if changes.len() < 2 {
        return;
    }
    let key = |c: &Change| (c.resource, c.twins, c.from as u8, c.to as u8);
    // Pass 1: merge contiguous mips within identical (planes, slices).
    changes.sort_unstable_by_key(|c| (key(c), c.range.is_none(), c.range.map(|r| (r.planes, r.slices, r.mips))));
    out.clear();
    for c in changes.drain(..) {
        if let (Some(prev), Some(cr)) = (out.last_mut(), c.range)
            && key(prev) == key(&c)
            && let Some(pr) = &mut prev.range
            && pr.planes == cr.planes
            && pr.slices == cr.slices
            && pr.mips[0] + pr.mips[1] == cr.mips[0]
        {
            pr.mips[1] += cr.mips[1];
        } else {
            out.push(c);
        }
    }
    // Pass 2: merge contiguous slices with identical (planes, mips).
    out.sort_unstable_by_key(|c| (key(c), c.range.is_none(), c.range.map(|r| (r.planes, r.mips, r.slices))));
    for c in out.drain(..) {
        if let (Some(prev), Some(cr)) = (changes.last_mut(), c.range)
            && key(prev) == key(&c)
            && let Some(pr) = &mut prev.range
            && pr.planes == cr.planes
            && pr.mips == cr.mips
            && pr.slices[0] + pr.slices[1] == cr.slices[0]
        {
            pr.slices[1] += cr.slices[1];
        } else {
            changes.push(c);
        }
    }
    // Pass 3: merge contiguous planes with identical (mips, slices).
    changes.sort_unstable_by_key(|c| (key(c), c.range.is_none(), c.range.map(|r| (r.mips, r.slices, r.planes))));
    for c in changes.drain(..) {
        if let (Some(prev), Some(cr)) = (out.last_mut(), c.range)
            && key(prev) == key(&c)
            && let Some(pr) = &mut prev.range
            && pr.mips == cr.mips
            && pr.slices == cr.slices
            && pr.planes[0] + pr.planes[1] == cr.planes[0]
        {
            pr.planes[1] += cr.planes[1];
        } else {
            out.push(c);
        }
    }
    std::mem::swap(changes, out);
}

impl Tracker {
    /// Changes the layout of a part: one barrier where all of it was in one layout, else one for each subresource.
    /// `mark_wrote`: `false` for read-only/restore transitions (`visit`, `after_visit`, `back`) so `rows_in_place` cannot self-re-enqueue.
    fn turn(pending: &mut Pending, memory: &mut bool, waiting_twins: &mut Vec<u32>, state: &mut State, range: Range, mark_wrote: bool, to: impl Fn(&[Layout], usize) -> Layout) {
        let [mips, slices, planes] = shape(&state.tex);
        let plane_len = (mips * slices) as usize;
        let resource = windows::core::Interface::as_raw(&state.tex.resource) as usize;
        let of = [mips, slices];
        let can_twin = state.tex.can_have_twins();
        if !can_twin {
            let mut each = range.each(mips, slices);
            let Some(first) = each.next() else { return };
            if mark_wrote {
                state.wrote |= range.each(mips, slices).any(|i| to(&state.want, i) != Layout::Home);
            }
            let (from, target) = (state.now[first], to(&state.want, first));
            let alike = each.all(|i| state.now[i] == from && to(&state.want, i) == target);
            if alike {
                if from != target {
                    let whole = range == Range::whole(&state.tex);
                    *memory |= pending.push(Change { resource, twins: [0, 0], of, from, to: target, range: (!whole).then_some(range) });
                    range.each(mips, slices).for_each(|i| state.now[i] = target);
                }
                return;
            }
            for i in range.each(mips, slices) {
                let (from, to) = (state.now[i], to(&state.want, i));
                if from != to {
                    *memory |= pending.push(Change { resource, twins: [0, 0], of, from, to, range: Some(Range::one(i as u32, mips, slices)) });
                    state.now[i] = to;
                }
            }
            return;
        }
        // Per-plane lazy twin handling: never transition the base depth texture to `LAYOUT_UNORDERED_ACCESS`,
        // and only transition/copy back twins that were actually handed over (`state.handed_twins`).
        let mut need_wait = false;
        let mut left_written = false;
        for i in range.each(mips, slices) {
            let p = i / plane_len;
            let from = state.now[i];
            let mut target = to(&state.want, i);
            if target == Layout::Written && from != Layout::Written {
                let raw = state.tex.twin_raw(p as u32);
                if raw == 0 {
                    // Stay at Home (or leave current non-Written layout alone if already Home).
                    need_wait = true;
                    if from == Layout::Home {
                        continue;
                    }
                    target = Layout::Home;
                } else {
                    if mark_wrote {
                        state.wrote = true;
                    }
                    let mut twins = [0, 0];
                    twins[p] = raw;
                    state.handed_twins[p] = raw;
                    *memory |= pending.push(Change { resource, twins, of, from, to: Layout::Written, range: Some(Range::one(i as u32, mips, slices)) });
                    state.now[i] = Layout::Written;
                    continue;
                }
            }
            if from == Layout::Written && target != Layout::Written {
                left_written = true;
                let twins = state.handed_twins;
                *memory |= pending.push(Change { resource, twins, of, from, to: target, range: Some(Range::one(i as u32, mips, slices)) });
                state.now[i] = target;
                continue;
            }
            if mark_wrote && target != Layout::Home {
                state.wrote = true;
            }
            if from != target {
                *memory |= pending.push(Change { resource, twins: [0, 0], of, from, to: target, range: Some(Range::one(i as u32, mips, slices)) });
                state.now[i] = target;
            }
        }
        if left_written {
            for p in 0..planes.min(2) as usize {
                let start = p * plane_len;
                let end = (start + plane_len).min(state.now.len());
                if !state.now[start..end].contains(&Layout::Written) {
                    state.handed_twins[p] = 0;
                }
            }
        }
        if need_wait && !waiting_twins.contains(&state.tex.id) {
            waiting_twins.push(state.tex.id);
        }
    }

    fn entry(&mut self, tex: &Arc<Tex>) -> &mut State {
        self.states.entry(tex.id).or_insert_with(|| {
            tex.touch();
            let n = shape(tex).iter().product::<u32>() as usize;
            State { tex: tex.clone(), now: vec![Layout::Home; n].into(), want: vec![Layout::Home; n].into(), handed_twins: [0, 0], wrote: false }
        })
    }

    /// The engine says how a part of a texture is used from here on: shaders write it, or not. `now`: the change is due (a list of ours is
    /// being recorded, and it is no target the part becomes, which binding it sees to).
    /// Returns `true` when every subresource in `range` transitions away from `Layout::Written` directly (no twin hand-over), covering UAV visibility without a global barrier.
    pub(crate) fn state(&mut self, tex: &Arc<Tex>, range: Range, written: bool, now: bool) -> bool {
        let to = if written && tex.written() { Layout::Written } else { Layout::Home };
        if to == Layout::Home && !self.states.contains_key(&tex.id) {
            return false;
        }
        let [mips, slices, _] = shape(tex);
        let state = self.entry(tex);
        let mut any = false;
        let leaves_written = now
            && to != Layout::Written
            && !state.tex.can_have_twins()
            && range.each(mips, slices).all(|i| {
                any = true;
                state.now[i] == Layout::Written
            })
            && any;
        range.each(mips, slices).for_each(|i| state.want[i] = to);
        if now {
            Self::turn(&mut self.pending, &mut self.memory, &mut self.waiting_twins, self.states.get_mut(&tex.id).expect("just there"), range, written, |_, _| to);
        }
        if self.bound.iter().any(|b| b.tex.id == tex.id) {
            self.settled = false;
        }
        leaves_written
    }

    /// What was written before is seen by what comes.
    pub(crate) fn memory(&mut self) {
        self.memory = true;
    }

    /// The next draw's targets. (Told again for every draw: nothing to do as long as they are the same and nothing moved them.)
    pub(crate) fn bind(&mut self, targets: &[Bound]) {
        let same = self.bound.len() == targets.len()
            && self.bound.iter().zip(targets).all(|(a, b)| a.tex.id == b.tex.id && a.range == b.range && a.layout == b.layout);
        if same && self.settled {
            return;
        }
        if !same {
            // What is no target any more goes back; what stays one keeps its layout.
            let before = std::mem::take(&mut self.bound);
            for b in before.iter().filter(|b| !targets.iter().any(|t| t.tex.id == b.tex.id && t.range == b.range)) {
                self.back(b);
            }
            self.bound = targets.to_vec();
        }
        for b in targets {
            self.entry(&b.tex);
            let state = self.states.get_mut(&b.tex.id).expect("just there");
            Self::turn(&mut self.pending, &mut self.memory, &mut self.waiting_twins, state, b.range, true, |_, _| b.layout);
        }
        self.settled = true;
    }

    /// Nothing is drawn into for now: targets go back to what the engine said of them.
    #[cfg(test)]
    pub(crate) fn unbind(&mut self) {
        for b in std::mem::take(&mut self.bound) {
            self.back(&b);
        }
        self.settled = false;
    }

    fn back(&mut self, b: &Bound) {
        if let Some(state) = self.states.get_mut(&b.tex.id) {
            Self::turn(&mut self.pending, &mut self.memory, &mut self.waiting_twins, state, b.range, false, |want, i| want[i]);
        }
    }

    /// A command of ours (a copy) takes the part at home; [`Self::after_visit`] says that it is over.
    pub(crate) fn visit(&mut self, tex: &Arc<Tex>, range: Range) {
        tex.touch();
        if let Some(state) = self.states.get_mut(&tex.id) {
            Self::turn(&mut self.pending, &mut self.memory, &mut self.waiting_twins, state, range, false, |_, _| Layout::Home);
        }
    }

    /// What was at home for a command goes back to what the engine said.
    pub(crate) fn after_visit(&mut self, tex: &Arc<Tex>, range: Range) {
        if let Some(state) = self.states.get_mut(&tex.id) {
            Self::turn(&mut self.pending, &mut self.memory, &mut self.waiting_twins, state, range, false, |want, i| want[i]);
        }
        if self.bound.iter().any(|b| b.tex.id == tex.id) {
            self.settled = false;
        }
    }

    /// The list being recorded copies something into the texture.
    pub(crate) fn wrote(&mut self, tex: &Arc<Tex>) {
        if tex.in_place.is_some() {
            self.entry(tex).wrote = true;
        }
    }

    /// The textures the list may have written so far (since this was last asked) that the title's processor reads in place ([`Tex::in_place`]).
    pub(crate) fn written(&mut self) -> Vec<Arc<Tex>> {
        let read = |s: &mut State| (std::mem::take(&mut s.wrote) && s.tex.in_place.is_some()).then(|| s.tex.clone());
        self.states.values_mut().filter_map(read).collect()
    }

    /// A list begins: what the engine said of textures in this segment holds for it too.
    pub(crate) fn enter(&mut self) {
        self.memory = !std::mem::take(&mut self.left_synced);
        self.left_pending = false;
        self.settled = false;
        debug_assert!(self.pending.changes.is_empty());
        for state in self.states.values_mut() {
            if state.want.iter().any(|w| *w != Layout::Home) {
                self.counts.entered += 1;
                let whole = Range::whole(&state.tex);
                Self::turn(&mut self.pending, &mut self.memory, &mut self.waiting_twins, state, whole, true, |want, i| want[i]);
            }
        }
    }

    /// A list ends: everything goes home. Its [`Self::written`].
    pub(crate) fn leave(&mut self) -> Vec<Arc<Tex>> {
        let written = self.written();
        self.bound.clear();
        self.waiting_twins.clear();
        self.settled = false;
        self.memory = true;
        self.left_pending = true;
        for state in self.states.values_mut() {
            let whole = Range::whole(&state.tex);
            Self::turn(&mut self.pending, &mut self.memory, &mut self.waiting_twins, state, whole, false, |_, _| Layout::Home);
        }
        written
    }

    /// Nothing recorded in the list is worth running: it is as if it had not begun (nothing was sent, everything is at home).
    pub(crate) fn forget(&mut self) {
        self.pending.changes.clear();
        self.pending.before.clear();
        self.pending.batch = 0;
        self.waiting_twins.clear();
        self.memory = false;
        self.left_pending = false;
        self.left_synced = false;
    }

    /// The textures that left home in this segment.
    pub(crate) fn seen(&self) -> Vec<Arc<Tex>> {
        self.states.values().map(|s| s.tex.clone()).collect()
    }

    /// A segment of the engine's ended (no list is open): it says anew what it wants of a texture from here on.
    pub(crate) fn segment(&mut self) {
        debug_assert!(self.states.values().all(|s| s.now.iter().all(|l| *l == Layout::Home) && s.handed_twins == [0, 0]));
        self.waiting_twins.clear();
        self.states.clear();
        self.left_pending = false;
        self.left_synced = false;
    }

    /// Promotes waiting subresources whose lazy twin was created between `state(..., true, true)` and `emit()` (e.g. inside `Views::own`).
    fn sync_twins(&mut self) {
        if self.waiting_twins.is_empty() {
            return;
        }
        let waiting = std::mem::take(&mut self.waiting_twins);
        for id in waiting {
            let Some(state) = self.states.get_mut(&id) else { continue };
            let [mips, slices, _] = shape(&state.tex);
            let plane_len = (mips * slices) as usize;
            let resource = windows::core::Interface::as_raw(&state.tex.resource) as usize;
            let of = [mips, slices];
            let mut still_waiting = false;
            for i in 0..state.want.len() {
                if state.want[i] != Layout::Written || state.now[i] != Layout::Home {
                    continue;
                }
                let p = i / plane_len;
                let raw = state.tex.twin_raw(p as u32);
                if raw == 0 {
                    still_waiting = true;
                    continue;
                }
                let mut twins = [0, 0];
                twins[p] = raw;
                state.handed_twins[p] = raw;
                state.wrote = true;
                self.memory |= self.pending.push(Change { resource, twins, of, from: Layout::Home, to: Layout::Written, range: Some(Range::one(i as u32, mips, slices)) });
                state.now[i] = Layout::Written;
            }
            if still_waiting {
                self.waiting_twins.push(id);
            }
        }
    }

    /// Whether a texture is written by shaders as far as the engine said (for the log).
    #[cfg(test)]
    fn layout(&self, tex: &Tex, subresource: usize) -> Layout {
        self.states.get(&tex.id).map_or(Layout::Home, |s| s.now[subresource])
    }

    /// Puts the barriers that wait into the list.
    pub(crate) fn emit(&mut self, list: &ID3D12GraphicsCommandList7) {
        self.sync_twins();
        if self.pending.changes.is_empty() {
            if self.memory {
                let emitted = put(list, true, &[]);
                self.counts.emitted += u64::from(emitted);
                self.memory = false;
                self.left_synced = emitted && std::mem::take(&mut self.left_pending);
                self.left_pending = false;
                self.pending.before.clear();
                self.pending.batch = 0;
            }
            return;
        }
        let changes = std::mem::take(&mut self.pending.changes);
        let mut starts = std::mem::take(&mut self.pending.before);
        starts.push(self.pending.batch);
        let mut before = std::mem::take(&mut self.before);
        let mut after = std::mem::take(&mut self.after);
        let mut batch = std::mem::take(&mut self.batch);
        let mut scratch = std::mem::take(&mut self.scratch);
        for (n, &from) in starts.iter().enumerate() {
            batch.clear();
            batch.extend_from_slice(&changes[from..starts.get(n + 1).copied().unwrap_or(changes.len())]);
            coalesce_changes(&mut batch, &mut scratch);
            let of = &batch;
            // What hands texels to twins or back has the copy between two barriers: both sides at home, then where they go.
            before.clear();
            after.clear();
            for c in of {
                if !c.hands_over() {
                    before.push(barrier(c.resource, c.from, c.to, c.range));
                    continue;
                }
                match (c.from, c.to) {
                    (Layout::Written, to) => {
                        before.extend(c.of_twins(Layout::Written, Layout::Home));
                        if to != Layout::Home {
                            after.push(barrier(c.resource, Layout::Home, to, c.range));
                        }
                    }
                    (from, _) => {
                        if from != Layout::Home {
                            before.push(barrier(c.resource, from, Layout::Home, c.range));
                        }
                        after.extend(c.of_twins(Layout::Home, Layout::Written));
                    }
                }
            }
            let hands = of.iter().filter(|c| c.hands_over()).count() as u64;
            self.counts.emitted += u64::from(put(list, self.memory && n == 0 || hands != 0, &before));
            if hands != 0 {
                of.iter().filter(|c| c.hands_over()).for_each(|c| hand_over(list, c));
                self.counts.handed += hands;
                self.counts.emitted += u64::from(put(list, true, &after));
            }
        }
        self.before = before;
        self.after = after;
        self.batch = batch;
        self.scratch = scratch;
        self.counts.textures += changes.len() as u64;
        self.left_synced = self.memory && std::mem::take(&mut self.left_pending);
        self.left_pending = false;
        self.memory = false;
        self.pending.batch = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::testgpu::Gpu;
    use crate::render::textures::{DEPTH, Shape, TARGET, Textures, UNORDERED};

    fn texture(textures: &Textures, mips: u32, slices: u32, format: u32, flags: u32) -> Arc<Tex> {
        Arc::new(textures.make(Shape { dimension: 3, width: 64, height: 64, depth: slices, mips, format, samples: 1, flags }).expect("a texture"))
    }

    #[test]
    fn the_engines_short_ranges_and_barriers_name_the_same_parts() {
        let Some(gpu) = Gpu::get() else { return };
        let textures = Textures::new(&gpu.device).expect("textures");
        let t = texture(&textures, 5, 3, 28, TARGET);
        let r = |mips, slices, planes| Range { mips, slices, planes };
        assert_eq!(Range::of_engine([0xffff, 0xffff, 0xffff], &t), r([0, 5], [0, 3], [0, 1]));
        // Level 2 to 3 of slice 1.
        assert_eq!(Range::of_engine([2 | 1 << 5, 2 | 1 << 5, 0x5003], &t), r([2, 2], [1, 1], [0, 1]));
        assert_eq!(Range::of_barrier([2, 2, 1, 1, 0, 1], &t), r([2, 2], [1, 1], [0, 1]));
        assert_eq!(Range::of_barrier([u32::MAX, 0, 0, 0, 0, 0], &t), Range::whole(&t));
        assert_eq!(Range::of_barrier([7, 0, 0, 0, 0, 0], &t), r([2, 1], [1, 1], [0, 1]));
        // Past the end: what there is of it.
        assert_eq!(Range::of_barrier([4, 9, 2, 9, 0, 9], &t), r([4, 1], [2, 1], [0, 1]));
        assert_eq!(r([1, 2], [1, 2], [0, 1]).each(5, 3).collect::<Vec<_>>(), [6, 7, 11, 12]);
    }

    /// Goes through what a frame does to textures; the debug layer checks every barrier against the ones before it.
    #[test]
    fn textures_leave_home_and_come_back_with_barriers_the_card_takes() {
        let Some(gpu) = Gpu::get() else { return };
        let textures = Textures::new(&gpu.device).expect("textures");
        let colour = texture(&textures, 4, 2, 28, TARGET | UNORDERED);
        let other = texture(&textures, 1, 1, 10, TARGET);
        let depth = texture(&textures, 1, 1, 45, DEPTH);
        let mut t = Tracker::default();
        let target = |tex: &Arc<Tex>, range, layout| Bound { tex: tex.clone(), range, layout };
        let level = |m| Range { mips: [m, 1], slices: [0, 1], planes: [0, 1] };
        let work = crate::render::testgpu::committed(&gpu.device, D3D12_HEAP_TYPE_DEFAULT, 256, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS);
        // (The second time level 3 is written already, so its neighbours change one by one, and level 2 in the barrier that waits for it.)
        for calls in [4, 2] {
            t.enter();
            gpu.run(|l| {
                // (A list of barriers alone is something the debug layer remarks on.)
                // SAFETY: a buffer of ours that outlives the run.
                unsafe { l.WriteBufferImmediate(1, &D3D12_WRITEBUFFERIMMEDIATE_PARAMETER { Dest: work.GetGPUVirtualAddress(), Value: 1 }, None) };
                // Shaders write two levels, one is then drawn into and back.
                t.state(&colour, Range { mips: [1, 2], slices: [0, 2], planes: [0, 1] }, true, true);
                t.emit(l);
                assert_eq!((t.layout(&colour, 0), t.layout(&colour, 1), t.layout(&colour, 6)), (Layout::Home, Layout::Written, Layout::Written));
                let planes = |p| Range { mips: [0, 1], slices: [0, 1], planes: [p, 1] };
                let first = [target(&colour, level(1), Layout::Target), target(&depth, planes(0), Layout::DepthRead), target(&depth, planes(1), Layout::Depth)];
                t.bind(&first);
                t.emit(l);
                let before = t.counts.textures;
                t.bind(&first);
                t.emit(l);
                assert_eq!((t.counts.textures, t.layout(&colour, 1)), (before, Layout::Target), "the same targets again cost nothing");
                // The engine reads the level while it is still bound; the next draw takes it back.
                t.state(&colour, level(1), false, true);
                t.emit(l);
                assert_eq!(t.layout(&colour, 1), Layout::Home);
                t.bind(&first);
                t.emit(l);
                assert_eq!(t.layout(&colour, 1), Layout::Target);
                // Another target: the first goes to what was said last, depth stays.
                t.bind(&[target(&other, Range::whole(&other), Layout::Target), first[1].clone(), first[2].clone()]);
                t.emit(l);
                assert_eq!((t.layout(&colour, 1), t.layout(&colour, 2), t.layout(&depth, 0)), (Layout::Home, Layout::Written, Layout::DepthRead));
                t.unbind();
                t.emit(l);
                assert_eq!((t.layout(&other, 0), t.layout(&depth, 1)), (Layout::Home, Layout::Home));
                // Changed twice before a command: one barrier where it is the same part, two calls where it is not.
                let before = (t.counts.emitted, t.counts.textures);
                t.state(&colour, level(2), false, true);
                t.bind(&[target(&colour, level(2), Layout::Target)]);
                t.emit(l);
                assert_eq!((t.counts.emitted - before.0, t.counts.textures - before.1), (1, 1));
                t.unbind();
                t.state(&colour, Range { mips: [1, 3], slices: [0, 1], planes: [0, 1] }, true, true);
                t.visit(&colour, level(2));
                t.emit(l);
                assert_eq!((t.counts.emitted - before.0, t.layout(&colour, 2), t.layout(&colour, 3)), (calls, Layout::Home, Layout::Written));
                t.after_visit(&colour, level(2));
                t.emit(l);
                assert_eq!(t.layout(&colour, 2), Layout::Written);
                t.leave();
                t.emit(l);
            });
            assert!((0..8).all(|i| t.layout(&colour, i) == Layout::Home), "everything is home at the end of a list");
        }
        // The second list began with what shaders write; a new segment does not.
        assert_eq!(t.counts.entered, 1);
        t.segment();
        t.enter();
        assert!(t.pending.changes.is_empty() && t.memory);
        // Without a list only the wish is noted.
        t.state(&colour, level(3), true, false);
        assert!(t.pending.changes.is_empty());
        t.enter();
        assert_eq!(t.pending.changes.len(), 1);
        let said = gpu.complaints();
        assert!(said.is_empty(), "{}", said.join(" | "));
    }

    /// The card has no depth texture that shaders write: the texels go to another one, and come back when something else is next.
    #[test]
    fn what_shaders_write_of_a_depth_texture_goes_there_and_comes_back() {
        const ROW: u64 = 256;
        const SLICE: u64 = 64 * ROW;
        let Some(gpu) = Gpu::get() else { return };
        let device = &gpu.device;
        let textures = Textures::new(device).expect("textures");
        let tex = texture(&textures, 1, 3, 53, DEPTH | UNORDERED);
        let twin = textures.ensure_twin(&tex, 0).expect("one for shaders to write").clone();
        let bytes = crate::render::testgpu::committed(device, D3D12_HEAP_TYPE_DEFAULT, 6 * SLICE, D3D12_RESOURCE_FLAG_NONE);
        let texels: Vec<u8> = (0..3 * SLICE / 2).flat_map(|i| ((i * 37 + 11) as u16).to_le_bytes()).collect();
        gpu.write_buffer(&bytes, 0, &texels);
        let slice = |s| Range { mips: [0, 1], slices: [s, 1], planes: [0, 1] };
        let lent = |r: &ID3D12Resource| std::mem::ManuallyDrop::new(Some(r.clone()));
        let texel_side = |s: u32| D3D12_TEXTURE_COPY_LOCATION {
            pResource: lent(&tex.resource),
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: s },
        };
        let byte_side = |at: u64| D3D12_TEXTURE_COPY_LOCATION {
            pResource: lent(&bytes),
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                    Offset: at,
                    Footprint: D3D12_SUBRESOURCE_FOOTPRINT { Format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT(53), Width: 64, Height: 64, Depth: 1, RowPitch: ROW as u32 },
                },
            },
        };
        // Views of what shaders write, one for each slice: where the processor finds them, and where the card does.
        // SAFETY: heaps of our own, views of a live texture.
        let (seen, plain, step) = unsafe {
            let heap = |flags| -> ID3D12DescriptorHeap {
                let desc = D3D12_DESCRIPTOR_HEAP_DESC { Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, NumDescriptors: 3, Flags: flags, NodeMask: 0 };
                device.CreateDescriptorHeap(&desc).expect("a heap")
            };
            let (seen, plain) = (heap(D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE), heap(D3D12_DESCRIPTOR_HEAP_FLAG_NONE));
            let step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
            for s in 0..3 {
                let asked = [57, 5, 0, s, 1, 0, 0, 0, 0, 0];
                let (w, _) = tex.view(Some(&asked), true).expect("a view for shaders to write");
                let w = crate::render::textures::as_desc::<D3D12_UNORDERED_ACCESS_VIEW_DESC, 10>(&w);
                for h in [&seen, &plain] {
                    let at = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: h.GetCPUDescriptorHandleForHeapStart().ptr + (s * step) as usize };
                    device.CreateUnorderedAccessView(tex.viewed(true, 0), None, Some(&w), at);
                }
            }
            (seen, plain, step)
        };
        let write = |l: &ID3D12GraphicsCommandList7, s: u32, value: u32| {
            // SAFETY: the views just made; the heap stays until the work is done.
            unsafe {
                l.SetDescriptorHeaps(&[Some(seen.clone())]);
                let card = D3D12_GPU_DESCRIPTOR_HANDLE { ptr: seen.GetGPUDescriptorHandleForHeapStart().ptr + u64::from(s * step) };
                let here = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: plain.GetCPUDescriptorHandleForHeapStart().ptr + (s * step) as usize };
                l.ClearUnorderedAccessViewUint(card, here, &twin, &[value; 4], &[]);
            }
        };
        let mut t = Tracker::default();
        t.enter();
        gpu.run(|l| {
            t.emit(l);
            // SAFETY: whole slices, both sides at home.
            (0..3).for_each(|s| unsafe { l.CopyTextureRegion(&texel_side(s), 0, 0, 0, &byte_side(u64::from(s) * SLICE), None) });
            t.memory();
            // Slice 1: from home and home again.
            t.state(&tex, slice(1), true, true);
            t.emit(l);
            assert_eq!((t.counts.handed, t.layout(&tex, 1), t.layout(&tex, 0)), (1, Layout::Written, Layout::Home));
            write(l, 1, 0x1234);
            // Said twice before a command, there and back: nothing to do.
            t.state(&tex, slice(1), false, true);
            t.state(&tex, slice(1), true, true);
            t.memory();
            t.emit(l);
            assert_eq!(t.counts.handed, 1);
            t.state(&tex, slice(1), false, true);
            // Slice 2: a target, then written, then a target again, and home with the list's end.
            let target = [Bound { tex: tex.clone(), range: slice(2), layout: Layout::Depth }];
            t.bind(&target);
            t.emit(l);
            t.unbind();
            t.state(&tex, slice(2), true, true);
            t.emit(l);
            write(l, 2, 0x4321);
            t.state(&tex, slice(2), false, false);
            t.bind(&target);
            t.emit(l);
            assert_eq!((t.counts.handed, t.layout(&tex, 2)), (4, Layout::Depth));
            t.leave();
            t.emit(l);
        });
        let read_back = || {
            gpu.run(|l| {
                // SAFETY: as above.
                (0..3).for_each(|s| unsafe { l.CopyTextureRegion(&byte_side((3 + u64::from(s)) * SLICE), 0, 0, 0, &texel_side(s), None) });
            });
            let all = gpu.read_buffer(&bytes, 3 * SLICE, 3 * SLICE);
            // (Of each row what the texture has: 128 bytes.)
            move |s: u64, y: u64| all[(s * SLICE + y * ROW) as usize..][..128].to_vec()
        };
        let of = |value: u16| value.to_le_bytes().repeat(64);
        let row = read_back();
        for y in [0, 63] {
            assert_eq!(row(0, y), texels[(y * ROW) as usize..][..128], "nobody wrote the first slice");
            assert_eq!((row(1, y), row(2, y)), (of(0x1234), of(0x4321)));
        }
        // On a compute queue too.
        // SAFETY: objects of our own; the wait returns when the queue is done.
        unsafe {
            let queue: ID3D12CommandQueue =
                device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_COMPUTE, ..Default::default() }).expect("a queue");
            let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_COMPUTE).expect("an allocator");
            let l: ID3D12GraphicsCommandList7 = device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_COMPUTE, &allocator, None).expect("a list");
            t.segment();
            t.enter();
            t.state(&tex, slice(0), true, true);
            t.emit(&l);
            write(&l, 0, 0x777);
            t.leave();
            t.emit(&l);
            l.Close().expect("closed");
            queue.ExecuteCommandLists(&[Some(windows::core::Interface::cast(&l).expect("a list"))]);
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence");
            queue.Signal(&fence, 1).expect("a signal");
            fence.SetEventOnCompletion(1, Default::default()).expect("done");
        }
        let row = read_back();
        assert_eq!((row(0, 0), row(0, 63), row(1, 5), row(2, 5)), (of(0x777), of(0x777), of(0x1234), of(0x4321)));
        let said = gpu.complaints();
        assert!(said.is_empty(), "{}", said.join(" | "));
    }
    /// Depth with a stencil: compute programs write each half on its own, and the other one keeps what it has.
    #[test]
    fn both_halves_of_depth_with_a_stencil_go_there_and_come_back() {
        const ROW: u64 = 256;
        const PART: u64 = 64 * ROW;
        let Some(gpu) = Gpu::get() else { return };
        let device = &gpu.device;
        let textures = Textures::new(device).expect("textures");
        // Two slices; the parts in the buffer as the texture numbers them: depth, depth, stencil, stencil.
        let tex = texture(&textures, 1, 2, 118, DEPTH | UNORDERED);
        let bytes = crate::render::testgpu::committed(device, D3D12_HEAP_TYPE_DEFAULT, 8 * PART, D3D12_RESOURCE_FLAG_NONE);
        let mut first = vec![0u8; 4 * PART as usize];
        for i in 0..2 * PART as usize / 4 {
            first[4 * i..][..4].copy_from_slice(&((i % 9973) as f32 / 9973.0).to_le_bytes());
        }
        for (i, b) in first[2 * PART as usize..].iter_mut().enumerate() {
            *b = if i % 256 < 64 { (i * 7 / 3) as u8 } else { 0 };
        }
        gpu.write_buffer(&bytes, 0, &first);
        let lent = |r: &ID3D12Resource| std::mem::ManuallyDrop::new(Some(r.clone()));
        let texels = |part: u32| D3D12_TEXTURE_COPY_LOCATION {
            pResource: lent(&tex.resource),
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: part },
        };
        let place = |at: u64, part: u32| D3D12_TEXTURE_COPY_LOCATION {
            pResource: lent(&bytes),
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                    Offset: at + u64::from(part) * PART,
                    Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                        Format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT(if part < 2 { 39 } else { 60 }),
                        Width: 64,
                        Height: 64,
                        Depth: 1,
                        RowPitch: ROW as u32,
                    },
                },
            },
        };
        // The views compute programs write through: 16-bit numbers and bytes, as the engine asks for them.
        // SAFETY: heaps of our own, views of a live texture.
        let (seen, plain, step) = unsafe {
            let heap = |flags| -> ID3D12DescriptorHeap {
                let desc = D3D12_DESCRIPTOR_HEAP_DESC { Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, NumDescriptors: 4, Flags: flags, NodeMask: 0 };
                device.CreateDescriptorHeap(&desc).expect("a heap")
            };
            let (seen, plain) = (heap(D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE), heap(D3D12_DESCRIPTOR_HEAP_FLAG_NONE));
            let step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
            for part in 0..4 {
                let (slice, plane) = (part % 2, part / 2);
                let (w, of) = tex.view(Some(&[[56, 62][plane as usize], 5, 0, slice, 1, plane, 0, 0, 0, 0]), true).expect("a view");
                assert_eq!(of.plane, plane);
                let twin = textures.ensure_twin(&tex, plane).expect("lazy twin");
                let w = crate::render::textures::as_desc::<D3D12_UNORDERED_ACCESS_VIEW_DESC, 10>(&w);
                for h in [&seen, &plain] {
                    let at = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: h.GetCPUDescriptorHandleForHeapStart().ptr + (part * step) as usize };
                    device.CreateUnorderedAccessView(twin, None, Some(&w), at);
                }
            }
            (seen, plain, step)
        };
        // A kind of light, as the engine writes it down and compares it, and bits beside it.
        let kind = |k: u32| k as f32 * 1.525_902_2e-5;
        let write = |l: &ID3D12GraphicsCommandList7, part: u32, value: u32| {
            // SAFETY: the views just made; the heap stays until the work is done.
            unsafe {
                l.SetDescriptorHeaps(&[Some(seen.clone())]);
                let card = D3D12_GPU_DESCRIPTOR_HANDLE { ptr: seen.GetGPUDescriptorHandleForHeapStart().ptr + u64::from(part * step) };
                let here = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: plain.GetCPUDescriptorHandleForHeapStart().ptr + (part * step) as usize };
                if part < 2 {
                    l.ClearUnorderedAccessViewFloat(card, here, tex.viewed(true, 0), &[kind(value); 4], &[]);
                } else {
                    l.ClearUnorderedAccessViewUint(card, here, tex.viewed(true, 1), &[value; 4], &[]);
                }
            }
        };
        let read_back = || {
            gpu.run(|l| {
                // SAFETY: whole parts, both sides at home.
                (0..4).for_each(|p| unsafe { l.CopyTextureRegion(&place(4 * PART, p), 0, 0, 0, &texels(p), None) });
            });
            let all = gpu.read_buffer(&bytes, 4 * PART, 4 * PART);
            // (Of each row what the part has.)
            move |part: usize, y: usize| all[part * PART as usize + y * ROW as usize..][..if part < 2 { 256 } else { 64 }].to_vec()
        };
        let before = |part: usize, y: usize| first[part * PART as usize + y * ROW as usize..][..if part < 2 { 256 } else { 64 }].to_vec();
        let depth = |k: u32| kind(k).to_le_bytes().repeat(64);
        let mut t = Tracker::default();
        t.enter();
        gpu.run(|l| {
            t.emit(l);
            // SAFETY: whole parts, both sides at home.
            (0..4).for_each(|p| unsafe { l.CopyTextureRegion(&texels(p), 0, 0, 0, &place(0, p), None) });
            t.memory();
            // The stencil of the second slice alone, then both halves of the first.
            t.state(&tex, Range { mips: [0, 1], slices: [1, 1], planes: [1, 1] }, true, true);
            t.emit(l);
            assert_eq!((t.counts.handed, t.layout(&tex, 3), t.layout(&tex, 1)), (1, Layout::Written, Layout::Home));
            write(l, 3, 0x85);
            t.state(&tex, Range { mips: [0, 1], slices: [0, 1], planes: [0, 2] }, true, true);
            t.emit(l);
            write(l, 0, 3);
            write(l, 2, 7);
            t.leave();
            t.emit(l);
        });
        let row = read_back();
        for y in [0, 31, 63] {
            assert_eq!((row(0, y), row(2, y)), (depth(3), vec![7; 64]), "row {y}: both halves written");
            assert_eq!((row(1, y), row(3, y)), (before(1, y), vec![0x85; 64]), "row {y}: the stencil alone");
        }
        // All of it at once, of which one part is written, on its way to be a target that is only compared.
        t.segment();
        t.enter();
        gpu.run(|l| {
            t.state(&tex, Range::whole(&tex), true, true);
            t.emit(l);
            write(l, 1, 254);
            t.state(&tex, Range::whole(&tex), false, false);
            t.bind(&[Bound { tex: tex.clone(), range: Range::whole(&tex), layout: Layout::DepthRead }]);
            t.emit(l);
            assert_eq!(t.layout(&tex, 1), Layout::DepthRead);
            t.leave();
            t.emit(l);
        });
        let row = read_back();
        for y in [0, 63] {
            assert_eq!((row(0, y), row(1, y), row(2, y), row(3, y)), (depth(3), depth(254), vec![7; 64], vec![0x85; 64]), "row {y}");
        }
        let said = gpu.complaints();
        assert!(said.is_empty(), "{}", said.join(" | "));
    }

    #[test]
    fn coalesce_changes_merges_contiguous_mips_slices_and_planes() {
        let mk = |mips, slices, planes| Change {
            resource: 1,
            twins: [0, 0],
            of: [4, 2],
            from: Layout::Home,
            to: Layout::Written,
            range: Some(Range { mips, slices, planes }),
        };
        // Contiguous mips across two contiguous slices collapse to one 2D range.
        let mut batch = vec![
            mk([1, 1], [0, 1], [0, 1]),
            mk([0, 1], [0, 1], [0, 1]),
            mk([0, 2], [1, 1], [0, 1]),
            mk([0, 2], [0, 2], [1, 1]),
        ];
        let mut scratch = Vec::new();
        coalesce_changes(&mut batch, &mut scratch);
        assert_eq!(batch.len(), 1);
        assert_eq!(batch[0].range, Some(Range { mips: [0, 2], slices: [0, 2], planes: [0, 2] }));
    }

    #[test]
    fn visit_and_after_visit_do_not_reenqueue_in_place_and_state_reports_leaves_written() {
        let Some(gpu) = Gpu::get() else { return };
        let textures = Textures::new(&gpu.device).expect("textures");
        let tex = texture(&textures, 1, 1, 28, UNORDERED);
        let mut t = Tracker::default();
        assert!(!t.state(&tex, Range::whole(&tex), true, true));
        assert!(t.states.get(&tex.id).unwrap().wrote);
        t.states.get_mut(&tex.id).unwrap().wrote = false;
        // Simulate rows_in_place: visit(Home) then after_visit(Written) must not re-mark `wrote`.
        t.visit(&tex, Range::whole(&tex));
        t.after_visit(&tex, Range::whole(&tex));
        assert!(!t.states.get(&tex.id).unwrap().wrote);
        // Transitioning directly away from Written on a non-twin texture covers UAV visibility.
        assert!(t.state(&tex, Range::whole(&tex), false, true));
        // Already at Home: second transition must return false.
        assert!(!t.state(&tex, Range::whole(&tex), false, true));
    }

    #[test]
    fn lazy_depth_twins_guard_missing_and_plane_one_only_changes() {
        let none = Change { resource: 1, twins: [0, 0], of: [1, 2], from: Layout::Home, to: Layout::Written, range: None };
        assert!(!none.hands_over());
        assert_eq!(none.parts().planes, [0, 0]);
        assert_eq!(none.of_twins(Layout::Home, Layout::Written).count(), 0);

        let p1 = Change { resource: 1, twins: [0, 0x20], of: [1, 2], from: Layout::Home, to: Layout::Written, range: None };
        assert!(p1.hands_over());
        assert_eq!(p1.parts().planes, [1, 1]);
        assert_eq!(p1.of_twins(Layout::Home, Layout::Written).count(), 1);

        let p0_range_with_p1_twin = Change { resource: 1, twins: [0, 0x20], of: [1, 2], from: Layout::Home, to: Layout::Written, range: Some(Range { mips: [0, 1], slices: [0, 2], planes: [0, 1] }) };
        assert!(!p0_range_with_p1_twin.hands_over());
        assert_eq!(p0_range_with_p1_twin.of_twins(Layout::Home, Layout::Written).count(), 0);
    }

    #[test]
    fn lazy_depth_twin_created_mid_segment_syncs_on_emit_and_skips_unhanded_writeback() {
        let Some(gpu) = Gpu::get() else { return };
        let textures = Textures::new(&gpu.device).expect("textures");
        let tex = texture(&textures, 1, 1, 118, DEPTH | UNORDERED);
        let mut t = Tracker::default();
        t.enter();
        // Neither twin exists yet: stays at Home and waits without touching the base depth resource.
        assert!(!t.state(&tex, Range::whole(&tex), true, true));
        assert_eq!((t.layout(&tex, 0), t.layout(&tex, 1)), (Layout::Home, Layout::Home));
        assert_eq!(t.waiting_twins, vec![tex.id]);
        gpu.run(|l| {
            t.emit(l);
            assert_eq!(t.counts.handed, 0);
            // Creating plane 1 now and emitting promotes ONLY plane 1 via sync_twins.
            let _ = textures.ensure_twin(&tex, 1).expect("plane 1");
            t.emit(l);
            assert_eq!((t.layout(&tex, 0), t.layout(&tex, 1)), (Layout::Home, Layout::Written));
            assert_eq!(t.counts.handed, 1);
            // Plane 0 created right before leave() without an intervening emit() must NOT be handed back.
            let _ = textures.ensure_twin(&tex, 0).expect("plane 0");
            t.leave();
            t.emit(l);
            assert_eq!(t.counts.handed, 2);
            assert_eq!((t.layout(&tex, 0), t.layout(&tex, 1)), (Layout::Home, Layout::Home));
        });
        t.segment();
        let said = gpu.complaints();
        assert!(said.is_empty(), "{}", said.join(" | "));
    }

    #[test]
    fn cancelling_depth_read_transition_skips_memory_barrier() {
        let mk = |from, to| Change {
            resource: 1,
            twins: [0, 0],
            of: [1, 1],
            from,
            to,
            range: Some(Range { mips: [0, 1], slices: [0, 1], planes: [0, 1] }),
        };
        let mut p = Pending::default();
        assert!(!p.push(mk(Layout::Home, Layout::DepthRead)));
        assert!(!p.push(mk(Layout::DepthRead, Layout::Home)));
        assert!(p.changes.is_empty());

        assert!(!p.push(mk(Layout::Home, Layout::Target)));
        assert!(p.push(mk(Layout::Target, Layout::Home)));
        assert!(!p.push(mk(Layout::DepthRead, Layout::Home)));
        assert!(p.push(mk(Layout::Home, Layout::DepthRead)));
    }

    #[test]
    fn enter_after_flushed_leave_skips_double_global_barrier() {
        let Some(gpu) = Gpu::get() else { return };
        let mut t = Tracker::default();
        t.enter();
        assert!(t.memory);
        gpu.run(|l| {
            t.emit(l);
            let after_enter = t.counts.emitted;
            t.leave();
            assert!(t.memory && t.left_pending);
            t.emit(l);
            assert_eq!(t.counts.emitted, after_enter + 1);
            assert!(t.left_synced);
            // Next list right after flushed leave skips redundant SYNC_ALL.
            t.enter();
            assert!(!t.memory && !t.left_synced);
            t.emit(l);
            assert_eq!(t.counts.emitted, after_enter + 1);
            // Segment boundary resets left_synced so new segment starts conservatively.
            t.leave();
            t.emit(l);
            assert!(t.left_synced);
            t.segment();
            t.enter();
            assert!(t.memory);
        });
    }
}
