# NovaLarp — working notes (2026-12-10)

NovaLarp is LarpCity `larp` **1.2.5-rc.1** plus Nova's own changes (dynamic VRAM governor, filled
levels, texture size cap, mip bias, RAM guard, HDR, CPU/thread tuning). The log's start line says
so: `NovaLarp 1.0 (SeriesS-6G unified build on larp 1.2.5-rc.1)`.

Target machine: RTX 4050 Laptop (6 GB; DXGI budget 5,153 MB), 16 GB RAM, i7-13700H, Series S profile.

## The two problems

1. **Stutter in indoor places** (stores, interiors).
2. **Dark blotches on character clothing** that move from frame to frame.

## What the logs showed (runs of 2026-12-09)

- The card sat over its 5,153 MB budget in most minutes; median 15–22 fps with the GPU 94–100 % busy.
- With `stream_budget` at 2,000–2,816 MB the title was refused 7–129 million streamed loads a minute
  and asked for them again every frame (models and textures dropped and reloaded).
- Two runs with `stream_budget = 3072` and `texture_detail = 2 levels down` had no refusals and a
  26–30 fps median.
- Nova's dynamic VRAM governor reached its 512 px stage within about 20 s and never stepped back,
  while the card stayed over budget.

## Compared with LarpCity v1.3.1-rc.3 (both measured from the 1.2.5-rc.1 base)

Already in Nova, identical to rc.3:

- **#433** black / flickering objects on NVIDIA (`USER_ZERO`: graphics stages read root constants at
  `row + a host zero`). `crates/larp-shader/src/emit/lower.rs` `user_zero_wanted`, host side in
  `crates/larp-gpu/src/draw.rs`.
- **#432** blocky tiled sun shadows (`ir.rs` `site_pairs` / `early_out_continuation`, the
  `Rule::LanePairs` entries in `emit/by_hash/whole.rs`).

Ported into Nova on 2026-12-10 (not compiled or tested yet):

- **Render-target heap kept on the card** (#3789, #4650): `crates/larp-gpu/src/residency.rs`
  `alias_pool()` and its call in `crates/larp-gpu/src/poolheap.rs`. The shared alias pool's heaps
  (about 0.5 GB of render targets and depth buffers) get the render targets' residency priority, so
  Windows does not move them to system memory when the card is full. Upstream measured an 8 GB card
  at 7.7 fps without it and 18–20 fps with it. Default on; `LARP_RESIDENCY_ALIAS_POOL=0` turns it
  off; needs `LARP_RESIDENCY_PRIORITY` on (Nova's launcher sets it to 1).
- **Starved stream-budget warning** (#4320): `crates/larp-gpu/src/pager.rs`. One WARN line when a
  `stream_budget` set at launch makes the title refuse 10,000+ loads in one report period.

Ported into Nova on 2026-12-10, second pass (graphics; not compiled or tested yet):

- **A new shader is compiled by one worker only** (rc.1, "slow initial loading"):
  `crates/larp-gpu/src/pipeline/make.rs` `Queue::pop_graphics` / `Pending::stage_keys`. Workers pass
  over a graphics pipeline whose new shader another worker is compiling (up to 256 deep), so the
  driver does not compile it twice; upstream measured -14 % compile time on a cold cache. Only the
  order changes. Test: `graphics_lane_passes_over_a_shader_another_worker_compiles_first`.
- **F10 picture controls** (rc.3), on the Display tab:
  - **HDR** section: `hdr`, `hdr_paper_white`, `hdr_peak_nits` (`crates/larp-gpu/src/hdr.rs` is
    rc.3's: the same functions as before plus `ask_hdr` / `ask_paper_white` / `ask_max_nits`;
    paper white changes live). At default the rows follow `LARP_HDR`, `LARP_HDR_PAPER_WHITE`,
    `LARP_HDR_MAX_NITS`, so the Nova launcher's `hdr = on` still turns HDR on.
  - **Screen effects** section: `vignette`, `film_grain`, `lens_flares` (`crates/larp-hle/src/screenfx.rs`,
    game build 1.0.2.1 only; grain and flares are marked experimental upstream). Default on, as the
    title draws them. Nova's own `LARP_NO_AIM_VIGNETTE` / `LARP_NO_LENS_FLARE` patches hook other
    sites and still work beside them.
  - **Field of view** section: third/first person, on foot/vehicle, 80-120 degrees
    (`crates/larp-hle/src/fov.rs`, build 1.0.2.1 only). Default is the title's own.
  - Wired in `crates/larp-game/src/settings.rs` (rc.3's table without its weather row),
    `crates/larp-hle/src/settings.rs`, `settings/look.rs`, `crates/larp-hle/src/lib.rs`,
    `apps/larp/src/run.rs`; their strings added to all 11 `locales/*.json` from rc.3's translations.
- Left out of rc.3 on purpose: the weather fix row, the "recommended settings" screen, the LOD scale
  hold.

In rc.3 but not ported (judged not related to the two problems): ray-query site work, opt-in NVIDIA
float fast paths (`LARP_HOST_FLOAT`), cube-map sampling, buffer heap free-list rework, mods /
zip-logs / nv-profile / recommend commands. rc.3 changed no file in `shaders/replace/`. (Its
reciprocal rounding fix, `rcp_rounded`, came in the third pass below.)

## Ported from VODKA 0.5.1 and GimzzyLarp 4.5.2 (2026-12-10, third pass; not compiled or tested yet)

Both are GPL-3.0-or-later larp forks; each change was ported by hand (the trees differ in ~270 files).
The full comparison, with what was left out and why, is `Downloads\11\nova-port-candidates.md` on the
PC it was written on.

- **A1, clothing / foliage blotches** (`LOOPS_OPEN`, VODKA; GimzzyLarp names the same nine programs
  `COUNTED_LOOPS`): `crates/larp-shader/src/emit/by_hash.rs` `LOOPS_OPEN` (the six blotch programs
  below plus `d7db57731ada919b`, `b4b0427232707598`, `abd7a22106898c66`), `ir.rs` `loops_open` /
  `with_loops_open` and the stall guard's `cautious` test in `without_skips`, wrapped in `emit/mod.rs`
  `emit`. For these programs the stripped form no longer keeps the skips the guard's cautious half
  kept, so they stop falling to the approximate local-waves form. All their loops end on scalar counts
  and their `STRIPPED_GONE` marks end them for an empty wave; the water program the guard was written
  for (`5dc3b25986622949`) keeps it. Risk to watch: the cautious half once stopped a GPU hang (Xid 109)
  on an RTX 4080; if the card hangs or the game freezes in shadowed places, this is the first suspect.
  Keyed in `rules_for` (tag 10). Test: `loops_open_is_nine_stripped_gone_shadow_programs_and_not_the_water`.
- **A2, root signatures made in the same order every run** (GimzzyLarp `pipeline/roots.rs`): new
  `crates/larp-gpu/src/pipeline/roots.rs`, used by `pipeline/host.rs` `cached_root`. The list is
  `root-signatures.bin` in the pipeline cache folder (tag `NOVROOT1`); the first run writes it, the
  runs after it make those first, in that order, so pipelines made from their blobs are not partly
  compiled again (GimzzyLarp measured 13–20 s vs 1.4–1.7 s for 234 of them). A new root signature
  is now made under the map's write lock (so the listed order is the made order). Log line:
  `host root signatures: those of earlier runs made again first`.
- **C1, the title's upscaler mip bias** (GimzzyLarp `sampler.rs` `level_bias`): a console sampler's
  second bias (the title's upscaler bias, -1.58 at 2/3 scale) was dropped. It now stands **only while
  `LARP_MIP_BIAS` is off** (`mip_bias::offsets`); with Nova's own offset set the second is still left
  out, so the two never stack. The Nova launcher sets `mip_bias = auto-soft` by default, so to get the
  title's bias put `mip_bias = off` in `options.ini`. It is about one mip sharper than auto-soft at
  DLSS Quality (-1.58 vs -0.58): watch VRAM and shimmer.
- **C2, DLSS history restarted after a pause or a loading screen** (GimzzyLarp `history_is_old`):
  `crates/larp-gpu/src/dlss.rs` `History::last_good`, `HISTORY_KEPT` (1 s). Log line (3 times at
  most): `DLSS: history restarted after a break of over a second`.
- **C3** sampler heaps: the slots past the title's keep the linear sampler (the null fill overwrote
  them with point samplers; LarpCity #4133). `descriptor/host.rs`.
- **C4** ray queries: `tmin` held at +0 or more (negative or denormal made invalid rays; mythical
  d639ce9). `emit/rayquery.rs` `traced_tmin`.
- **C5** staged descriptor slots made null when their resource is released (LarpCity #5145).
  `descriptor/stage.rs` (`Staged` and `Ended` drops).
- **C6** the card-memory placement check and its count in one atomic step (larp-amd PR 727).
  `cardmem.rs` `may_place`.
- **C7** an empty shader-cache file (what a system crash can leave) is translated again; writes are
  synced before the rename (LarpCity #4355). `crates/larp-pipeline/src/cache.rs` `kept`.
- **C8** `rcp_rounded` (LarpCity #3251): a reciprocal that a rounding reads soon after is corrected to
  the rounded reciprocal, ending 4 x 4 squares in water, boat and glass reflections. `emit/lower.rs`
  `rcp_quantized`, `rcp_rounded`; CPU twin and tests in `rcp_tests`.
- **C9** wave64 tile-list allocations on 32-lane hosts (GimzzyLarp `tile_alloc.rs`, from CNF): a program
  with the exact two-allocation pattern has each lane take its own slot, so the two half-waves stop
  overwriting each other's tiles. New `crates/larp-shader/src/tile_alloc.rs`, applied in
  `native.rs` `patched_code`; on by default, `LARP_TILE_ALLOC_PATCH=0` turns it off (in
  `larp_shader::SWITCHES`). Which of the title's programs match is not known.

**The shader cache is rebuilt once** after installing this build: A1, C4, C8 and C9 change the
translator's sources (`larp_shader::sources`), so every translation is made again (and its pipelines).
Click through the first long load; let it finish before judging stutter or fps.

## Ported from VODKA 0.5.2–0.5.4 (2026-12-11, fourth pass; not compiled or tested yet)

Most are LarpCity fixes VODKA took in; each was ported by hand at the site VODKA changed. V8 changes
the translator too, so it rides on the same one-time shader rebuild as the third pass.

- **V1, coloured outlines along water edges** (LarpCity #1816): `crates/larp-gpu/src/poolheap.rs`
  `lay_out` holds two alias-pool members' host overlap to the bytes they share on the console
  (`allowed_overlap`). Nova shares the pool on this card (budget under 12 GiB), so it was exposed.
  Uses a little more VRAM. `LARP_ALIAS_OVERLAP_LIMIT=0` turns it off. Log line:
  `alias pool: host overlaps held to the console's common bytes`.
- **V2, camera turn limit removed** (LarpCity #3362): `crates/larp-game/src/hooks.rs`
  `Hooks::turn_limit` (`ja` at title+0x8752D4 made six nops, bytes checked first),
  `apps/larp/src/hooks.rs` `turn_limit`, called in `run.rs` after `first_person`. Less DLSS ghosting
  on fast turns. `LARP_TURN_LIMIT=1` keeps the title's. Log line: `motion vectors follow the camera
  through fast turns`.
- **V3, heap pass stamp** (LarpCity #5504): `crates/larp-gpu/src/draw.rs` heap buffer pass: the frame's
  stamp is published after the pass, under a lock, so a list recorded at the same time waits for it.
- **V4, typed buffer views reach 4 KiB past the title's count** within their host copy (LarpCity #5522,
  stale fog / cloud tiles in open sky): `descriptor/host.rs` `VIEW_SLACK`, `with_slack`.
- **V5, a read lock's unlock no longer closes a write lock** at the same address (LarpCity #5466):
  `crates/larp-gpu/src/wcheap.rs` `unlocking`.
- **V6, unaligned read of a pipeline subobject's bytecode** (LarpCity #5473): `pipeline.rs`.
- **V7 + V9, ray-tracing structure updates**: an in-place update keeps the compactability of what it
  updates (`compactable_after_build`; VODKA #158 / #66, objects vanishing when shot or crashed), and
  is made only where the flags and geometry layout match the built structure, else a full build
  (`update_compatible`, `geom_signature`; LarpCity #5464). `crates/larp-gpu/src/rt.rs`.
- **V8, mirror makeup dark and glossy** (LarpCity #3260 + #3261): `native.rs` reads `CB_SHADER_MASK`;
  `emit/lower.rs` `color_outputs` numbers color exports densely over the enabled targets where the
  exports are exactly `mrt0..N-1`; `emit/by_hash/bounded_scalar_reads.rs` names the decoration blur's
  two programs, whose computed-offset table reads take a bounded slot (`Lower::smem`).
- **V10, bulk compile waits on low memory** (VODKA #239 / PR #209): `pipeline/make.rs`
  `wait_for_memory_headroom`. During the menu hold or a load's phases, workers past the first two wait
  while free RAM or free commit is under 2 GiB, until both are over 3 GiB. Log line (once):
  `host pipeline workers: little free memory`.
- **V11, a pipeline refused with a shader replacement is made again with the translation**
  (VODKA 0.5.2): `pipeline.rs` `Shader::unreplaced_translated`, `pipeline/host.rs`
  `HostPipeline::build(.., fallback)` and `Stage::fallback`, at a refused root signature or compute
  pipeline. Log lines: `refused with a shader replacement, made again with the translation`.
- **V12, two use-after-free fixes in the HLE**: `crates/larp-hle/src/modules/dstorage.rs`
  `QueuedRequest` holds the request's file while it is queued or running (LarpCity #5461);
  `xasync.rs` reads an async call's completion routine and queue before its status is published, and
  the task runs the routine it read (`TaskCallback`; LarpCity #5490).
- **V13, the view heap's shift table holds its buffer** (LarpCity #5488): `descriptor/host.rs`
  `Shifts::_buffer`, so `stage::REGION`'s clone never outlives the mapping.

Left out of VODKA 0.5.2–0.5.4 (frame generation, its mouse code, async compute, its own regressions):
`Downloads\11\nova-port-candidates.md` on the PC it was written on.

### Clothing blotches: not fixed upstream either

(2026-12-10, third pass: VODKA's and GimzzyLarp's fix for these six, `LOOPS_OPEN`, is now ported; see
A1 above. What follows is the state before it.)

Six tiled sun-shadow programs move values between lanes (DPP rows, `v_permlanex16_b32`,
`v_readlane_b32`) and have no exact form on 32-lane NVIDIA hosts, in rc.3 as in Nova: they run as two
32-lane halves, each deciding the console wave's values on its own. rc.3's own note says "why is
still open" (`crates/larp-shader/src/emit/by_hash/stripped_gone.rs`).

| Hash | Program |
|---|---|
| `f133e35efed2a48a` | CS_ShadowRenderTiledCascadesAlphaCBPPPC |
| `20b78ee12ecdb57d` | CS_ShadowRenderTiledCascadesCBPPPC |
| `ce79e9eba7ae0348` | CS_ShadowRenderTiledCascadesPPPC |
| `fa0bd10a35bfef3c` | CS_ShadowRenderTiledMiscAlphaPPPC |
| `922e1d0ee1e19a85` | CS_ShadowRenderTiledCascadesAlphaCB |
| `be6ce5d849d51127` | CS_ShadowRenderTiledCascadesCB |

- Upstream's workaround (`docs/troubleshooting-and-crashes.md`): `shadow_soft_shadows = low`,
  `directional_screen_space_shadow_quality = 0`, `rt_directional_shadows = low`.
- Quick test of the cause: launch once with `LARP_LEAVE_OUT` set to the six hashes (comma separated);
  if the blotches go, these programs are it.
- Unconfirmed lead for a real fix: in `emit/lower.rs`, DPP (`fn dpp`) and `v_permlane16/x16_b32`
  read a source lane that is outside EXEC as the host gives it ("shortcut" comments). The console
  instead keeps the destination (bound_ctrl 0) or reads 0 (bound_ctrl 1). Under `Rule::LanePairs`
  every host lane runs, so such a read returns that lane's stale register. That may be why lane pairs
  draw dark blocks for these six. The plain cascades program has a hand-written replacement
  (`shaders/replace/191ecaed66eea3b1.compute.hlsl`) that a fix could follow.

## Building on another Windows PC

1. Install **Visual Studio 2022 Build Tools** with the "Desktop development with C++" workload
   (MSVC v143 x64 tools + a Windows 11 SDK). The SDK's `dxc.exe` compiles `shaders/replace/*.hlsl`
   into `target/shader-replace/` during the build (that folder is not in the repository).
2. Install **Rust** with rustup (https://rustup.rs). `rust-toolchain.toml` pins 1.98.1; rustup
   fetches it on the first build.
3. Build:

   ```powershell
   cargo build --release -p larp
   ```

   The result is `target\release\larp.exe`. The changed code's tests:

   ```powershell
   cargo test -p larp-gpu --lib -- residency pager
   ```

   The third pass's tests (A1, A2, C1–C9):

   ```powershell
   cargo test -p larp-shader
   ```

   ```powershell
   cargo test -p larp-gpu --lib -- dlss sampler mip_bias roots pipeline::host
   ```

   ```powershell
   cargo test -p larp-pipeline
   ```

   The fourth pass's tests (V1–V13):

   ```powershell
   cargo test -p larp-game hooks
   ```

   ```powershell
   cargo test -p larp-gpu --lib -- overlap_tests update_tests descriptor
   ```

   ```powershell
   cargo test -p larp-hle --lib -- dstorage xasync
   ```

4. Install: back up the install's `bin\larp.exe`, then copy the new one over it. The install's
   `bin\shader-replace\` already matches these sources (no shader source changed). After the third
   pass the first run rebuilds the whole shader cache (see above).
5. The install's shader cache was deleted on 2026-12-09, so the first runs rebuild it: longer loads
   and more hitches until it is filled again.
6. In the run's log (`logs\play-*.log`, UTF-16), look for
   `residency: the shared alias pool's heaps at the render targets' priority` with `on=true`.

## The install's own settings (not in this repository)

- `options.ini`: `stream_budget = 2816` (the refusal storms above), `dynamic_vram = on`.
- `data\<title id>\settings.ini`: `texture_detail = 1 level down`, `shadow_soft_shadows = high`.
- These were left as the user had them. Any default changed in code does not apply while these lines
  set the values.

## Reference

- `docs/nova/rc3-texture-patch.patch`: a patch written on 2026-12-10 for LarpCity rc.3-test1 (not
  Nova): stream budget never under 3,072 MB on cards under 10 GB, and texture detail by default from
  the card's memory (2 levels down under 7 GB). Not applied here: Nova's texture handling is its own
  (`crates/larp-gpu/src/cardmem.rs`, `pager.rs`). Kept as an idea to port.
- `.github/workflows/` is left out of this repository: upstream's CI and mirror jobs, which need
  upstream's secrets.
