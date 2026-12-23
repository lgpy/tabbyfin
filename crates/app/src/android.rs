//! What winit 0.30 drops on Android, passed on to egui: the window insets (status bar, gesture
//! bar, cutouts and the soft keyboard), as egui's safe area, and the soft keyboard's text, as
//! IME events and its action key as Enter, and the system's Back, as Escape. `MainActivity.java`
//! reports them; [`raw_input`] applies them each frame. Also whether the network is metered,
//! for the downloads, and their notification ([`downloads_notice`]); the Wi-Fi multicast lock
//! discovery needs ([`multicast_lock`]); and the volume keys while casting, which go to the TV
//! ([`take_volume_steps`]). And picture-in-picture (`crate::pip`): what the player offers the
//! system, whether the app is in a picture, and what its buttons asked for.
//!
//! The state is process-wide because Java calls in through plain functions with no handle to the
//! app. It's set once, by `android_main`, before eframe starts.

use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Mutex, OnceLock};

use winit::platform::android::activity::AndroidApp;
use winit::platform::android::activity::input::{ImeOptions, InputType, TextInputAction, TextInputState, TextSpan};
use winit::platform::android::activity::ndk::configuration::UiModeNight;

use crate::keyboard;

static APP: OnceLock<AndroidApp> = OnceLock::new();
/// Repainted when Java reports a change, since winit wakes nothing for it.
static CONTEXT: OnceLock<egui::Context> = OnceLock::new();
/// Left, top, right and bottom system bar insets, then the keyboard's height, in pixels.
static INSETS: [AtomicI32; 5] = [const { AtomicI32::new(0) }; 5];
/// Set when the keyboard's text changed, so it's read only then: android-activity 0.6.1 builds a
/// slice from a null pointer when it's read before the keyboard has had any text.
static TEXT_CHANGED: AtomicBool = AtomicBool::new(false);
/// Set when the keyboard's action key was pressed, which the app takes as Enter.
static ENTER: AtomicBool = AtomicBool::new(false);
/// Whether Back has somewhere to go in the app, as of the last frame; Java asks before passing
/// it on.
static GOES_BACK: AtomicBool = AtomicBool::new(false);
/// Set when Back was passed on, which the app takes as Escape.
static BACK: AtomicBool = AtomicBool::new(false);
/// Whether the app was casting as of the last frame: Java asks before giving it the volume keys,
/// which are the TV's while casting and Android's own otherwise.
static CASTING: AtomicBool = AtomicBool::new(false);
/// The volume steps the hardware keys asked for since the last frame, +1 for each press of up
/// and -1 for each of down, taken by the frame that moves the TV's volume.
static VOLUME_STEPS: AtomicI32 = AtomicI32::new(0);
/// The phone's media stream volume in percent (0–100), as MainActivity's AudioManager reports
/// it, and whether it changed since the last frame took it.
static SYSTEM_VOLUME: AtomicI32 = AtomicI32::new(100);
static SYSTEM_VOLUME_CHANGED: AtomicBool = AtomicBool::new(false);
/// The keyboard's height as of the last frame, in pixels, and whether it grew since: a focused
/// field the keyboard now covers scrolls itself into view (`keyboard::reveal`).
static KEYBOARD_HEIGHT: AtomicI32 = AtomicI32::new(0);
static KEYBOARD_GREW: AtomicBool = AtomicBool::new(false);
/// The focused field's kind and whether it's a password, as the keyboard was last told: it's told
/// again only when that pair changes, since Java restarts the input each time.
static EDITOR_INFO: Mutex<(keyboard::Kind, bool)> = Mutex::new((keyboard::Kind::Text, false));
/// Whether the status bar's icons were last set for a light theme, so the bars are told only when
/// the theme changes.
static LIGHT_BARS: Mutex<Option<bool>> = Mutex::new(None);
/// Whether the activity is in picture-in-picture, from `onPictureInPictureModeChanged`.
static IN_PIP: AtomicBool = AtomicBool::new(false);
/// What the system was last offered for picture-in-picture (`pip_params`), so Java hears only
/// of changes: the video's aspect in thousandths and whether it plays, or nothing.
static PIP_OFFER: Mutex<Option<(i32, bool)>> = Mutex::new(None);
/// The offered session's controls, for the picture's buttons and for closing it: they run on
/// Java's thread and need no frame, since the app may draw none while it's out of sight.
struct PipControls {
    commands: crate::playback::PlayerCommands,
    seek_step: f64,
}
static PIP_COMMANDS: Mutex<Option<PipControls>> = Mutex::new(None);
static KEYBOARD: Mutex<Keyboard> = Mutex::new(Keyboard {
    finished: String::new(),
    word: String::new(),
    focus: None,
});

/// The keyboard's text as the field has been told it. GameActivity keeps the keyboard's own copy
/// of what was typed into the focused field, and the field holds the real text: each change to
/// the keyboard's copy is passed on as the difference from what it was. It's never written back
/// while typing, since the keyboard may have moved on by then and that would lose what it typed;
/// it's emptied when another field takes the focus.
struct Keyboard {
    /// What the keyboard has finished: its text outside the composing region.
    finished: String,
    /// The word it's composing, which the field shows as IME pre-edit text.
    word: String,
    /// The field the text is going to.
    focus: Option<egui::Id>,
}

pub fn init(app: AndroidApp) {
    let _ = APP.set(app);
    tabbyfin_engine::platform::install(Phone);
}

pub fn set_context(ctx: egui::Context) {
    let _ = CONTEXT.set(ctx);
}

/// Adds the frame's safe area and keyboard text to egui's input.
pub fn raw_input(ctx: &egui::Context, raw_input: &mut egui::RawInput) {
    let keyboard = INSETS[4].load(Ordering::Relaxed);
    if keyboard > KEYBOARD_HEIGHT.swap(keyboard, Ordering::Relaxed) {
        KEYBOARD_GREW.store(true, Ordering::Relaxed);
    }
    let px = |i: usize| INSETS[i].load(Ordering::Relaxed) as f32 / ctx.pixels_per_point();
    raw_input.safe_area_insets = Some(egui::SafeAreaInsets(egui::epaint::MarginF32 {
        left: px(0),
        top: px(1),
        right: px(2),
        // The keyboard's inset includes the gesture bar beneath it.
        bottom: px(3).max(px(4)),
    }));
    if let Some(app) = APP.get() {
        // winit reports no system theme on Android; the activity's night mode is it.
        raw_input.system_theme = match app.config().ui_mode_night() {
            UiModeNight::Yes => Some(egui::Theme::Dark),
            UiModeNight::No => Some(egui::Theme::Light),
            _ => None,
        };
        keyboard_text(ctx, app, &mut raw_input.events);
        for (flag, key) in [(&ENTER, egui::Key::Enter), (&BACK, egui::Key::Escape)] {
            if flag.swap(false, Ordering::Relaxed) {
                for pressed in [true, false] {
                    raw_input.events.push(egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
            }
        }
    }
}

/// Turns what the soft keyboard typed into egui events: Backspace for what it deleted, an IME
/// commit for what it finished, and pre-edit text for the word it's composing. Deleting past
/// what the keyboard holds (text that was in the field before) arrives as Backspace key presses,
/// which winit does pass on.
fn keyboard_text(ctx: &egui::Context, app: &AndroidApp, events: &mut Vec<egui::Event>) {
    let mut keyboard = KEYBOARD.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let focus = ctx.memory(|memory| memory.focused());
    if focus != keyboard.focus {
        keyboard.focus = focus;
        keyboard.finished.clear();
        keyboard.word.clear();
        app.set_text_input_state(TextInputState {
            text: String::new(),
            selection: TextSpan { start: 0, end: 0 },
            compose_region: None,
        });
        return;
    }
    if !TEXT_CHANGED.swap(false, Ordering::Relaxed) {
        return;
    }
    let state = app.text_input_state();
    tracing::debug!(?state, "keyboard text");
    let composing = state
        .compose_region
        .filter(|region| region.start < region.end)
        .map(|region| byte_range(&state.text, region));
    let (finished, word) = match composing {
        Some(range) => (
            format!("{}{}", &state.text[..range.start], &state.text[range.end..]),
            state.text[range].to_owned(),
        ),
        None => (state.text.clone(), String::new()),
    };
    if finished == keyboard.finished && word == keyboard.word {
        return;
    }

    // The pre-edit text goes first, so the deletes and the commit land where it was.
    if !keyboard.word.is_empty() {
        events.push(egui::Event::Ime(egui::ImeEvent::Preedit {
            text: String::new(),
            active_range_chars: None,
        }));
    }
    let kept = keyboard
        .finished
        .chars()
        .zip(finished.chars())
        .take_while(|(old, new)| old == new)
        .count();
    for _ in kept..keyboard.finished.chars().count() {
        events.push(egui::Event::Key {
            key: egui::Key::Backspace,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
    }
    let typed: String = finished.chars().skip(kept).collect();
    if !typed.is_empty() {
        events.push(egui::Event::Ime(egui::ImeEvent::Commit(typed)));
    }
    if !word.is_empty() {
        let chars = word.chars().count();
        events.push(egui::Event::Ime(egui::ImeEvent::Preedit {
            text: word.clone(),
            active_range_chars: Some(chars..chars),
        }));
    }
    keyboard.finished = finished;
    keyboard.word = word;
}

/// Whether the keyboard's inset grew this frame, which `keyboard::reveal` scrolls a covered field
/// back into view for.
pub fn keyboard_grew() -> bool {
    KEYBOARD_GREW.load(Ordering::Relaxed)
}

/// Takes what a frame decided: whether Back has somewhere to go (`goes_back`), whether the app
/// is casting (the volume keys are the TV's then), the keyboard's kind for the focused field,
/// and the status bar icons' colour for the theme.
pub fn after_frame(ctx: &egui::Context, goes_back: bool, casting: bool) {
    GOES_BACK.store(goes_back, Ordering::Relaxed);
    CASTING.store(casting, Ordering::Relaxed);
    keyboard_kind(ctx);
    bar_icons(ctx.theme() == egui::Theme::Light);
    // The fields have scrolled themselves by now: the keyboard's growth is news for one frame.
    KEYBOARD_GREW.store(false, Ordering::Relaxed);
}

/// Sets the soft keyboard's kind for the focused field, when it changed: a server address gets the
/// URL layout, a name no suggestions, a search box a Search action key (which still arrives as
/// Enter), and a password field a password keyboard, which suggests and learns nothing.
fn keyboard_kind(ctx: &egui::Context) {
    let Some(ime) = ctx.output(|output| output.ime) else {
        return;
    };
    let editor = (keyboard::focused(ctx), ime.purpose == egui::IMEPurpose::Password);
    let mut last = EDITOR_INFO.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if *last == editor {
        return;
    }
    *last = editor;
    drop(last);
    let (kind, password) = editor;
    let (input_type, action, mut options) = if password {
        (
            InputType::TYPE_CLASS_TEXT | InputType::TYPE_TEXT_VARIATION_PASSWORD,
            TextInputAction::Done,
            ImeOptions::IME_FLAG_NO_PERSONALIZED_LEARNING,
        )
    } else {
        match kind {
            keyboard::Kind::Url => (
                InputType::TYPE_CLASS_TEXT | InputType::TYPE_TEXT_VARIATION_URI,
                TextInputAction::Done,
                ImeOptions::IME_FLAG_NO_PERSONALIZED_LEARNING,
            ),
            keyboard::Kind::Name => (
                InputType::TYPE_CLASS_TEXT | InputType::TYPE_TEXT_FLAG_NO_SUGGESTIONS,
                TextInputAction::Done,
                ImeOptions::IME_FLAG_NO_PERSONALIZED_LEARNING,
            ),
            keyboard::Kind::Search => (
                InputType::TYPE_CLASS_TEXT,
                TextInputAction::Search,
                ImeOptions::IME_NULL,
            ),
            keyboard::Kind::Text => (InputType::TYPE_CLASS_TEXT, TextInputAction::Done, ImeOptions::IME_NULL),
        }
    };
    if let Some(app) = APP.get() {
        // The action has to be in the options as well as passed as the action id: a keyboard
        // labels its action key from the options' action bits, and GameActivity hands the two
        // on separately.
        options.set_action(action);
        app.set_ime_editor_info(input_type, action, options);
    }
}

/// The status and navigation bar icons, dark over the light theme and light over the dark one, so
/// they're readable on either backdrop. Only when the theme changes: it's a call into Java, and the
/// icons keep their colour while the player hides the bars.
fn bar_icons(light: bool) {
    let mut last = LIGHT_BARS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if *last == Some(light) {
        return;
    }
    *last = Some(light);
    drop(last);
    player::android::light_system_bars(light);
}

/// Sets the environment variables listed in the system property `debug.tabbyfin.env`
/// (`NAME=value;NAME=value`), the stand-in for the desktop's environment, which an app on Android
/// doesn't get: `adb shell setprop debug.tabbyfin.env "WGPU_BACKEND=vulkan;RUST_LOG=debug"`, then
/// restart the app. On the emulator, also picks the GL backend unless told otherwise. Call it
/// before any other thread starts.
pub fn env_from_property() {
    let properties = android_system_properties::AndroidSystemProperties::new();
    if let Some(vars) = properties.get("debug.tabbyfin.env") {
        for (name, value) in vars.split(';').filter_map(|pair| pair.split_once('=')) {
            // SAFETY: `android_main` calls this before starting any thread.
            unsafe { std::env::set_var(name.trim(), value.trim()) };
        }
    }
    // The emulator's software Vulkan draws the first frames and then times out on every one
    // after; its GLES works.
    let emulator = properties
        .get("ro.hardware")
        .is_some_and(|hw| hw == "ranchu" || hw == "goldfish");
    if emulator && std::env::var_os("WGPU_BACKEND").is_none() {
        // SAFETY: as above.
        unsafe { std::env::set_var("WGPU_BACKEND", "gl") };
    }
}

/// The downloads' notification and the foreground service that comes with it
/// (`DownloadService.java`), which keeps the process going while the app is in the background:
/// shown or updated while `activity` is `Some`, gone with `None`. Called from the download
/// workers on tokio, under their queue's lock, so the calls arrive in order.
pub fn downloads_notice(activity: Option<&crate::downloads::Activity>) {
    /// Whether the service was last told to show, so `None` after `None` isn't another call.
    static SHOWN: AtomicBool = AtomicBool::new(false);
    let result = match activity {
        Some(activity) => {
            SHOWN.store(true, Ordering::Relaxed);
            // The bar in thousandths, -1 for one with no end yet.
            let progress = activity.progress.map_or(-1, |share| (share * 1000.).round() as i32);
            player::android::call_with_context(
                c"io.github.lgpy.tabbyfin.DownloadService",
                c"show",
                c"(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;I)V",
                &[activity.title.as_str(), activity.text.as_str()],
                &[progress],
            )
        }
        None if SHOWN.swap(false, Ordering::Relaxed) => player::android::call_with_context(
            c"io.github.lgpy.tabbyfin.DownloadService",
            c"hide",
            c"(Landroid/content/Context;)V",
            &[],
            &[],
        ),
        None => return,
    };
    if let Err(err) = result {
        tracing::warn!("couldn't update the downloads' notification: {err}");
    }
}

/// Holds or lets go of the Wi-Fi multicast lock that a browse for cast devices needs: without it
/// the system drops the multicast packets mDNS is made of, so no TV is ever found
/// (docs/chromecast.md, *Android*). Called from `cast.rs` as discovery starts and stops.
pub fn multicast_lock(held: bool) {
    let method = if held {
        c"acquireMulticastLock"
    } else {
        c"releaseMulticastLock"
    };
    let result = player::android::call_with_context(
        c"io.github.lgpy.tabbyfin.MainActivity",
        method,
        c"(Landroid/app/Activity;)V",
        &[],
        &[],
    );
    match result {
        // Logged because a TV that's never found is usually a lock that wasn't held.
        Ok(()) => tracing::info!(held, "cast: multicast lock"),
        Err(err) => tracing::warn!("couldn't set the multicast lock: {err}"),
    }
}

/// The volume steps the hardware keys asked for since the last frame, taken: +1 for each press
/// of volume up while casting, -1 for each of down. Java takes the keys before the app's next
/// frame, so they wait here; `App::logic` moves the TV's volume with them.
pub fn take_volume_steps() -> i32 {
    VOLUME_STEPS.swap(0, Ordering::Relaxed)
}

/// The phone's media stream volume in percent (0–100), for local playback's starting volume.
pub fn system_volume() -> f64 {
    f64::from(SYSTEM_VOLUME.load(Ordering::Relaxed).clamp(0, 100))
}

/// The media stream volume MainActivity reported changing, if it changed since the last frame.
pub fn take_system_volume() -> Option<f64> {
    SYSTEM_VOLUME_CHANGED
        .swap(false, Ordering::Relaxed)
        .then(|| f64::from(SYSTEM_VOLUME.load(Ordering::Relaxed).clamp(0, 100)))
}

/// Sets the phone's media stream volume, in percent (0–100), through AudioManager on the UI
/// thread. The change comes back through `nativeSystemVolume` with the stream's own step.
pub fn set_system_volume(percent: f64) {
    let result = player::android::call_with_context(
        c"io.github.lgpy.tabbyfin.MainActivity",
        c"setSystemVolume",
        c"(Landroid/app/Activity;I)V",
        &[],
        &[percent.round().clamp(0., 100.) as i32],
    );
    if let Err(err) = result {
        tracing::warn!("couldn't set the system volume: {err}");
    }
}

/// Whether the app is in picture-in-picture.
pub fn in_pip() -> bool {
    IN_PIP.load(Ordering::Relaxed)
}

/// Offers the system a picture of the playing video: its aspect (width over height) and whether
/// it plays, which lets the app go into one by itself when the user leaves it while it plays;
/// `None` takes the offer back. Only a change is passed on to Java.
pub fn pip_params(video: Option<crate::pip::Offer>) {
    let offer = video
        .as_ref()
        .map(|video| ((video.aspect * 1000.).round() as i32, video.playing));
    *PIP_COMMANDS.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = video.as_ref().map(|video| PipControls {
        commands: video.commands.clone(),
        seek_step: video.seek_step,
    });
    let mut last = PIP_OFFER.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if *last == offer {
        return;
    }
    *last = offer;
    drop(last);
    let (enabled, width, playing) = match offer {
        Some((width, playing)) => (1, width, i32::from(playing)),
        None => (0, 1000, 0),
    };
    let names = [
        crate::i18n::tr!("player-pip-back"),
        crate::i18n::tr!("player-pip-play"),
        crate::i18n::tr!("player-pip-pause"),
        crate::i18n::tr!("player-pip-forward"),
    ];
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let result = player::android::call_with_context(
        c"io.github.lgpy.tabbyfin.MainActivity",
        c"pipParams",
        c"(Landroid/app/Activity;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;IIII)V",
        &names,
        &[enabled, width, 1000, playing],
    );
    if let Err(err) = result {
        tracing::warn!("couldn't offer picture-in-picture: {err}");
    }
}

/// Puts the app in picture-in-picture now, as offered last.
pub fn enter_pip() {
    let result = player::android::call_with_context(
        c"io.github.lgpy.tabbyfin.MainActivity",
        c"enterPip",
        c"(Landroid/app/Activity;)V",
        &[],
        &[],
    );
    if let Err(err) = result {
        tracing::warn!("couldn't enter picture-in-picture: {err}");
    }
}

/// Closes the picture-in-picture window, if the app is in one: the player closed in it.
pub fn close_pip() {
    let result = player::android::call_with_context(
        c"io.github.lgpy.tabbyfin.MainActivity",
        c"closePip",
        c"(Landroid/app/Activity;)V",
        &[],
        &[],
    );
    if let Err(err) = result {
        tracing::warn!("couldn't close picture-in-picture: {err}");
    }
}

/// The phone's model ("Pixel 7"), which Jellyfin shows as the device's name.
pub fn device_name() -> Option<String> {
    android_system_properties::AndroidSystemProperties::new()
        .get("ro.product.model")
        .filter(|model| !model.is_empty())
}

/// The byte range of `span`, which counts UTF-16 units (Java's string indices), in `text`.
fn byte_range(text: &str, span: TextSpan) -> std::ops::Range<usize> {
    let mut units = 0;
    let mut start = text.len();
    let mut end = text.len();
    for (byte, ch) in text.char_indices() {
        if units == span.start {
            start = byte;
        }
        if units == span.end {
            end = byte;
            break;
        }
        units += ch.len_utf16();
    }
    start.min(end)..end
}

/// What the engine asks of a phone.
struct Phone;

impl tabbyfin_engine::platform::Platform for Phone {
    fn system_volume(&self) -> Option<f64> {
        Some(system_volume())
    }

    fn take_system_volume(&self) -> Option<f64> {
        take_system_volume()
    }

    fn set_system_volume(&self, percent: f64) {
        set_system_volume(percent);
    }

    fn downloads_notice(&self, activity: Option<&crate::downloads::Activity>) {
        downloads_notice(activity);
    }

    fn multicast_lock(&self, held: bool) {
        multicast_lock(held);
    }

    fn device_name(&self) -> Option<String> {
        device_name()
    }
}

fn repaint() {
    if let Some(ctx) = CONTEXT.get() {
        ctx.request_repaint();
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_io_github_lgpy_tabbyfin_MainActivity_nativeInsets(
    _env: *mut std::ffi::c_void,
    _class: *mut std::ffi::c_void,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    keyboard: i32,
) {
    tracing::debug!(left, top, right, bottom, keyboard, "insets");
    for (slot, value) in INSETS.iter().zip([left, top, right, bottom, keyboard]) {
        slot.store(value, Ordering::Relaxed);
    }
    repaint();
}

#[unsafe(no_mangle)]
extern "system" fn Java_io_github_lgpy_tabbyfin_MainActivity_nativeTextChanged(
    _env: *mut std::ffi::c_void,
    _class: *mut std::ffi::c_void,
) {
    TEXT_CHANGED.store(true, Ordering::Relaxed);
    repaint();
}

#[unsafe(no_mangle)]
extern "system" fn Java_io_github_lgpy_tabbyfin_MainActivity_nativeEditorAction(
    _env: *mut std::ffi::c_void,
    _class: *mut std::ffi::c_void,
) {
    ENTER.store(true, Ordering::Relaxed);
    repaint();
}

#[unsafe(no_mangle)]
extern "system" fn Java_io_github_lgpy_tabbyfin_MainActivity_nativeGoesBack(
    _env: *mut std::ffi::c_void,
    _class: *mut std::ffi::c_void,
) -> u8 {
    GOES_BACK.load(Ordering::Relaxed).into()
}

/// The phone's media stream volume changed (a hardware key, the system panel, or the app's own
/// volume control), in percent 0–100.
#[unsafe(no_mangle)]
extern "system" fn Java_io_github_lgpy_tabbyfin_MainActivity_nativeSystemVolume(
    _env: *mut std::ffi::c_void,
    _class: *mut std::ffi::c_void,
    percent: i32,
) {
    let percent = percent.clamp(0, 100);
    // The app's own write reports the stream twice (explicitly and through the settings
    // observer); the same level reported again is not a change.
    if SYSTEM_VOLUME.swap(percent, Ordering::Relaxed) == percent {
        return;
    }
    SYSTEM_VOLUME_CHANGED.store(true, Ordering::Relaxed);
    repaint();
}

/// A volume key pressed while casting: `direction` is 1 for up and -1 for down, and a held key's
/// repeats each come as a press. Answers whether the app took it, so Java knows whether to show
/// its own volume UI.
#[unsafe(no_mangle)]
extern "system" fn Java_io_github_lgpy_tabbyfin_MainActivity_nativeCastVolume(
    _env: *mut std::ffi::c_void,
    _class: *mut std::ffi::c_void,
    direction: i32,
) -> u8 {
    // Java hands every volume key here, whether or not it's casting; the answer decides.
    tracing::debug!(direction, casting = CASTING.load(Ordering::Relaxed), "cast: volume key");
    if !CASTING.load(Ordering::Relaxed) {
        return 0;
    }
    VOLUME_STEPS.fetch_add(direction.signum(), Ordering::Relaxed);
    repaint();
    1
}

/// Whether an unmetered network (Wi-Fi, Ethernet) is there, from the activity's network
/// callback: what *Download over Wi-Fi only* waits for.
#[unsafe(no_mangle)]
extern "system" fn Java_io_github_lgpy_tabbyfin_MainActivity_nativeUnmetered(
    _env: *mut std::ffi::c_void,
    _class: *mut std::ffi::c_void,
    unmetered: u8,
) {
    if crate::downloads::set_unmetered(unmetered != 0) {
        tracing::info!(unmetered = unmetered != 0, "network");
        repaint();
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_io_github_lgpy_tabbyfin_MainActivity_nativeBack(
    _env: *mut std::ffi::c_void,
    _class: *mut std::ffi::c_void,
) {
    BACK.store(true, Ordering::Relaxed);
    repaint();
}

/// The activity went into picture-in-picture or out of it; `dismissed` when the user closed the
/// picture rather than opening the app again.
#[unsafe(no_mangle)]
extern "system" fn Java_io_github_lgpy_tabbyfin_MainActivity_nativePip(
    _env: *mut std::ffi::c_void,
    _class: *mut std::ffi::c_void,
    in_pip: u8,
    dismissed: u8,
) {
    tracing::info!(in_pip = in_pip != 0, dismissed = dismissed != 0, "picture-in-picture");
    IN_PIP.store(in_pip != 0, Ordering::Relaxed);
    if dismissed != 0 {
        // Straight to the session: the app is out of sight and draws no frame to do it in. The
        // player hears it as a local pause, not a SyncPlay group's.
        let controls = PIP_COMMANDS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(controls) = controls.as_ref() {
            let _ = controls.commands.send(crate::playback::UiCommand::SetPause(true));
        }
    }
    repaint();
}

/// One of the picture's buttons: 0 is play/pause, 1 back and 2 forward.
#[unsafe(no_mangle)]
extern "system" fn Java_io_github_lgpy_tabbyfin_MainActivity_nativePipAction(
    _env: *mut std::ffi::c_void,
    _class: *mut std::ffi::c_void,
    action: i32,
) {
    let unlocked = PIP_COMMANDS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(controls) = unlocked.as_ref() else {
        return;
    };
    let command = match action {
        0 => crate::playback::UiCommand::TogglePause,
        1 => crate::playback::UiCommand::SeekBy(-controls.seek_step),
        2 => crate::playback::UiCommand::SeekBy(controls.seek_step),
        _ => return,
    };
    let _ = controls.commands.send(command);
    drop(unlocked);
    repaint();
}
