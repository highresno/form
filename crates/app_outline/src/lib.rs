//! Flat outlines and what stands up from them: text from any font, drawings and simple shapes, as clean rings, and the
//! solid with depth, bevel and an even edge loop.

mod draw;
mod fonts;
mod inset;
mod ring;
mod sheet;
mod solid;
mod svg;
mod tips;

pub use draw::{Drawn, drawn};
pub use fonts::{Align, Family, Fonts, Style, Text};
pub use ring::{Path, Sheet, sheets};
pub use sheet::{Base, Flat};
pub use solid::{Dress, dress, source};
pub use svg::{SvgError, svg};
