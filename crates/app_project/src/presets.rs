//! Ready layers. A preset is a recipe that reads the baked maps, so it fits any model and can be changed afterwards.

use crate::{Filter, FilterKind, Layer, LayerKind, Mask, MaskKind, MaskMode, Pattern, PatternKind};

#[derive(Clone)]
pub struct Preset {
    /// Its code name in the labels, or a name from a file.
    pub code: String,
    pub layers: Vec<Layer>,
}

#[derive(Clone, Default)]
pub struct Shelf {
    pub looks: Vec<Preset>,
    pub materials: Vec<Preset>,
    pub wear: Vec<Preset>,
    pub filters: Vec<Preset>,
}

fn hex(c: u32) -> [f32; 3] {
    [c >> 16 & 255, c >> 8 & 255, c & 255].map(|x| x as f32 / 255.0)
}

fn fill(code: &str, color: u32, roughness: f32, metallic: f32) -> Layer {
    Layer { name: code.into(), color: hex(color), roughness, metallic, ..Layer::default() }
}

fn material(code: &str, color: u32, roughness: f32, metallic: f32, vary: f32, grain: f32) -> Layer {
    Layer { vary, grain, ..fill(code, color, roughness, metallic) }
}

fn patterned(layer: Layer, kind: PatternKind, scale: f32, amount: f32, relief: f32, color: u32) -> Layer {
    let channels = [true, true, true, relief != 0.0];
    Layer { pattern: Pattern { kind, scale, amount, relief, color: hex(color), seed: 1 }, channels, ..layer }
}

fn mask(kind: MaskKind, amount: f32, contrast: f32, scale: f32, breakup: f32, seed: u32) -> Mask {
    Mask { kind, amount, contrast, scale, breakup, seed, ..Mask::default() }
}

/// Wear with height has it in the height too.
fn wear(layer: Layer, height: f32, vary: f32, grain: f32, opacity: f32, masks: Vec<Mask>) -> Layer {
    Layer { height, vary, grain, opacity, masks, channels: [true, true, true, height != 0.0], ..layer }
}

fn materials() -> Vec<Layer> {
    use PatternKind as P;
    vec![
        material("red_paint", 0xA3271F, 0.38, 0.0, 0.12, 0.18),
        material("olive_paint", 0x5A5F3A, 0.58, 0.0, 0.2, 0.2),
        material("blue_enamel", 0x1F4F86, 0.24, 0.0, 0.08, 0.1),
        material("safety_yellow", 0xD99A12, 0.42, 0.0, 0.12, 0.16),
        material("off_white_paint", 0xD5D2C8, 0.45, 0.0, 0.08, 0.14),
        patterned(material("powder_coat", 0x2C2F35, 0.62, 0.0, 0.05, 0.2), P::Grain, 3.0, 0.1, 0.12, 0x24272C),
        material("bare_steel", 0xA9ACB1, 0.34, 1.0, 0.12, 0.3),
        patterned(material("brushed_steel", 0xB4B7BC, 0.36, 1.0, 0.05, 0.1), P::Brushed, 1.0, 0.35, 0.04, 0x8E9196),
        material("dark_steel", 0x4A4C52, 0.42, 1.0, 0.2, 0.3),
        patterned(material("cast_iron", 0x3C3D40, 0.66, 1.0, 0.2, 0.3), P::Hammered, 2.4, 0.2, 0.2, 0x2E2F32),
        patterned(material("diamond_plate", 0x9A9DA2, 0.38, 1.0, 0.1, 0.2), P::Diamond, 1.0, 0.1, 0.8, 0xB6B9BE),
        material("aluminium", 0xC9CBCF, 0.3, 1.0, 0.05, 0.15),
        material("brass", 0xC39A4E, 0.3, 1.0, 0.16, 0.25),
        material("copper", 0xB8704C, 0.32, 1.0, 0.2, 0.25),
        material("gold", 0xD9A441, 0.22, 1.0, 0.06, 0.12),
        material("chrome", 0xD8DADF, 0.06, 1.0, 0.02, 0.04),
        material("rubber", 0x1D1E20, 0.85, 0.0, 0.1, 0.25),
        patterned(material("rubber_grip", 0x1B1C1E, 0.82, 0.0, 0.1, 0.2), P::Dots, 1.6, 0.1, 0.5, 0x232427),
        material("black_plastic", 0x2A2B2E, 0.5, 0.0, 0.05, 0.2),
        patterned(material("carbon_fibre", 0x17181A, 0.24, 0.0, 0.02, 0.05), P::Carbon, 1.4, 0.7, 0.04, 0x303236),
        material("ceramic", 0xE6E3DC, 0.12, 0.0, 0.04, 0.05),
        patterned(material("leather", 0x5B3A26, 0.55, 0.0, 0.25, 0.25), P::Leather, 1.0, 0.45, 0.35, 0x3A2316),
        patterned(material("canvas", 0x8A8163, 0.9, 0.0, 0.15, 0.2), P::Weave, 1.0, 0.45, 0.3, 0x5F5943),
        patterned(material("oak", 0xA67C4F, 0.55, 0.0, 0.2, 0.2), P::Wood, 1.0, 0.7, 0.1, 0x6E4B2B),
        patterned(material("walnut", 0x5E3F2A, 0.5, 0.0, 0.2, 0.2), P::Wood, 1.2, 0.7, 0.1, 0x35210F),
        patterned(material("marble", 0xE2DFDA, 0.18, 0.0, 0.05, 0.05), P::Marble, 1.0, 0.7, 0.0, 0x6F7177),
        patterned(material("concrete", 0x8D8B86, 0.88, 0.0, 0.35, 0.3), P::Cells, 2.5, 0.12, 0.1, 0x6D6B67),
        patterned(material("brick", 0x8A4632, 0.85, 0.0, 0.5, 0.3), P::Bricks, 1.0, 0.9, 0.6, 0xA79F92),
        material("rust", 0x7A4021, 0.9, 0.0, 0.85, 0.35),
    ]
}

fn wears() -> Vec<Layer> {
    use MaskKind as M;
    let smudge = |code, color, roughness, opacity, masks| Layer {
        channels: [false, true, false, false],
        ..wear(fill(code, color, roughness, 0.0), 0.0, 0.0, 0.0, opacity, masks)
    };
    vec![
        wear(
            fill("worn_edges", 0xB0B2B6, 0.32, 1.0),
            -0.12,
            0.2,
            0.25,
            1.0,
            vec![mask(M::EdgeWear, 0.5, 0.82, 1.0, 0.55, 3)],
        ),
        wear(
            fill("chipped_paint", 0x8F9196, 0.4, 1.0),
            -0.3,
            0.3,
            0.3,
            1.0,
            vec![mask(M::EdgeWear, 0.4, 0.97, 0.8, 0.95, 7)],
        ),
        wear(fill("dust", 0xB3A68C, 0.95, 0.0), 0.0, 0.25, 0.0, 0.8, vec![mask(M::Dust, 0.52, 0.2, 1.0, 0.6, 2)]),
        wear(
            fill("dirt_in_corners", 0x2A221A, 0.92, 0.0),
            0.0,
            0.4,
            0.0,
            0.8,
            vec![mask(M::Cavity, 0.5, 0.15, 1.1, 0.7, 4)],
        ),
        wear(
            fill("scratches", 0xC0C2C6, 0.3, 1.0),
            -0.06,
            0.0,
            0.0,
            0.8,
            vec![mask(M::Scratches, 0.34, 0.45, 1.15, 0.4, 5)],
        ),
        wear(
            fill("fine_scratches", 0xD5D6DA, 0.38, 0.4),
            0.0,
            0.0,
            0.0,
            0.4,
            vec![mask(M::Scratches, 0.5, 0.25, 2.2, 0.5, 8)],
        ),
        wear(
            fill("rust_spots", 0x6E3517, 0.93, 0.0),
            0.12,
            0.9,
            0.35,
            1.0,
            vec![mask(M::Spots, 0.34, 0.7, 1.0, 0.8, 6), mask(M::EdgeWear, 0.75, 0.2, 1.0, 0.6, 2)],
        ),
        wear(fill("rust_runs", 0x6B3A1C, 0.8, 0.0), 0.0, 0.5, 0.0, 0.7, vec![mask(M::Runs, 0.42, 0.35, 1.0, 0.6, 3)]),
        wear(fill("mud", 0x5A4833, 0.95, 0.0), 0.2, 0.5, 0.3, 1.0, vec![mask(M::Ground, 0.3, 0.45, 1.0, 0.75, 5)]),
        smudge("smudges", 0x77746C, 0.22, 0.35, vec![mask(M::Smudges, 0.5, 0.3, 1.0, 0.6, 9)]),
        smudge("fingerprints", 0x77746C, 0.62, 0.4, vec![mask(M::Smudges, 0.42, 0.55, 2.6, 0.9, 12)]),
        wear(fill("sun_faded", 0xD9CBB4, 0.75, 0.0), 0.0, 0.0, 0.0, 0.4, vec![mask(M::Dust, 0.42, 0.05, 0.6, 0.25, 3)]),
        wear(
            fill("oil_stains", 0x17130F, 0.14, 0.0),
            0.0,
            0.2,
            0.0,
            0.75,
            vec![mask(M::Smudges, 0.33, 0.75, 0.8, 0.8, 4)],
        ),
        wear(
            fill("moss", 0x4A5A2A, 0.95, 0.0),
            0.25,
            0.6,
            0.4,
            1.0,
            vec![mask(M::Cavity, 0.62, 0.5, 1.2, 0.9, 11), mask(M::Dust, 0.6, 0.3, 1.0, 0.5, 6)],
        ),
        wear(
            fill("bleached_edges", 0xE8E2D4, 0.7, 0.0),
            0.0,
            0.0,
            0.0,
            0.45,
            vec![mask(M::EdgeWear, 0.55, 0.2, 0.7, 0.3, 15)],
        ),
    ]
}

fn filters() -> Vec<Layer> {
    FilterKind::ALL
        .iter()
        .map(|&kind| {
            let mut layer = Layer::adjust(kind);
            // What moves or softens things does it to everything, what is about colour only to the colour.
            let on_all =
                !matches!(kind, FilterKind::Hsl | FilterKind::GradientMap | FilterKind::Posterize | FilterKind::Levels);
            layer.channels = [true, on_all, on_all, on_all];
            layer
        })
        .collect()
}

pub fn shelf() -> Shelf {
    let (m, w) = (materials(), wears());
    let of = |code: &str| m.iter().chain(&w).find(|l| l.name == code).cloned().unwrap_or_default();
    let look = |code: &str, list: &[&str]| Preset { code: code.into(), layers: list.iter().map(|c| of(c)).collect() };
    let one =
        |layers: Vec<Layer>| layers.into_iter().map(|l| Preset { code: l.name.clone(), layers: vec![l] }).collect();
    let mut barn = look("left_in_a_barn", &["rust", "off_white_paint", "rust_runs", "dirt_in_corners", "dust"]);
    if let Some(paint) = barn.layers.get_mut(1) {
        let mut edges = mask(MaskKind::EdgeWear, 0.5, 0.8, 1.0, 0.7, 5);
        edges.mode = MaskMode::Subtract;
        paint.masks = vec![mask(MaskKind::Spots, 0.72, 0.9, 0.7, 0.7, 4), edges];
        (paint.height, paint.channels) = (0.2, [true; 4]);
    }
    let mut steel = look("used_steel", &["dark_steel", "worn_edges", "fine_scratches", "smudges", "dirt_in_corners"]);
    if let Some(edges) = steel.layers.get_mut(1) {
        edges.color = hex(0xD0D2D6);
    }
    let mut sketch = look("graphic_poster", &["blue_enamel", "worn_edges"]);
    let mut map = Layer::adjust(FilterKind::GradientMap);
    map.filters.push(Filter::new(FilterKind::Posterize));
    sketch.layers.push(map);
    Shelf {
        looks: vec![
            look(
                "old_fuel_can",
                &[
                    "red_paint",
                    "sun_faded",
                    "worn_edges",
                    "chipped_paint",
                    "rust_spots",
                    "dirt_in_corners",
                    "scratches",
                    "dust",
                ],
            ),
            look("field_issue", &["olive_paint", "worn_edges", "fine_scratches", "dirt_in_corners", "mud", "dust"]),
            look("factory_new", &["blue_enamel", "smudges"]),
            look(
                "workshop_yellow",
                &["safety_yellow", "chipped_paint", "oil_stains", "dirt_in_corners", "fine_scratches"],
            ),
            barn,
            steel,
            look("old_brass", &["brass", "dirt_in_corners", "fingerprints", "fine_scratches"]),
            look("forgotten_outdoors", &["concrete", "dirt_in_corners", "moss"]),
            sketch,
        ],
        materials: one(m.clone()),
        wear: one(w.clone()),
        filters: one(filters()),
    }
}

impl Preset {
    pub fn is_filter(&self) -> bool {
        self.layers.iter().all(|l| l.kind == LayerKind::Adjust)
    }
}
