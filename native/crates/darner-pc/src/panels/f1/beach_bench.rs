//! Top-right F1 benchmark: teleports to the heavy Ocean Beach corridor from
//! `tools/bench-kit/routes/areas.txt` (`x = 2166..2175, y = 84..392`), spawns a
//! vehicle, enables read-only save protection so disk saves/deletes are blocked
//! while active, and logs frame-by-frame timings plus 1 s VRAM/RAM/draw snapshots
//! to `%LOCALAPPDATA%\darner\logs\benchmark-ocean-beach-<timestamp>.log`.
//!
//! Because automated road-spline driving is not wired in `darner-pc`, this run
//! asks the player to drive north along Ocean Beach for 30 s after a 4 s warmup
//! while recording every frame losslessly and protecting save files.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows_sys::Win32::Foundation::SYSTEMTIME;
use windows_sys::Win32::System::SystemInformation::{GetLocalTime, GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

use super::State;
use crate::render::{figures, frames, strayed};
use crate::system;
use crate::trainer;

/// Real Ocean Beach street corridor verified in `tools/bench-kit/routes/areas.txt`.
pub(super) const START_X: f32 = 2166.04;
pub(super) const START_Y: f32 = 84.00;
pub(super) const START_Z: f32 = 4.00;
pub(super) const END_Y: f32 = 392.00;

/// Bravado '19 Buffalo (verified in `trainer/vehicles.rs`).
const BENCH_VEHICLE_KEY: u64 = 0x006fb8715d528cae;

const WARMUP: Duration = Duration::from_secs(4);
const SPAWN_DELAY: Duration = Duration::from_millis(1500);
const MEASURE: Duration = Duration::from_secs(30);
const SAMPLE_EVERY: Duration = Duration::from_secs(1);

static ACTIVE: AtomicBool = AtomicBool::new(false);
static RUN: OnceLock<Mutex<Option<Run>>> = OnceLock::new();

fn slot() -> &'static Mutex<Option<Run>> {
    RUN.get_or_init(|| Mutex::new(None))
}

/// Whether an Ocean Beach benchmark session is currently running.
pub(super) fn active() -> bool {
    ACTIVE.load(Relaxed)
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Summary {
    frames: usize,
    seconds: f64,
    avg_fps: f64,
    avg_ms: f64,
    low_1_fps: f64,
    low_01_fps: f64,
    min_ms: f64,
    p50_ms: f64,
    p95_ms: f64,
    p99_ms: f64,
    max_ms: f64,
}

fn summarize(samples_ms: &[f32], seconds: f64) -> Summary {
    if samples_ms.is_empty() {
        return Summary {
            frames: 0,
            seconds,
            avg_fps: 0.0,
            avg_ms: 0.0,
            low_1_fps: 0.0,
            low_01_fps: 0.0,
            min_ms: 0.0,
            p50_ms: 0.0,
            p95_ms: 0.0,
            p99_ms: 0.0,
            max_ms: 0.0,
        };
    }
    let mut sorted = samples_ms.to_vec();
    sorted.sort_by(f32::total_cmp);
    let n = sorted.len();
    let total_ms: f64 = sorted.iter().map(|&x| f64::from(x)).sum();
    let avg_ms = total_ms / n as f64;
    let avg_fps = if avg_ms > 0.0 { 1000.0 / avg_ms } else { 0.0 };
    let pct = |p: f64| -> f64 {
        let idx = ((n as f64 - 1.0) * p).round().clamp(0.0, (n - 1) as f64) as usize;
        f64::from(sorted[idx])
    };
    let tail_fps = |frac: f64| -> f64 {
        let count = ((n as f64 * frac).ceil() as usize).clamp(1, n);
        let mean_ms: f64 = sorted[n - count..].iter().map(|&x| f64::from(x)).sum::<f64>() / count as f64;
        if mean_ms > 0.0 { 1000.0 / mean_ms } else { 0.0 }
    };
    Summary {
        frames: n,
        seconds,
        avg_fps,
        avg_ms,
        low_1_fps: tail_fps(0.01),
        low_01_fps: tail_fps(0.001),
        min_ms: f64::from(sorted[0]),
        p50_ms: pct(0.50),
        p95_ms: pct(0.95),
        p99_ms: pct(0.99),
        max_ms: f64::from(sorted[n - 1]),
    }
}

struct SampleLine {
    text: String,
}

struct Writer {
    tx: Option<SyncSender<SampleLine>>,
    join: Option<JoinHandle<()>>,
    path: PathBuf,
}

impl Writer {
    fn open(path: PathBuf, header: String) -> Result<Self, String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create log folder: {e}"))?;
        }
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&path)
            .map_err(|e| format!("open {}: {e}", path.display()))?;
        file.write_all(header.as_bytes()).map_err(|e| format!("write header: {e}"))?;
        let _ = file.flush();
        let (tx, rx) = mpsc::sync_channel::<SampleLine>(2048);
        let join = std::thread::Builder::new()
            .name("beach-bench-log".into())
            .spawn(move || {
                while let Ok(line) = rx.recv() {
                    let _ = file.write_all(line.text.as_bytes());
                    let _ = file.flush();
                }
            })
            .map_err(|e| format!("spawn bench logger: {e}"))?;
        Ok(Self { tx: Some(tx), join: Some(join), path })
    }

    fn send(&self, text: String) {
        if let Some(tx) = &self.tx {
            let _ = tx.try_send(SampleLine { text });
        }
    }

    fn finish(mut self, footer: String) {
        self.send(footer);
        self.tx.take();
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

struct Run {
    started: Instant,
    measure_started: Option<Instant>,
    spawned: bool,
    last_sample: Instant,
    frame_cursor: u64,
    prev_draws: u64,
    prev_frames: u64,
    prev_late: u64,
    frames_ms: Vec<f32>,
    vram_sum_mib: f64,
    vram_samples: u64,
    vram_peak_mib: u64,
    beside_peak_mib: u64,
    strayed_peak_mib: u64,
    ram_peak_mib: u64,
    draws_total: u64,
    dropped_total: u64,
    prior_switches: u128,
    writer: Option<Writer>,
    log_path: PathBuf,
    finished: bool,
}

impl Drop for Run {
    fn drop(&mut self) {
        // Always release save protection, drop queued teleport/spawn, and restore trainer switches even on panic/exit.
        if !self.finished {
            trainer::clear_benchmark_requests();
            system::set_saves_read_only(false);
            trainer::set_switches(self.prior_switches);
            ACTIVE.store(false, Relaxed);
        }
    }
}

fn home_folder() -> PathBuf {
    if let Some(home) = std::env::var_os("DARNER_HOME").filter(|s| !s.is_empty()) {
        return PathBuf::from(home);
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|s| !s.is_empty()) {
        return PathBuf::from(local).join("darner");
    }
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn log_folder() -> PathBuf {
    home_folder().join("logs")
}

/// Optional shoreline coordinate override at `<home>/beach-bench.txt` (`x y [z]`, `#` comments allowed).
fn spot_file() -> PathBuf {
    home_folder().join("beach-bench.txt")
}

fn parse_spot(text: &str) -> Option<(f32, f32, Option<f32>)> {
    for raw in text.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let x: f32 = parts.next()?.parse().ok()?;
        let y: f32 = parts.next()?.parse().ok()?;
        let z = parts.next().and_then(|s| s.parse::<f32>().ok());
        if x.is_finite() && y.is_finite() && z.is_none_or(f32::is_finite) {
            return Some((x, y, z));
        }
        return None;
    }
    None
}

fn resolve_start() -> ((f32, f32, Option<f32>), String) {
    let file = spot_file();
    if let Ok(text) = fs::read_to_string(&file)
        && let Some((x, y, z)) = parse_spot(&text)
    {
        let z_text = z.map_or_else(|| "ground".to_owned(), |v| format!("{v:.2}"));
        return ((x, y, z), format!("Ocean Beach shore override ({}: x={x:.2}, y={y:.2}, z={z_text})", file.display()));
    }
    (
        (START_X, START_Y, Some(START_Z)),
        format!(
            "Ocean Beach street corridor (tools/bench-kit/routes/areas.txt x={START_X:.2}..2175.20, y={START_Y:.2}..{END_Y:.2}, street z={START_Z:.2}; put `x y z` in {} to pin exact shoreline sand)",
            file.display()
        ),
    )
}

fn stamp() -> String {
    let mut t = SYSTEMTIME::default();
    // SAFETY: plain Win32 local clock query into our own struct.
    unsafe { GetLocalTime(&mut t) };
    format!("{:04}{:02}{:02}-{:02}{:02}{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

fn memory_mib() -> (u64, u64) {
    let mut game = PROCESS_MEMORY_COUNTERS { cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32, ..Default::default() };
    let mut all = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: plain process/system memory queries with initialized sizes.
    unsafe {
        let ws = if K32GetProcessMemoryInfo(windows::Win32::Foundation::HANDLE(GetCurrentProcess()), &mut game, game.cb).as_bool() {
            game.WorkingSetSize as u64 >> 20
        } else {
            0
        };
        let free = if GlobalMemoryStatusEx(&mut all) != 0 { all.ullAvailPhys >> 20 } else { 0 };
        (ws, free)
    }
}

fn toggle_switches(enable: bool) {
    for key in ["invincible", "invincible_vehicle", "never_wanted"] {
        if let Some(i) = trainer::action_index(key) {
            trainer::set_on(i, enable);
        }
    }
}

fn build_header(path: &PathBuf, route: &str) -> String {
    let console = super::base::console::current();
    let gpu = figures::card_name().unwrap_or_else(|| "unknown".to_owned());
    let [[vram_used, vram_budget], _] = figures::memory().unwrap_or([[0, 0], [0, 0]]).map(|pair| pair.map(|x| x >> 20));
    let (ws_mib, avail_mib) = memory_mib();
    format!(
        "PotatoDarner Ocean Beach Driving Benchmark\n\
         version: {}\n\
         log: {}\n\
         route: {route}\n\
         warmup_s: {}\n\
         duration_s: {}\n\
         save_protection: read-only (disk save writes and deletes blocked)\n\
         console: {console:?}\n\
         gpu: {gpu}\n\
         vram_start_mib: {vram_used} / {vram_budget}\n\
         ram_start_mib: working_set={ws_mib} avail_phys={avail_mib}\n\
         note: manual forward drive requested after vehicle spawn; in-memory world state changes are not saved.\n\
         ---\n\
         elapsed_s,frames,avg_fps,avg_ms,draws_per_f,dropped,vram_mib,budget_mib,beside_mib,strayed_mib,ram_ws_mib,avail_phys_mib\n",
        super::base::gpu::build_name(),
        path.display(),
        WARMUP.as_secs(),
        MEASURE.as_secs(),
    )
}

/// Starts the Ocean Beach benchmark if idle, or stops & finalizes it if running.
pub(super) fn toggle(s: &mut State) {
    if active() {
        stop(s, "CANCELLED");
        return;
    }
    if !frames::world_drawn() {
        s.menu.note = Some("Load into the game world first, then start the benchmark.".to_owned());
        return;
    }
    if !system::saves_settle(Duration::from_secs(5)) {
        s.menu.note = Some("Game is still saving. Try again in a moment.".to_owned());
        return;
    }
    let ((x, y, z), route) = resolve_start();
    let path = log_folder().join(format!("benchmark-ocean-beach-{}.log", stamp()));
    let writer = match Writer::open(path.clone(), build_header(&path, &route)) {
        Ok(w) => w,
        Err(why) => {
            s.menu.note = Some(format!("Benchmark log failed: {why}"));
            return;
        }
    };
    let prior_switches = trainer::switches();
    system::set_saves_read_only(true);
    toggle_switches(true);
    trainer::teleport_to(x, y, z);
    let counted = figures::counted();
    let now = Instant::now();
    *slot().lock().unwrap_or_else(|e| e.into_inner()) = Some(Run {
        started: now,
        measure_started: None,
        spawned: false,
        last_sample: now,
        frame_cursor: frames::cursor(),
        prev_draws: counted.draws,
        prev_frames: counted.frames,
        prev_late: counted.late,
        frames_ms: Vec::with_capacity(2048),
        vram_sum_mib: 0.0,
        vram_samples: 0,
        vram_peak_mib: 0,
        beside_peak_mib: 0,
        strayed_peak_mib: 0,
        ram_peak_mib: 0,
        draws_total: 0,
        dropped_total: 0,
        prior_switches,
        log_path: path.clone(),
        writer: Some(writer),
        finished: false,
    });
    ACTIVE.store(true, Relaxed);
    tracing::info!(log = %path.display(), "benchmark: started Ocean Beach driving benchmark (saves read-only)");
    // Close F1 menu so the player can drive unobstructed along Ocean Beach.
    super::menu::close(s);
    crate::panels::notice(
        "Ocean Beach Benchmark",
        "Saves protected (read-only). Loading Ocean Beach & vehicle — drive north for 30s after warmup. Open F1 -> Stop bench to cancel.".to_owned(),
    );
}

/// Polled each menu tick while active: spawns the vehicle after teleport lands, records every frame and 1 s snapshot, and finalizes after 30 s.
pub(super) fn tick(s: &mut State) {
    if !active() {
        return;
    }
    let finish_now = {
        let mut guard = slot().lock().unwrap_or_else(|e| e.into_inner());
        let Some(run) = guard.as_mut() else {
            ACTIVE.store(false, Relaxed);
            return;
        };
        let now = Instant::now();
        if !run.spawned && now.duration_since(run.started) >= SPAWN_DELAY {
            trainer::spawn_vehicle(BENCH_VEHICLE_KEY);
            run.spawned = true;
        }
        let Some(m_start) = run.measure_started else {
            if now.duration_since(run.started) >= WARMUP {
                run.measure_started = Some(now);
                run.last_sample = now;
                run.frame_cursor = frames::cursor();
                let counted = figures::counted();
                run.prev_draws = counted.draws;
                run.prev_frames = counted.frames;
                run.prev_late = counted.late;
                crate::panels::notice(
                    "Ocean Beach Benchmark",
                    "Recording 30s — drive north along Ocean Beach now (saves protected).".to_owned(),
                );
            }
            return;
        };
        let new_frames = frames::since(&mut run.frame_cursor);
        run.frames_ms.extend(new_frames);
        if now.duration_since(run.last_sample) >= SAMPLE_EVERY {
            run.last_sample = now;
            let elapsed = now.duration_since(m_start).as_secs_f64();
            let counted = figures::counted();
            let df = counted.frames.saturating_sub(run.prev_frames);
            let dd = counted.draws.saturating_sub(run.prev_draws);
            let dl = counted.late.saturating_sub(run.prev_late);
            run.prev_frames = counted.frames;
            run.prev_draws = counted.draws;
            run.prev_late = counted.late;
            run.draws_total = run.draws_total.saturating_add(dd);
            run.dropped_total = run.dropped_total.saturating_add(dl);
            let recent = if run.frames_ms.len() > df as usize && df > 0 {
                &run.frames_ms[run.frames_ms.len() - df as usize..]
            } else {
                &run.frames_ms[..]
            };
            let avg_ms = if !recent.is_empty() {
                recent.iter().map(|&x| f64::from(x)).sum::<f64>() / recent.len() as f64
            } else {
                0.0
            };
            let avg_fps = if avg_ms > 0.0 { 1000.0 / avg_ms } else { 0.0 };
            let draws_per_f = if df > 0 { dd as f64 / df as f64 } else { 0.0 };
            let [[vram_used, vram_budget], [beside_used, _]] = figures::memory().unwrap_or([[0, 0], [0, 0]]).map(|pair| pair.map(|x| x >> 20));
            let beside_mib = beside_used;
            let strayed_mib = strayed::bytes() >> 20;
            let (ws_mib, avail_mib) = memory_mib();
            run.vram_sum_mib += vram_used as f64;
            run.vram_samples += 1;
            run.vram_peak_mib = run.vram_peak_mib.max(vram_used);
            run.beside_peak_mib = run.beside_peak_mib.max(beside_mib);
            run.strayed_peak_mib = run.strayed_peak_mib.max(strayed_mib);
            run.ram_peak_mib = run.ram_peak_mib.max(ws_mib);
            if let Some(writer) = &run.writer {
                writer.send(format!(
                    "{elapsed:.1},{df},{avg_fps:.1},{avg_ms:.2},{draws_per_f:.0},{dl},{vram_used},{vram_budget},{beside_mib},{strayed_mib},{ws_mib},{avail_mib}\n"
                ));
            }
        }
        now.duration_since(m_start) >= MEASURE
    };
    if finish_now {
        stop(s, "COMPLETED");
    }
}

fn stop(s: &mut State, status: &'static str) {
    trainer::clear_benchmark_requests();
    let Some(mut run) = slot().lock().unwrap_or_else(|e| e.into_inner()).take() else {
        ACTIVE.store(false, Relaxed);
        system::set_saves_read_only(false);
        return;
    };
    run.finished = true;
    ACTIVE.store(false, Relaxed);
    system::set_saves_read_only(false);
    trainer::set_switches(run.prior_switches);
    let secs = run.measure_started.map_or(0.0, |t| t.elapsed().as_secs_f64());
    let new_frames = frames::since(&mut run.frame_cursor);
    run.frames_ms.extend(new_frames);
    let sum = summarize(&run.frames_ms, secs);
    let avg_vram = if run.vram_samples > 0 { run.vram_sum_mib / run.vram_samples as f64 } else { 0.0 };
    let avg_draws = if sum.frames > 0 { run.draws_total as f64 / sum.frames as f64 } else { 0.0 };
    let path = run.log_path.clone();
    let footer = format!(
        "---\n\
         status: {status}\n\
         duration_s: {:.2}\n\
         frames: {}\n\
         avg_fps: {:.2}\n\
         avg_ms: {:.2}\n\
         low_1_pct_fps: {:.2}\n\
         low_01_pct_fps: {:.2}\n\
         min_ms: {:.2}\n\
         p50_ms: {:.2}\n\
         p95_ms: {:.2}\n\
         p99_ms: {:.2}\n\
         max_ms: {:.2}\n\
         avg_draws_per_frame: {:.0}\n\
         dropped_draws: {}\n\
         vram_avg_mib: {:.0}\n\
         vram_peak_mib: {}\n\
         beside_peak_mib: {}\n\
         strayed_peak_mib: {}\n\
         ram_ws_peak_mib: {}\n\
         save_protection_restored: true\n",
        sum.seconds,
        sum.frames,
        sum.avg_fps,
        sum.avg_ms,
        sum.low_1_fps,
        sum.low_01_fps,
        sum.min_ms,
        sum.p50_ms,
        sum.p95_ms,
        sum.p99_ms,
        sum.max_ms,
        avg_draws,
        run.dropped_total,
        avg_vram,
        run.vram_peak_mib,
        run.beside_peak_mib,
        run.strayed_peak_mib,
        run.ram_peak_mib,
    );
    let note = format!(
        "Ocean Beach benchmark {status}: {:.1} avg FPS, {:.1} 1% low, peak VRAM {} MiB. Saved to {}",
        sum.avg_fps,
        sum.low_1_fps,
        run.vram_peak_mib,
        path.file_name().and_then(|n| n.to_str()).unwrap_or("benchmark.log"),
    );
    tracing::info!(status, avg_fps = sum.avg_fps, low_1 = sum.low_1_fps, vram_peak = run.vram_peak_mib, log = %path.display(), "benchmark: finished");
    if let Some(writer) = run.writer.take() {
        writer.finish(footer);
    }
    s.menu.note = Some(note.clone());
    crate::panels::notice("Ocean Beach Benchmark", note);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ocean_beach_summary_stats_are_accurate() {
        let mut samples = vec![33.0f32; 99];
        samples.push(100.0);
        let s = summarize(&samples, 3.367);
        assert_eq!(s.frames, 100);
        assert!((s.avg_ms - 33.67).abs() < 0.01);
        assert!((s.p50_ms - 33.0).abs() < 0.01);
        assert!((s.max_ms - 100.0).abs() < 0.01);
        assert!((s.low_1_fps - 10.0).abs() < 0.01);
        assert!((s.low_01_fps - 10.0).abs() < 0.01);
        assert!(START_Y < END_Y && START_X > 2100.0);
        assert_eq!(summarize(&[], 0.0).frames, 0);
    }

    #[test]
    fn shore_override_parser_handles_comments_and_rejects_bad_coords() {
        assert_eq!(parse_spot("# Ocean Beach sand\n\n2210.5 120.25 3.5\n"), Some((2210.5, 120.25, Some(3.5))));
        assert_eq!(parse_spot("2210.5 120.25 # ground z\n"), Some((2210.5, 120.25, None)));
        assert_eq!(parse_spot("nan 120.0 3.0"), None);
        assert_eq!(parse_spot("only-one"), None);
        assert_eq!(parse_spot("# comment only\n"), None);
    }
}
