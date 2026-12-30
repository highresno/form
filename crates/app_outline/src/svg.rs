//! Drawings: everything that is filled or drawn with a line in an SVG file, as one flat shape.

use crate::ring::{Path, Sheet, sheets};
use glam::{DVec2, Vec2};
use usvg::tiny_skia_path::{PathSegment, Point};

#[derive(Debug)]
pub enum SvgError {
    Damaged,
    /// Pictures only, or nothing at all.
    Empty,
}

impl SvgError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Damaged => "svg.damaged",
            Self::Empty => "svg.empty",
        }
    }
}

fn path_of(data: &usvg::tiny_skia_path::Path, turn: usvg::Transform) -> Path {
    let at = |mut p: Point| {
        turn.map_point(&mut p);
        // Down in the file is down in space.
        DVec2::new(f64::from(p.x), -f64::from(p.y))
    };
    let mut out = Path::default();
    for piece in data.segments() {
        match piece {
            PathSegment::MoveTo(p) => out.move_to(at(p)),
            PathSegment::LineTo(p) => out.line_to(at(p)),
            PathSegment::QuadTo(a, b) => out.quad_to(at(a), at(b)),
            PathSegment::CubicTo(a, b, c) => out.cubic_to(at(a), at(b), at(c)),
            PathSegment::Close => out.close(),
        }
    }
    out.close();
    out
}

fn gather(group: &usvg::Group, to: &mut Vec<Vec<DVec2>>) {
    for node in group.children() {
        match node {
            usvg::Node::Group(g) => gather(g, to),
            usvg::Node::Path(p) if p.is_visible() => {
                let turn = p.abs_transform();
                // Each by itself first: its own rule for holes, and no line that takes away from another.
                let mut put = |path: Path, even: bool| {
                    to.extend(sheets("", &path.rings, even).iter().flat_map(Sheet::placed));
                };
                if let Some(fill) = p.fill() {
                    put(path_of(p.data(), turn), fill.rule() == usvg::FillRule::EvenOdd);
                }
                if let Some(line) = p.stroke().and_then(|s| p.data().stroke(&s.to_tiny_skia(), 4.0)) {
                    put(path_of(&line, turn), false);
                }
            }
            usvg::Node::Text(t) => gather(t.flattened(), to),
            _ => {}
        }
    }
}

/// One unit tall or wide, whichever is longer, with its middle in the middle.
pub fn svg(name: &str, bytes: &[u8]) -> Result<Vec<Sheet>, SvgError> {
    let tree = usvg::Tree::from_data(bytes, &usvg::Options::default(), &usvg::Resolvers::default())
        .map_err(|_| SvgError::Damaged)?;
    let mut rings = Vec::new();
    gather(tree.root(), &mut rings);
    let points = || rings.iter().flatten();
    let low = points().fold(DVec2::INFINITY, |a, p| a.min(*p));
    let high = points().fold(DVec2::NEG_INFINITY, |a, p| a.max(*p));
    let size = (high - low).max_element();
    // A sheet of paper behind the drawing is not part of it.
    let covers = |r: &Vec<DVec2>| r.len() == 4 && r.iter().all(|p| on_edge(*p, low, high, size));
    if rings.len() > 1 && covers(&rings[0]) && !rings[1..].iter().any(covers) {
        rings.remove(0);
    }
    cut_out(name, rings)
}

fn on_edge(p: DVec2, low: DVec2, high: DVec2, size: f64) -> bool {
    let near = (p - low).abs().min((p - high).abs());
    near.max_element() < size * 1e-3
}

fn cut_out(name: &str, mut rings: Vec<Vec<DVec2>>) -> Result<Vec<Sheet>, SvgError> {
    let points = || rings.iter().flatten();
    let low = points().fold(DVec2::INFINITY, |a, p| a.min(*p));
    let high = points().fold(DVec2::NEG_INFINITY, |a, p| a.max(*p));
    let size = (high - low).max_element();
    if !size.is_finite() || size <= 0.0 {
        return Err(SvgError::Empty);
    }
    let middle = (low + high) / 2.0;
    rings.iter_mut().flatten().for_each(|p| *p = (*p - middle) / size);
    let mut all = sheets(name, &rings, false);
    if all.is_empty() {
        return Err(SvgError::Empty);
    }
    if all.len() > 1 {
        // From left to right, as he reads them.
        all.sort_by(|a, b| a.at.x.total_cmp(&b.at.x));
        all.iter_mut().enumerate().for_each(|(i, s)| s.name = format!("{name} {}", i + 1));
    }
    all.iter_mut().for_each(|s| s.at = if s.at.is_finite() { s.at } else { Vec2::ZERO });
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_lines_and_holes_are_read() {
        let file = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
            <path fill-rule="evenodd" d="M0 0H40V40H0Z M10 10H30V30H10Z"/>
            <circle cx="80" cy="80" r="15" fill="none" stroke="red" stroke-width="4"/>
            <g transform="translate(60 0)"><rect width="20" height="20"/><rect x="10" y="5" width="20" height="20"/></g>
        </svg>"##;
        let all = svg("logo", file).unwrap();
        let holes: Vec<usize> = all.iter().map(|s| s.rings.len()).collect();
        assert_eq!(holes, [2, 1, 2]);
        assert_eq!(all[0].name, "logo 1");
        // The square lies on top on the left.
        assert!(all[0].at.x < -0.4 && all[0].at.y > 0.0);
        assert!(matches!(svg("x", b"<svg"), Err(SvgError::Damaged)));
    }
}
