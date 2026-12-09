//! Mewdusa, the jellycat from the app icon, drawn as the loading indicator.
//!
//! Ported from the egui version (see git history): the head pulses and bobs, the tentacles
//! wave, and now and then it blinks or flicks an ear. With animations off it holds still in
//! its rest pose.
//!
//! It has three faces, each from its own drawing. A loader shows the cute or the evil one
//! (eyes cut flat by slanted brows, an "ω" mouth); the caller picks the face and keeps it
//! while the loader shows ([`Face::for_loader`] rolls one). Empty pages show the confused one,
//! scratching its head under a question mark. The sign-in form's mascot ([`watching`]) also
//! looks at what's being typed, shuts its eyes for a password, and wears the confused face
//! over an error.
//!
//! Blinks and flicks come from a hash of the time slot rather than stored state: nothing about
//! the animation is kept per mascot, and the flicks don't land in lockstep.
//!
//! The egui version tessellated every outline once with `lyon_tessellation` and moved the
//! cached mesh vertices into each pose. Here each frame builds Rune `Path`s from the same
//! point data, moves the outline and control points by the same wave/flick math, and maps
//! them into element points with `(p - FRAME_ORIGIN) * (side / FRAME_SIZE)` (through the
//! pose/view affines). Rune's compound fill ear-clips concave outlines, so no lyon pass is
//! needed. Tentacles, which egui stroked, are filled as offset outlines so Rune's linear
//! gradient can colour them top-to-bottom as before; the gradient axis is fixed in element
//! space (transformed by the bob/view, not bent by the wave), and stroke widths under the
//! head's non-uniform squash use the geometric-mean scale `sqrt(det)` — both invisible at
//! loader sizes. The old glance smoothing (eyes gliding to a new target over 0.18 s) is
//! dropped: this is a pure element builder with no clock or stored state, so `look_offset`
//! and `eyes_shut` apply at once; a caller that wants the glide smooths the offset itself.
//!
//! Pose time comes from `Instant::now()` inside the `canvas_with` closure (against a
//! process-wide start, so every mascot shares the drawings' clock). The caller owns the
//! 33 ms poll that rebuilds the element while a mascot is up; with animations off nothing
//! moves and no poll is needed.

use std::f32::consts::TAU;
use std::sync::OnceLock;
use std::time::Instant;

use rune::{Color, El, LineCap, Path, Shape, ShapeGradient, canvas_with};

/// A point in the drawings' 2000×2000 space.
type P = [f32; 2];

/// The drawings' frame, plus room above for the ears: at the top of the bob the stretched head
/// lifts them past y = 0.
const FRAME_ORIGIN: P = [-40., -110.];
const FRAME_SIZE: f32 = 2080.;

/// Seconds per pulse.
const PERIOD: f32 = 1.0;
/// How far the tentacle tips usually swing, in drawing units.
const SWAY: f32 = 126.;
const BOB: f32 = 46.;
const SQUASH: f32 = 0.045;
/// Where the head scales from as it pulses.
const BODY_CENTER: P = [980., 600.];

const BLINK_LEN: f32 = 0.24;
const BLINK_EVERY: f32 = 3.6;
const FLICK_LEN: f32 = 0.55;
const FLICK_EVERY: f32 = 5.0;
/// Seconds after which the pose repeats exactly: the pulse (1 s), the blinks (3.6 s) and the
/// flicks (5 s) all come round together every 90 s, which is what [`Pose::at`] takes the time
/// within.
const CYCLE: f64 = 90.;

/// The palette, as the exact RGB bytes the drawings shipped (linearised by [`rgb`]).
const BODY: [u8; 3] = [0xc3, 0x96, 0xe7];
const EAR_INNER: [u8; 3] = [0x8a, 0x63, 0xa9];
const TENTACLE_TOP: [u8; 3] = [0xbd, 0x97, 0xe7];
const TENTACLE_BOTTOM: [u8; 3] = [0x9a, 0x8e, 0xe9];
const WHITE_RGB: [u8; 3] = [0xff, 0xff, 0xff];
/// The blush's colour with a low alpha; it's stacked to fade out from the middle.
const BLUSH: [u8; 4] = [0xe0, 0x8c, 0xe0, 0x22];
const QUESTION_MARK: [u8; 3] = [0xdd, 0x7a, 0x93];

/// Linear-sRGB colour from exact sRGB bytes (Rune colours are linear).
fn rgb([r, g, b]: [u8; 3]) -> Color {
    Color {
        r: rune::color::srgb_decode(r as f32 / 255.),
        g: rune::color::srgb_decode(g as f32 / 255.),
        b: rune::color::srgb_decode(b as f32 / 255.),
        a: 1.,
    }
}

fn rgba([r, g, b, a]: [u8; 4]) -> Color {
    Color {
        a: a as f32 / 255.,
        ..rgb([r, g, b])
    }
}

const TENTACLE_WIDTH: f32 = 134.;
const EAR_ROUNDING: f32 = 40.;
const EAR_INNER_ROUNDING: f32 = 30.;
const MOUTH_WIDTH: f32 = 26.;
const CLOSED_EYE_WIDTH: f32 = 34.;
const QUESTION_WIDTH: f32 = 72.;
/// Samples per cubic segment when a tentacle's centreline is resampled for its outline.
const CENTER_STEPS: usize = 12;

/// How often a loader shows the evil face rather than the cute one.
const EVIL_ODDS: f32 = 0.5;

/// The head's outline without the ears. The points behind the ears stay inside both ear poses.
#[rustfmt::skip]
const HEAD: [P; 46] = [
    [350., 470.], [372., 360.], [430., 262.], [505., 205.], [570., 160.], [650., 122.], [730., 94.],
    [850., 70.], [970., 64.], [1090., 64.], [1170., 73.], [1250., 86.], [1330., 104.], [1400., 170.],
    [1470., 262.], [1495., 350.], [1513., 410.], [1549., 475.], [1640., 550.], [1725., 600.],
    [1783., 650.], [1834., 725.], [1855., 825.], [1851., 875.], [1830., 925.], [1782., 975.],
    [1678., 1025.], [1575., 1052.], [1489., 1072.], [1330., 1083.], [1090., 1093.], [890., 1091.],
    [650., 1080.], [410., 1053.], [290., 1028.], [210., 997.], [146., 950.], [116., 900.],
    [111., 850.], [117., 800.], [134., 750.], [171., 700.], [262., 650.], [320., 600.],
    [341., 550.], [348., 500.],
];

/// An ear's rest pose and its flicked pose (from the flick drawing), as polygons with rounded
/// corners. The base points sit inside the head and don't move, so the seam stays hidden.
struct Ear {
    up: &'static [P],
    flicked: &'static [P],
    inner_up: [P; 3],
    inner_flicked: [P; 3],
}

#[rustfmt::skip]
const EARS: [Ear; 2] = [
    Ear {
        up: &[[312., 190.], [522., 192.], [580., 178.], [515., 420.], [362., 462.], [334., 330.]],
        flicked: &[[268., 350.], [522., 192.], [580., 178.], [515., 420.], [362., 462.], [305., 420.]],
        inner_up: [[356., 256.], [458., 275.], [406., 405.]],
        inner_flicked: [[332., 352.], [466., 284.], [402., 420.]],
    },
    Ear {
        up: &[[1275., 108.], [1335., 118.], [1495., 66.], [1506., 190.], [1505., 385.], [1505., 430.], [1390., 330.]],
        flicked: &[[1275., 108.], [1335., 118.], [1612., 250.], [1560., 325.], [1515., 395.], [1505., 430.], [1390., 330.]],
        inner_up: [[1337., 172.], [1447., 130.], [1420., 275.]],
        inner_flicked: [[1345., 182.], [1545., 242.], [1440., 300.]],
    },
];

/// A tentacle's rest pose from its root (hidden under the head) to its tip, where in the wave it
/// starts so neighbours swing one after another, and how far its tip swings.
struct Tentacle {
    points: &'static [P],
    phase: f32,
    sway: f32,
}

#[rustfmt::skip]
const TENTACLES: [Tentacle; 5] = [
    Tentacle {
        points: &[[487., 1000.], [480., 1150.], [472., 1290.], [450., 1385.], [400., 1452.], [320., 1500.], [220., 1517.], [128., 1507.]],
        phase: 0.0,
        sway: SWAY,
    },
    Tentacle {
        points: &[[752., 1000.], [756., 1200.], [764., 1450.], [780., 1640.], [778., 1730.], [772., 1795.]],
        phase: 0.8,
        sway: SWAY,
    },
    Tentacle {
        points: &[[1012., 1000.], [1022., 1200.], [1050., 1460.], [1085., 1620.], [1120., 1715.], [1143., 1770.]],
        phase: 1.6,
        sway: SWAY,
    },
    Tentacle {
        points: &[[1227., 1000.], [1245., 1200.], [1295., 1360.], [1370., 1500.], [1460., 1620.], [1585., 1745.]],
        phase: 2.4,
        sway: SWAY,
    },
    Tentacle {
        points: &[[1427., 1000.], [1462., 1200.], [1500., 1290.], [1560., 1350.], [1660., 1380.], [1750., 1365.], [1815., 1330.], [1858., 1285.]],
        phase: 3.2,
        sway: SWAY,
    },
];

/// Centre and radius of each eye.
const EYES: [(P, f32); 2] = [([686., 621.], 106.), ([1228., 544.], 111.)];
/// The closed eyes from the blink drawing, as quadratic curves: start, control, end.
const CLOSED_EYES: [[P; 3]; 2] = [
    [[572., 647.], [680., 607.], [798., 625.]],
    [[1115., 583.], [1230., 539.], [1342., 514.]],
];
/// The pouty mouth: up to the peak, round over it, down the other side.
const MOUTH: [[P; 3]; 3] = [
    [[932., 790.], [957., 747.5], [982., 705.]],
    [[982., 705.], [994., 690.], [1010., 700.]],
    [[1010., 700.], [1044., 727.5], [1078., 755.]],
];
/// The evil eyes keep only what's below these brow lines, one per eye, each given by two points.
const BROWS: [[P; 2]; 2] = [[[560., 573.], [815., 592.]], [[1095., 569.], [1355., 460.]]];
/// The evil "ω" mouth as cubic curves: start, control, control, end.
const EVIL_MOUTH: [[P; 4]; 5] = [
    [[895., 718.], [888., 770.], [915., 798.], [945., 796.]],
    [[945., 796.], [972., 794.], [985., 770.], [990., 745.]],
    [[990., 745.], [1000., 775.], [1025., 795.], [1055., 790.]],
    [[1055., 790.], [1090., 786.], [1112., 760.], [1106., 730.]],
    [[1106., 730.], [1104., 712.], [1095., 700.], [1088., 690.]],
];
/// Points sampled around an evil eye before it's cut by its brow.
const EYE_SAMPLES: usize = 48;

/// The confused face's rightmost tentacle: it comes out from under the head, curls down and
/// back up, and scratches the side of the head with its tip.
#[rustfmt::skip]
const SCRATCHING: Tentacle = Tentacle {
    points: &[[1430., 980.], [1470., 1030.], [1530., 1105.], [1590., 1180.], [1670., 1245.], [1760., 1255.],
        [1850., 1215.], [1895., 1140.], [1900., 1060.], [1860., 975.], [1790., 905.], [1700., 855.]],
    phase: 3.2,
    // A gentler sway than the others, so the tip stays on the head.
    sway: 0.35 * SWAY,
};
/// The point from which the scratching tentacle is painted again over the head. It's below the
/// head, so the seam doesn't show.
const SCRATCHING_FRONT: usize = 6;
/// The question mark's hook as cubic curves, and its dot's centre and radius.
const QUESTION_HOOK: [[P; 4]; 3] = [
    [[1744., 134.], [1786., 104.], [1862., 108.], [1891., 192.]],
    [[1891., 192.], [1908., 250.], [1852., 292.], [1790., 293.]],
    [[1790., 293.], [1752., 294.], [1735., 302.], [1726., 322.]],
];
const QUESTION_DOT: (P, f32) = ([1680., 439.], 54.);
/// How far the question mark floats up and down, in drawing units.
const QUESTION_FLOAT: f32 = 16.;
/// Centre and radii of each cheek.
const CHEEKS: [(P, f32, f32); 2] = [([626., 801.], 155., 95.), ([1338., 681.], 145., 88.)];
const SHADOW: P = [990., 1915.];
/// The shadow's width at the top and bottom of the bob.
const SHADOW_WIDTH: f32 = 500.;
const SHADOW_GROWTH: f32 = 140.;
const SHADOW_HEIGHT: f32 = 30.;

/// The size a page draws the mascot at in its loader and over an empty state.
pub const PAGE: f32 = 96.;

/// How far the eyes move toward what the mascot looks at, in drawing units: under an eye's
/// radius, so they stay well inside the head. The mouth and cheeks follow half as far, which
/// reads as the face turning rather than the eyes sliding.
const LOOK: [f32; 2] = [80., 60.];

/// What the sign-in form's mascot does, from what's happening in the form.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Watch {
    /// Where it looks, already gaze-scaled into drawing units (see [`gaze`]): pass the
    /// output of `gaze(centre, caret, size)`.
    pub look_offset: [f32; 2],
    /// Its eyes shut, so it doesn't watch a password being typed.
    pub eyes_shut: bool,
    /// The confused face, while the form shows an error.
    pub puzzled: bool,
}

/// The face's offset toward `at` from `center` (both in the caller's screen points, for a
/// mascot `size` points wide), saturating softly — a target half the mascot's width away gets
/// half of [`LOOK`], one far off nearly all of it. The result is a [`Watch::look_offset`].
pub fn gaze(center: [f32; 2], at: Option<[f32; 2]>, size: f32) -> [f32; 2] {
    let Some(at) = at else {
        return [0., 0.];
    };
    let d = [at[0] - center[0], at[1] - center[1]];
    let reach = size * 0.5;
    [
        LOOK[0] * d[0] / (d[0].abs() + reach),
        LOOK[1] * d[1] / (d[1].abs() + reach),
    ]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    Cute,
    Confused,
    Evil,
}

impl Face {
    /// The cute or the evil face for `roll`, a number in 0..1: a loader rolls this once when
    /// it appears and keeps the face while it shows.
    #[allow(dead_code)]
    fn for_loader(roll: f32) -> Self {
        if roll < EVIL_ODDS { Face::Evil } else { Face::Cute }
    }
}

/// `eyes` with the lids `shut` of the way down (0 to 1), the way a blink closes them: squashed
/// to a third, then closed.
fn shut_by(eyes: Eyes, shut: f32) -> Eyes {
    match eyes {
        _ if shut >= 1. => Eyes::Closed,
        Eyes::Closed => Eyes::Closed,
        Eyes::Open(open) => Eyes::Open(open.min(1. - 0.65 * shut)),
    }
}

/// The mascot in a `size * scale` square (both at the caller's UI scale — pass `scale` 1 if
/// `size` already includes it), doing what `watch` says. It floats with no shadow, as on the
/// sign-in form. Look and lids apply at once: there is no stored glide state here.
pub fn watching(watch: Watch, size: f32, animated: bool, scale: f32) -> El {
    let face = if watch.puzzled { Face::Confused } else { Face::Cute };
    mascot(face, size, animated, scale, false, watch, "mascot-watch")
}

/// The mascot as a loader in a `size * scale` square, showing `face`, animating unless
/// animations are off. The caller picks (and keeps) the cute/evil face; the soft shadow
/// under it is drawn, as on the pages.
pub fn show(face: Face, size: f32, animated: bool, scale: f32) -> El {
    mascot(face, size, animated, scale, true, Watch::default(), "mascot")
}

/// The confused mascot, for a page with nothing on it.
pub fn confused(size: f32, animated: bool, scale: f32) -> El {
    show(Face::Confused, size, animated, scale)
}

/// The element both entry points build: a `size * scale` square whose canvas closure poses
/// the drawings at paint time.
fn mascot(face: Face, size: f32, animated: bool, scale: f32, shadow: bool, watch: Watch, key: &'static str) -> El {
    let side = size * if scale.is_finite() && scale > 0. { scale } else { 1. };
    let look = watch.look_offset;
    let eyes_shut = watch.eyes_shut;
    canvas_with(move |[w, h], _device_scale| {
        let mut pose = if animated { pose_now() } else { Pose::rest() };
        pose.look = look;
        if eyes_shut {
            pose.eyes = shut_by(pose.eyes, 1.);
        }
        build_shape(face, &pose, shadow, w, h, side)
    })
    .key(key)
    .size(side, side)
}

/// The pose at `Instant::now()` on the shared process clock (the drawings' 90 s cycle takes
/// the time within itself, so every mascot shares the drawings' clock, as on egui's).
fn pose_now() -> Pose {
    static START: OnceLock<Instant> = OnceLock::new();
    Pose::at(START.get_or_init(Instant::now).elapsed().as_secs_f64())
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Eyes {
    /// Open, squashed vertically to this fraction while blinking.
    Open(f32),
    Closed,
}

/// Where the mascot is at one moment: what the pose does to the drawings' own shapes.
struct Pose {
    /// Vertical offset of everything but the shadow.
    bob: f32,
    /// The head's horizontal and vertical scale around [`BODY_CENTER`].
    scale: [f32; 2],
    /// How far each ear is toward its flicked pose, 0 to 1.
    ears: [f32; 2],
    eyes: Eyes,
    /// 0 at the top of the bob, 1 at the bottom.
    low: f32,
    /// The confused face's question mark's offset from its place, on top of the bob.
    float: f32,
    /// The phase the tentacles wave at, or `None` to hold them in their rest pose (the wave
    /// still applies at phase 0, exactly as the egui paint did).
    phase: Option<f32>,
    /// Where the eyes look, as an offset in drawing units (see [`LOOK`]).
    look: [f32; 2],
}

impl Pose {
    fn rest() -> Self {
        Pose {
            bob: 0.,
            scale: [1., 1.],
            ears: [0., 0.],
            eyes: Eyes::Open(1.),
            low: 0.5,
            float: 0.,
            phase: None,
            look: [0., 0.],
        }
    }

    fn at(time: f64) -> Self {
        // The clock counts seconds as an f64 from the app's start, and an f32 loses
        // millimetres of a pulse once it's been up for hours: take the time within the
        // pose's repeat instead.
        let time = (time % CYCLE) as f32;
        let phase = time * TAU / PERIOD;
        let pulse = phase.sin();
        // The bob lags the pulse a little, and the ears droop a touch after that.
        let bob = -BOB * (phase - 0.6).sin();
        let droop = 0.07 * (0.5 + 0.5 * (phase - 1.).sin());
        let flicks = flicks(time);
        Pose {
            bob,
            // Narrow and tall on the push, then relaxed.
            scale: [1. - SQUASH * pulse, 1. + SQUASH * pulse],
            ears: [0, 1].map(|i| (flicks[i] + droop).min(1.)),
            eyes: blink(time),
            low: (bob + BOB) / (2. * BOB),
            float: QUESTION_FLOAT * (phase - 1.6).sin(),
            phase: Some(phase),
            look: [0., 0.],
        }
    }

    /// The transform from the drawings' space to this moment's: the head's scale around
    /// [`BODY_CENTER`], then the bob.
    fn body(&self) -> Affine {
        Affine::scale(BODY_CENTER, self.scale).then(Affine::translate([0., self.bob]))
    }
}

/// One blink at a random moment in each [`BLINK_EVERY`]: the eyes squash, close, and open again.
fn blink(time: f32) -> Eyes {
    let slot = (time / BLINK_EVERY).floor();
    let at = slot * BLINK_EVERY + 0.4 + noise(slot as u64) * (BLINK_EVERY - BLINK_LEN - 0.8);
    match (time - at) / BLINK_LEN {
        u if !(0. ..=1.).contains(&u) => Eyes::Open(1.),
        u if u < 0.25 => Eyes::Open(1. - u / 0.25 * 0.65),
        u if u < 0.7 => Eyes::Closed,
        u => Eyes::Open(0.35 + (u - 0.7) / 0.3 * 0.65),
    }
}

/// One ear flick at a random moment in each [`FLICK_EVERY`]: out, back, and a smaller second
/// flick, like a cat's. Usually one ear, now and then both.
fn flicks(time: f32) -> [f32; 2] {
    let slot = (time / FLICK_EVERY).floor();
    let n = slot as u64;
    let at = slot * FLICK_EVERY + 1. + noise(n ^ 0xf11c) * (FLICK_EVERY - FLICK_LEN - 1.5);
    let u = (time - at) / FLICK_LEN;
    if !(0. ..=1.).contains(&u) {
        return [0., 0.];
    }
    let amount = (u * TAU).sin().powi(2) * if u < 0.5 { 1. } else { 0.55 };
    let pick = noise(n ^ 0xea25);
    [
        if pick < 0.55 { amount } else { 0. },
        if pick >= 0.45 { amount } else { 0. },
    ]
}

/// A repeatable number in 0..1 for `n` (SplitMix64).
fn noise(n: u64) -> f32 {
    let mut x = n.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^= x >> 31;
    (x >> 40) as f32 / (1u64 << 24) as f32
}

fn lerp(a: P, b: P, t: f32) -> P {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

/// Moves `p` straight down onto the brow line if it's above it. Clamping every point of a shape
/// whose outline is one top and one bottom curve cuts it along the line, as a clip would: where a
/// column lies wholly above the line, both its points land on it and it has no width.
fn below_brow(p: P, [a, b]: [P; 2]) -> P {
    let line = a[1] + (b[1] - a[1]) * (p[0] - a[0]) / (b[0] - a[0]);
    [p[0], p[1].max(line)]
}

/// The quadratic curve `[start, control, end]` as the same curve in cubic form.
fn cubic([start, control, end]: [P; 3]) -> [P; 4] {
    [start, lerp(start, control, 2. / 3.), lerp(end, control, 2. / 3.), end]
}

/// Cubic Bézier segments `[start, control, control, end]` through `points` (Catmull-Rom).
fn smooth(points: &[P], closed: bool) -> Vec<[P; 4]> {
    let n = points.len() as isize;
    let at = |i: isize| {
        if closed {
            points[i.rem_euclid(n) as usize]
        } else {
            points[i.clamp(0, n - 1) as usize]
        }
    };
    let segments = if closed { n } else { n - 1 };
    (0..segments)
        .map(|i| {
            let (p0, p1, p2, p3) = (at(i - 1), at(i), at(i + 1), at(i + 2));
            [
                p1,
                [p1[0] + (p2[0] - p0[0]) / 6., p1[1] + (p2[1] - p0[1]) / 6.],
                [p2[0] - (p3[0] - p1[0]) / 6., p2[1] - (p3[1] - p1[1]) / 6.],
                p2,
            ]
        })
        .collect()
}
/// Each point's share of the tentacle's wave: the direction and size it swings (the tip most,
/// the root not at all), and how much of the wave's phase it trails by. The swing is
/// `sway * along^1.3`, perpendicular to the difference between each point's neighbours, and the
/// phase trails by `along * 2.4`, so the stroke between the points swings with them.
#[cfg(test)]
fn wave_shift(tentacle: &Tentacle, points: &[P]) -> Vec<[f32; 3]> {
    points.iter().map(|&p| wave_shift_at(tentacle, p)).collect()
}

fn wave_shift_at(tentacle: &Tentacle, p: P) -> [f32; 3] {
    let points = tentacle.points;
    let last = points.len() - 1;
    let (segment, within) = closest(points, p);
    // Where the point lies along the tentacle, in point indices.
    let along_point = segment as f32 + within;
    let along = along_point / last as f32;
    let [dx, dy] = tangent(points, along_point);
    let length = dx.hypot(dy).max(1.);
    let swing = tentacle.sway * along.powf(1.3);
    [-dy / length * swing, dx / length * swing, along * 2.4 - tentacle.phase]
}

/// The direction the wave pushes a tentacle at `along_point`, a fractional point index: the
/// difference between the point's neighbours, blended between the two points `along_point` lies
/// between so that the stroke deforms smoothly rather than in steps.
fn tangent(points: &[P], along_point: f32) -> P {
    let last = points.len() - 1;
    let around = |i: usize| {
        let (a, b) = (points[i.saturating_sub(1)], points[(i + 1).min(last)]);
        [b[0] - a[0], b[1] - a[1]]
    };
    let i = (along_point.floor().max(0.) as usize).min(last);
    lerp(around(i), around((i + 1).min(last)), along_point - i as f32)
}

/// The point `p` moved by the tentacle wave at `wave` (the pose phase, 0 at rest).
fn waved(tentacle: &Tentacle, p: P, wave: f32) -> P {
    let [dx, dy, lag] = wave_shift_at(tentacle, p);
    let swing = (wave - lag).sin();
    [p[0] + dx * swing, p[1] + dy * swing]
}

/// Each point's share of an ear's flick: the drawing's own points move by the difference
/// between the two poses, and the points between them by inverse-distance weighting from those
/// points, which is exact at the points and smooth in between.
fn flick_shift(up: &[P], flicked: &[P], points: &[P]) -> Vec<[f32; 2]> {
    points.iter().map(|&p| flick_shift_at(up, flicked, p)).collect()
}

fn flick_shift_at(up: &[P], flicked: &[P], p: P) -> [f32; 2] {
    let (mut dx, mut dy, mut weight) = (0., 0., 0.);
    for (&a, &b) in up.iter().zip(flicked) {
        let distance = (p[0] - a[0]).powi(2) + (p[1] - a[1]).powi(2);
        let share = 1. / distance.max(1e-3);
        dx += share * (b[0] - a[0]);
        dy += share * (b[1] - a[1]);
        weight += share;
    }
    [dx / weight, dy / weight]
}

/// The segment of `points` nearest to `p`, and how far along it `p` lies (0 at its start, 1 at
/// its end).
fn closest(points: &[P], p: P) -> (usize, f32) {
    let mut best = (0, 0.);
    let mut nearest = f32::MAX;
    for i in 0..points.len().saturating_sub(1) {
        let (a, b) = (points[i], points[i + 1]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let length = (dx * dx + dy * dy).max(1e-6);
        let along = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / length).clamp(0., 1.);
        let q = [a[0] + dx * along, a[1] + dy * along];
        let distance = (p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2);
        if distance < nearest {
            nearest = distance;
            best = (i, along);
        }
    }
    best
}

/// An affine map of the drawings' space: `x' = a x + b y + c`, `y' = d x + e y + f`.
#[derive(Clone, Copy, Debug)]
struct Affine {
    a: f32,
    b: f32,
    c: f32,
    d: f32,
    e: f32,
    f: f32,
}

impl Affine {
    /// Scales `x` by `scale[0]` and `y` by `scale[1]`, around `center`.
    fn scale(center: P, [x, y]: [f32; 2]) -> Self {
        Affine {
            a: x,
            b: 0.,
            c: center[0] * (1. - x),
            d: 0.,
            e: y,
            f: center[1] * (1. - y),
        }
    }

    fn translate([x, y]: P) -> Self {
        Affine {
            a: 1.,
            b: 0.,
            c: x,
            d: 0.,
            e: 1.,
            f: y,
        }
    }

    /// This map, then `next`.
    fn then(self, next: Self) -> Self {
        Affine {
            a: next.a * self.a + next.b * self.d,
            b: next.a * self.b + next.b * self.e,
            c: next.a * self.c + next.b * self.f + next.c,
            d: next.d * self.a + next.e * self.d,
            e: next.d * self.b + next.e * self.e,
            f: next.d * self.c + next.e * self.f + next.f,
        }
    }

    fn pos(self, [x, y]: P) -> [f32; 2] {
        [self.a * x + self.b * y + self.c, self.d * x + self.e * y + self.f]
    }
}

/// A stroke width in element points for a width in drawing units under `affine`: the
/// geometric-mean scale, which is exact for the uniform view scale and within the squash
/// for the head's pulse (Rune strokes have one width, where egui's mesh took the
/// non-uniform scale exactly).
fn width_factor(affine: Affine) -> f32 {
    (affine.a * affine.e - affine.b * affine.d).abs().sqrt()
}

/// The drawings' space to the element's `w`×`h`: the frame's square centred in it. Falls
/// back to the requested `side` before the first layout.
fn view_affine(w: f32, h: f32, side: f32) -> Affine {
    let (w, h) = if w > 0. && h > 0. { (w, h) } else { (side, side) };
    let square = w.min(h);
    let scale = square / FRAME_SIZE;
    Affine {
        a: scale,
        b: 0.,
        c: (w - square) / 2. - FRAME_ORIGIN[0] * scale,
        d: 0.,
        e: scale,
        f: (h - square) / 2. - FRAME_ORIGIN[1] * scale,
    }
}

/// Everything `face` shows in this pose in a `w`×`h` element, back to front, with its shadow
/// if `shadow` — the Rune counterpart of the egui `frame`/`paint` pair.
fn build_shape(face: Face, pose: &Pose, shadow: bool, w: f32, h: f32, side: f32) -> Shape {
    let view = view_affine(w, h, side);
    let body = pose.body();
    let bob = Affine::translate([0., pose.bob]);
    // The eyes move with the look and the rest of the face half as far.
    let [x, y] = pose.look;
    let eyes_pose = Affine::translate([x, y]).then(body);
    let face_pose = Affine::translate([x / 2., y / 2.]).then(body);
    let wave = pose.phase.unwrap_or(0.);
    let mut shape = Shape::new();

    if shadow {
        let low = pose.low;
        let alpha = ((0.08 + 0.1 * low) * 255.).round() / 255.;
        let m = Affine::scale(SHADOW, [(SHADOW_WIDTH + SHADOW_GROWTH * low) / SHADOW_WIDTH, 1.]).then(view);
        shape = shape.fill_path(
            &ellipse_path(SHADOW, SHADOW_WIDTH, SHADOW_HEIGHT, m),
            Color {
                r: 0.,
                g: 0.,
                b: 0.,
                a: alpha,
            },
        );
    }
    for (i, tentacle) in TENTACLES.iter().enumerate() {
        if face == Face::Confused && i == TENTACLES.len() - 1 {
            continue;
        }
        shape = tentacle_fill(shape, tentacle, 0, wave, bob.then(view), true);
    }
    if face == Face::Confused {
        // Behind the head it's one of the tentacles, gradient and all.
        shape = tentacle_fill(shape, &SCRATCHING, 0, wave, bob.then(view), true);
    }
    shape = shape.fill_path(
        &path_from_cubics(&smooth(&HEAD, true), true, body.then(view)),
        rgb(BODY),
    );
    for (i, ear) in EARS.iter().enumerate() {
        shape = ear_fill(
            shape,
            ear.up,
            ear.flicked,
            pose.ears[i],
            body.then(view),
            EAR_ROUNDING,
            rgb(BODY),
        );
        shape = ear_fill(
            shape,
            &ear.inner_up,
            &ear.inner_flicked,
            pose.ears[i],
            body.then(view),
            EAR_INNER_ROUNDING,
            rgb(EAR_INNER),
        );
    }
    for &(center, rx, ry) in &CHEEKS {
        // Soft cheeks: stacked translucent ellipses, as before.
        for layer in 0..6 {
            let shrink = 1. - layer as f32 * 0.14;
            shape = shape.fill_path(
                &ellipse_path(center, rx * shrink, ry * shrink, face_pose.then(view)),
                rgba(BLUSH),
            );
        }
    }
    match pose.eyes {
        Eyes::Closed => {
            // One stroke per lid: a single path would draw a line from one eye to the other.
            for lid in CLOSED_EYES {
                let m = eyes_pose.then(view);
                let lid_path = path_from_cubics(&[cubic(lid)], false, m);
                shape = shape.stroke_path(
                    &lid_path,
                    CLOSED_EYE_WIDTH * width_factor(m),
                    LineCap::Round,
                    rgb(WHITE_RGB),
                );
            }
        }
        Eyes::Open(open) => {
            for (eye, &(center, r)) in EYES.iter().enumerate() {
                let m = Affine::scale(center, [1., open]).then(eyes_pose).then(view);
                let eye_path = if face == Face::Evil {
                    // Sampled and pushed below the brow rather than clipped; the blink then
                    // squashes what's left towards the eye's middle.
                    let points: Vec<P> = (0..EYE_SAMPLES)
                        .map(|i| {
                            let angle = i as f32 / EYE_SAMPLES as f32 * TAU;
                            below_brow([center[0] + r * angle.cos(), center[1] + r * angle.sin()], BROWS[eye])
                        })
                        .collect();
                    polygon_path(&points, m)
                } else {
                    ellipse_path(center, r, r, m)
                };
                shape = shape.fill_path(&eye_path, rgb(WHITE_RGB));
            }
        }
    }
    let mouth_pose = face_pose.then(view);
    let mouth_path = if face == Face::Evil {
        path_from_cubics(&EVIL_MOUTH, false, mouth_pose)
    } else {
        path_from_cubics(&MOUTH.map(cubic), false, mouth_pose)
    };
    shape = shape.stroke_path(
        &mouth_path,
        MOUTH_WIDTH * width_factor(mouth_pose),
        LineCap::Round,
        rgb(WHITE_RGB),
    );
    if face == Face::Confused {
        // Over the head it's one solid colour, the bottom of the gradient, as in the drawing.
        shape = tentacle_fill(shape, &SCRATCHING, SCRATCHING_FRONT, wave, bob.then(view), false);
        let q = body.then(Affine::translate([0., pose.float])).then(view);
        let hook = path_from_cubics(&QUESTION_HOOK, false, q);
        shape = shape.stroke_path(
            &hook,
            QUESTION_WIDTH * width_factor(q),
            LineCap::Round,
            rgb(QUESTION_MARK),
        );
        shape = shape.fill_path(
            &ellipse_path(QUESTION_DOT.0, QUESTION_DOT.1, QUESTION_DOT.1, q),
            rgb(QUESTION_MARK),
        );
    }
    shape
}

/// A tentacle painted as the filled outline of its waved centreline: from segment `from` of
/// its smoothing on (0 for the whole tentacle) to its tip. With `gradient` it takes the
/// linear top-to-bottom colour of the stroke it replaces (see the module note); without,
/// the gradient's bottom colour, as the scratching front was.
fn tentacle_fill(
    mut shape: Shape,
    tentacle: &Tentacle,
    from: usize,
    wave: f32,
    affine: Affine,
    gradient: bool,
) -> Shape {
    let centerline = tentacle_centerline(tentacle, from, wave);
    let outline = offset_outline(&centerline, TENTACLE_WIDTH / 2.);
    let path = Path::new().polygon(outline.iter().map(|&p| affine.pos(p)).collect::<Vec<[f32; 2]>>());
    if gradient {
        // The gradient spans the stroke's bounds, so the tip takes the colour at its height
        // there: from the top of the stroke to the bottom, in element points.
        let (top, bottom) = bounds_y(tentacle.points);
        let start = affine.pos([0., top - TENTACLE_WIDTH / 2.]);
        let end = affine.pos([0., bottom + TENTACLE_WIDTH / 2.]);
        let grad = ShapeGradient::linear(start, end, [(0., rgb(TENTACLE_TOP)), (1., rgb(TENTACLE_BOTTOM))]);
        shape = shape.fill_path_gradient(&path, grad);
    } else {
        shape = shape.fill_path(&path, rgb(TENTACLE_BOTTOM));
    }
    shape
}

/// The tentacle's smoothed centreline from segment `from`, resampled and moved by its wave.
fn tentacle_centerline(tentacle: &Tentacle, from: usize, wave: f32) -> Vec<P> {
    let segments = smooth(tentacle.points, false);
    let mut points = Vec::with_capacity((segments.len() - from) * CENTER_STEPS + 1);
    for segment in &segments[from.min(segments.len())..] {
        for i in 0..CENTER_STEPS {
            points.push(waved(
                tentacle,
                sample_cubic(segment, i as f32 / CENTER_STEPS as f32),
                wave,
            ));
        }
    }
    points.push(waved(tentacle, segments[segments.len() - 1][3], wave));
    points
}

/// The outline of a stroke of half-width `half` along `centerline`: both sides joined by
/// semicircles at the root and the tip, so the ends are round as the old stroke's caps were
/// (the tip ellipse the egui mesh appended is this same semicircle).
fn offset_outline(centerline: &[P], half: f32) -> Vec<P> {
    let n = centerline.len();
    if n < 2 {
        return Vec::new();
    }
    let tangent_at = |i: usize| -> P {
        let a = centerline[i.saturating_sub(1)];
        let b = centerline[(i + 1).min(n - 1)];
        let [dx, dy] = [b[0] - a[0], b[1] - a[1]];
        let len = dx.hypot(dy).max(1.);
        [dx / len, dy / len]
    };
    let normal_at = |i: usize| -> P {
        let [tx, ty] = tangent_at(i);
        [-ty, tx]
    };
    let mut outline: Vec<P> = (0..n)
        .map(|i| {
            let normal = normal_at(i);
            [centerline[i][0] + normal[0] * half, centerline[i][1] + normal[1] * half]
        })
        .collect();
    outline.extend(arc_points(centerline[n - 1], half, normal_at(n - 1), tangent_at(n - 1)));
    for i in (0..n).rev() {
        let normal = normal_at(i);
        outline.push([centerline[i][0] - normal[0] * half, centerline[i][1] - normal[1] * half]);
    }
    let last_tangent = tangent_at(0);
    let first = normal_at(0);
    outline.extend(arc_points(
        centerline[0],
        half,
        [-first[0], -first[1]],
        [-last_tangent[0], -last_tangent[1]],
    ));
    outline
}

/// The interior points of the semicircle of radius `r` about `center`, from direction `from`
/// around through `through` to the opposite direction — both endpoints excluded (they are
/// the outline's own points).
fn arc_points(center: P, r: f32, from: P, through: P) -> Vec<P> {
    const STEPS: usize = 8;
    let unwrap_near = |angle: f32, near: f32| angle + TAU * ((near - angle) / TAU).round();
    let a0 = from[1].atan2(from[0]);
    let amid = unwrap_near(through[1].atan2(through[0]), a0);
    let mut a1 = unwrap_near(from[1].atan2(from[0]) + std::f32::consts::PI, amid);
    if (amid - a0) * (a1 - a0) < 0. {
        a1 += if a1 > a0 { -TAU } else { TAU };
    }
    (1..STEPS)
        .map(|i| {
            let a = lerp([a0, 0.], [a1, 0.], i as f32 / STEPS as f32)[0];
            [center[0] + r * a.cos(), center[1] + r * a.sin()]
        })
        .collect()
}

/// An ear polygon, filled and stroked `rounding` wide in its own colour so its corners round
/// as the old filled-plus-stroked mesh's did, moved toward its flicked pose by `amount`.
fn ear_fill(
    mut shape: Shape,
    up: &[P],
    flicked: &[P],
    amount: f32,
    affine: Affine,
    rounding: f32,
    color: Color,
) -> Shape {
    let shifts = flick_shift(up, flicked, up);
    let points: Vec<[f32; 2]> = up
        .iter()
        .zip(&shifts)
        .map(|(&p, &[dx, dy])| affine.pos([p[0] + dx * amount, p[1] + dy * amount]))
        .collect();
    let ear_path = Path::new().polygon(points);
    shape = shape.fill_path(&ear_path, color);
    shape.stroke_path(&ear_path, rounding * width_factor(affine), LineCap::Round, color)
}

/// A path through `segments`, starting at the first one's start, closed if asked, with every
/// point mapped by `affine`.
fn path_from_cubics(segments: &[[P; 4]], closed: bool, affine: Affine) -> Path {
    if segments.is_empty() {
        return Path::new();
    }
    let mut path = Path::new().move_to(affine.pos(segments[0][0]));
    for segment in segments {
        path = path.cubic_to(affine.pos(segment[1]), affine.pos(segment[2]), affine.pos(segment[3]));
    }
    if closed {
        path = path.close();
    }
    path
}

/// The closed polygon through `points`, mapped by `affine`.
fn polygon_path(points: &[P], affine: Affine) -> Path {
    Path::new().polygon(points.iter().map(|&p| affine.pos(p)).collect::<Vec<[f32; 2]>>())
}

/// An ellipse as four cubic quarter arcs; 0.5523 puts the control points where they best fit a
/// circle.
fn ellipse_path(center: P, rx: f32, ry: f32, affine: Affine) -> Path {
    const K: f32 = 0.5523;
    let [x, y] = center;
    let (kx, ky) = (rx * K, ry * K);
    let segments = [
        [[x + rx, y], [x + rx, y + ky], [x + kx, y + ry], [x, y + ry]],
        [[x, y + ry], [x - kx, y + ry], [x - rx, y + ky], [x - rx, y]],
        [[x - rx, y], [x - rx, y - ky], [x - kx, y - ry], [x, y - ry]],
        [[x, y - ry], [x + kx, y - ry], [x + rx, y - ky], [x + rx, y]],
    ];
    path_from_cubics(&segments, true, affine)
}

/// The point at `t` on the cubic `[start, control, control, end]`.
fn sample_cubic([a, b, c, d]: &[P; 4], t: f32) -> P {
    let u = 1. - t;
    let (w0, w1, w2, w3) = (u * u * u, 3. * u * u * t, 3. * u * t * t, t * t * t);
    [
        w0 * a[0] + w1 * b[0] + w2 * c[0] + w3 * d[0],
        w0 * a[1] + w1 * b[1] + w2 * c[1] + w3 * d[1],
    ]
}

fn bounds_y(points: &[P]) -> (f32, f32) {
    points
        .iter()
        .fold((f32::MAX, f32::MIN), |(low, high), p| (low.min(p[1]), high.max(p[1])))
}
#[cfg(test)]
mod tests {
    use super::{
        BROWS, CLOSED_EYE_WIDTH, CLOSED_EYES, EVIL_ODDS, EYES, Eyes, FLICK_EVERY, Face, HEAD, LOOK, Pose, SCRATCHING,
        SCRATCHING_FRONT, TENTACLE_WIDTH, TENTACLES, Tentacle, arc_points, below_brow, blink, build_shape, cubic,
        flick_shift, flicks, gaze, noise, offset_outline, sample_cubic, shut_by, smooth, tentacle_centerline,
        wave_shift,
    };

    /// The eyes turn toward what's looked at, never past [`LOOK`], and ahead when nothing is.
    #[test]
    fn the_gaze_follows_its_target_within_the_head() {
        let center = [500., 300.];
        assert_eq!(gaze(center, None, 160.), [0., 0.]);
        let [x, y] = gaze(center, Some([420., 460.]), 160.);
        assert!(x < 0. && y > 0., "a field below and to the left: {x}, {y}");
        let [x, y] = gaze(center, Some([1e6, -1e6]), 160.);
        assert!(x > 0. && x < LOOK[0] && y < 0. && y > -LOOK[1], "far off: {x}, {y}");
    }

    /// Shutting the eyes goes the way a blink does, and a blink under way keeps its lower lid.
    #[test]
    fn eyes_shut_the_way_they_blink() {
        assert_eq!(shut_by(Eyes::Open(1.), 0.), Eyes::Open(1.));
        assert_eq!(shut_by(Eyes::Open(1.), 0.5), Eyes::Open(1. - 0.65 * 0.5));
        assert_eq!(shut_by(Eyes::Open(0.2), 0.5), Eyes::Open(0.2));
        assert_eq!(shut_by(Eyes::Open(1.), 1.), Eyes::Closed);
        assert_eq!(shut_by(Eyes::Closed, 0.), Eyes::Closed);
    }

    #[test]
    fn noise_stays_in_range() {
        for n in 0..10_000 {
            assert!((0. ..1.).contains(&noise(n)));
        }
    }

    #[test]
    fn blinks_once_per_slot() {
        // Sampled every 10 ms, each 3.6 s slot has one closed stretch.
        let closed_starts = (0..3600)
            .map(|i| matches!(blink(i as f32 * 0.01), Eyes::Closed))
            .collect::<Vec<_>>()
            .windows(2)
            .filter(|w| !w[0] && w[1])
            .count();
        assert_eq!(closed_starts, 10);
    }

    #[test]
    fn flicks_settle_back_to_rest() {
        let peak = (0..(FLICK_EVERY * 1000.) as usize)
            .map(|i| flicks(i as f32 * 0.001))
            .fold(0f32, |m, [l, r]| m.max(l).max(r));
        assert!(peak > 0.9 && peak <= 1.);
        assert_eq!(flicks(0.), [0., 0.]);
    }

    #[test]
    fn brow_clamp_keeps_points_below_the_line() {
        for ((center, r), brow) in EYES.into_iter().zip(BROWS) {
            let [a, b] = brow;
            let line = |x: f32| a[1] + (b[1] - a[1]) * (x - a[0]) / (b[0] - a[0]);
            for i in 0..360 {
                let angle = (i as f32).to_radians();
                let p = [center[0] + r * angle.cos(), center[1] + r * angle.sin()];
                let q = below_brow(p, brow);
                assert_eq!(q[0], p[0], "only moves straight down");
                assert!(q[1] >= line(q[0]) - 1e-3, "{q:?} is above {brow:?}");
                if p[1] >= line(p[0]) {
                    assert_eq!(q, p, "a point already below the brow moved");
                }
            }
        }
    }

    #[test]
    fn a_loader_rolls_the_evil_face_up_to_its_odds() {
        assert_eq!(Face::for_loader(0.), Face::Evil);
        assert_eq!(Face::for_loader(EVIL_ODDS - 0.001), Face::Evil);
        assert_eq!(Face::for_loader(EVIL_ODDS), Face::Cute);
        assert_eq!(Face::for_loader(0.999), Face::Cute);
    }

    #[test]
    fn a_flick_moves_the_drawings_points_to_their_other_pose() {
        for ear in super::EARS.iter() {
            let shifts = flick_shift(ear.up, ear.flicked, ear.up);
            for (i, (&from, &to)) in ear.up.iter().zip(ear.flicked).enumerate() {
                let [dx, dy] = shifts[i];
                assert!((dx - (to[0] - from[0])).abs() < 1e-3, "{from:?} should move to {to:?}");
                assert!((dy - (to[1] - from[1])).abs() < 1e-3, "{from:?} should move to {to:?}");
            }
        }
    }

    #[test]
    fn the_wave_holds_the_root_and_swings_the_tip_by_its_sway() {
        for tentacle in &TENTACLES {
            let last = tentacle.points.len() - 1;
            let shifts = wave_shift(tentacle, &[tentacle.points[0], tentacle.points[last]]);
            let swing = |[dx, dy, _]: [f32; 3]| dx.hypot(dy);
            assert!(swing(shifts[0]) < 1e-3, "the root is under the head and stays put");
            assert!(
                (swing(shifts[1]) - tentacle.sway).abs() < 1e-3,
                "the tip swings by the tentacle's sway, {} instead",
                swing(shifts[1])
            );
        }
    }

    #[test]
    fn the_wave_moves_the_points_where_main_moved_them() {
        for tentacle in &TENTACLES {
            let shifts = wave_shift(tentacle, tentacle.points);
            for phase in [0., 0.7, 2.5, 5.1] {
                let expected = main_wave(tentacle, phase);
                for (i, &point) in tentacle.points.iter().enumerate() {
                    let [dx, dy, lag] = shifts[i];
                    let swing = (phase - lag).sin();
                    let moved = [point[0] + dx * swing, point[1] + dy * swing];
                    assert!(
                        (moved[0] - expected[i][0]).abs() < 1e-2 && (moved[1] - expected[i][1]).abs() < 1e-2,
                        "point {i} of {tentacle:?}: {moved:?} against {expected:?}",
                        tentacle = tentacle.points[i]
                    );
                }
            }
        }
    }

    /// The wave the drawing's points follow: each pushed sideways by a travelling wave, the tip
    /// moving most.
    fn main_wave(tentacle: &Tentacle, phase: f32) -> Vec<[f32; 2]> {
        let points = tentacle.points;
        let last = points.len() - 1;
        (0..=last)
            .map(|i| {
                let (a, b) = (points[i.saturating_sub(1)], points[(i + 1).min(last)]);
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let len = dx.hypot(dy).max(1.);
                let along = i as f32 / last as f32;
                let offset = tentacle.sway * along.powf(1.3) * (phase - along * 2.4 + tentacle.phase).sin();
                [points[i][0] - dy / len * offset, points[i][1] + dx / len * offset]
            })
            .collect()
    }

    #[test]
    fn a_blinking_eye_squashes_before_the_head_moves_it() {
        let pose = Pose {
            bob: 30.,
            scale: [1., 1.],
            ears: [0., 0.],
            eyes: Eyes::Open(0.4),
            low: 0.5,
            float: 0.,
            phase: None,
            look: [0., 0.],
        };
        let (center, r) = EYES[0];
        // The lid comes down in the drawings' space: the eye's affine is the squash about its
        // own middle, then the look/bob carried by the body, so the squashed eye's edges land
        // where the body puts them.
        let body = pose.body();
        let eye_pose = super::Affine::scale(center, [1., 0.4]).then(body);
        for y in [-r, r] {
            let squashed = [center[0], center[1] + y * 0.4];
            assert_eq!(eye_pose.pos([center[0], center[1] + y]), body.pos(squashed));
        }
        assert_eq!(eye_pose.pos(center), body.pos(center));
    }

    #[test]
    fn scratching_front_starts_below_the_head() {
        let head_bottom = HEAD.iter().fold(f32::MIN, |m, p| m.max(p[1]));
        let seam = SCRATCHING.points[SCRATCHING_FRONT];
        assert!(
            seam[1] - TENTACLE_WIDTH / 2. > head_bottom,
            "{seam:?} would show a seam on the head"
        );
    }

    #[test]
    fn cubic_keeps_the_quadratic_ends() {
        let [start, a, b, end] = cubic([[0., 0.], [30., 60.], [60., 0.]]);
        assert_eq!((start, end), ([0., 0.], [60., 0.]));
        assert_eq!((a, b), ([20., 40.], [40., 40.]));
    }

    #[test]
    fn smooth_passes_through_points() {
        let points = [[0., 0.], [10., 5.], [20., 0.], [30., 5.]];
        let open = smooth(&points, false);
        assert_eq!(open.len(), 3);
        assert_eq!(open[1][0], [10., 5.]);
        assert_eq!(open[2][3], [30., 5.]);
        assert_eq!(smooth(&points, true).len(), 4);
    }

    #[test]
    fn the_pose_repeats_within_its_cycle() {
        // An hour of uptime: an f32 of that time has lost enough of a pulse to be visible, so the
        // pose is taken within [`super::CYCLE`] first.
        for time in [0., 0.3, 1.7, 42.25] {
            let now = Pose::at(time);
            let later = Pose::at(3600. + time);
            assert_eq!(
                (now.bob, now.scale, now.ears, now.eyes, now.low, now.float, now.phase),
                (
                    later.bob,
                    later.scale,
                    later.ears,
                    later.eyes,
                    later.low,
                    later.float,
                    later.phase
                )
            );
        }
    }

    /// The closed lids are two strokes, with nothing drawn across the gap between the eyes.
    #[test]
    fn the_closed_lids_are_not_joined() {
        let gap = CLOSED_EYES[0][2][0] + CLOSED_EYE_WIDTH..CLOSED_EYES[1][0][0] - CLOSED_EYE_WIDTH;
        for lid in CLOSED_EYES {
            let curve = cubic(lid);
            for i in 0..=20 {
                let p = sample_cubic(&curve, i as f32 / 20.);
                assert!(!gap.contains(&p[0]), "{p:?} would cross the gap between the lids");
            }
        }
    }

    /// The sign-in form's mascot floats with no shadow; the loaders keep theirs.
    #[test]
    fn the_shadow_is_drawn_only_when_asked_for() {
        let pose = Pose::at(0.3);
        let with_shadow = build_shape(Face::Cute, &pose, true, 96., 96., 96.);
        let without_shadow = build_shape(Face::Cute, &pose, false, 96., 96., 96.);
        assert_eq!(with_shadow.ops.len(), without_shadow.ops.len() + 1);
    }

    /// The semicircle joining a tentacle outline's two sides at its end goes the round way,
    /// through the end's own direction, not back along the tentacle.
    #[test]
    fn arc_points_go_the_round_way() {
        for p in arc_points([0., 0.], 10., [0., 1.], [1., 0.]) {
            assert!(p[0] > 0., "{p:?} is not past the tip");
            assert!((p[0].powi(2) + p[1].powi(2)).sqrt() - 10. < 1e-3);
        }
        for p in arc_points([0., 0.], 10., [1., 0.], [0., -1.]) {
            assert!(p[1] < 0., "{p:?} is not past the tip");
        }
    }

    #[test]
    fn tentacle_outlines_are_finite_and_cover_the_centreline() {
        for tentacle in &TENTACLES {
            let centerline = tentacle_centerline(tentacle, 0, 0.7);
            let outline = offset_outline(&centerline, TENTACLE_WIDTH / 2.);
            assert!(
                outline.len() > 2 * centerline.len(),
                "the outline joins the sides round the ends"
            );
            assert!(
                outline.iter().all(|p| p[0].is_finite() && p[1].is_finite()),
                "the outline stays finite"
            );
        }
    }

    #[test]
    fn every_face_draws() {
        let pose = Pose::at(0.3);
        for face in [Face::Cute, Face::Evil, Face::Confused] {
            let shape = build_shape(face, &pose, true, 96., 96., 96.);
            assert!(shape.ops.len() > 10, "{face:?} draws only {} pieces", shape.ops.len());
        }
        // The confused drawing has its scratching tentacle and question mark, the others don't:
        // both extra fills/strokes make it the largest drawing.
        let counts = [Face::Cute, Face::Evil, Face::Confused]
            .map(|face| build_shape(face, &pose, true, 96., 96., 96.).ops.len());
        assert!(
            counts[2] > counts[0] && counts[2] > counts[1],
            "the confused face draws {counts:?}"
        );
    }
}
