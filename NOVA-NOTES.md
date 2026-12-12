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

## Ported from GimzzyLarp V4.6 / V4.7 (2026-12-11, fifth pass)

Source: `Downloads\GimzzyLarp-V4.7\gimzzylarp` (GPL-3.0-or-later). Gimzzy's tree has diverged far
from Nova (about 100 files Nova does not have: its own mouse and keyboard layer, its own audio stack,
its own F10 menu), so each item was ported by hand at Nova's own site. Below is where each item of
its V4.7 update text stands in Nova.

Ported:

- **Drive nearly full / PC memory nearly out warnings** (V4.6/V4.7 `memwatch.rs`):
  `crates/larp-gpu/src/memwatch.rs`, started beside `ramguard` in `host.rs`. A line at the top of the
  screen while the shader cache's drive (`LARP_CACHE_DIR`) has under 2 GB free, or (at most once in ten
  minutes) when the PC has under 2 GB of commit left after the game has run (`LARP_MEMORY_WARNING=0`
  turns that one off; F10 > Speed). Also memory lines in the log when the frame rate collapses
  (`memory (FRAMES COLLAPSED): …`, `memory: card by pool: …`; `LARP_MEMORY_WATCH=0` turns the thread off).
- **Drag the panels with the mouse** (V4.7 `overlay::drag`): `crates/larp-gpu/src/overlay.rs`
  (`MOVED`, `RECTS`, `drag`, `positions`, `place_rect`) and `crates/larp-hle/src/modules/gameinput.rs`
  `drag_panels`. While F10 is open (the pointer is free), the left button drags the F9 panel, the top
  warning/progress panel or the classic F10 panel; the topmost is tried first and a picture as large as
  the output (the new look) does not move. Places kept in `panels.txt` beside `settings.ini`.
- **Quit game** (V4.6): a row in both F10 styles (classic panel's first page, new look's Display > Menu
  section), two presses (`extra::quit`).
- **Low VRAM preset** (V4.6 `graphics = low vram`): `extra.rs` `apply_low_vram_preset`, a row beside
  the performance preset (Upscaling > Detail). Only ever saves more: texture detail at least 1 level
  down, upscaler mode no larger than balanced (left at default: kept), stream budget at most 3000 MB
  unless the command line / launcher gives it (Nova's launcher does: `stream_budget = 2816`). Kept
  values restore with the same row.
- **F10 > Speed tab** (V4.7, new look only): start options for the switches Nova has — Save RAM
  (`LARP_RAM_GUARD`; Nova's launcher sets it to 1, so the row shows as fixed), low memory warning,
  open driver cache in menu, reuse small GPU memory, geometry memory step (1/2/4 MB), hair sun
  shadows, GI ultra reflections fix. Mapped to their variables at the start in `run.rs`
  `menu_choices`. Gimzzy's other Speed rows (`LARP_URGENT_HELP`, `LARP_KEEP_SIBLINGS`,
  `LARP_DRIVER_FILL`, `LARP_WARM`, `LARP_PIPELINE_THREADS`, `LARP_COMPILE_ASYNC`, …) drive Gimzzy
  subsystems Nova does not have.
- **Less video memory held by the geometry pool** (V4.7, Nerr): `pieces.rs` `chunk()`, the sparse
  geometry buffers mapped in 1 MiB chunks instead of 4 (`LARP_GEOMETRY_CHUNK_MB=1|2|4`).
- **Small buffers in a standing heap, fewer hitches** (V4.7, Nerr 5.2 / koolaid): `host.rs`
  `Host::uav_piece` (a `heaps::buffer` piece, not zeroed) for the indirect budget (zeroed by its list)
  and uploaded buffer-object copies (`shadow.rs`). `LARP_SMALL_BUFFERS_PLACED=0`: committed as before.
- **The driver opens its disk cache at the menu** ("less stutter after the menu"): `pipeline/blobs.rs`
  `open_driver_cache`, once, at the first graphics pipeline made from its blob: the same pipeline is
  also compiled without it and let go. `LARP_DRIVER_CACHE_OPEN=0`: not done. Log line: `one pipeline
  compiled without its blob at the start, for the driver to open its disk cache before play`.
- **Glowing hair with ray-traced local shadows low** (V4.7, larp frontier RC9):
  `apps/larp/src/hair.rs`, bit 28 of the strand hair's draw flags set (title+0x3B10A5, 15 bytes, the
  35 bytes there compared first). `LARP_HAIR_TILE_SHADOWS=off` leaves it. Nova's settings have
  `rt_local_shadows = low`, so it applies.
- **Blurry picture with Windows display scaling above 100%** (V4.7): `apps/larp/src/main.rs`
  `dpi_aware`, Per-Monitor V2 before any window. The swap chain keeps the title's own output size
  (1920x1080 in Nova's runs), so this removes the second stretch rather than raising the render cost.
  `LARP_DPI_AWARE=0` leaves the process as Windows starts it.
- **Water reflections at global illumination ultra** (V4.7, Nerr 5.2): `apps/larp/src/gi_ultra.rs`
  (the ultra row's three empty reflection ranges given medium's, all four rows compared first;
  `LARP_GI_ULTRA_FIX=0`) and `draw.rs` `sr_water_resolve_back` (the water's temporal resolve dispatched
  from its full-resolution record), with `resource::texture_width`. Nova runs GI medium, so this only
  matters at ultra.
- **Dark squares on sunlit ground with soft shadows** (V4.6, larpcity/larp PR 4426): translator change,
  `emit/by_hash/rounded_point_samples.rs` (CS_MinMaxGenerateMipMaps `52a86f2c41d1882b`),
  `by_hash::Lowering::rounded_points` (cache tag 11, only that program's key changes) and `lower.rs`
  `point_rounds`: its point samples move up by 1/512 texel. Gimzzy's cube test (`kind == 5`) is
  `kind == 9` in Nova's numbering. Nova runs `shadow_soft_shadows = high`, so it applies. One
  program is translated again on the first start.

Already in Nova before this pass (nothing to port):

- Field of view (rc.3's four FOV rows, in degrees, Display > Field of view).
- Keyboard driving (Controls > Vehicle).
- Panel opacity (HUD > Panels > panel opacity for F9; Display > Menu > menu background transparency).
- RAM saving on by default (`ramguard.rs`: the NVIDIA DXCache trim and RAM relief, on at <= 20 GiB).
- Safer shader compiling when RAM runs low (fourth pass V10, `wait_for_memory_headroom`, watches
  physical memory and commit).
- A crash in a compile worker no longer hangs the start screen (`Pending::catch_make`).
- Blue lines on water edges (fourth pass V1; Nova-Larp also runs `alias_share = off`).
- Dark faces at the mirror (fourth pass V8).
- Lost quick key presses (`gameinput/taps.rs`, LarpCity v1.3.0).

Not ported:

- **Sound clipping**: Gimzzy's fix put its own XMA decoder back to its V4.0.4 code after its 4.5.2
  change. Nova's audio stack is a different one (`apu.rs` 1,772 lines vs Gimzzy's 459) and never took
  that change.
- Gimzzy's own extras that its update text does not name (`LARP_GAME_LANGUAGE`,
  `LARP_HIDE_PIPELINE_BANNER`, pad merge, speckle filter colour, Gimzzy's car-reflection filter fix).

## 16:10 output sizes from VODKA 0.5.5 (2026-12-11, sixth pass)

Source: `Downloads\vodka-0.5.5\vodka-0.5.5` (VODKA PR #233). The title's own mode list is 16:9 only
(3840x2160, 2560x1440, 1920x1080, 1664x936, 1280x720), so a 16:10 size needs patches before the title
runs. VODKA makes them with VI-Ultrawide v0.1.9 by outcome (github.com/outcome/VI-Ultrawide), built in
as the crate `larp-ultrawide`; Nova now vendors that crate as VODKA 0.5.5 has it, with one addition.

- **Resolution** (`settings.ini` `resolution`, F10, `LARP_RESOLUTION`) gains `2560x1600`, `1920x1200`,
  `1680x1050` and `1280x800` (`larp_game::settings::SIXTEEN_TEN`). VODKA's `3840x2400` is left out:
  past 4K's render size it needs larger render-target heaps, which VODKA's capacities give and Nova's do not.
- At start, for one of those sizes, `apps/larp` (`hooks.rs` `sixteen_ten_output`) writes VI-Ultrawide's
  "hosted" patches into the mapped image: the title's mode table, the screen-size setter, the camera
  aspect (3D and cutscenes), the UI projection, viewport and screen rectangle, the Series S UI-plane
  target and FSR4 choice, the HUD and menus laid out at 4K proportions (3840x2400) and drawn back at
  the output size, and the pause map and its cursor. `uw-options.ini` is not used.
- Nova's addition: `larp_ultrawide::patch_hosted` writes them from Nova's own thread right after the image
  is mapped, before any title thread. VODKA instead starts the crate's patcher thread, which searches memory
  for the image, and waits for it at the first settings apply. Nova decides the UI pool and present size
  right after mapping, so it cannot wait like that. Every expected byte is checked before anything is written.
- The UI memory pool (`+0x247AD45` Series S / `+0x247AD4A` Series X) is sized for two UI-plane buffers at
  VI-Ultrawide's UI size plus two at the output (`larp_game::settings::ui_plane`, the same sizes as VODKA's
  back-buffer budget: 1920x1200 90 MiB, 2560x1600 104 MiB). The patches also lift the pool's leftover check.
- If the patches cannot go in (another build, or different code at a site), the run uses the title's own
  size inside the 16:10 one (1920x1200 → 1920x1080), with the pool sized for that. The same applies to a
  16:10 size the title saved from an earlier run when this run has no patches for it (for example after
  setting Resolution back to default): the settings layer puts the listed size in its place at every apply
  (`larp_hle::settings::settle_output`, VODKA's `settle_output`).
- Log lines: `resolution     1920x1200 (16:10): VI-Ultrawide's resolution, aspect and UI patches in (N) ...`
  and `uw: patched the game in memory at ...`. A fallback logs `... not made (...)` or
  `output WxH is not one of the title's sizes ...`.
- Not tested in game yet. Nova's own mouse-on-map layer (`larp-hle/src/mapmouse.rs`, which VODKA does not
  have) runs beside VI-Ultrawide's pause-map cursor patches. If the map cursor is off at 16:10, look there first.
  Cost: 1920x1200 renders 11% more pixels than 1920x1080 (DLSS Quality: 1280x800 vs 1280x720).

## Ported from VODKA 0.6.0 (2026-12-12, seventh pass)

Source: `Downloads\vodka-0.6.0\vodka-0.6.0`, the same tree as tag `v0.6.0` of github.com/skuza-oss/vodka
(checked file by file against the tag). Each 0.5.5 -> 0.6.0 change was compared with Nova's code
at the site VODKA changed. Built on branch `vodka-0.6.0-port` (on top of the sixth pass).

Ported (on by default; each has a switch to turn it off):

- **Alias pool in 64 KiB tiles** (LarpCity #5693, `poolheap.rs`): with one heap for any resource and tiled
  resources tier 2 (Windows NVIDIA, not AMD or Wine), the pool's host copies are reserved resources whose
  tiles are mapped like the title's pages, a heap tile per title page. VODKA measured 389 MB for what the
  placed layout held in 476-499 MB. Depth/stencil copies, which can't be reserved, are placed whole in the
  same heap. The mappings go to the graphics queue ahead of the lists (`host.rs`: card prep, texture send,
  `small_send`, the batched small/heap send). Textures: `resource.rs` `CreateReservedResource2`; buffers:
  `Host::owned_title_buffer_reserved` (`shadow.rs` `owned_copy`). `LARP_ALIAS_TILED=0` keeps the placed layout.
- **Copy-queue race with the tiles** (VODKA Wave 6C): `poolheap::send` signals the tiles fence after its
  mappings, and uploads into pool buffers wait for it (`copies_behind_tiles`) before the copy queue writes.
- **Shoreline blue/purple fringe** (VODKA PR #443, rison1337; issues #295/#322): the shoreline pass's
  RGBA32F UAV and the R11G11B10_FLOAT render target that partly aliases it on the console get no shared host
  bytes (tiled and placed layouts). This is the fringe Nova showed along water (12-11 screenshot). While
  `alias_share = off` in options.ini (LARP_ALIAS_SHARE=0) the pool isn't used at all, so neither this nor
  the tiles applies. They apply once `alias_share` is back on.
- **Fixed-tile heaps** (LarpCity #5692, `heaps.rs`): ray tracing's structure tiles and positions' pool chunks
  (never moved) go to 4 MiB card heaps of their own (`Kind::CardTilesFixed`), so they no longer keep the
  frame buffers' 128 MiB heaps from emptying (VODKA: about 90 MB back on a 6 GB card).
- **Smaller buffer heaps under 10 GB** (LarpCity #5691, the heap-size part only): 64 MiB instead of 128 MiB
  on cards under 10 GiB, so a heap empties sooner and the spare kept empty is half the size.
- **Ray-tracing geometry bounds** (LarpCity #2004, `rt.rs`): the packed-index decoder checks block ids,
  stream bytes and vertex counts (out of range: a degenerate triangle), and the quantised-position decoder
  writes NaN/Inf or |coord| > 1e10 as a quiet NaN (an inactive triangle to DXR) instead of garbage that can
  break a BLAS build. Internal compute shaders only: no title pipeline changes.
- **GPU texture detiling** (LarpCity #5479, new `detile_gpu.rs`, `mips.rs`, `host.rs` mip send): a streamed
  mip that is 2D, block-compressed (8/16-byte blocks), on a non-XOR addressable swizzle and at least 64 KiB is
  detiled by a compute pass on the graphics queue instead of the CPU. Scratch is two 8 MiB arenas (16 MiB in
  all). A piece it can't take (no scratch free, other layouts, CPU-read or hash-checked pieces) goes the CPU
  way as before. `LARP_GPU_DETILE=0` keeps everything on the CPU.
- **DXIL shedding** (DarlingLucia `03ad2d8`, `pipeline.rs`, `pipeline/host.rs`, `make.rs`): a translation's
  DXIL now sits in a slot of its own. Once the warmup is over (the "every queued one is made" line, the
  render-phase hold, and a batch of 10+ made in play), a thread `larp-shed-dxil` lets go of each one whose
  shader-cache entry gives the same bytes back. A pipeline made later reads them again from the cache.
  Replacements, postfx-patched translations and the quad-mask stage are never shed. Log line:
  `shader translations: DXIL let go after the warmup`. `LARP_SHED_DXIL=0` keeps them.
- **CPU fence wait no longer starts the device** (`host.rs` `settle_now`): `host_if_initialized()`
  in place of `host()`.
- **Volumetric froxel light-march replacement** (OceanDrive, `shaders/replace/6697dff15287e544.compute.hlsl`
  + `volumetric_froxel_march.hlsli`): same view-heap layout as Nova's (`view_heap_layout.hlsli` is
  identical). If its interface does not match Nova's translation, `shader_replace` refuses it and the
  translation is used. Only the pipelines using that shader rebuild.
- The three new switches are runtime-only in the warm manifest (`pipeline/manifest.rs`).

Not ported, and why:

- Direct VRAM writes (`LARP_HEAP_DIRECT`, `LARP_OBJECT_DIRECT`, LarpCity #5707 and its race fixes) and FIFO
  submit-ahead (`LARP_SUBMIT_AHEAD`, #5706): opt-in, off by default in VODKA too.
- Frame Warp (Reflex 2), DLSS SR kept beside Ray Reconstruction, DLSS-FG pause reasons: Nova has no RR
  and runs frame generation off.
- Texture heap compaction and adaptive pressure drop (#5691's other parts): written for VODKA's size-split
  allocator. Nova's `d3d12ma/shim.cpp` splits heaps by lifetime (permanent / transient) and releases
  spares itself (`larp_d3d12ma_spares`), and Nova's dynamic VRAM governor already thins textures. Larger
  texture blocks (`LARP_TEX_BLOCK_MB`) only switch on with a 6 GB+ budget and 4 GB free, never on this card.
- Startup preload of drawn and shadow-caster pipelines, and the "startup race" fix: Nova keeps compute, drawn
  (`drawn-pipelines.txt`), world-load and quad-variant pipelines resident at startup under commit and VRAM
  guards (LarpCity's design). It decides per pipeline when made, so it has no such race. The 12-12 run's
  in-play waits (191 pipelines from blob, 52 s blocked) were pipelines never drawn before, and they are now
  in `drawn-pipelines.txt` for the next run.
- Tequila scheduling (E-core workers, translator priority): Nova's own hybrid placement already keeps frame
  threads on P-cores, background workers off them, and the process above normal priority.
- Barrier merge (OceanDrive): Nova already drops duplicate and subsumed global barriers (`LARP_DEDUP_BARRIERS`).
  RT scoped UAV barriers: left out to keep the device-removed risk down.
- mimalloc tuning: Nova's `larp-core` allocator tuning already goes further (purge delay 0, eager commit off).
- DRED `hw` mode: Nova's DRED notes the program of each draw, which is what makes its report useful.
- #266 (loose windows clipped around taken buffers), #5646 (lock-free card dirty hints), #5399 (upload
  dedup), long-frame hitch fields, Fat LTO, the installer: VODKA's own code paths, or not needed by Nova.

Not tested in game yet. First run: the pipelines using `6697dff15287e544` rebuild. Nothing else changes
pipeline names. Log lines to look for: `alias pool: 64 KiB tiles mapped like the title's pages`
(`on=true`, only with `alias_share` on), `shader translations: DXIL let go after the warmup`,
and no `GPU mip detile unavailable` line.

## DLSS Ray Reconstruction and the DLSS INT8 Accelerator (2026-12-12, eighth pass)

Source: VODKA 0.6.0 (`rr.rs`, `rr/gbuffer.rs`, `rr/convert.rs`, its port of LarpCity PR #930, and
its `LARP_DLSS_INT8` loader). Branch `ray-reconstruction`, on top of the seventh pass.

- **Ray Reconstruction** (`crates/larp-gpu/src/rr*.rs`, `dlss.rs`, `draw.rs`): off by default. On
  (`settings.ini` `[picture] ray_reconstruction = on`, the F10 Picture row, or `LARP_RR=1`), DLSS
  evaluates NGX feature 13 (SuperSamplingDenoising) in place of Super Resolution on every frame whose
  G-buffer was seen. `draw.rs` `targets_viewed` hands each render-target binding to
  `rr::gbuffer::bound`, which matches the title's G-buffer pass by its formats (built-in map
  `pass:29/28/28/28/34/28`, `LARP_RR_GBUFFER` to override, `LARP_RR_PROBE=<frames>` to dump bindings).
  A compute pass (`rr/convert.rs`) turns its targets into linear diffuse albedo, integrated specular
  albedo (EnvBRDFApprox2 from F0²) and world normals + roughness (oct24, 1 − gloss), plus the
  reflections' hit distance and a reactive mask. The camera comes from `71883e40620a567a`'s constants
  and the hit distance from `63381c3250b287fa`'s texture (`draw.rs` `observe_rr_dispatch`). Any frame
  without these falls back to Super Resolution. 30 NGX refusals in a row turn RR off for the run.
  - `dlss.rs`: the RR feature lives in its own slot beside Super Resolution's; SR stays made
    (`LARP_DLSS_KEEP_SR=0` frees it while RR runs). `LARP_RR_PRESET` picks the RR preset (default F).
    The NGX line at start says `Ray Reconstruction available/unavailable`.
  - Needs `nvngx_dlssd.dll` where NGX looks: `bin\dlss\` (Nova's model folder) or beside `larp.exe`.
    Not in this repository (NVIDIA's runtime).
  - Cost: more GPU time than Super Resolution and card memory for a second feature plus about 30 MB
    of guides at 1280x720. Nova runs close to its 6 GB card's budget, so turn `alias_share` on first.
- **DLSS INT8 Accelerator** (`dlss.rs` `load_dlss_int8`): opt-in `LARP_DLSS_INT8=<mode>` (`auto-precision`,
  `auto-performance`, `m-int8`, `m-perf`, `l-int8`, `l-perf`; `off` by default) loads the third-party
  sdli1995/dlssg_for_sm86 package (`dlssg_sm86.dll`) before NGX, from `LARP_DLSS_INT8_DIR` or
  `dlss-int8\` beside `larp.exe`, and writes its `dlssg_sm86.ini` (its own frame generation off).
  It runs DLSS SR/RR networks on INT8 kernels and is made for RTX 20/30 cards. On RTX 40/50
  (this PC's RTX 4050) DLSS already runs on the card's own kernels, so leave it off unless testing.
  The package is not part of Nova.
- New locale keys in all 11 catalogs: `setting.ray_reconstruction.label/about`,
  `pool.ray_reconstruction` (the guides' memory pool, `hostmem::Pool::RayReconstruction`).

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
