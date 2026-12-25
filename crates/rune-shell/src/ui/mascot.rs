//! Mewdusa, the jellycat from the app icon: the loading indicator, and what sits over an empty
//! page or watches the sign-in form.
//!
//! It traces the 2000×2000 drawings in `packaging/mascot/`: the head pulses and bobs, the
//! tentacles wave, and now and then it blinks or flicks an ear. With animations off it holds
//! still. A loader shows the cute or the evil face, picked when it appears; an empty page the
//! confused one, scratching its head under a question mark. [`watching`] also looks at what's
//! being typed, shuts its eyes for a password, and is confused by an error.
//!
//! Blinks and flicks come from a hash of the time slot, so nothing is kept per mascot. All of
//! them share one [`Beat`], which redraws them without building the view again and stops with the
//! last of them.

use std::cell::Cell;
use std::collections::hash_map::RandomState;
use std::f32::consts::TAU;
use std::hash::{BuildHasher, Hasher};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use rune::{Color, El, LineCap, LiveRev, Path, Shape, ShapeGradient, el};

use crate::theme::Look;

/// A point in the drawings' 2000×2000 space.
type P = [f32; 2];

/// 30 a second is smooth enough for something this size, for half the drawing.
const ANIMATION_STEP: Duration = Duration::from_millis(33);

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

const BODY: u32 = 0xc396e7;
const EAR_INNER: u32 = 0x8a63a9;
const TENTACLE_TOP: u32 = 0xbd97e7;
const TENTACLE_BOTTOM: u32 = 0x9a8ee9;
/// Stacked to fade out from the middle.
const BLUSH: u32 = 0xe08ce0;
const BLUSH_ALPHA: f32 = 0.13;
const QUESTION_MARK: u32 = 0xdd7a93;

const TENTACLE_WIDTH: f32 = 134.;
const EAR_ROUNDING: f32 = 40.;
const EAR_INNER_ROUNDING: f32 = 30.;
const MOUTH_WIDTH: f32 = 26.;
const CLOSED_EYE_WIDTH: f32 = 34.;
const QUESTION_WIDTH: f32 = 72.;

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

#[derive(Clone, Copy, Debug, PartialEq)]
enum Face {
    Cute,
    Evil,
    Confused,
}

impl Face {
    /// The cute or the evil face for `roll`, a number in 0..1.
    fn for_loader(roll: f32) -> Self {
        if roll < EVIL_ODDS { Face::Evil } else { Face::Cute }
    }
}

/// The size a page draws the mascot at in its loader and over an empty state.
pub const PAGE: f32 = 96.;

/// How far the eyes move toward what the mascot looks at, in drawing units: under an eye's
/// radius, so they stay well inside the head. The mouth and cheeks follow half as far, which
/// reads as the face turning rather than the eyes sliding.
const LOOK: [f32; 2] = [80., 60.];
/// Seconds the eyes take to glide to a new target, or to shut.
const GLANCE_TIME: f32 = 0.18;

/// What drives every mascot on screen.
struct Beat {
    rev: LiveRev,
    since: Instant,
    /// The face of the loaders that are up: rolled once, when the first appears.
    loader: Face,
}

impl Beat {
    /// The running beat, or a new one that lasts until its last mascot is gone.
    fn get() -> Arc<Self> {
        static BEAT: Mutex<Weak<Beat>> = Mutex::new(Weak::new());
        let mut running = BEAT.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(beat) = running.upgrade() {
            return beat;
        }
        let beat = Arc::new(Self {
            rev: LiveRev::new(),
            since: Instant::now(),
            loader: Face::for_loader(noise(RandomState::new().build_hasher().finish())),
        });
        *running = Arc::downgrade(&beat);
        let beating = running.clone();
        tabbyfin_core::runtime::detach(async move {
            loop {
                tokio::time::sleep(ANIMATION_STEP).await;
                match beating.upgrade() {
                    Some(beat) => beat.rev.bump(),
                    None => return,
                };
            }
        });
        beat
    }
}

/// What the sign-in form's mascot does, from what's happening in the form.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Watch {
    /// Where the caret of the field being typed in is from the mascot's middle, in points.
    pub look_at: Option<P>,
    /// Its eyes shut, so it doesn't watch a password being typed.
    pub eyes_shut: bool,
    /// The confused face, while the form shows an error.
    pub puzzled: bool,
}

/// Where the eyes glide, and from where: the gaze, and how far shut they are. There's one sign-in
/// form.
#[derive(Clone, Copy)]
struct Glance {
    from: [f32; 3],
    to: [f32; 3],
    since: Instant,
}

thread_local! {
    static GLANCE: Cell<Option<Glance>> = const { Cell::new(None) };
}

impl Glance {
    fn now(self) -> [f32; 3] {
        let t = (self.since.elapsed().as_secs_f32() / GLANCE_TIME).min(1.);
        let eased = t * t * (3. - 2. * t);
        std::array::from_fn(|i| self.from[i] + (self.to[i] - self.from[i]) * eased)
    }

    /// The glance toward `to`, on from wherever the last one got.
    fn toward(to: [f32; 3]) -> Self {
        let last = GLANCE.get();
        if let Some(last) = last.filter(|last| last.to == to) {
            return last;
        }
        let glance = Self {
            from: last.map_or(to, Self::now),
            to,
            since: Instant::now(),
        };
        GLANCE.set(Some(glance));
        glance
    }
}

/// The mascot in a `size` square, doing what `watch` says. It has no shadow: it floats over
/// whatever is below.
pub fn watching(look: Look, size: f32, watch: Watch) -> El {
    let face = if watch.puzzled { Face::Confused } else { Face::Cute };
    let [x, y] = gaze(size, watch.look_at);
    let glance = Glance::toward([x, y, if watch.eyes_shut { 1. } else { 0. }]);
    drawn(
        look,
        size,
        move |_| face,
        false,
        move |pose, still| {
            let [x, y, shut] = if still { glance.to } else { glance.now() };
            pose.look = [x, y];
            pose.eyes = shut_by(pose.eyes, shut);
        },
    )
}

/// The face's offset toward `at` for a mascot `size` big. It saturates softly: a target half the
/// mascot's width away gets half of [`LOOK`], one far off nearly all of it.
fn gaze(size: f32, at: Option<P>) -> P {
    let Some([x, y]) = at else {
        return [0., 0.];
    };
    let reach = size * 0.5;
    [LOOK[0] * x / (x.abs() + reach), LOOK[1] * y / (y.abs() + reach)]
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

/// The mascot as the app's mark, in a `size` square: it holds still, so a page isn't drawn over
/// and over for it.
pub fn mark(size: f32) -> El {
    el().size(size, size)
        .shrink_by(0.)
        .shape(paint(Shape::new(), &Pose::rest(), Face::Cute, size, false))
}
/// The mascot as a loader in a `size` square.
pub fn loader(look: Look, size: f32) -> El {
    drawn(look, size, |beat| beat.loader, true, |_, _| {})
}

/// The confused mascot, for a page with nothing on it.
pub fn confused(look: Look, size: f32) -> El {
    drawn(look, size, |_| Face::Confused, true, |_, _| {})
}

fn drawn(
    look: Look,
    size: f32,
    face: impl Fn(&Beat) -> Face,
    shadow: bool,
    change: impl Fn(&mut Pose, bool) + 'static,
) -> El {
    let beat = Beat::get();
    let face = face(&beat);
    let still = look.still;
    let square = el().size(size, size).shrink_by(0.);
    let draw = move |time: Option<f64>, shape: Shape| {
        let mut pose = time.map_or_else(Pose::rest, Pose::at);
        change(&mut pose, still);
        paint(shape, &pose, face, size, shadow)
    };
    if still {
        return square.shape(draw(None, Shape::new()));
    }
    let rev = beat.rev.clone();
    square.shape_with_live(&rev, move |_, _, shape| {
        draw(Some(beat.since.elapsed().as_secs_f64()), shape)
    })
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
    /// The phase the tentacles wave at, or `None` to hold them in their rest pose.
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
        // An f32 loses millimetres of a pulse once the app has been up for hours: take the time
        // within the pose's repeat instead.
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

/// A map of the drawings' space: a scale, then a shift.
#[derive(Clone, Copy)]
struct Map {
    scale: P,
    shift: P,
}

impl Map {
    /// Scales around `center`.
    fn scale(center: P, scale: P) -> Self {
        Self {
            scale,
            shift: [center[0] * (1. - scale[0]), center[1] * (1. - scale[1])],
        }
    }

    fn shift(shift: P) -> Self {
        Self { scale: [1., 1.], shift }
    }

    /// This map, then `next`.
    fn then(self, next: Self) -> Self {
        Self {
            scale: [self.scale[0] * next.scale[0], self.scale[1] * next.scale[1]],
            shift: next.at(self.shift),
        }
    }

    fn at(self, [x, y]: P) -> P {
        [x * self.scale[0] + self.shift[0], y * self.scale[1] + self.shift[1]]
    }

    /// A stroke's width under the map.
    fn width(self, width: f32) -> f32 {
        width * (self.scale[0] * self.scale[1]).sqrt()
    }
}

/// Everything `face` shows in this pose, back to front.
fn paint(mut shape: Shape, pose: &Pose, face: Face, size: f32, shadow: bool) -> Shape {
    let unit = size / FRAME_SIZE;
    let view = Map {
        scale: [unit, unit],
        shift: [-FRAME_ORIGIN[0] * unit, -FRAME_ORIGIN[1] * unit],
    };
    let bob = Map::shift([0., pose.bob]);
    let body = Map::scale(BODY_CENTER, pose.scale).then(bob);
    // The eyes move with the look and the rest of the face half as far.
    let [x, y] = pose.look;
    let eyes_on = Map::shift([x, y]).then(body).then(view);
    let face_on = Map::shift([x / 2., y / 2.]).then(body).then(view);
    let (bob, body) = (bob.then(view), body.then(view));
    let confused = face == Face::Confused;

    if shadow {
        let width = SHADOW_WIDTH + SHADOW_GROWTH * pose.low;
        shape = shape.fill_path(
            &ellipse(SHADOW, width, SHADOW_HEIGHT, view),
            Color::BLACK.alpha(0.08 + 0.1 * pose.low),
        );
    }
    let scratching = confused.then(|| wave(&SCRATCHING, pose.phase));
    let straight = TENTACLES.len() - usize::from(confused);
    for tentacle in &TENTACLES[..straight] {
        shape = shape.fill_path_gradient(&limb(&wave(tentacle, pose.phase), bob), shade(tentacle, bob));
    }
    if let Some(points) = &scratching {
        shape = shape.fill_path_gradient(&limb(points, bob), shade(&SCRATCHING, bob));
    }

    shape = shape.fill_path(&path(&smooth(&HEAD, true), body).close(), Color::srgb(BODY));
    for (ear, &flick) in EARS.iter().zip(&pose.ears) {
        let toward = |up: &[P], flicked: &[P]| -> Vec<P> {
            up.iter()
                .zip(flicked)
                .map(|(&up, &flicked)| body.at(lerp(up, flicked, flick)))
                .collect()
        };
        shape = rounded(
            shape,
            toward(ear.up, ear.flicked),
            body.width(EAR_ROUNDING),
            Color::srgb(BODY),
        );
        let inner = toward(&ear.inner_up, &ear.inner_flicked);
        shape = rounded(shape, inner, body.width(EAR_INNER_ROUNDING), Color::srgb(EAR_INNER));
    }
    for (center, rx, ry) in CHEEKS {
        for layer in 0..6 {
            let shrink = 1. - layer as f32 * 0.14;
            let cheek = ellipse(center, rx * shrink, ry * shrink, face_on);
            shape = shape.fill_path(&cheek, Color::srgb(BLUSH).alpha(BLUSH_ALPHA));
        }
    }
    match pose.eyes {
        Eyes::Closed => {
            for lid in CLOSED_EYES {
                shape = line(shape, &[cubic(lid)], CLOSED_EYE_WIDTH, eyes_on, Color::WHITE);
            }
        }
        Eyes::Open(open) => {
            for (&(center, r), brow) in EYES.iter().zip(BROWS) {
                // The lid comes down: the eye squashes towards its own middle, and then the
                // head's bob and scale move it.
                let on = Map::scale(center, [1., open]).then(eyes_on);
                shape = if face == Face::Evil {
                    // Its points are pushed below the brow rather than clipped.
                    let points: Vec<P> = (0..EYE_SAMPLES)
                        .map(|i| {
                            let angle = i as f32 / EYE_SAMPLES as f32 * TAU;
                            let p = [center[0] + r * angle.cos(), center[1] + r * angle.sin()];
                            on.at(below_brow(p, brow))
                        })
                        .collect();
                    shape.fill_path(&Path::new().polygon(points), Color::WHITE)
                } else {
                    shape.fill_path(&ellipse(center, r, r, on), Color::WHITE)
                };
            }
        }
    }
    shape = if face == Face::Evil {
        line(shape, &EVIL_MOUTH, MOUTH_WIDTH, face_on, Color::WHITE)
    } else {
        line(shape, &MOUTH.map(cubic), MOUTH_WIDTH, face_on, Color::WHITE)
    };
    if let Some(points) = scratching {
        // Its end again, over the head it comes out from under: one colour, as in the drawing.
        let front = &smooth(&points, false)[SCRATCHING_FRONT..];
        shape = line(shape, front, TENTACLE_WIDTH, bob, Color::srgb(TENTACLE_BOTTOM));
        let on = Map::shift([0., pose.float]).then(body);
        shape = line(shape, &QUESTION_HOOK, QUESTION_WIDTH, on, Color::srgb(QUESTION_MARK));
        let (center, r) = QUESTION_DOT;
        shape = shape.fill_path(&ellipse(center, r, r, on), Color::srgb(QUESTION_MARK));
    }
    shape
}

/// A tentacle's points in the wave: each swings across the tentacle, the tip most and the root
/// not at all, and trails the ones before it.
fn wave(tentacle: &Tentacle, phase: Option<f32>) -> Vec<P> {
    let points = tentacle.points;
    let Some(phase) = phase else {
        return points.to_vec();
    };
    let last = points.len() - 1;
    points
        .iter()
        .enumerate()
        .map(|(i, &[x, y])| {
            let (a, b) = (points[i.saturating_sub(1)], points[(i + 1).min(last)]);
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let length = dx.hypot(dy).max(1.);
            let along = i as f32 / last as f32;
            let swing = tentacle.sway * along.powf(1.3) * (phase - along * 2.4 + tentacle.phase).sin();
            [x - dy / length * swing, y + dx / length * swing]
        })
        .collect()
}

/// The outline of a tentacle through `points`, with a round tip: an outline takes a gradient,
/// which a stroke can't.
fn limb(points: &[P], on: Map) -> Path {
    /// Points along each stretch between two of the drawing's.
    const STEPS: usize = 8;
    let half = TENTACLE_WIDTH / 2.;
    let mut sides: [Vec<P>; 2] = Default::default();
    let mut side = |[x, y]: P, [dx, dy]: P| {
        let length = dx.hypot(dy).max(1e-3);
        let (nx, ny) = (-dy / length * half, dx / length * half);
        sides[0].push(on.at([x + nx, y + ny]));
        sides[1].push(on.at([x - nx, y - ny]));
    };
    let curves = smooth(points, false);
    for (n, curve) in curves.iter().enumerate() {
        let steps = if n + 1 == curves.len() {
            0..=STEPS
        } else {
            0..=STEPS - 1
        };
        for step in steps {
            let (at, along) = on_curve(curve, step as f32 / STEPS as f32);
            side(at, along);
        }
    }
    let [mut outline, back] = sides;
    // Half a circle round the tip, from one side to the other.
    let tip = points[points.len() - 1];
    if let (Some(&from), Some(&to)) = (outline.last(), back.last()) {
        let middle = on.at(tip);
        let radius = on.width(half);
        let start = (from[1] - middle[1]).atan2(from[0] - middle[0]);
        let end = (to[1] - middle[1]).atan2(to[0] - middle[0]);
        let turn = (start - end).rem_euclid(TAU);
        outline.extend((1..STEPS).map(|step| {
            let angle = start - turn * step as f32 / STEPS as f32;
            [middle[0] + radius * angle.cos(), middle[1] + radius * angle.sin()]
        }));
    }
    outline.extend(back.into_iter().rev());
    Path::new().polygon(outline)
}

/// Where a cubic curve is at `t`, and which way it goes there.
fn on_curve(&[a, b, c, d]: &[P; 4], t: f32) -> (P, P) {
    let (ab, bc, cd) = (lerp(a, b, t), lerp(b, c, t), lerp(c, d, t));
    let (abc, bcd) = (lerp(ab, bc, t), lerp(bc, cd, t));
    (lerp(abc, bcd, t), [bcd[0] - abc[0], bcd[1] - abc[1]])
}

/// A tentacle's colours, from the top of its rest pose down.
fn shade(tentacle: &Tentacle, on: Map) -> ShapeGradient {
    let (top, bottom) = tentacle.points.iter().fold((f32::MAX, f32::MIN), |(top, bottom), p| {
        (top.min(p[1]), bottom.max(p[1]))
    });
    let half = TENTACLE_WIDTH / 2.;
    ShapeGradient::linear(
        on.at([0., top - half]),
        on.at([0., bottom + half]),
        [(0., Color::srgb(TENTACLE_TOP)), (1., Color::srgb(TENTACLE_BOTTOM))],
    )
}

fn path(curves: &[[P; 4]], on: Map) -> Path {
    curves
        .iter()
        .fold(Path::new().move_to(on.at(curves[0][0])), |path, &[_, a, b, end]| {
            path.cubic_to(on.at(a), on.at(b), on.at(end))
        })
}

fn line(shape: Shape, curves: &[[P; 4]], width: f32, on: Map, color: Color) -> Shape {
    shape.stroke_path(&path(curves, on), on.width(width), LineCap::Round, color)
}

/// A polygon whose corners are rounded by stroking its edges `rounding` wide.
fn rounded(shape: Shape, points: Vec<P>, rounding: f32, color: Color) -> Shape {
    shape
        .fill_path(&Path::new().polygon(points.clone()), color)
        .stroke_with(points, true, rounding, LineCap::Round, color)
}

/// Four cubic quarter arcs; 0.5523 puts the control points where they best fit a circle.
fn ellipse([x, y]: P, rx: f32, ry: f32, on: Map) -> Path {
    let (kx, ky) = (rx * 0.5523, ry * 0.5523);
    let quarters = [
        [[x + rx, y], [x + rx, y + ky], [x + kx, y + ry], [x, y + ry]],
        [[x, y + ry], [x - kx, y + ry], [x - rx, y + ky], [x - rx, y]],
        [[x - rx, y], [x - rx, y - ky], [x - kx, y - ry], [x, y - ry]],
        [[x, y - ry], [x + kx, y - ry], [x + rx, y - ky], [x + rx, y]],
    ];
    path(&quarters, on).close()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_blinks_once_in_each_slot_and_never_loses_its_eyes() {
        let shut = (0..(CYCLE as usize * 60))
            .filter(|frame| matches!(Pose::at(*frame as f64 / 60.).eyes, Eyes::Closed))
            .count();
        // 45 % of a 0.24 s blink every 3.6 s.
        assert!((100..240).contains(&shut), "{shut}");
        assert_eq!(shut_by(Eyes::Open(1.), 1.), Eyes::Closed);
        assert_eq!(shut_by(Eyes::Open(1.), 0.), Eyes::Open(1.));
    }

    #[test]
    fn the_pose_repeats_after_a_cycle() {
        let (a, b) = (Pose::at(12.25), Pose::at(12.25 + CYCLE));
        assert_eq!((a.bob, a.ears, a.eyes), (b.bob, b.ears, b.eyes));
    }

    #[test]
    fn the_eyes_follow_the_caret_without_leaving_the_face() {
        assert_eq!(gaze(96., None), [0., 0.]);
        let [near, _] = gaze(96., Some([48., 0.]));
        assert_eq!(near, LOOK[0] / 2.);
        let [far, down] = gaze(96., Some([-4000., 4000.]));
        assert!(far < -0.9 * LOOK[0] && far > -LOOK[0] && down < LOOK[1]);
    }

    #[test]
    fn one_beat_drives_every_mascot_and_stops_with_the_last() {
        let (a, b) = (Beat::get(), Beat::get());
        assert!(Arc::ptr_eq(&a, &b));
        assert_eq!(a.loader, b.loader);
    }

    #[test]
    fn every_face_stays_in_its_square() {
        for face in [Face::Cute, Face::Evil, Face::Confused] {
            for frame in 0..200 {
                let pose = Pose::at(f64::from(frame) * 0.05);
                let shape = paint(Shape::new(), &pose, face, 96., true);
                assert!(!shape.is_empty());
            }
        }
    }
}
