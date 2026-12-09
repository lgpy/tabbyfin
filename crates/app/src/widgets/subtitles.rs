//! Subtitle cues drawn over the video, for a player that leaves them to the UI (Media3 on
//! Android; mpv draws its own). They follow mpv's defaults so both players look alike: text at
//! the bottom of the video, sized to its height, in the colour and style from Settings and the
//! size from the player's menu; pictures (PGS and the like) where the cue puts them.
//!
//! The egui version drew the outline style with eight offset copies and a shadow; Rune draws
//! the same copies behind the text (see `text_block`), the box style as a black-backed block.

use std::cell::RefCell;

use player::{Cue, Cues};
use rune::{Color, El, SurfaceFit, TextStyle, el, text};

use crate::config::{SubtitleColor, SubtitleStyle};

/// mpv's `sub-font-size` (55) and `sub-margin-y` (22), in pixels of a 720-pixel-high video.
const FONT_SIZE: f32 = 55. / 720.;
const MARGIN: f32 = 22. / 720.;
/// The smallest text, in points, whatever the video's size.
const MIN_FONT: f32 = 14.;
/// How much of the video's width a line may take before it wraps.
const WRAP: f32 = 0.9;

/// Subtitle cue rendering over the video: the colour and style from Settings, and a cache of
/// the pictures of the cues shown (uploaded once per cue change, as the egui version did).
pub struct Subtitles {
    color: Color,
    style: SubtitleStyle,
    /// The pictures of the cues the cache is for, and the change they belong to.
    images: RefCell<(u64, Vec<rune::Pixels>)>,
}

impl Subtitles {
    pub fn new(color: SubtitleColor, style: SubtitleStyle) -> Self {
        let color = match color {
            SubtitleColor::White => Color::WHITE,
            SubtitleColor::Yellow => Color {
                r: 1.0,
                g: 0.882,
                b: 0.302,
                a: 1.0,
            },
        };
        Self {
            color,
            style,
            images: RefCell::new((u64::MAX, Vec::new())),
        }
    }

    /// Draws `cues` over the video, which is letterboxed in `rect` ([x, y, width, height] in
    /// window points): an element placed at the letterboxed video rectangle inside it, taking
    /// no presses. `changed` counts the changes of cues, so pictures are uploaded once;
    /// `scale` is the player's subtitle size, and `position` its `sub-pos` (100 at the bottom,
    /// less is higher up).
    pub fn view(&self, cues: &Cues, changed: u64, scale: f32, position: u8, rect: [f32; 4]) -> El {
        let video = fit(rect, cues.aspect);
        let [fx, fy, fw, fh] = video;
        // How far the position lifts subtitles from where they start, in points.
        let lift = fh * (100. - f32::from(position)) / 100.;
        let texts: Vec<&str> = cues
            .cues
            .iter()
            .filter_map(|cue| match cue {
                Cue::Text(text) => Some(text.as_str()),
                Cue::Image(_) => None,
            })
            .collect();
        let mut frame = el().key("subtitles").absolute(fx, fy).size(fw, fh);
        if !texts.is_empty() {
            frame = frame.child(self.text_block(&texts.join("\n"), scale, lift, fw, fh));
        }
        self.load(cues, changed);
        if let Ok(cache) = self.images.try_borrow() {
            for (cue, pixels) in cues.cues.iter().zip(cache.1.iter()) {
                if let Cue::Image(image) = cue {
                    let [left, top, width, height] = image.rect;
                    let w = width * fw;
                    let h = if height > 0. {
                        height * fh
                    } else {
                        w * image.height as f32 / image.width.max(1) as f32
                    };
                    frame = frame.child(
                        el().key("subtitle-picture")
                            .absolute(left * fw, top * fh - lift)
                            .size(w, h)
                            .pixels_fit(pixels, SurfaceFit::Fill),
                    );
                }
            }
        }
        frame
    }

    /// Uploads the cue pictures when the cues changed since the cache was filled.
    fn load(&self, cues: &Cues, changed: u64) {
        let mut cache = self.images.borrow_mut();
        if cache.0 == changed {
            return;
        }
        cache.0 = changed;
        cache.1 = cues
            .cues
            .iter()
            .map(|cue| match cue {
                Cue::Image(image) => {
                    let pixels = rune::Pixels::new();
                    pixels.set(image.width, image.height, image.rgba.clone());
                    pixels
                }
                Cue::Text(_) => rune::Pixels::new(),
            })
            .collect();
    }

    /// Text at the bottom of the video, each line centred, wrapped to most of its width:
    /// a bottom-anchored centred column inside the video rectangle (the caller sizes it).
    fn text_block(&self, cue_text: &str, scale: f32, lift: f32, video_w: f32, video_h: f32) -> El {
        let size = (video_h * FONT_SIZE * scale).max(MIN_FONT);
        let font = TextStyle::new(size, 400.);
        let margin = video_h * MARGIN + lift;
        let wrap_w = video_w * WRAP;
        let line = |color: Color| {
            text(cue_text.to_owned())
                .key("subtitle-text")
                .w(wrap_w)
                .font(font)
                .color(color)
        };
        let centered = |child: El| {
            rune::col()
                .key("subtitle-line")
                .w(wrap_w)
                .align(rune::Align::Center)
                .child(child)
        };
        // The flow copy: the one that gives the block its height.
        let mut block = centered(line(self.color));
        if self.style == SubtitleStyle::Outline {
            // mpv's outline (3 of 55) and a shadow under it, as offset copies behind.
            let outline = (size * 3. / 55.).max(1.);
            let directions = [
                (-outline, -outline),
                (0., -outline),
                (outline, -outline),
                (-outline, 0.),
                (outline, 0.),
                (-outline, outline),
                (0., outline),
                (outline, outline),
            ];
            for (dx, dy) in directions {
                block = block.child(centered(line(Color::BLACK)).absolute(dx, dy));
            }
            block = block.child(
                centered(line(Color {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.5,
                }))
                .absolute(outline * 1.5, outline * 1.5),
            );
        }
        let mut anchored = rune::col()
            .key("subtitle-anchor")
            .absolute(0., 0.)
            .w(video_w)
            .h(video_h)
            .align(rune::Align::Center)
            .justify_end()
            .pb(margin)
            .child(block);
        if self.style == SubtitleStyle::Box {
            // The black back goes round the text: re-wrap the block (the flow copy only; the
            // outline copies don't exist in this style).
            let pad_x = size * 0.3;
            let pad_y = size * 0.1;
            let back = el()
                .key("subtitle-box")
                .radius(4.)
                .fill(Color {
                    r: 0.,
                    g: 0.,
                    b: 0.,
                    a: 0.69,
                })
                .px(pad_x)
                .py(pad_y)
                .child(centered(line(self.color)));
            anchored = rune::col()
                .key("subtitle-anchor")
                .absolute(0., 0.)
                .w(video_w)
                .h(video_h)
                .align(rune::Align::Center)
                .justify_end()
                .pb(margin)
                .child(back);
        }
        anchored
    }
}

/// The largest rectangle of `aspect` (width over height) centred in `rect`
/// ([x, y, width, height]); `rect` itself when the aspect is unknown.
fn fit(rect: [f32; 4], aspect: f32) -> [f32; 4] {
    let [x, y, w, h] = rect;
    if aspect <= 0. || h <= 0. {
        return rect;
    }
    let (fw, fh) = if w > h * aspect {
        (h * aspect, h)
    } else {
        (w, w / aspect)
    };
    [x + (w - fw) / 2., y + (h - fh) / 2., fw, fh]
}

#[cfg(test)]
mod tests {
    use super::fit;

    #[test]
    fn fits_the_video_in_the_view() {
        // Portrait view, wide video: bars top and bottom.
        assert_eq!(fit([0., 0., 400., 800.], 2.), [0., 300., 400., 200.]);
        // Wide view: bars at the sides.
        assert_eq!(fit([0., 0., 1000., 400.], 2.), [100., 0., 800., 400.]);
        assert_eq!(fit([0., 0., 1000., 400.], 0.), [0., 0., 1000., 400.]);
        // An offset rect keeps its centre.
        assert_eq!(fit([10., 20., 1000., 400.], 2.), [110., 20., 800., 400.]);
    }
}
