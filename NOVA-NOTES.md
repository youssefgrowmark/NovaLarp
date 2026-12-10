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

In rc.3 but not ported (judged not related to the two problems): ray-query site work, a reciprocal
rounding fix (`rcp_rounded`, a one-step error in `ceil(w * rcp(w / 2))`), opt-in NVIDIA float fast
paths (`LARP_HOST_FLOAT`), cube-map sampling, buffer heap free-list rework, mods / zip-logs /
nv-profile / recommend commands. rc.3 changed no file in `shaders/replace/`.

### Clothing blotches: not fixed upstream either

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
   cargo test -p larp-gpu --lib residency pager
   ```

4. Install: back up the install's `bin\larp.exe`, then copy the new one over it. The install's
   `bin\shader-replace\` already matches these sources (no shader source changed).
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
