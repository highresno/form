//! Layers, masks and filters, as they are saved. The kinds have code names; what he sees is in the labels.

use crate::Decal;
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

macro_rules! kinds {
    ($(#[$doc:meta])* $name:ident { $($kind:ident = $code:literal),+ $(,)? }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum $name { #[default] $(#[serde(rename = $code)] $kind),+ }
        impl $name {
            pub const ALL: &[Self] = &[$(Self::$kind),+];
            pub fn code(self) -> &'static str { match self { $(Self::$kind => $code),+ } }
            pub fn of(code: &str) -> Option<Self> { Self::ALL.iter().copied().find(|k| k.code() == code) }
            /// Its number in the shaders.
            pub fn number(self) -> u32 { self as u32 }
        }
    };
}

kinds! { LayerKind { Fill = "fill", Paint = "paint", Adjust = "adjust" } }
kinds! { Blend {
    Normal = "normal", Multiply = "multiply", Screen = "screen", Overlay = "overlay", Add = "add", Darken = "darken",
    Lighten = "lighten",
} }
kinds! { MaskMode { Multiply = "multiply", Add = "add", Subtract = "subtract", Max = "max" } }
kinds! {
    /// What puts wear and dirt in its place. All of them read the baked maps, so they fit any model.
    MaskKind {
        EdgeWear = "edge_wear", Dust = "dust", Cavity = "cavity", Scratches = "scratches", Runs = "runs", Spots = "spots",
        Ground = "ground", Smudges = "smudges", Noise = "noise", Part = "part", Pattern = "pattern", Library = "library",
    }
}
kinds! {
    FilterKind {
        Blur = "blur", Sharpen = "sharpen", Levels = "levels", Hsl = "hsl", GradientMap = "gradient_map",
        Posterize = "posterize", Noise = "noise", Warp = "warp", DirectionalBlur = "directional_blur",
        SlopeBlur = "slope_blur", Dilate = "dilate", Emboss = "emboss", HistogramScan = "histogram_scan",
        Contrast = "contrast", Kuwahara = "kuwahara",
    }
}
kinds! {
    PatternKind {
        None = "none", Grain = "grain", Brushed = "brushed", Cells = "cells", Weave = "weave", Wood = "wood",
        Hammered = "hammered", Checker = "checker", Stripes = "stripes", Dots = "dots", Bricks = "bricks",
        Hexagons = "hexagons", Leather = "leather", Marble = "marble", Diamond = "diamond_plate", Carbon = "carbon",
        Clouds = "clouds", Voronoi = "voronoi", Pores = "pores", Grunge = "grunge", Streaks = "streaks", Tiles = "tiles",
        Twill = "twill", Chips = "chips", Splatter = "splatter",
    }
}

impl PatternKind {
    /// How many there are across the model when the scale is one.
    pub fn tiles(self) -> f32 {
        match self {
            Self::None => 1.0,
            Self::Grain => 60.0,
            Self::Brushed => 160.0,
            Self::Cells => 8.0,
            Self::Weave => 90.0,
            Self::Wood => 5.0,
            Self::Hammered => 24.0,
            Self::Checker => 10.0,
            Self::Stripes | Self::Bricks => 12.0,
            Self::Dots => 40.0,
            Self::Hexagons => 24.0,
            Self::Leather => 60.0,
            Self::Marble => 3.0,
            Self::Diamond => 26.0,
            Self::Carbon => 60.0,
            Self::Clouds | Self::Grunge => 4.0,
            Self::Voronoi => 30.0,
            Self::Pores | Self::Twill => 20.0,
            Self::Streaks | Self::Tiles | Self::Chips | Self::Splatter => 8.0,
        }
    }
}

/// One value of a filter: its code name, least, most, and what it is to begin with.
pub struct FilterValue {
    pub code: &'static str,
    pub range: [f32; 2],
    pub start: f32,
}

const fn value(code: &'static str, low: f32, high: f32, start: f32) -> FilterValue {
    FilterValue { code, range: [low, high], start }
}

impl FilterKind {
    /// At most four, in the order the shader has them.
    pub fn values(self) -> &'static [FilterValue] {
        const RADIUS: FilterValue = value("radius", 0.0, 1.0, 0.25);
        const AMOUNT: FilterValue = value("amount", 0.0, 1.0, 0.5);
        const SCALE: FilterValue = value("scale", 0.1, 8.0, 1.0);
        match self {
            Self::Blur => const { &[RADIUS] },
            Self::Sharpen => const { &[AMOUNT, RADIUS] },
            Self::Levels => {
                const { &[value("black", 0.0, 1.0, 0.0), value("white", 0.0, 1.0, 1.0), value("gamma", 0.1, 4.0, 1.0)] }
            }
            Self::Hsl => {
                const {
                    &[
                        value("hue", -1.0, 1.0, 0.0),
                        value("saturation", -1.0, 1.0, 0.0),
                        value("lightness", -1.0, 1.0, 0.0),
                        value("contrast", -1.0, 1.0, 0.0),
                    ]
                }
            }
            Self::GradientMap => const { &[value("middle", 0.05, 0.95, 0.5)] },
            Self::Posterize => const { &[value("steps", 2.0, 16.0, 5.0), value("softness", 0.0, 1.0, 0.1)] },
            Self::Noise => const { &[value("amount", 0.0, 1.0, 0.25), SCALE] },
            Self::Warp => const { &[value("amount", 0.0, 1.0, 0.3), SCALE] },
            Self::DirectionalBlur => const { &[RADIUS, value("angle", 0.0, 180.0, 0.0)] },
            Self::SlopeBlur => const { &[value("amount", 0.0, 1.0, 0.4), SCALE] },
            Self::Dilate => const { &[value("size", -1.0, 1.0, 0.3)] },
            Self::Emboss => const { &[AMOUNT, value("angle", 0.0, 360.0, 135.0)] },
            Self::HistogramScan => const { &[value("position", 0.0, 1.0, 0.5), value("contrast", 0.0, 1.0, 0.5)] },
            Self::Contrast => const { &[value("contrast", -1.0, 1.0, 0.3), value("brightness", -1.0, 1.0, 0.0)] },
            Self::Kuwahara => const { &[RADIUS, value("sharpness", 0.0, 1.0, 0.6)] },
        }
    }

    /// Filters that need colours of their own.
    pub fn has_colors(self) -> bool {
        self == Self::GradientMap
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Filter {
    pub kind: FilterKind,
    pub on: bool,
    pub opacity: f32,
    pub values: [f32; 4],
    pub colors: [[f32; 3]; 3],
    pub seed: u32,
}

impl Filter {
    pub fn new(kind: FilterKind) -> Self {
        let mut values = [0.0; 4];
        kind.values().iter().zip(&mut values).for_each(|(v, own)| *own = v.start);
        let colors = [[0.05, 0.04, 0.05], [0.55, 0.3, 0.16], [0.95, 0.88, 0.74]];
        Self { kind, on: true, opacity: 1.0, values, colors, seed: 1 }
    }
}

impl Default for Filter {
    fn default() -> Self {
        Self::new(FilterKind::Blur)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mask {
    pub kind: MaskKind,
    pub on: bool,
    pub amount: f32,
    pub contrast: f32,
    pub scale: f32,
    pub breakup: f32,
    pub seed: u32,
    pub mode: MaskMode,
    pub invert: bool,
    /// Which part of the model, for `Part`.
    pub part: u32,
    pub pattern: PatternKind,
    /// A picture from the library, for `Library`.
    pub picture: Option<String>,
}

impl Default for Mask {
    fn default() -> Self {
        Self {
            kind: MaskKind::EdgeWear,
            on: true,
            amount: 0.5,
            contrast: 0.6,
            scale: 1.0,
            breakup: 0.5,
            seed: 1,
            mode: MaskMode::Multiply,
            invert: false,
            part: 0,
            pattern: PatternKind::Cells,
            picture: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pattern {
    pub kind: PatternKind,
    pub scale: f32,
    pub amount: f32,
    /// How much of the pattern goes into the height.
    pub relief: f32,
    pub color: [f32; 3],
    pub seed: u32,
}

impl Default for Pattern {
    fn default() -> Self {
        Self { kind: PatternKind::None, scale: 1.0, amount: 0.5, relief: 0.3, color: [0.2; 3], seed: 1 }
    }
}

/// A pattern for one of the other channels alone. Recipes from the library have them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MorePattern {
    /// 1 roughness, 2 metal, 3 height.
    pub channel: u8,
    pub kind: PatternKind,
    pub scale: f32,
    pub seed: u32,
    pub range: [f32; 2],
}

/// Where a stroke went in files of the first format. Now it lies with what it was painted on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StrokeTo {
    #[default]
    Content,
    Mask,
}

/// A picture the brush stamps along its way.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tip {
    /// Where it lies in the library.
    pub picture: String,
    /// From one stamp to the next, as part of the radius.
    pub spacing: f32,
    /// How much every stamp differs: size, turn, place.
    pub jitter: [f32; 3],
    /// Turns with the stroke.
    pub follow: bool,
}

/// A stroke of the brush, on the surface itself, so that it stays when the map or the quads change.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stroke {
    #[serde(skip_serializing)]
    pub to: StrokeTo,
    pub erase: bool,
    pub color: [f32; 3],
    pub radius: f32,
    pub hardness: f32,
    pub flow: f32,
    /// How grainy the brush is.
    pub grain: f32,
    pub tip: Option<Tip>,
    pub seed: u32,
    /// Every point with the pressure there. Below zero: the brush was lifted before it.
    pub points: Vec<[f32; 4]>,
    /// The side it was painted from; the back is left alone. Zero on the flat map, where all of it is seen.
    pub side: Vec3,
    pub mirror: [bool; 3],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Layer {
    pub id: u64,
    /// His own name for it, else the code name of what it is.
    pub name: String,
    pub is_named: bool,
    pub on: bool,
    pub kind: LayerKind,
    pub color: [f32; 3],
    pub roughness: f32,
    pub metallic: f32,
    pub height: f32,
    pub blend: Blend,
    pub opacity: f32,
    /// Colour, roughness, metal, height.
    pub channels: [bool; 4],
    /// How uneven the colour is, how grainy the roughness, and how much the edge of the layer stands up.
    pub vary: f32,
    pub grain: f32,
    pub rim: f32,
    pub seed: u32,
    pub pattern: Pattern,
    pub more_patterns: Vec<MorePattern>,
    /// A material with pictures from the library, and how large one tile is.
    pub picture: Option<String>,
    pub picture_scale: f32,
    /// Lies on one place instead of all over.
    pub decal: Option<Decal>,
    pub masks: Vec<Mask>,
    pub mask_invert: bool,
    pub filters: Vec<Filter>,
    /// On the finished mask.
    pub mask_filters: Vec<Filter>,
    pub strokes: Vec<Arc<Stroke>>,
    /// Over all that the layer does: its content, filters and masks.
    pub master: Cover,
    /// From files of the first format.
    #[serde(skip_serializing)]
    pub hidden_first: bool,
}

/// A mask painted by hand. White shows, black hides. All masks have this in them, so that they work alike.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cover {
    pub on: bool,
    /// It begins black, not white.
    pub black: bool,
    /// Each lays the grey in its colour on what was there.
    pub strokes: Vec<Arc<Stroke>>,
    pub invert: bool,
    /// How much it hides where it is black.
    pub density: f32,
    /// How soft the edge is, and how far it is moved out, both as part of the size of the model.
    pub feather: f32,
    pub expand: f32,
}

impl Default for Cover {
    fn default() -> Self {
        Self { on: true, black: false, strokes: Vec::new(), invert: false, density: 1.0, feather: 0.0, expand: 0.0 }
    }
}

impl Cover {
    /// Nothing is hidden by it.
    pub fn is_white(&self) -> bool {
        !self.on || self.density <= 0.0 || self.strokes.is_empty() && self.black == self.invert
    }

    pub fn fill(&mut self, black: bool) {
        self.strokes.clear();
        (self.black, self.invert) = (black, false);
    }

    /// As new, with nothing painted and nothing set.
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

/// Something that can be painted on, by the number of what it belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Spot {
    Content(u64),
    Master(u64),
}

impl Spot {
    pub fn is_mask(self) -> bool {
        !matches!(self, Self::Content(_))
    }
}

/// What has been painted on one spot, and whether it began black.
pub type Painting<'a> = (Spot, &'a [Arc<Stroke>], bool);

impl Default for Layer {
    fn default() -> Self {
        Self {
            id: 0,
            name: "fill".into(),
            is_named: false,
            on: true,
            kind: LayerKind::Fill,
            color: [0.54, 0.55, 0.59],
            roughness: 0.5,
            metallic: 0.0,
            height: 0.0,
            blend: Blend::Normal,
            opacity: 1.0,
            channels: [true, true, true, false],
            vary: 0.0,
            grain: 0.0,
            rim: 0.0,
            seed: 1,
            pattern: Pattern::default(),
            more_patterns: Vec::new(),
            picture: None,
            picture_scale: 1.0,
            decal: None,
            masks: Vec::new(),
            mask_invert: false,
            filters: Vec::new(),
            mask_filters: Vec::new(),
            strokes: Vec::new(),
            master: Cover::default(),
            hidden_first: false,
        }
    }
}

impl Layer {
    pub fn paint() -> Self {
        Self { name: "paint".into(), kind: LayerKind::Paint, ..Self::default() }
    }

    pub fn decal(name: &str, decal: Decal) -> Self {
        Self {
            name: name.to_owned(),
            is_named: true,
            color: [1.0; 3],
            channels: [true; 4],
            decal: Some(decal),
            ..Self::default()
        }
    }

    pub fn adjust(kind: FilterKind) -> Self {
        Self {
            name: kind.code().into(),
            kind: LayerKind::Adjust,
            channels: [true, false, false, false],
            filters: vec![Filter::new(kind)],
            ..Self::default()
        }
    }

    pub fn paintings(&self) -> Vec<Painting<'_>> {
        vec![
            (Spot::Content(self.id), &self.strokes, false),
            (Spot::Master(self.id), &self.master.strokes, self.master.black),
        ]
    }

    pub fn cover(&self, spot: Spot) -> Option<&Cover> {
        match spot {
            Spot::Master(id) if id == self.id => Some(&self.master),
            _ => None,
        }
    }

    pub fn cover_mut(&mut self, spot: Spot) -> Option<&mut Cover> {
        match spot {
            Spot::Master(id) if id == self.id => Some(&mut self.master),
            _ => None,
        }
    }

    /// In the first format the strokes on the mask lay among the others, and only hid or showed again.
    pub(crate) fn renew(&mut self) {
        self.master.black |= std::mem::take(&mut self.hidden_first);
        let (mask, own): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.strokes).into_iter().partition(|s| s.to == StrokeTo::Mask);
        self.strokes = own;
        self.master.strokes.extend(mask.into_iter().map(|s| {
            let mut s = Arc::unwrap_or_clone(s);
            s.color = [f32::from(u8::from(!s.erase)); 3];
            (s.to, s.erase) = (StrokeTo::Content, false);
            Arc::new(s)
        }));
    }
}
