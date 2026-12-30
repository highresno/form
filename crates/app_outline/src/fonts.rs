//! The fonts on his computer, and words set in one of them.

use crate::ring::{Path, Sheet, sheets};
use glam::{DVec2, Vec2};
use rustybuzz::ttf_parser::{GlyphId, OutlineBuilder, Tag};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

const WEIGHT: Tag = Tag::from_bytes(b"wght");

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

/// Words and how they are set. One unit is the size of the font.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Text {
    pub words: String,
    pub family: String,
    pub style: String,
    /// Between the letters, and from line to line.
    pub spacing: f32,
    pub leading: f32,
    pub align: Align,
}

#[derive(Clone, Debug)]
pub struct Style {
    pub name: String,
    weight: u16,
    is_italic: bool,
    is_wide: u16,
    id: fontdb::ID,
    /// The font has all weights in one file.
    by_axis: bool,
}

#[derive(Clone, Debug)]
pub struct Family {
    pub name: String,
    pub styles: Vec<Style>,
}

/// Every font there is, by family.
#[derive(Default)]
pub struct Fonts {
    db: fontdb::Database,
    pub families: Vec<Family>,
}

fn weight_name(weight: u16) -> String {
    let name = match weight {
        0..=149 => "Thin",
        150..=249 => "ExtraLight",
        250..=324 => "Light",
        325..=374 => "SemiLight",
        375..=449 => "Regular",
        450..=549 => "Medium",
        550..=649 => "SemiBold",
        650..=749 => "Bold",
        750..=849 => "ExtraBold",
        _ => "Black",
    };
    name.to_owned()
}

fn style_name(weight: u16, is_italic: bool, stretch: fontdb::Stretch) -> String {
    let wide = match stretch.to_number() {
        1 | 2 => "ExtraCondensed ",
        3 => "Condensed ",
        4 => "SemiCondensed ",
        6 => "SemiExpanded ",
        7 => "Expanded ",
        8.. => "ExtraExpanded ",
        _ => "",
    };
    match (weight_name(weight).as_str(), is_italic) {
        ("Regular", true) => format!("{wide}Italic"),
        (w, true) => format!("{wide}{w} Italic"),
        (w, false) => format!("{wide}{w}"),
    }
}

impl Fonts {
    /// Looks through the folders of the system. Takes a while.
    pub fn system() -> Self {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        let mut all: BTreeMap<String, (String, Vec<Style>)> = BTreeMap::new();
        for face in db.faces() {
            let Some((family, _)) = face.families.first() else { continue };
            // Hidden ones, that only the system itself uses.
            if family.starts_with(['.', '@']) {
                continue;
            }
            let read = |data: &[u8], index: u32| {
                let face = rustybuzz::Face::from_slice(data, index)?;
                let has_letters = face.glyph_index('A').is_some_and(|g| face.glyph_bounding_box(g).is_some())
                    || face.glyph_index('a').is_some()
                    || face.number_of_glyphs() > 40;
                let axis = face.variation_axes().into_iter().find(|a| a.tag == WEIGHT);
                Some((has_letters, axis.map(|a| (a.min_value, a.max_value))))
            };
            let Some(Some((true, axis))) = db.with_face_data(face.id, read) else { continue };
            let is_italic = face.style != fontdb::Style::Normal;
            let one = |weight: u16, by_axis: bool| Style {
                name: style_name(weight, is_italic, face.stretch),
                weight,
                is_italic,
                is_wide: face.stretch.to_number(),
                id: face.id,
                by_axis,
            };
            let list = &mut all.entry(family.to_lowercase()).or_insert_with(|| (family.clone(), Vec::new())).1;
            match axis {
                Some((low, high)) if high - low > 50.0 => {
                    let has = |w: &u16| f32::from(*w) >= low - 1.0 && f32::from(*w) <= high + 1.0;
                    list.extend((1..=9).map(|i| i * 100).filter(has).map(|w| one(w, true)));
                }
                _ => list.push(one(face.weight.0, false)),
            }
        }
        let families = all
            .into_values()
            .map(|(name, mut styles)| {
                styles.sort_by_key(|s| (s.is_wide.abs_diff(5), s.is_wide, s.weight, s.is_italic, s.by_axis));
                styles.dedup_by(|a, b| a.name == b.name);
                Family { name, styles }
            })
            .collect();
        Self { db, families }
    }

    pub fn family(&self, name: &str) -> Option<&Family> {
        self.families.iter().find(|f| f.name.eq_ignore_ascii_case(name))
    }

    /// One to begin with: heavy enough to be seen in space.
    pub fn first(&self) -> Option<(String, String)> {
        let usual = ["Inter", "Segoe UI", "Arial", "Helvetica Neue", "Liberation Sans", "DejaVu Sans"];
        let family = usual.iter().find_map(|n| self.family(n)).or_else(|| self.families.first())?;
        Some((family.name.clone(), self.near(family, "Bold")?.name.clone()))
    }

    /// The style by that name, or the one most like it.
    fn near<'a>(&self, family: &'a Family, style: &str) -> Option<&'a Style> {
        let words = |s: &str| s.split(' ').map(str::to_owned).collect::<Vec<_>>();
        let wanted = words(style);
        let like = |s: &&Style| {
            let own = words(&s.name);
            let shared = own.iter().filter(|w| wanted.contains(w)).count() as i32 * 4;
            shared - own.len() as i32 - i32::from(s.weight.abs_diff(400) / 100) / 2
        };
        family.styles.iter().find(|s| s.name == style).or_else(|| family.styles.iter().max_by_key(like))
    }

    /// The name of the style that is really used.
    pub fn style(&self, family: &str, style: &str) -> Option<String> {
        self.near(self.family(family)?, style).map(|s| s.name.clone())
    }

    /// The letters as flat pieces. None: the font is not on this computer.
    pub fn set(&self, text: &Text) -> Option<Vec<Sheet>> {
        let style = self.near(self.family(&text.family)?, &text.style)?;
        self.db
            .with_face_data(style.id, |data, index| {
                let mut face = rustybuzz::Face::from_slice(data, index)?;
                if style.by_axis {
                    face.set_variations(&[rustybuzz::Variation { tag: WEIGHT, value: f32::from(style.weight) }]);
                }
                Some(set(&face, text))
            })
            .flatten()
    }
}

struct Pen {
    path: Path,
    one: f64,
}

impl Pen {
    fn at(&self, x: f32, y: f32) -> DVec2 {
        DVec2::new(f64::from(x), f64::from(y)) * self.one
    }
}

impl OutlineBuilder for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.path.move_to(self.at(x, y));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.path.line_to(self.at(x, y));
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.path.quad_to(self.at(x1, y1), self.at(x, y));
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.path.cubic_to(self.at(x1, y1), self.at(x2, y2), self.at(x, y));
    }

    fn close(&mut self) {
        self.path.close();
    }
}

fn set(face: &rustybuzz::Face, text: &Text) -> Vec<Sheet> {
    let one = 1.0 / f64::from(face.units_per_em().max(1));
    let mut known: HashMap<u16, Vec<Sheet>> = HashMap::new();
    let mut lines: Vec<(Vec<Sheet>, f32)> = Vec::new();
    for (row, words) in text.words.lines().enumerate() {
        let mut buffer = rustybuzz::UnicodeBuffer::new();
        buffer.push_str(words);
        let shaped = rustybuzz::shape(face, &[], buffer);
        let (mut line, mut x) = (Vec::new(), 0.0f64);
        for (info, place) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
            let id = info.glyph_id as u16;
            let letter = words.get(info.cluster as usize..).and_then(|w| w.chars().next()).unwrap_or(' ');
            let own = known.entry(id).or_insert_with(|| {
                let mut pen = Pen { path: Path::default(), one };
                face.outline_glyph(GlyphId(id), &mut pen);
                pen.path.close();
                sheets(&letter.to_string(), &pen.path.rings, false)
            });
            let at = DVec2::new(
                x + f64::from(place.x_offset) * one,
                f64::from(place.y_offset) * one - row as f64 * f64::from(text.leading),
            );
            line.extend(own.iter().map(|s| Sheet { at: s.at + at.as_vec2(), ..s.clone() }));
            x += f64::from(place.x_advance) * one + f64::from(text.spacing);
        }
        lines.push((line, (x - f64::from(text.spacing)).max(0.0) as f32));
    }
    let widest = lines.iter().map(|l| l.1).fold(0.0, f32::max);
    let mut all = Vec::new();
    for (line, wide) in lines {
        let by = match text.align {
            Align::Left => -widest / 2.0,
            Align::Center => -wide / 2.0,
            Align::Right => widest / 2.0 - wide,
        };
        all.extend(line.into_iter().map(|s| Sheet { at: s.at + Vec2::new(by, 0.0), ..s }));
    }
    join(all)
}

/// Letters that lie over each other, as in writing by hand, become one piece.
fn join(all: Vec<Sheet>) -> Vec<Sheet> {
    let mut out: Vec<Sheet> = Vec::with_capacity(all.len());
    for mut sheet in all {
        let mut i = 0;
        while i < out.len() {
            if !out[i].meets(&sheet) {
                i += 1;
                continue;
            }
            let mut rings = out[i].placed();
            rings.extend(sheet.placed());
            let both = sheets(&format!("{}{}", out[i].name, sheet.name), &rings, false);
            // Those that only just touch would hang together by a thread.
            let (a, b) = (out[i].area(), sheet.area());
            let shared = a + b - both.iter().map(Sheet::area).sum::<f32>();
            if shared < a.min(b) * 0.015 {
                i += 1;
                continue;
            }
            if let Ok([one]) = <[Sheet; 1]>::try_from(both) {
                sheet = one;
                out.remove(i);
                i = 0;
            } else {
                i += 1;
            }
        }
        out.push(sheet);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styles_have_names_he_knows() {
        assert_eq!(style_name(700, true, fontdb::Stretch::Normal), "Bold Italic");
        assert_eq!(style_name(400, true, fontdb::Stretch::Condensed), "Condensed Italic");
        assert_eq!(style_name(400, false, fontdb::Stretch::Normal), "Regular");
    }

    #[test]
    fn a_letter_over_another_becomes_one_piece() {
        let square = |x: f64| {
            let at = |a: f64, b: f64| DVec2::new(x + a, b);
            sheets("a", &[vec![at(0.0, 0.0), at(1.0, 0.0), at(1.0, 1.0), at(0.0, 1.0)]], false).remove(0)
        };
        assert_eq!(join(vec![square(0.0), square(0.5), square(3.0)]).len(), 2);
        assert_eq!(join(vec![square(0.0), square(1.5), square(3.0)]).len(), 3);
    }
}
