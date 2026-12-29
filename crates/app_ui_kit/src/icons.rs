//! Every icon by code name, from `icons.txt`.

use egui::{Color32, Painter, Pos2, Shape, Stroke};
use kurbo::{BezPath, PathEl};
use std::collections::BTreeMap;
use std::sync::OnceLock;

const BOX: f32 = 24.0;
const LINE: f32 = 1.5;

struct Part {
    points: Vec<Pos2>,
    closed: bool,
    filled: bool,
}

/// Draws it around `center`, `size` large. A name that is not there draws nothing; a test looks for those.
pub fn icon(painter: &Painter, name: &str, center: Pos2, size: f32, color: Color32) {
    let Some(parts) = table().get(name) else { return };
    let (scale, corner) = (size / BOX, center - egui::vec2(size, size) / 2.0);
    let stroke = Stroke::new(LINE * scale, color);
    for part in parts {
        let points: Vec<_> = part.points.iter().map(|p| corner + p.to_vec2() * scale).collect();
        painter.add(match (part.filled, part.closed) {
            (true, _) => Shape::convex_polygon(points, color, Stroke::NONE),
            (false, true) => Shape::closed_line(points, stroke),
            (false, false) => Shape::line(points, stroke),
        });
    }
}

pub fn exists(name: &str) -> bool {
    table().contains_key(name)
}

fn table() -> &'static BTreeMap<&'static str, Vec<Part>> {
    static TABLE: OnceLock<BTreeMap<&'static str, Vec<Part>>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let lines = include_str!("icons.txt").lines().filter(|l| !l.starts_with('#'));
        lines
            .filter_map(|l| l.split_once('\t'))
            .map(|(name, parts)| {
                let parts = parts.split(" | ").filter_map(|p| p.split_once(' '));
                (name, parts.flat_map(|(how, path)| read(how == "F", path)).collect())
            })
            .collect()
    })
}

fn read(filled: bool, path: &str) -> Vec<Part> {
    let Ok(path) = BezPath::from_svg(path) else { return Vec::new() };
    let mut out: Vec<Part> = Vec::new();
    let point = |p: kurbo::Point| egui::pos2(p.x as f32, p.y as f32);
    kurbo::flatten(path, 0.02, |element| match element {
        PathEl::MoveTo(p) => out.push(Part { points: vec![point(p)], closed: false, filled }),
        PathEl::ClosePath => {
            if let Some(part) = out.last_mut() {
                part.closed = true;
                if part.points.len() > 2 && part.points.first() == part.points.last() {
                    part.points.pop();
                }
            }
        }
        PathEl::LineTo(p) | PathEl::QuadTo(_, p) | PathEl::CurveTo(_, _, p) => {
            if let Some(part) = out.last_mut() {
                part.points.push(point(p));
            }
        }
    });
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_icon_can_be_drawn() {
        for (name, parts) in super::table() {
            assert!(!parts.is_empty(), "{name} is empty");
        }
    }
}
