//! CPU renderer for the same clipped, pre-multiplied meshes that eframe sends
//! to the GPU. It works without a display server and is shared by the
//! documentation screenshots and the GIF export.
use crate::Workbench;
use eframe::egui::{
    self, ColorImage, Context, ImageData, RawInput, Rect, TextureId,
    epaint::{Primitive, Vertex},
    pos2, vec2,
};
use std::collections::BTreeMap;

const MAX_SIDE: usize = 1920;
const MAX_PIXELS: usize = 1920 * 1080;

#[derive(Debug, thiserror::Error)]
pub enum CaptureError {
    #[error("Textura ausente ou sem alocação prévia")]
    Texture,
    #[error("Dimensões de captura inválidas")]
    Size,
}

pub struct Renderer {
    ctx: Context,
    textures: BTreeMap<TextureId, ColorImage>,
    pixels: Vec<u8>,
    width: usize,
    height: usize,
    /// Pointer parked here for the documentation shots with an open tool tip.
    hover: Option<egui::Pos2>,
}

impl Renderer {
    pub fn new(width: usize, height: usize, dark: bool) -> Result<Self, CaptureError> {
        if width == 0
            || height == 0
            || width > MAX_SIDE
            || height > MAX_SIDE
            || width.checked_mul(height).is_none_or(|p| p > MAX_PIXELS)
        {
            return Err(CaptureError::Size);
        }
        let ctx = Context::default();
        Workbench::configure(&ctx);
        ctx.set_theme(if dark {
            egui::ThemePreference::Dark
        } else {
            egui::ThemePreference::Light
        });
        Ok(Self {
            ctx,
            textures: BTreeMap::new(),
            pixels: vec![255; width * height * 3],
            width,
            height,
            hover: None,
        })
    }

    /// Parks the pointer over `pos` for the next `render`; frames then advance virtual time so
    /// tool tips open as for a real hover.
    #[cfg(test)]
    pub fn hover(&mut self, pos: egui::Pos2) {
        self.hover = Some(pos);
    }

    /// Runs `passes` egui frames and rasterizes the last one. Later animation
    /// frames only need one or two passes once panels and textures settled.
    pub fn render(&mut self, app: &mut Workbench, passes: u8) -> Result<&[u8], CaptureError> {
        let passes = passes.max(1);
        for pass in 0..passes {
            let mut raw = viewport(self.width, self.height);
            if let Some(pos) = self.hover {
                raw.time = Some(f64::from(pass) * 0.4);
                if pass == 0 {
                    raw.events.push(egui::Event::PointerMoved(pos));
                }
            }
            let mut frame = self.ctx.run_ui(raw, |ui| app.show(ui));
            for (&id, changes) in &frame.textures_delta.set {
                for delta in changes {
                    let ImageData::Color(ref image) = delta.image;
                    if let Some([x, y]) = delta.pos {
                        let target = self.textures.get_mut(&id).ok_or(CaptureError::Texture)?;
                        for j in 0..image.height() {
                            for i in 0..image.width() {
                                target[(x + i, y + j)] = image[(i, j)];
                            }
                        }
                    } else {
                        self.textures.insert(id, image.as_ref().clone());
                    }
                }
            }
            frame.textures_delta.clear();
            let meshes = self.ctx.tessellate(frame.shapes, frame.pixels_per_point);
            if pass + 1 < passes {
                continue;
            }
            self.pixels.fill(255);
            for part in meshes {
                let Primitive::Mesh(mesh) = part.primitive else {
                    continue;
                };
                let texture = self
                    .textures
                    .get(&mesh.texture_id)
                    .ok_or(CaptureError::Texture)?;
                let clip = part.clip_rect.intersect(Rect::from_min_size(
                    pos2(0.0, 0.0),
                    vec2(self.width as f32, self.height as f32),
                ));
                for triangle in mesh.indices.as_chunks::<3>().0 {
                    let v = |i: usize| mesh.vertices[triangle[i] as usize];
                    raster(
                        &mut self.pixels,
                        self.width,
                        [v(0), v(1), v(2)],
                        clip,
                        texture,
                    );
                }
            }
        }
        Ok(&self.pixels)
    }
}

fn viewport(width: usize, height: usize) -> RawInput {
    RawInput {
        screen_rect: Some(Rect::from_min_size(
            pos2(0.0, 0.0),
            vec2(width as f32, height as f32),
        )),
        ..Default::default()
    }
}

fn raster(
    pixels: &mut [u8],
    width: usize,
    [a, b, c]: [Vertex; 3],
    clip: Rect,
    texture: &ColorImage,
) {
    let bounds = Rect::from_points(&[a.pos, b.pos, c.pos]).intersect(clip);
    if !bounds.is_positive() {
        return;
    }
    let (u, v) = (b.pos - a.pos, c.pos - a.pos);
    let cross = |a: egui::Vec2, b: egui::Vec2| a.x * b.y - a.y * b.x;
    let divisor = cross(u, v);
    if divisor.abs() < 1e-5 {
        return;
    }
    for y in bounds.top().floor() as usize..bounds.bottom().ceil() as usize {
        for x in bounds.left().floor() as usize..bounds.right().ceil() as usize {
            let p = pos2(x as f32 + 0.5, y as f32 + 0.5) - a.pos;
            let (t, r) = (cross(p, v) / divisor, cross(u, p) / divisor);
            let s = 1.0 - t - r;
            if s < -0.00001 || r < -0.00001 || t < -0.00001 {
                continue;
            }
            let uv = a.uv + (b.uv - a.uv) * t + (c.uv - a.uv) * r;
            let tx = ((uv.x * texture.width() as f32) as usize).min(texture.width() - 1);
            let ty = ((uv.y * texture.height() as f32) as usize).min(texture.height() - 1);
            let tex = texture[(tx, ty)];
            let sample = |i: usize| {
                (s * a.color[i] as f32 + t * b.color[i] as f32 + r * c.color[i] as f32)
                    * tex[i] as f32
                    / 255.0
            };
            let alpha = 1.0 - sample(3) / 255.0;
            let offset = (x + y * width) * 3;
            for (i, value) in pixels[offset..offset + 3].iter_mut().enumerate() {
                *value = (sample(i) + *value as f32 * alpha).round() as u8;
            }
        }
    }
}
