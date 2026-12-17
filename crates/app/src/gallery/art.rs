//! Generated artwork for the gallery's image, hero, subtitle and video examples. Nothing here
//! touches the network or the disk: each frame is a deterministic aurora drawn into RGBA pixels
//! and uploaded once as an egui texture.

use egui::{ColorImage, Context, TextureHandle, TextureOptions};

/// The generated clip's size in pixels: 16:9, small enough to upload quickly and detailed enough
/// to read as a picture when stretched into a poster or a hero.
const W: u32 = 320;
const H: u32 = 180;
/// How many generated frames the sample video cycles through.
pub const FRAME_COUNT: usize = 6;

/// Uploads the generated frames as egui textures.
pub fn frames(ctx: &Context) -> Vec<TextureHandle> {
    (0..FRAME_COUNT)
        .map(|index| {
            let phase = index as f32 / FRAME_COUNT as f32;
            ctx.load_texture(format!("gallery-art-{index}"), frame(phase), TextureOptions::LINEAR)
        })
        .collect()
}

/// Builds one frame of the aurora, `phase` from 0 to 1 around the loop.
pub fn frame(phase: f32) -> ColorImage {
    let mut bytes = Vec::with_capacity((W * H * 4) as usize);
    let tau = std::f32::consts::TAU;
    let angle = phase * tau;
    let glow_x = 0.5 + 0.24 * angle.sin();
    let glow_y = 0.46 + 0.05 * angle.cos();
    for y in 0..H {
        let v = y as f32 / (H - 1) as f32;
        for x in 0..W {
            let u = x as f32 / (W - 1) as f32;
            // A deep indigo sky, with violet and teal ribbons drifting along the horizon.
            let sky = lerp3((0.035, 0.028, 0.075), (0.16, 0.10, 0.27), v.powf(1.6));
            let ribbon = (u * 8.0 + angle * 1.4).sin() * 0.5 + 0.5;
            let ribbon2 = (u * 5.0 - v * 6.0 + angle * 2.1).sin() * 0.5 + 0.5;
            let aurora = (0.25 + 0.45 * ribbon2, 0.30 + 0.35 * ribbon, 0.55 + 0.25 * ribbon2);
            let glow_d = ((u - glow_x).powi(2) * 5.5 + (v - glow_y).powi(2) * 9.0).sqrt();
            let glow = (1.0 - glow_d).max(0.0).powf(2.4);
            let mut c = add(sky, scale(aurora, 0.22 + 0.18 * (v * 3.0).sin().abs()));
            c = add(c, scale((0.78, 0.64, 1.0), 0.72 * glow));
            // A soft horizon line and a dimmer mirrored water band below it.
            let horizon = 0.64;
            if v > horizon {
                let down = (v - horizon) / (1.0 - horizon);
                let water = lerp3((0.11, 0.085, 0.22), (0.015, 0.012, 0.045), down.powf(0.7));
                let ripple =
                    ((down.sqrt() * 22.0 - angle * 1.7 + (u - 0.5).abs() * 6.0).sin() * 0.5 + 0.5) * (1.0 - down);
                c = add(water, scale((0.44, 0.36, 0.72), 0.16 * ripple));
                let reflection = (-((u - glow_x).powi(2) * 7.0 + down * 3.2)).exp();
                c = add(c, scale((0.68, 0.52, 0.95), 0.34 * reflection));
            } else {
                let line = (-((v - horizon) * 90.0).powi(2)).exp();
                c = add(c, scale((0.86, 0.78, 1.0), 0.16 * line));
            }
            // A vignette that lets the picture settle into rounded corners.
            let edge = ((u - 0.5).powi(2) + (v - 0.5).powi(2)) * 0.95;
            let fade = (1.0 - 0.48 * edge).clamp(0.0, 1.0);
            let c = scale(c, fade);
            bytes.extend_from_slice(&[to_u8(c.0), to_u8(c.1), to_u8(c.2), 255]);
        }
    }
    ColorImage::from_rgba_unmultiplied([W as usize, H as usize], &bytes)
}

fn lerp3(a: (f32, f32, f32), b: (f32, f32, f32), t: f32) -> (f32, f32, f32) {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, a.2 + (b.2 - a.2) * t)
}

fn add(a: (f32, f32, f32), b: (f32, f32, f32)) -> (f32, f32, f32) {
    (a.0 + b.0, a.1 + b.1, a.2 + b.2)
}

fn scale(a: (f32, f32, f32), k: f32) -> (f32, f32, f32) {
    (a.0 * k, a.1 * k, a.2 * k)
}

fn to_u8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}
