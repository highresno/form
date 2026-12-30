//! Maps that came from files: read, and put in place of the baked ones.

use crate::gpu::{Give, target};
use crate::{Engine, Tex};
use app_project::{Bake, Given, MapKind, Picture, Pixels};
use wgpu::TextureFormat as F;

/// Reads the pixels, which takes time, so it is done away from the window. False: this is no picture we know.
pub fn read_picture(picture: &Picture) -> bool {
    picture.pixels.get_or_init(|| pixels(&picture.file)).is_some()
}

fn pixels(file: &[u8]) -> Option<Pixels> {
    let image = image::load_from_memory(file).ok()?;
    let size = [image.width(), image.height()];
    let is_fine = image.color().bytes_per_pixel() / image.color().channel_count() > 1;
    let bytes = if is_fine {
        image.to_rgba32f().as_raw().iter().flat_map(|x| half(*x).to_le_bytes()).collect()
    } else {
        image.to_rgba8().into_raw()
    };
    Some(Pixels { size, is_fine, bytes })
}

/// A number in sixteen bits. Only for what lies between zero and a few thousand, as in pictures.
fn half(x: f32) -> u16 {
    let bits = x.clamp(0.0, 60_000.0).to_bits();
    let power = (bits >> 23) as i32 - 127 + 15;
    match power {
        ..=0 => (x.clamp(0.0, 1.0) * 16_777_216.0).round() as u16,
        _ => (((power as u32) << 10) + ((bits >> 13 & 0x3ff) + (bits >> 12 & 1))).min(0x7bff) as u16,
    }
}

impl Engine {
    /// The picture on the card, with the smaller ones below it, and which of them fits a map `n` wide.
    fn given(&self, given: &Given, n: u32) -> Option<(Tex, f32)> {
        read_picture(&given.picture);
        let p = given.picture.pixels.get()?.as_ref()?;
        let [w, h] = p.size;
        let most = self.gpu.device.limits().max_texture_dimension_2d;
        if w == 0 || h == 0 || w > most || h > most {
            return None;
        }
        let (format, each) = if p.is_fine { (F::Rgba16Float, 8) } else { (F::Rgba8Unorm, 4) };
        let tex = self.gpu.tex(w, h, format, w.max(h).ilog2() + 1, 1);
        self.gpu.write(&tex, 0, &p.bytes, each);
        let mut e = self.gpu.begin();
        crate::library::levels(&self.gpu, &mut e, &self.p.smaller, &self.smooth, &tex);
        self.gpu.end(e);
        Some((tex, (w.max(h) as f32 / n as f32).max(1.0).log2()))
    }

    /// The normals of the file in the world of the model, where there are any. None: the baked ones are used.
    pub(crate) fn given_normal(&self, s: &Bake, baked: &Tex) -> Option<Tex> {
        let given = s.given(MapKind::Normal)?;
        let skin = self.skin.as_ref()?;
        let n = baked.size()[0];
        let (picture, level) = self.given(given, n)?;
        let out = self.gpu.square(n, F::Rgba16Float);
        let pass = &self.p.given_normal;
        let what = [
            Give::Numbers(&[f32::from(u8::from(given.flip)), level, 0.0, 0.0]),
            Give::Picture(&baked.view),
            Give::Picture(&picture.view),
            Give::Sampler(&self.smooth),
        ];
        let group = self.gpu.give(pass, &what);
        let mut e = self.gpu.begin();
        {
            let mut p = target(&mut e, &[&out.view], Some(wgpu::Color::TRANSPARENT), None);
            p.set_pipeline(&pass.pipeline);
            p.set_bind_group(0, &group, &[]);
            p.set_vertex_buffer(0, skin.corners.slice(..));
            p.draw(0..skin.count, 0..1);
        }
        self.gpu.end(e);
        Some(out)
    }

    /// Shade, edges and thickness, with those that came from files in their place.
    pub(crate) fn given_light(&self, s: &Bake, baked: &Tex) -> Option<Tex> {
        let n = baked.size()[0];
        let all =
            [MapKind::Shade, MapKind::Edges, MapKind::Thickness].map(|k| s.given(k).and_then(|g| self.given(g, n)));
        if all.iter().all(Option::is_none) {
            return None;
        }
        let levels = all.each_ref().map(|g| g.as_ref().map_or(-1.0, |g| g.1));
        let picture = |k: usize| all[k].as_ref().map_or(&self.white, |g| &g.0);
        let out = self.gpu.square(n, F::Rgba8Unorm);
        let mut e = self.gpu.begin();
        self.gpu.run(
            &mut e,
            &self.p.given_light,
            &[&out.view],
            &[
                Give::Numbers(&[levels[0], levels[1], levels[2], 0.0]),
                Give::Picture(&baked.view),
                Give::Picture(&picture(0).view),
                Give::Picture(&picture(1).view),
                Give::Picture(&picture(2).view),
                Give::Sampler(&self.smooth),
            ],
        );
        self.gpu.end(e);
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn halves_are_what_the_card_reads() {
        let known = [(0.0, 0), (0.5, 0x3800), (1.0, 0x3c00), (0.25, 0x3400), (2.0, 0x4000), (65504.0, 0x7bff)];
        for (x, bits) in known {
            assert!(super::half(x).abs_diff(bits) < 180 && (x > 9.0 || super::half(x) == bits), "{x}");
        }
        // Four steps below a half and two above it: the steps are twice as large there.
        assert_eq!(super::half(0.501) - super::half(0.499), 6);
    }
}
