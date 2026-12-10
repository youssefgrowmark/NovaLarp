//! The rules by hash of the tiled shadow programs, read from their data files as
//! `emit::by_hash` reads them (`include!`).
//!
//! Here, not in `src/emit/by_hash.rs`: that file is among the translator's sources
//! (`larp_shader::sources`), and a test added to it would change the key of every kept
//! translation. The data files are not.

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rule {
    WaveWide,
    LanePairs,
    ConsoleBranches,
    WaveWideMade,
    LocalWaves,
}

const WHOLE: &[(u64, Rule)] = include!("../src/emit/by_hash/whole.rs");
const STRIPPED_GONE: &[u64] = include!("../src/emit/by_hash/stripped_gone.rs");

/// The 11 tiled shadow variants with no cross-lane movement stay in `Rule::LanePairs`
/// and in `STRIPPED_GONE`; the 6 cross-lane variants live in `STRIPPED_GONE` only
/// (with `ir.rs` #432, leaving `Rule::LanePairs` eliminates dark tile-sized blocks on
/// foliage, fences, and clothes on 32-lane NVIDIA GPUs).
#[test]
fn tiled_shadows_without_cross_lane_code_are_lane_pairs() {
    let lane_pairs: [(u64, &str); 11] = [
        (0x804b342cb4b9d1e9, "CS_ShadowRenderTiledMiscCB"),
        (0x65de113e23fa4fdd, "CS_ShadowRenderTiledMisc"),
        (0x466ec41d3f9d24c0, "CS_ShadowRenderTiledMiscPPPC"),
        (0x56f3bf2d9388e5a7, "CS_ShadowRenderTiledMiscCBPPPC"),
        (0x31d703207b51549a, "CS_ShadowRenderTiledMiscAlpha"),
        (0x240cb516c1af0bc3, "CS_ShadowRenderTiledMiscHair"),
        (0x1d44a723bdebbf27, "CS_ShadowRenderTiledMiscHairAlpha"),
        (0xb4b0427232707598, "CS_ShadowRenderTiledMiscHairPPPC"),
        (0xabd7a22106898c66, "CS_ShadowRenderTiledMiscHairAlphaPPPC"),
        (0xab5455fc6abb804f, "CS_ShadowRenderTiledCascadesAlpha"),
        (0xd7db57731ada919b, "CS_ShadowRenderTiledCascadesAlphaPPPC"),
    ];
    for (hash, name) in lane_pairs {
        let rule = WHOLE.iter().find(|e| e.0 == hash).map(|e| e.1);
        assert_eq!(rule, Some(Rule::LanePairs), "{name} ({hash:016x})");
        assert!(STRIPPED_GONE.contains(&hash), "{name} ({hash:016x}) in STRIPPED_GONE");
    }
    let cross_lane: [(u64, &str); 6] = [
        (0xf133e35efed2a48a, "CS_ShadowRenderTiledCascadesAlphaCBPPPC"),
        (0x20b78ee12ecdb57d, "CS_ShadowRenderTiledCascadesCBPPPC"),
        (0xce79e9eba7ae0348, "CS_ShadowRenderTiledCascadesPPPC"),
        (0xfa0bd10a35bfef3c, "CS_ShadowRenderTiledMiscAlphaPPPC"),
        (0x922e1d0ee1e19a85, "CS_ShadowRenderTiledCascadesAlphaCB"),
        (0xbe6ce5d849d51127, "CS_ShadowRenderTiledCascadesCB"),
    ];
    for (hash, name) in cross_lane {
        let rule = WHOLE.iter().find(|e| e.0 == hash).map(|e| e.1);
        assert_eq!(rule, None, "{name} ({hash:016x}) must not use Rule::LanePairs");
        assert!(STRIPPED_GONE.contains(&hash), "{name} ({hash:016x}) in STRIPPED_GONE");
    }
}
