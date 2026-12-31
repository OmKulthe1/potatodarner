//! Darner's F1 Picture and Screen effects rows that the base's menu did not
//! have (the rows themselves are `super::extra::STARTS` entries, placed by
//! `super::look::LAYOUT`): the PRESETS row, the rows that act at once
//! (SHARPENER, TEXTURE LOD BIAS), the names of the PC's cards for the GPU row,
//! and the rows whose feature this build does not have, shown dimmed.
//!
//! PRESETS (Darner's `PRESETS`, `host/menu.rs`): a preset sets the rows it
//! names at once. Left and right show a preset, Enter applies it (as in
//! Darner: a preset never changes the picture rows unseen); a row changed
//! by hand afterwards makes it CUSTOM again. Darner's preset rows map onto
//! the base's own: the console, the resolution (Series X 2560x1440 or
//! 3840x2160, Series S 1920x1080), DLSS's mode as the upscaler's mode
//! (DLAA as native), and texture quality as the base's texture detail. Its
//! ray tracing and light rows are the rows other parts of the menu have for
//! the same switches (`DARNER_MENU_RT`, `DARNER_AMBIENT`,
//! `DARNER_AMBIENT_SPECULAR`, `DARNER_AMBIENT_AIR`), each set where there is
//! one with that value; repainted textures is not in this build (below).

use std::sync::Mutex;

use super::State;
use super::extra::{self, STARTS};
use super::menu;

/// The PRESETS row's key, a `STARTS` entry.
pub(super) const PRESET: &str = "picture_preset";

/// The preset key for the tuned 4 GB VRAM preset (includes engine tweaks).
const FOUR_GB: &str = "4gb";

/// The preset key for the native Series S console defaults preset.
const SERIES_S: &str = "series_s";

/// Restores native Series S console defaults (1920x1080 output, title's own TAAU at 1280x720,
/// hardware RT default, and resets all 42 `[untested]` engine tweaks left by `4gb`).
const NATIVE_SERIES_S_SETS: &[Set] = &[
    Set::Console(true),
    // [picture]
    Set::Opt("resolution", "1920x1080"),
    Set::Opt("upscaler", "off"),
    Set::Opt("upscaler_mode", "quality"),
    Set::Opt("scaling_mode", "default"),
    Set::Opt("upscaler_sharpening", "default"),
    Set::Opt("frame_rate", "default"),
    Set::Opt("frame_generation", "off"),
    Set::Opt("frame_generator", "default"),
    Set::Opt("reflex", "default"),
    Set::Opt("nvapi_cvv", "off"),
    Set::Opt("texture_detail", "full"),
    Set::Opt("draw_distance", "default"),
    Set::Opt("crowd_density", "default"),
    Set::Opt("traffic_density", "default"),
    Set::Opt("car_detail_distance", "default"),
    // Start / lighting / RT switches
    Set::Start("DARNER_MENU_RT", "hardware"),
    Set::Start("DARNER_RR", "0"),
    Set::Start("DARNER_DISTANT_RT_SHADOWS", "1"),
    Set::Start("DARNER_WATER_LIGHT", "1"),
    Set::Start("DARNER_LEAVE_OUT", ""),
    Set::Start("DARNER_AMBIENT", "0.8"),
    Set::Start("DARNER_AMBIENT_SPECULAR", "0"),
    Set::Start("DARNER_AMBIENT_AIR", "1"),
    Set::Start("DARNER_WEATHER", "game"),
    Set::Start("DARNER_SKIP_BINK", "0"),
    // Reset all [untested] engine tweaks back to the title's own Series S defaults
    Set::Opt("directional_shadow_quality", "default"),
    Set::Opt("global_illumination_quality", "default"),
    Set::Opt("lighting_quality", "default"),
    Set::Opt("mirror_quality", "default"),
    Set::Opt("particle_quality", "default"),
    Set::Opt("reflection_quality", "default"),
    Set::Opt("subsurface_scatter_quality", "default"),
    Set::Opt("texture_quality", "default"),
    Set::Opt("volumetrics_quality", "default"),
    Set::Opt("volumetrics_lighting_quality", "default"),
    Set::Opt("volumetrics_raymarch_quality", "default"),
    Set::Opt("water_quality", "default"),
    Set::Opt("water_lighting_quality", "default"),
    Set::Opt("water_reflection_res_x", "default"),
    Set::Opt("water_reflection_res_y", "default"),
    Set::Opt("water_reflection_ssr", "default"),
    Set::Opt("water_simulation_quality", "default"),
    Set::Opt("water_surface_wave_sim_quality", "default"),
    Set::Opt("alpha_transmission", "default"),
    Set::Opt("decal_quality", "default"),
    Set::Opt("decoration_texture_shift", "default"),
    Set::Opt("deepsurface_quality", "default"),
    Set::Opt("grass_lod", "default"),
    Set::Opt("object_detail_distance", "default"),
    Set::Opt("texture_distance_all", "default"),
    Set::Opt("texture_distance_low_mat", "default"),
    Set::Opt("texture_distance_buildings", "default"),
    Set::Opt("texture_distance_objects", "default"),
    Set::Opt("texture_distance_hd_models", "default"),
    Set::Opt("texture_distance_lone_hd", "default"),
    Set::Opt("texture_distance_distant", "default"),
    Set::Opt("texture_distance_far_1", "default"),
    Set::Opt("texture_distance_far_2", "default"),
    Set::Opt("texture_distance_far_3", "default"),
    Set::Opt("texture_distance_far_4", "default"),
    Set::Opt("small_cull_threshold", "default"),
    Set::Opt("people_texture_limit", "default"),
    Set::Opt("people_props_texture_limit", "default"),
    Set::Opt("rt_dynamic_shadows", "default"),
    Set::Opt("shadow_particle_shadows", "default"),
    Set::Opt("shadow_soft_shadows", "default"),
    Set::Opt("vehicle_hd_count", "default"),
];

/// Full settings applied by the `4gb` ("4GB settings") preset, matching the tuned
/// 4 GB VRAM profile (picture, upscaler, ray tracing, world density, and engine tweaks).
const FOUR_GB_SETS: &[Set] = &[
    Set::Console(true),
    // [picture]
    Set::Opt("resolution", "1280x720"),
    Set::Opt("upscaler", "dlss"),
    Set::Opt("upscaler_mode", "native"),
    Set::Opt("upscaler_sharpening", "0.2"),
    Set::Opt("frame_generation", "2x"),
    Set::Opt("frame_generator", "xess"),
    Set::Opt("reflex", "on"),
    Set::Opt("nvapi_cvv", "on"),
    Set::Opt("texture_detail", "2 levels down"),
    Set::Opt("ray_reconstruction", "off"),
    Set::Opt("neural_rendering", "off"),
    Set::Opt("draw_distance", "50%"),
    Set::Opt("crowd_density", "50%"),
    Set::Opt("traffic_density", "50%"),
    Set::Opt("car_detail_distance", "50%"),
    // Start / lighting / RT switches
    Set::Start("DARNER_MENU_RT", "hardware"),
    Set::Start("DARNER_DISTANT_RT_SHADOWS", "0"),
    Set::Start("DARNER_WATER_LIGHT", "0"),
    Set::Start("DARNER_LEAVE_OUT", ""),
    Set::Start("DARNER_AMBIENT_AIR", "0.5"),
    Set::Start("DARNER_WEATHER", "rain"),
    Set::Start("DARNER_SKIP_BINK", "1"),
    // [untested] engine tweaks
    Set::Opt("directional_shadow_quality", "low"),
    Set::Opt("global_illumination_quality", "medium"),
    Set::Opt("lighting_quality", "low"),
    Set::Opt("mirror_quality", "medium"),
    Set::Opt("particle_quality", "low"),
    Set::Opt("reflection_quality", "low"),
    Set::Opt("subsurface_scatter_quality", "medium"),
    Set::Opt("texture_quality", "low"),
    Set::Opt("volumetrics_quality", "low"),
    Set::Opt("volumetrics_lighting_quality", "low"),
    Set::Opt("volumetrics_raymarch_quality", "low"),
    Set::Opt("water_quality", "medium"),
    Set::Opt("water_lighting_quality", "medium"),
    Set::Opt("water_reflection_res_x", "256"),
    Set::Opt("water_reflection_res_y", "128"),
    Set::Opt("water_reflection_ssr", "on"),
    Set::Opt("water_simulation_quality", "medium"),
    Set::Opt("water_surface_wave_sim_quality", "medium"),
    Set::Opt("alpha_transmission", "medium"),
    Set::Opt("decal_quality", "low"),
    Set::Opt("decoration_texture_shift", "1"),
    Set::Opt("deepsurface_quality", "low"),
    Set::Opt("grass_lod", "0.5"),
    Set::Opt("object_detail_distance", "0.5"),
    Set::Opt("texture_distance_all", "0.5"),
    Set::Opt("texture_distance_low_mat", "0.5"),
    Set::Opt("texture_distance_buildings", "0.5"),
    Set::Opt("texture_distance_objects", "0.5"),
    Set::Opt("texture_distance_hd_models", "0.5"),
    Set::Opt("texture_distance_lone_hd", "0.5"),
    Set::Opt("texture_distance_distant", "1"),
    Set::Opt("texture_distance_far_1", "2"),
    Set::Opt("texture_distance_far_2", "4"),
    Set::Opt("texture_distance_far_3", "8"),
    Set::Opt("texture_distance_far_4", "16"),
    Set::Opt("small_cull_threshold", "1"),
    Set::Opt("people_texture_limit", "medium"),
    Set::Opt("people_props_texture_limit", "low"),
    Set::Opt("rt_dynamic_shadows", "off"),
    Set::Opt("shadow_particle_shadows", "off"),
    Set::Opt("shadow_soft_shadows", "low"),
    Set::Opt("vehicle_hd_count", "0"),
];

/// Returns the list of `Set` actions for a named preset (`"4gb"`, `"series_s"`, or one of `PRESETS`).
fn preset_sets(name: &str) -> Option<Vec<Set>> {
    if name == FOUR_GB {
        return Some(FOUR_GB_SETS.to_vec());
    }
    if name == SERIES_S {
        return Some(NATIVE_SERIES_S_SETS.to_vec());
    }
    PRESETS.iter().find(|(n, _)| *n == name).map(|(_, p)| p.sets())
}

/// The presets in the row's order (after CUSTOM), from the most frames to
/// the best picture, as Darner's `PRESETS`: console, Series X resolution,
/// Series S scene height, DLSS mode, ray tracing, light estimate,
/// reflection estimate, fog cap, repainted textures, texture quality.
#[rustfmt::skip]
const PRESETS: &[(&str, Preset)] = &[
    ("ultra", Preset { series_s: true, x_res: "1080to1440", s_res: "540", dlss: "performance", rt: "off", ambient: "", specular: "", air: "", painted: "", textures: "low" }),
    ("low", Preset { series_s: true, x_res: "1080to1440", s_res: "540", dlss: "performance", rt: "off", ambient: "0.8", specular: "1", air: "1", painted: "", textures: "half" }),
    ("medium", Preset { series_s: true, x_res: "1080to1440", s_res: "720", dlss: "quality", rt: "off", ambient: "0.8", specular: "1", air: "1", painted: "", textures: "half" }),
    ("high", Preset { series_s: false, x_res: "1080to1440", s_res: "720", dlss: "quality", rt: "off", ambient: "0.8", specular: "1", air: "1", painted: "", textures: "medium" }),
    ("veryhigh", Preset { series_s: false, x_res: "1440", s_res: "720", dlss: "dlaa", rt: "software", ambient: "0.8", specular: "1", air: "1", painted: "", textures: "" }),
    ("max", Preset { series_s: false, x_res: "4k", s_res: "720", dlss: "dlaa", rt: "hardware", ambient: "0.8", specular: "1", air: "1", painted: "4", textures: "" }),
];

/// One of Darner's presets, by its own values.
#[derive(Clone, Copy, Debug)]
struct Preset {
    series_s: bool,
    x_res: &'static str,
    s_res: &'static str,
    dlss: &'static str,
    rt: &'static str,
    ambient: &'static str,
    specular: &'static str,
    air: &'static str,
    #[allow(dead_code)]
    painted: &'static str,
    textures: &'static str,
}

/// What a preset sets in this menu.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Set {
    /// The console of the next start (true: Series S).
    Console(bool),
    /// A title or layer option, by its key, to the choice of this text
    /// (`default`: the option's default).
    Opt(&'static str, &'static str),
    /// The start row whose variable this is, to this value.
    Start(&'static str, &'static str),
}

impl Preset {
    fn sets(&self) -> Vec<Set> {
        let resolution = if self.series_s {
            "1920x1080"
        } else if self.x_res == "4k" {
            "3840x2160"
        } else {
            "2560x1440"
        };
        // Series S: the scene's height is DLSS's mode (Darner's `S_MODES`).
        let dlss = if self.series_s {
            match self.s_res {
                "540" => "performance",
                "626" => "balanced",
                "360" => "ultraperformance",
                _ => "quality",
            }
        } else {
            self.dlss
        };
        let mode = match dlss {
            "dlaa" => "native",
            "ultraperformance" => "ultra performance",
            other => other,
        };
        // Darner's texture quality as the base's texture detail: half and
        // medium a level down, low two, full and high as they come.
        let detail = match self.textures {
            "low" => "2 levels down",
            "half" | "medium" => "1 level down",
            _ => "default",
        };
        vec![
            Set::Console(self.series_s),
            Set::Opt("resolution", resolution),
            Set::Opt("upscaler_mode", mode),
            Set::Opt("texture_detail", detail),
            Set::Start("DARNER_MENU_RT", self.rt),
            Set::Start("DARNER_AMBIENT", self.ambient),
            Set::Start("DARNER_AMBIENT_SPECULAR", self.specular),
            Set::Start("DARNER_AMBIENT_AIR", self.air),
        ]
    }
}

/// The start row of variable `var` and the index of `value` among its
/// values, if the menu has that row with that value.
fn start_of(var: &str, value: &str) -> Option<(usize, usize)> {
    let i = STARTS.iter().position(|o| o.first == Some(var))?;
    Some((i, STARTS[i].values.iter().position(|(v, _)| *v == value)?))
}

/// Whether `set` holds now; `None` where it cannot be set here (a value
/// the environment or the command line fixes, or no such row).
fn holds(s: &State, set: &Set) -> Option<bool> {
    match *set {
        Set::Console(series_s) => (!menu::console_fixed()).then(|| menu::series_s(s) == series_s),
        Set::Opt(key, text) => {
            let o = s.opts.iter().position(|o| o.def.key == key)?;
            let opt = &s.opts[o];
            if opt.env.is_some() {
                return None;
            }
            if !opt.ready {
                return None;
            }
            Some(opt.wanted == super::parse(opt.def, text)?)
        }
        Set::Start(var, value) => {
            let (i, at) = start_of(var, value)?;
            (!extra::fixed(i) && super::base::ready::start(STARTS[i].key)).then(|| extra::current(s, i) == at)
        }
    }
}

fn apply(s: &mut State, set: &Set) {
    if holds(s, set) != Some(false) {
        return;
    }
    match *set {
        Set::Console(_) => menu::switch_console(s),
        Set::Opt(key, text) => {
            if let Some(o) = s.opts.iter().position(|o| o.def.key == key)
                && let Some(pick) = super::parse(s.opts[o].def, text)
            {
                menu::change(s, o, pick);
            }
        }
        Set::Start(var, value) => {
            if let Some((i, at)) = start_of(var, value) {
                extra::set(s, i, at);
            }
        }
    }
}

/// The preset shown but not applied yet (left and right on the row), by
/// its index in the row's values.
static PENDING: Mutex<Option<usize>> = Mutex::new(None);

pub(super) fn pending() -> Option<usize> {
    *PENDING.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn set_pending(to: Option<usize>) {
    *PENDING.lock().unwrap_or_else(|e| e.into_inner()) = to;
}

/// The row's value (an index into its values) for start row `i`: for
/// PRESETS the preset shown, else the one applied while all of its rows
/// still hold (else CUSTOM); for any other row its kept value.
pub(super) fn current(s: &State, i: usize) -> usize {
    if STARTS[i].key != PRESET {
        return extra::current(s, i);
    }
    if let Some(p) = pending() {
        return p;
    }
    let kept = extra::current(s, i);
    let Some(sets) = STARTS[i].values.get(kept).and_then(|(v, _)| preset_sets(v)) else {
        return 0;
    };
    if sets.iter().all(|set| holds(s, set) != Some(false)) { kept } else { 0 }
}

/// Whether start row `i` is PRESETS.
pub(super) fn is_preset(i: usize) -> bool {
    STARTS[i].key == PRESET
}

/// Left or right on PRESETS: the preset before or after the one shown,
/// not applied yet. Its note asks for Enter.
pub(super) fn step_preset(s: &mut State, i: usize, back: bool) {
    let n = STARTS[i].values.len();
    let now = current(s, i);
    set_pending(Some(if back { (now + n - 1) % n } else { (now + 1) % n }));
    s.menu.note = Some(crate::panels::f1::base::core::i18n::text("look.start.picture_preset.ask").to_owned());
}

/// Enter on PRESETS: the preset shown is applied (CUSTOM: nothing changes).
pub(super) fn apply_preset(s: &mut State, i: usize, at: usize) {
    set_pending(None);
    let Some(&(name, _)) = STARTS[i].values.get(at) else { return };
    extra::set(s, i, at);
    let Some(sets) = preset_sets(name) else {
        return;
    };
    for set in sets {
        apply(s, &set);
    }
    tracing::info!("settings       menu: preset {name} applied");
    s.menu.note = Some(crate::panels::f1::base::core::i18n::text("look.start.picture_preset.done").to_owned());
}

/// Space on PRESETS: the preset shown goes back to the one in use.
pub(super) fn reset_preset(s: &mut State) {
    set_pending(None);
    s.menu.note = None;
}

/// Start row `key` was set to `value`: the rows that act at once in Darner
/// do so here too.
pub(super) fn after_set(key: &str, value: &str) {
    match key {
        "sharpener" => crate::panels::f1::base::gpu::sharpen::set_sharpener(value),
        "mip_bias" => crate::panels::f1::base::gpu::mip_bias::set(value),
        _ => {}
    }
}

/// Whether start row `key` acts at once (no "at the next start" note).
pub(super) fn live(key: &str) -> bool {
    matches!(key, "sharpener" | "dlss_preset" | "picture_preset")
}

/// The name a start row's value is shown by: for the GPU row's cards, the
/// card's name (`crate::panels::f1::base::gpu::adapter::cards`), else the value's own.
pub(super) fn value_name(key: &str, value: &str, name: &'static str) -> String {
    if key == "adapter"
        && let Some(n) = value.strip_prefix('#').and_then(|n| n.parse::<usize>().ok())
    {
        return match crate::panels::f1::base::gpu::adapter::cards().get(n.wrapping_sub(1)) {
            Some(card) => card.clone(),
            None => crate::panels::f1::base::core::i18n::format("look.start.adapter.none", &[&n]),
        };
    }
    if key == "monitor"
        && let Some(n) = value.strip_prefix('#').and_then(|n| n.parse::<usize>().ok())
    {
        use crate::panels::f1::base::core::i18n::format;
        return match crate::system::screens::all().get(n.wrapping_sub(1)) {
            Some(screen) => {
                let [w, h] = screen.size();
                format(if screen.main() { "look.start.monitor.main" } else { "look.start.monitor.there" }, &[&n, &w, &h])
            }
            None => format("look.start.monitor.none", &[&n]),
        };
    }
    extra::name(name).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_gb_preset_includes_graphics_and_engine_tweaks() {
        let sets = preset_sets(FOUR_GB).expect("4gb preset exists");
        assert!(sets.contains(&Set::Console(true)));
        assert!(sets.contains(&Set::Opt("resolution", "1280x720")));
        assert!(sets.contains(&Set::Opt("upscaler", "dlss")));
        assert!(sets.contains(&Set::Opt("upscaler_mode", "native")));
        assert!(sets.contains(&Set::Opt("texture_detail", "2 levels down")));
        assert!(sets.contains(&Set::Opt("draw_distance", "50%")));
        assert!(sets.contains(&Set::Opt("crowd_density", "50%")));
        assert!(sets.contains(&Set::Opt("traffic_density", "50%")));
        assert!(sets.contains(&Set::Opt("directional_shadow_quality", "low")));
        assert!(sets.contains(&Set::Opt("volumetrics_raymarch_quality", "low")));
        assert!(sets.contains(&Set::Opt("water_reflection_res_x", "256")));
        assert!(sets.contains(&Set::Opt("rt_dynamic_shadows", "off")));
        assert!(sets.contains(&Set::Opt("vehicle_hd_count", "0")));
        assert!(sets.contains(&Set::Start("DARNER_MENU_RT", "hardware")));
        assert!(sets.contains(&Set::Start("DARNER_DISTANT_RT_SHADOWS", "0")));
        assert!(sets.contains(&Set::Start("DARNER_WATER_LIGHT", "0")));
        assert!(sets.contains(&Set::Start("DARNER_AMBIENT_AIR", "0.5")));
        assert!(preset_sets("custom").is_none());
    }

    #[test]
    fn native_series_s_preset_restores_console_defaults_after_four_gb() {
        let sets = preset_sets(SERIES_S).expect("series_s preset exists");
        assert!(sets.contains(&Set::Console(true)));
        assert!(sets.contains(&Set::Opt("resolution", "1920x1080")));
        assert!(sets.contains(&Set::Opt("upscaler", "off")));
        assert!(sets.contains(&Set::Opt("upscaler_mode", "quality")));
        assert!(!sets.contains(&Set::Opt("upscaler_mode", "native")));
        assert!(sets.contains(&Set::Opt("frame_generation", "off")));
        assert!(sets.contains(&Set::Opt("nvapi_cvv", "off")));
        assert!(sets.contains(&Set::Opt("texture_detail", "full")));
        assert!(sets.contains(&Set::Opt("draw_distance", "default")));
        assert!(sets.contains(&Set::Start("DARNER_MENU_RT", "hardware")));
        assert!(sets.contains(&Set::Start("DARNER_RR", "0")));
        assert!(sets.contains(&Set::Start("DARNER_WEATHER", "game")));
        assert!(sets.contains(&Set::Start("DARNER_SKIP_BINK", "0")));
        // Sequence check: switching 4gb -> series_s must override every active 4gb key.
        for s in FOUR_GB_SETS {
            match *s {
                Set::Opt("ray_reconstruction" | "neural_rendering", _) => {}
                Set::Opt(key, _) => assert!(sets.iter().any(|x| matches!(x, Set::Opt(k, _) if *k == key)), "missing opt reset for {key}"),
                Set::Start(var, _) => assert!(sets.iter().any(|x| matches!(x, Set::Start(v, _) if *v == var)), "missing start reset for {var}"),
                Set::Console(_) => assert!(sets.contains(&Set::Console(true))),
            }
        }
        // Every start switch in series_s must resolve to a valid menu value.
        for s in &sets {
            if let Set::Start(var, val) = *s {
                assert!(start_of(var, val).is_some(), "invalid start value {var}={val}");
            }
        }
        // The presets row itself exposes `series_s`.
        let row = extra::start(PRESET).expect("picture_preset row exists");
        assert!(STARTS[row].values.contains(&(SERIES_S, "look.start.picture_preset.series_s")));
    }
}
