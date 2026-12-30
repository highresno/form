//! Baking in small squares, so that neither the window nor the card ever stops.

use crate::gpu::{Give, target};
use crate::{Engine, Maps, Tex};
use app_project::Bake;
use std::time::{Duration, Instant};
use wgpu::TextureFormat as F;

pub struct Baking {
    size: u32,
    numbers: [f32; 8],
    padding: u32,
    normal: Tex,
    light: Tex,
    place: Tex,
    /// First the shape, then the light.
    second: bool,
    /// The light too. Without it painting can begin many times sooner.
    pub full: bool,
    pub settings: Bake,
    /// The next square, and how large it is now.
    at: [u32; 2],
    side: u32,
    row: u32,
    pixels: u64,
}

impl Baking {
    pub fn new(engine: &Engine, s: &Bake, full: bool) -> Option<Self> {
        engine.skin.as_ref()?;
        let n = s.size.clamp(64, 8192);
        let by_part = f32::from(u8::from(s.by_part));
        let g = &engine.gpu;
        Some(Self {
            size: n,
            numbers: [
                (s.cage * 2.0).max(1e-4),
                by_part,
                s.smooth.clamp(1, 4) as f32,
                s.rays.clamp(1, 256) as f32,
                (s.shade * 2.0).max(1e-3),
                (s.edge * 2.0).max(1e-3),
                0.0,
                0.0,
            ],
            padding: s.padding,
            normal: g.square(n, F::Rgba16Float),
            light: g.square(n, F::Rgba8Unorm),
            place: g.square(n, F::Rgba32Float),
            second: false,
            full,
            settings: s.clone(),
            at: [0, 0],
            side: 128.min(n),
            row: 128.min(n),
            pixels: 0,
        })
    }

    pub fn done(&self) -> f32 {
        // The light takes most of the time.
        let part = self.pixels as f32 / (self.size as f32 * self.size as f32);
        match (self.full, self.second) {
            (false, _) => part * 0.99,
            (true, false) => part * 0.15,
            (true, true) => 0.15 + part * 0.84,
        }
    }

    /// Gives maps twice when there is more to them than the shape: without the light first, so that he can begin.
    pub fn more(&mut self, engine: &Engine, time: Duration) -> Option<Maps> {
        let start = Instant::now();
        let (Some(ground), Some(skin)) = (&engine.ground, &engine.skin) else { return None };
        let g = &engine.gpu;
        while start.elapsed() < time {
            let one = Instant::now();
            let pass = if self.second { &engine.p.light } else { &engine.p.shape };
            let group =
                g.give(pass, &[Give::Numbers(&self.numbers), Give::List(&ground.nodes), Give::List(&ground.triangles)]);
            let first = self.at == [0, 0];
            let [x, y] = self.at;
            let (w, h) = (self.side.min(self.size - x), self.row.min(self.size - y));
            let mut e = g.begin();
            {
                let clear = first.then_some(wgpu::Color::TRANSPARENT);
                let to: &[&wgpu::TextureView] =
                    if self.second { &[&self.light.view] } else { &[&self.normal.view, &self.place.view] };
                let mut p = target(&mut e, to, clear, None);
                p.set_pipeline(&pass.pipeline);
                p.set_bind_group(0, &group, &[]);
                p.set_vertex_buffer(0, skin.corners.slice(..));
                p.set_scissor_rect(x, y, w, h);
                p.draw(0..skin.count, 0..1);
            }
            g.end(e);
            g.wait();
            self.pixels += u64::from(w) * u64::from(h);
            self.at[0] += w;
            if self.at[0] >= self.size {
                self.at = [0, self.at[1] + h];
                // Large squares on a fast card, small on a slow one; changed between rows.
                let took = one.elapsed().as_secs_f32() / (w as f32 * h as f32) * (self.side as f32 * self.row as f32);
                let next = if took < 0.006 {
                    self.side * 2
                } else if took > 0.03 {
                    self.side / 2
                } else {
                    self.side
                };
                (self.side, self.row) = (next.clamp(16, 1024), next.clamp(16, 1024));
            }
            if self.at[1] >= self.size {
                let maps = self.finish(engine, self.second);
                (self.second, self.at, self.pixels, self.side, self.row) = (true, [0, 0], 0, 64, 64);
                return Some(maps);
            }
        }
        None
    }

    fn finish(&self, engine: &Engine, is_full: bool) -> Maps {
        let (g, p, n) = (&engine.gpu, &engine.p, self.size);
        let pixel = engine.skin.as_ref().map_or(1.0, |s| s.pixel) / n as f32;
        let mut e = g.begin();
        if !is_full {
            // Nothing lies in the shade, no edge is worn, and all is as thick.
            let plain = wgpu::Color { r: 1.0, g: 0.5, b: 0.5, a: 1.0 };
            drop(target(&mut e, &[&self.light.view], Some(plain), None));
        }
        let even = g.square(n, F::Rgba8Unorm);
        let mut seeds = [g.square(n, F::Rg16Uint), g.square(n, F::Rg16Uint)];
        let light = [0.0, pixel * 6.0, 0.0, 0.0];
        g.run(
            &mut e,
            &p.even,
            &[&even.view],
            &[
                Give::Numbers(&light),
                Give::Picture(&self.light.view),
                Give::Picture(&self.normal.view),
                Give::Picture(&self.place.view),
                Give::Picture(&seeds[0].view),
            ],
        );
        g.end(e);
        let even = engine.given_light(&self.settings, &even).unwrap_or(even);
        let own = engine.given_normal(&self.settings, &self.normal);
        let from = own.as_ref().unwrap_or(&self.normal);
        let mut e = g.begin();
        let reach = self.padding.clamp(1, 512) as f32;
        let three = |e: &mut wgpu::CommandEncoder, pass, to: &[&wgpu::TextureView], jump: f32, seeds: &Tex| {
            g.run(
                e,
                pass,
                to,
                &[
                    Give::Numbers(&[jump, reach, 0.0, 0.0]),
                    Give::Picture(&from.view),
                    Give::Picture(&even.view),
                    Give::Picture(&self.place.view),
                    Give::Picture(&seeds.view),
                ],
            );
        };
        three(&mut e, &p.seed, &[&seeds[0].view], 0.0, &seeds[1]);
        let mut jump = (reach as u32).next_power_of_two();
        loop {
            three(&mut e, &p.jump, &[&seeds[1].view], jump as f32, &seeds[0]);
            seeds.swap(0, 1);
            if jump == 1 {
                break;
            }
            jump /= 2;
        }
        let normal = g.square(n, F::Rgba16Float);
        let light = g.square(n, F::Rgba8Unorm);
        let place = g.square(n, F::Rgba32Float);
        three(&mut e, &p.fill, &[&normal.view, &light.view, &place.view], 0.0, &seeds[0]);
        g.end(e);
        let [seeds, _] = seeds;
        Maps { size: n, normal, light, place, seeds, pixel, is_full, settings: self.settings.clone() }
    }
}

impl Engine {
    /// Fills the space around the islands of any map that has been drawn over them.
    pub(crate) fn spread_one(&self, e: &mut wgpu::CommandEncoder, maps: &Maps, from: &Tex, to: &Tex) {
        self.gpu.run(
            e,
            &self.p.fill_one,
            &[&to.view],
            &[
                Give::Numbers(&[0.0; 4]),
                Give::Picture(&from.view),
                Give::Picture(&from.view),
                Give::Picture(&from.view),
                Give::Picture(&maps.seeds.view),
            ],
        );
    }
}
