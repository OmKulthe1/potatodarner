# PotatoDarner

PotatoDarner is a **fork of [Darner](https://git.gtahub.st/TrustNo1/Darner)** — an independent, universal compatibility layer that builds and runs Xbox Series software as a native Windows x64 program from files you supply. The title's own x86-64 code and shaders are translated and mapped onto native Windows APIs and Direct3D 12, with low-VRAM and low-RAM optimizations enabled automatically for constrained PCs (including 4 GB VRAM GPUs and 16 GB system RAM).

**This repository contains no game files, code, assets, or proprietary SDK binaries.** PotatoDarner is not affiliated with, endorsed by, or sponsored by any publisher, console maker, or GPU vendor. You must supply your own lawfully obtained copy of any supported title. PotatoDarner does not provide or authorize access to copyrighted content.

## Current Performance (Tested On)

| Component | Spec |
|---|---|
| **CPU** | AMD Ryzen 7 6800H (16 threads, 3194 MHz) |
| **GPU** | NVIDIA GeForce RTX 3050 Ti Laptop GPU (4 GB / `3,962 MiB`, DXGI budget `~3,682 MiB`, driver `32.0.16.1088`) |
| **RAM** | 16 GB (`15.2 GiB` usable, 2× DDR5-4800 MT/s) |
| **OS** | Windows 11 (build `26300`) |

**Measured in `v0.1.2` (`series-s`, same laptop, before `v0.1.3`/`v0.1.4` builds):**
- **DLSS Quality (`0.667`) alone:** **`26.2–29.8 fps` real** (`32.3–36.6 ms` GPU, `4,625–5,431` draws/frame).
- **DLSS Quality (`0.667`) + frame generation:** `22.1–24.4 fps` real (`43–46` generated) with FSR 3.1.6 2× FG; `20.2–25.2 fps` real (`40–54` generated) early/mid with XeSS 1.3.1 2× FG (dropping to `15.8–20.3 fps` real / `44.1–50.7 ms` GPU in heavier scenes).
- **Earlier DLSS Balanced (`0.580`) → 1080p run:** `15.0–17.8 fps` real (`56.2–66.5 ms/frame`, `6,573–7,842` draws/frame), **`28–36 fps` with XeSS FG 2×**.
- **Driver cache fix verified:** after running **F1 → Shaders → Preload shaders** once, `NVIDIA\DXCache` is preserved and background driver CPU dropped from `3,531–4,522 ms/s` down to **`12.2–280.7 ms/s`**.
- **CPU recording median:** improved from `24.8 ms` → `19.8–21.3 ms` → **`12.3–12.6 ms`** (`lighting` `8.5–13.5 ms`).
- **Stability:** zero crashes, zero `ERROR` logs, zero `0x887A0005` / `0x8007000E` errors.

## Compatibility with Existing Darner Installs

PotatoDarner intentionally keeps existing user data, caches, and configuration paths unchanged so upgrading from Darner is seamless:

- **Saves and settings:** `%LOCALAPPDATA%\darner\data`
- **Shader and pipeline caches:** `%LOCALAPPDATA%\darner\cache-next` (legacy caches in `%LOCALAPPDATA%\darner\cache` remain untouched)
- **Environment variables:** all existing `DARNER_*` switches continue to work as before (see [docs/environment-variables.md](docs/environment-variables.md))
- **Driver profile:** the existing `"Darner (shader heap)"` NVIDIA profile is preserved and extended to cover `potatodarner.exe` and `potatodarner-native.exe`
- **Executables & runtime library:** `potatodarner.exe` (launcher, with the native runtime bundled inside), `potatodarner-native.exe` (program builder), and `potatodarner_native.dll` (`potatodarner_start`)

## Installation

### Requirements
- Windows 10/11 x64
- [Visual C++ 2015–2022 x64 Redistributable](https://aka.ms/vs/17/release/vc_redist.x64.exe)
- A Direct3D 12 GPU supporting Mesh Shaders and Shader Model 6.6 (DirectX Raytracing 1.1 is optional for ray-traced lighting)
- Your own lawfully obtained title files (unpacked folder)

### Fresh Install
1. Go to the [Releases](https://github.com/OmKulthe1/potatodarner/releases) page and download **`potatodarner.exe`**.
   - `potatodarner.exe` bundles `potatodarner-native.exe` and `potatodarner_native.dll` inside it and automatically extracts them into a `native\` subfolder on launch.
   - The standalone `potatodarner-native.exe` and `potatodarner_native.dll` files are also attached on each release for manual placement or troubleshooting — if you download them manually, place them inside `<title-folder>\native\` (not the root folder).
2. Copy `potatodarner.exe` into your title folder, beside the title's executable.
   - **Mods note:** if you use a `dxgi.dll` proxy or similar loader DLL, place it inside `<title-folder>\native\`, because the runtime executes from `native\`.
3. Double-click `potatodarner.exe` to start (or launch from PowerShell with flags such as `--console series-s`):
   ```powershell
   & "C:\path\to\title-folder\potatodarner.exe" run "C:\path\to\title-folder\title.exe" --execute --console series-s
   ```
4. Accept the first-run prompts:
   - **NVIDIA shader heap:** sets the driver shader heap to `2048 MiB` (`1024 MiB` on 8 GB cards) and power mode to **Prefer maximum performance** to prevent `0x887A0005` crashes.
   - **Optional upscalers / frame generation:** download DLSS/Streamline (`potatodarner.exe get-dlss`), AMD FSR (`potatodarner.exe get-fsr`), or Intel XeSS (`potatodarner.exe get-xess`) when prompted or anytime via CLI.
   - **Dual-GPU laptops:** in **Windows Settings → System → Display → Graphics**, set `potatodarner.exe` (and `native\potatodarner.exe` after first run) to **High performance**.
5. Let the **Preparing shaders** pre-compiler finish before playing. Clicking **Play now** skips ahead and builds the rest live, which causes stutter.

### Upgrading from Darner or an Earlier PotatoDarner Release
1. Close the program cleanly via **F1 → Save → Save and close game** so the GPU driver flushes its shader cache.
2. Replace `potatodarner.exe` with the new release. On startup, `potatodarner.exe` checks BLAKE3 hashes and automatically updates `native\potatodarner-native.exe` and `native\potatodarner_native.dll` when they differ.
   - Your existing saves, settings (`%LOCALAPPDATA%\darner\data`), and caches (`%LOCALAPPDATA%\darner\cache-next`) are kept automatically.
   - *Manual fallback:* if you copied standalone `potatodarner-native.exe` or `potatodarner_native.dll` yourself, copy the matching release versions into `<title-folder>\native\`.
3. **One-time driver cache rebuild when upgrading to `v0.1.1` (NVIDIA):** Launch the program and click **F1 → Shaders → Preload shaders** once. It restarts and runs shader pre-compilation so `NVIDIA\DXCache` is populated and preserved. *(If skipped, the driver may keep compiling pipelines on background threads during play.)*

### Quick Verification
Check the newest log in `%LOCALAPPDATA%\darner\logs\`:
- `potatodarner.exe` is running from the title folder and `native\` has updated `potatodarner-native.exe` and `potatodarner_native.dll`.
- After clicking **F1 → Shaders → Preload shaders** once, a matching `*-pipelines.log` appears in `%LOCALAPPDATA%\darner\logs\`.

## Optimizations Implemented in This Fork

All low-memory optimizations scale automatically from detected GPU VRAM budget and system RAM — **no new environment variables are required**. Platform-specific safeguards (Wine `keep_heaps`, AMD RDNA2 ray-tracing batch barriers, and native per-adapter/per-driver PSO blob scoping) are preserved.

### 1. Automatic Low-VRAM & Low-RAM Detection
- Detects constrained GPUs (`small_vram()` under 5 GiB effective DXGI budget) and systems (`small_ram()` under 20 GiB RAM) with dynamic `effective_budget()`, `short_for()`, `reserve_for()`, and `comfort_for()` thresholds (`card.rs`).
- Scales heap granularities, pool reserves, stale-resource thresholds, sampler defaults, and compile-worker counts automatically.

### 2. VRAM Budget, Spill, Residency & Compaction
- **Automatic `BESIDE` spill routing** (`limit.rs`): enables spill backing automatically on `< 5 GiB` GPUs with a `192 MiB` free-headroom floor and commit-aware L0 spill gating (`ordinary_has_for()`).
- **Tighter heap & table sizing**: shrinks `files_card.rs` heap steps (`2–16 MiB`), `space.rs` sub-allocations (`512 KiB`), `field.rs` ray-pool blocks (`512 KiB` / `256 KiB`, unpinned), `views.rs` lazy `4 MiB` chunked descriptor copies, and `pool.rs` / `start.rs` table allocations (`16 MiB` + `4 MiB` extra).
- **Active compaction & idle buffer draining** (`files_card.rs`): `beside -> beside` compaction, `take_order`, `prefer_beside`, `compact_max_used`, per-chunk idle timestamps draining unused row buffers, and `Back::Moving` cancellation when free room tightens.
- **Reduced host & GPU duplication**: eliminates non-ReBAR double-RAM allocations, batches write-combined writes (`send_wc_nofence` + single trailing `wc_fence`), zeroes retained upload-chunk cache under VRAM pressure (`transfer.rs`), lowers `WAITING_SMALL` (`64 MiB`), tightens `stale.rs` eviction intervals, and adds `250 ms → 4 s` exponential backoff on repeatedly churned streamed view slots (`views.rs`).
- **System memory & streaming** (`system/{memory,streamed,reads,store,streams,files}.rs`, `darner-sound`): reduces allocation churn and downgrades benign optional-folder misses from `ERROR` to debug logs.

### 3. Lazy Per-Plane Depth Twins
- Allocates unordered-access twin resources for depth/stencil textures **lazily per plane** on first UAV view instead of eagerly allocating both planes at texture creation (`textures.rs`, `views.rs`).
- Snapshots `Gone::bytes` at retirement so concurrent twin creation cannot underflow waiting-byte counters, drops the `unborn` lock before D3D12 resource creation, tracks `handed_twins` + `waiting_twins` (`sync_twins()` on `emit()`), preserves twin handles across coalesced layout transitions, and clears `waiting_twins` on list exit so unhanded planes are never transitioned or copied back.

### 4. Ray Tracing & Acceleration Structure (BLAS) Optimizations
- **Smaller VA & metadata footprint** (`rays.rs`, `hooks_rays.rs`): shrinks ray VA span on `< 5 GiB` GPUs (`512 MiB`, cutting `places` from `32 MiB` to `8 MiB`) and caps RT materials at `8,192` on constrained profiles.
- **Capped persistent unpacked-index cache** (`rays.rs`, `structures.rs`): caches unpacked triangle indices for `ALLOW_UPDATE` BLASes inside `Rays::pool` (capped at `8 MiB` on `< 5 GiB`, `32 MiB` under `10 GiB`, `64 MiB` otherwise; `cap / 4` per-BLAS ceiling, skipped while `card::short()`, frame-delayed release). Populates on the **first update** so one-shot meshes consume zero cache budget, transfers entries across BLAS compaction, and includes index address and winding bit in `Inputs::sum()` to prevent stale hits.
- **Adaptive scratch `Bench` management** (`structures.rs`): scales scratch floor to `4 / 16 / 32 MiB`, releases idle buffers after 60 frames, and shrinks spike-grown buffers back to floor after 8 consecutive small batches when VRAM is short.
- **Lower CPU/barrier overhead**: inlined `Run.words: [u32; 24]` and removed redundant double barriers after `barrier_after_build` / `barrier_after_copy`.

### 5. Enhanced Barriers, Copy Paths & GPU Synchronization
- **Barrier coalescing & visibility** (`layouts.rs`, `recorder.rs`): `mark_wrote` prevents `rows_in_place` self-re-enqueue loops; per-batch `coalesce_changes` merges contiguous mips/slices/planes with reused scratch `Vec`s; `leaves_written` skips redundant global `SYNC_ALL` barriers on non-twin UAV transitions; `rays.rs` narrows unpack/build/UAV/copy barriers.
- **Copy & upload efficiency** (`buffers.rs`, `cached.rs`, `files.rs`, `transfer.rs`, `submit.rs`):
  - Batched command-list returns (`give_back_batch`).
  - 8-way sharded `cached.rs` blocks with a single `_mm_mfence()` per sweep.
  - Syscall-free `buffers::readable()` fast path over permanently committed `pieces::around(...)` ranges, canonicalized `INSIDE` skip for shown-in-place buffers (avoiding redundant copies and inflated copied-byte counters), and bounded diagnostic counters for unlock range analysis.
  - 1-byte probe before expanding `files::COPY` past `8 MiB` and self-healing `p.left` recovery.
  - Deduplicated in-place row write tracking by address (`textures.rs`) and stack-allocated clear targets (`transfer.rs`).

### 6. Pipeline Cache, CPU Threading, Upscaling & UI
- **PSO cache stability** (`pipelines.rs`, `host_cache.rs`, `start.rs`): commit-only `ram_pressured()` check with a `2,560`-pipeline eviction floor on `< 20 GiB` RAM systems to prevent thrashing, `2 GiB` host-cache reserve, and scaled compile thread counts (`4 / 6 / 8`).
- **Scheduler & recording efficiency** (`order.rs`, `jobs.rs`, `recorder.rs`, `ahead.rs`): caps elevated worker priority at `THREAD_PRIORITY_HIGHEST` (preventing starvation of driver/audio/frame-pacing threads), limits background lookahead concurrency to `4`, defers `self.list()` lookup below `graphics_program(bits)` in `draw()`, removes `ahead.rs` O(N²) scans, and eliminates redundant clones in `layouts.rs`.
- **Upscaling & sampler defaults** (`dlss.rs`, `samplers.rs`): defaults to `PRESET_K` / `UltraQuality` support and `8×` anisotropic filtering on `< 5 GiB` VRAM GPUs.
- **Presentation & overlay responsiveness** (`screen.rs`, `pause.rs`): non-blocking `try_lock()` in `Screen::line()`, explicit release of upscaler/frame-generation/`plain` surfaces before `ResizeBuffers`, and hoisted widget-tree scanning (`4 → 1` walks) in `achievements/pause.rs`.

### 7. PotatoDarner Menu, `4GB settings` Preset & GPU/VRAM/Barrier Fixes (`v0.1.3`–`v0.1.4`)
- **Rebranded F1 menu & `4GB settings` preset** (`panels/f1/`): warm obsidian / golden-amber / mint-teal theme, rounded `PD` badge, header release badge & footer build string (`v0.1.4`), and a one-click **4GB settings** preset covering graphics and engine tweaks.
- **Less PCIe texture spilling** (`card.rs`, `files_card.rs`, `files.rs`): lowers `< 10 GiB` restore hysteresis (`comfort_for`) so ~198 MiB more textures stay in fast VRAM on 3.5 GiB budgets instead of waiting behind double-counted `free_for + comfort` headroom; credits freed non-`beside` heaps back into `Card::left` immediately in `tidy()`; splits `kept_vram_bytes()` from L0 `beside` RAM in `Files::trim` and `kept_for_later()`.
- **Fewer GPU barriers & PCIe stalls** (`files_card.rs`, `transfer.rs`, `layouts.rs`): removes redundant global `COPY_DEST -> COPY_SOURCE` barriers in `fill_captures()` and skips them in `fill()` unless the source was written earlier in the same command list; filters skipped/waiting `in_place` textures in `rows_in_place()` *before* opening a command list or emitting layout barriers; switches wide rows in `rows_in()` to `send_wc_nofence` + single trailing `wc_fence()`; skips `SYNC_ALL` memory barriers when cancelling strictly read-only `DepthRead` transitions.
- **Tighter staging, scratch & heap caps** (`transfer.rs`, `files_card.rs`, `structures.rs`, `space.rs`, `cached.rs`): caps `GPU_UPLOAD` staging chunks to `2` on `< 5 GiB` VRAM (`~24 MiB` saved when `!short`), caps write-back RAM staging to `6 / 1` on `<= 16 GiB` RAM, enables ray-structure bench shrinking and 60-frame idle trim on `small_vram()`, lowers pre-short small-VRAM empty-heap reserve and `low_for` from `12 MiB` to `6 MiB`, and stack-allocates up to 8 block snapshots in `cached::whole()`.

### 8. Native Series S Preset, Top-Right Benchmark & Late-Run Cliff Fixes (`v0.1.5`)
- **Native Series S preset** (`panels/f1/extra.rs`, `picture.rs`, `locales/*.json`): adds `"Native Series S"` (`series_s`) right after `"4GB settings"` restoring `series-s` console defaults (`1920×1080`, title TAAU `1280×720`, hardware RT default, `DARNER_RR=0`, and resetting all 42 `[untested]` engine tweaks).
- **Top-right F1 driving benchmark with read-only save protection** (`panels/f1/beach_bench.rs`, `overlay/dmenu.rs`, `look.rs`, `system/saves.rs`, `trainer/mod.rs`, `render/frames.rs`): adds a **Benchmark** pill left of the `Expert` switch that blocks all disk save writes and deletes (`saves::set_read_only(true)`), teleports to the heavy coastal street corridor from `tools/bench-kit/routes/areas.txt`, spawns a vehicle, and logs lossless frame times, 1%/0.1% lows, p50/p95/p99, draws, VRAM, shared/beside, strayed memory, and RAM to `%LOCALAPPDATA%\darner\logs\benchmark-ocean-beach-*.log`.
- **Preventing late-run WDDM eviction & frame-time collapse** (`space.rs`, `card.rs`, `views.rs`, `transfer.rs`, `files_card.rs`, `files.rs`, `stale.rs`, `layouts.rs`, `limit.rs`):
  - Lowers dealt `space.rs` buffer-slab residency priority to `NORMAL` on `< 5 GiB` VRAM so WDDM protects active render targets and RT BVHs ahead of streaming buffer slabs.
  - Adds a 1 s empty-heap grace period (unless over DXGI budget) and raises `short()` reserve from `4` to `8` slabs (`low_for = 3 MiB`) to eliminate `CreateHeap`/`UpdateTileMappings` thrash.
  - Moves `Uploads` CPU→GPU copy staging out of `GPU_UPLOAD` VRAM into `D3D12_HEAP_TYPE_UPLOAD` system RAM (`Mapped::new_upload`).
  - Splits `Store::trim` (`trim_split`) so DXGI VRAM pressure keeps up to `min(256 MiB, avail_phys / 4)` of warm L0 `beside` textures when free RAM/commit permits (`>= 512 MiB` / `>= 4 GiB`).
  - Allows L0 spill down to `128 MiB` free RAM only when VRAM is actively evicted (`strayed >= 64 MiB`) and pagefile commit has `>= 4 GiB` free.
  - Halves `stale.rs` dead-target demotion windows (`OLD_PICTURE 1200 → 600`, `OLD 3600 → 1800`) on `small_vram() && short()`.
  - Widens `< 10 GiB` `comfort_for` to `4%` (`[96, 256] MiB`), drops freed DEFAULT heaps before crediting `left` (capped at `0`), rate-limits `l0_skipped` warnings, clarifies `on card` vs `total incl. beside` in `files:` logs, drops redundant frame-end `after_visit()` in `rows_in_place()`, and skips back-to-back double `SYNC_ALL` barriers between `Tracker::leave()`+`emit()` and `Tracker::enter()`.

### 9. Present, RT, PSO, Streaming & Audio Threading Optimizations (`v0.2.0`)
- **Single HDR/PQ present pass with frame generation + UI overlay** (`screen.hlsl`, `screen_over.dxil`, `screen.rs`): replaces the duplicate full-screen `TEXEL` draw with `CopyResource(buffer, plain)` followed by a premultiplied-alpha `over_only` draw that discards transparent overlay pixels (while preserving panel state and input region tracking).
- **Zero NVIDIA PSO eviction freezes** (`pipelines.rs`): restricts `ram_pressured()` cap shrinking to Radeon (`ram_pressured_for`), eliminating internal-pool PSO thrash on NVIDIA during long sessions (`6,416 → 0` evictions, `4,972 ms` max freeze removed).
- **RT PrebuildInfo caching, unpacked-index reuse & scoped copy barrier** (`rays.rs`, `structures.rs`): caches `UpdateScratchDataSizeInBytes` in `Built` to skip repeated PrebuildInfo queries on matching BLAS refits (`1.323 → 0.679` calls per build), narrows `rays::barrier_after_copy` to `COPY → COPY`, decouples packed-index caching per geometry, and retains half the unpacked-index cache cap (`4 MiB` on 4 GB cards) under `short()` (`0.1% → 71.6%` reuse).
- **Commit-aware move gating & startup spill fixes** (`files_card.rs`, `limit.rs`): caches `can_spill` on `Card` to gate emergency move batches, multi-heap closes, `draining`, and `32 ms` emergency `tidy()`; guards `fetch_back()` behind `textures::scene_ready()`; and marks pre-ready startup as VRAM-strained when free commit is healthy (`0` spill skips).
- **Oversized dead render-target demotion** (`stale.rs`): demotes unused non-square targets `>= 2×` the largest active picture size to `MINIMUM` residency priority after `old_picture` under `small_vram() && short()`.
- **O(1) empty-heap checks & multi-heap refill** (`space.rs`): adds `Tiles::empty_seq` to remove O(N²) `b.empty` scans under `space.backing` and lets `round()` deal up to 4 heaps per wakeup until `free >= low`.
- **Streamed view backoff fix** (`views.rs`): adds `keep_or_clear_backoff` so repeated arrivals of the same `(handle, words)` preserve active backoff instead of resetting it on every frame (`51.3 ms → 18.0 ms` max wait).
- **Bulk Opus audio priority isolation** (`darner-sound/src/crew.rs`): runs bulk `Job::Packet` Opus decoding at `THREAD_PRIORITY_ABOVE_NORMAL` so heavy bursts cannot preempt lighting or the D3D driver, while keeping `Job::Block` (reverb) and `Job::Voice` at `THREAD_PRIORITY_TIME_CRITICAL` so mixer rings stay fed.
- **Default-off slow PCIe constant verification** (`cached.rs`, `kept.rs`): gates `Kept::look()` readbacks behind the existing `DARNER_PC_RENDER_CACHED_CHECK=1` switch (no new env vars).
- **Measured on the same RTX 3050 Ti Laptop (4 GB VRAM, 16 GB RAM, `series-s`, `1280×720`, DLSS Quality `0.667`, XeSS FG 2×):**
  - Ocean Beach benchmark (`v0.1.5` vs `v0.2.0` candidate): `16.17 → 17.18` avg FPS (`+6.2%`), `p50` `61.70 → 57.17 ms` (`-7.3%`), `min` `49.93 → 32.29 ms`, while rendering `+5.9%` more draws/frame (`5,133 → 5,438`).
  - Gameplay `render::frames`: `18.33 → 20.27` avg FPS (`+10.6%`, median `18.10 → 19.50`).
  - `0` errors, `0` PSO evictions, `0` `L0 spill skipped` warnings, `0` startup `fetch_back`, `0` late reverb blocks.

## Documentation

| Guide | What it covers |
|---|---|
| [Setup and save migration](docs/setup-and-quickstart.md) | Folder layout, `nv-profile`, `series-s` / `series-x`, laptop GPU choice, save transfers |
| [Troubleshooting](docs/troubleshooting-and-crashes.md) | Exit codes and crash offsets |
| [Controls and input](docs/controls-and-input.md) | Mouse and keyboard, DualSense, `controls.ini`, `mods\` |
| [Achievements](docs/achievements.md) | Unlock notices, pause-menu entries, saved progress |
| [FAQ](docs/faq.md) | Common questions |
| [Switches](docs/environment-variables.md) | Every command and `DARNER_*` switch |

## Building from Source

Requirements: Windows 10/11 x64, Rust via rustup (matching `rust-toolchain.toml`), Visual Studio 2022 C++ Build Tools, and Windows 10/11 SDK (`dxc.exe`).

**Always use `--release` for playable performance** (enables Fat LTO and full optimizations across crates). Build `native/` first, then point `DARNER_NATIVE_DIR` at its release output:

```powershell
cd native
cargo build --release --locked -p potatodarner-native --target x86_64-pc-windows-msvc
cd ..
$env:DARNER_NATIVE_DIR = "$PWD\native\target\x86_64-pc-windows-msvc\release"
cargo build --release --locked -p potatodarner
```

This produces:
- `target\release\potatodarner.exe` (launcher)
- `native\target\x86_64-pc-windows-msvc\release\potatodarner-native.exe` (program builder, embedded into `potatodarner.exe`)
- `native\target\x86_64-pc-windows-msvc\release\potatodarner_native.dll` (runtime library, embedded into `potatodarner.exe`)

Without `DARNER_NATIVE_DIR`, `potatodarner.exe` still builds for CLI/inspection commands but reports that it was built without the native Windows runtime.

### Optional Runtime Components

Redistributable SDK binaries are **not** included in this repository. Place them beside `potatodarner.exe` (or fetch them via CLI commands):

| Component | Location / Env Var | Notes |
|---|---|---|
| Direct3D 12 Agility SDK | `D3D12\D3D12Core.dll` beside `potatodarner.exe` | From `Microsoft.Direct3D.D3D12` 1.620.2 (`build\native\bin\x64\`). |
| DLSS / Streamline | `DARNER_DLSS_PATH` or `dlss\` beside `potatodarner.exe` | Run `potatodarner get-dlss` or copy your own files. |
| AMD FSR | `DARNER_FSR_PATH` or `fsr\` beside `potatodarner.exe` | Run `potatodarner get-fsr` or copy your own files. |
| Intel XeSS FG | `intel-xess\` beside `potatodarner.exe` | Run `potatodarner get-xess` or copy your own files. |
| SDL3 (optional pads) | `DARNER_SDL_PATH` or `SDL3.dll` beside `potatodarner.exe` | Optional for generic/Switch Pro controllers. |

`potatodarner.exe` requires the [Visual C++ 2015–2022 x64 Redistributable](https://aka.ms/vs/17/release/vc_redist.x64.exe).

### Launch Example

```powershell
& .\target\release\potatodarner.exe run "C:\path\to\title.exe" --execute --console series-s
```

## License and Credits

PotatoDarner is a fork of [Darner](https://git.gtahub.st/TrustNo1/Darner) and is licensed under **GPL-3.0-or-later** (see [LICENSE](LICENSE)). Upstream projects and contributors are credited in [NOTICE.md](NOTICE.md) and [CREDITS.md](CREDITS.md).
