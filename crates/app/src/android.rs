//! Android process setup and the bits of the platform the app itself still owns under Rune's
//! host: where config and downloads live (`TABBYFIN_CONFIG_DIR` / `TABBYFIN_DOWNLOADS_DIR`,
//! handed over by `MainActivity` before the RuneView exists), the environment the system
//! property `debug.tabbyfin.env` stands in for, the phone's model as the device name, whether
//! the network is metered (for Wi-Fi-only downloads), the Wi-Fi multicast lock casting needs,
//! the downloads' foreground-service notification, and the hardware volume keys' steps while
//! casting.
//!
//! Everything winit/GameActivity used to drop — window insets and the soft keyboard (Rune's
//! `RuneInputConnection` and `Cx::safe_area()` / `keyboard_inset()`), the keyboard's text and
//! action key, and system Back as Escape — is Rune's now and deliberately not here. There is
//! no copy-diffing of IME text, no focus-change reset, and no `goes_back` question to Java:
//! Rune routes Back as Escape itself and moves the task to the back when the app doesn't
//! consume it (docs/android.md).
//!
//! Entry order (see `lib.rs`): `MainActivity.onCreate` loads `libtabbyfin.so`, our
//! `JNI_OnLoad` stores the JavaVM and registers the natives below, then calls
//! `nativeInitTabbyfin` with the app's directories *before* `super.onCreate` builds the
//! `RuneView` whose init runs the app entry — so [`init`] has set the environment by the time
//! `Config::load` reads it.

use std::ffi::{CStr, c_void};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Mutex, OnceLock};

use jni_sys::{JNI_ERR, JNI_OK, JNIEnv, jint, jobject, jstring};

/// The JavaVM, as an address, stored by `JNI_OnLoad` (`lib.rs`).
static VM: OnceLock<usize> = OnceLock::new();
/// Whether the app was casting as of the last poll: Java asks before giving the volume keys
/// to the TV, which are the phone's own otherwise.
static CASTING: AtomicBool = AtomicBool::new(false);
/// The volume steps the hardware keys asked for since the last poll, +1 for each press of up
/// and -1 for each of down.
static VOLUME_STEPS: AtomicI32 = AtomicI32::new(0);
/// Whether the system bar icons were last set for a light theme: told only on a change.
static LIGHT_BARS: Mutex<Option<bool>> = Mutex::new(None);

/// Stores the JavaVM `JNI_OnLoad` was handed. Called once, from `lib.rs`.
pub fn set_vm(vm: *mut c_void) {
    let _ = VM.set(vm as usize);
}

/// Hands the player crate the JavaVM and a global reference to the activity, and sets the
/// directories plus the property environment. Called by `MainActivity` (through
/// `nativeInitTabbyfin` below) before `super.onCreate` builds the RuneView, i.e. before any
/// thread of the app's own starts and before the entry loads the config.
///
/// # Safety
/// `activity` is a valid activity reference on this thread; a global reference to it is made
/// here and kept for the life of the process. `internal` is `filesDir`, `external` is
/// `getExternalFilesDir(null)` (empty when there is none), `cache` is `cacheDir`.
pub unsafe fn init(env: *mut JNIEnv, activity: jobject, internal: &str, external: &str, cache: &str) {
    let internal_path = std::path::Path::new(internal);
    // libass (mpv's subtitles) finds the system's fonts through fontconfig, which has no
    // configuration on Android: point it at one listing them, as Findroid does.
    let fonts = internal_path.join("fonts.conf");
    let cache_dir = std::path::Path::new(cache);
    if let Err(err) = std::fs::write(&fonts, fonts_conf(&cache_dir.join("fontconfig-cache"))) {
        eprintln!("couldn't write {}: {err}", fonts.display());
    }
    // SAFETY: no thread of the app's has started yet (Rune's logcat forwarder, installed by
    // its JNI_OnLoad just before, does not read the environment), and nothing reads these
    // variables until the entry runs.
    unsafe {
        std::env::set_var("TABBYFIN_CONFIG_DIR", internal_path);
        std::env::set_var("FONTCONFIG_FILE", &fonts);
        if !external.is_empty() {
            // Downloads go in the app's external files dir: shared storage, which has the room
            // for films, still the app's own and gone with it. Without the override the config
            // dir's downloads/ is used instead.
            std::env::set_var(
                "TABBYFIN_DOWNLOADS_DIR",
                std::path::Path::new(external).join("downloads"),
            );
        }
    }
    env_from_property();
    // SAFETY: `env` is this thread's, as the caller promises; `activity` likewise.
    unsafe {
        let global = ((**env).v1_1.NewGlobalRef)(env, activity);
        if let Some(&vm) = VM.get() {
            player::android::init(vm as *mut c_void, global as *mut c_void);
        }
    }
}

/// A fontconfig configuration for the system's fonts on Android, with its cache in `cache`.
fn fonts_conf(cache: &std::path::Path) -> String {
    format!(
        r#"<fontconfig>
    <dir>/system/fonts/</dir>
    <dir>/product/fonts/</dir>
    <cachedir>{}</cachedir>
    <alias><family>serif</family><prefer><family>Noto Serif</family></prefer></alias>
    <alias><family>sans-serif</family><prefer><family>Roboto</family><family>Noto Sans</family></prefer></alias>
    <alias><family>monospace</family><prefer><family>Droid Sans Mono</family></prefer></alias>
</fontconfig>
"#,
        cache.display()
    )
}

/// Sets the environment variables listed in the system property `debug.tabbyfin.env`
/// (`NAME=value;NAME=value`), the stand-in for the desktop's environment, which an app on
/// Android doesn't get: `adb shell setprop debug.tabbyfin.env "RUST_LOG=debug;WGPU_BACKEND=vulkan"`,
/// then restart the app.
pub fn env_from_property() {
    let properties = android_system_properties::AndroidSystemProperties::new();
    if let Some(vars) = properties.get("debug.tabbyfin.env") {
        for (name, value) in vars.split(';').filter_map(|pair| pair.split_once('=')) {
            // SAFETY: called from `init`, before any thread of the app's has started.
            unsafe { std::env::set_var(name.trim(), value.trim()) };
        }
    }
    // The emulator needs no backend override under Rune: it probes Vulkan then GL
    // itself. (A debug-profile build's wgpu debug flags crash the emulator's
    // SwiftShader Vulkan when naming objects; use a `--release` APK there, as CI's
    // are. Rune exposes no instance-flag override to clear them with.)
}

/// The phone's model ("Pixel 7"), which Jellyfin shows as the device's name.
pub fn device_name() -> Option<String> {
    android_system_properties::AndroidSystemProperties::new()
        .get("ro.product.model")
        .filter(|model| !model.is_empty())
}

/// The downloads' notification and the foreground service that comes with it
/// (`DownloadService`), which keeps the process going while the app is in the background:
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

/// Holds or lets go of the Wi-Fi multicast lock that a browse for cast devices needs: without
/// it the system drops the multicast packets mDNS is made of, so no TV is ever found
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

/// Says whether the app is casting, for the volume keys: Java asks before giving the volume
/// keys to the TV, which are the phone's own otherwise. Set from the app's poll.
#[allow(dead_code)]
pub fn set_casting(casting: bool) {
    CASTING.store(casting, Ordering::Relaxed);
}

/// The volume steps the hardware keys asked for since the last poll, taken: +1 for each press
/// of volume up while casting, -1 for each of down. Java takes the keys before the app's
/// next frame, so they wait here; the app's poll moves the TV's volume with them
/// (`Services::cast_volume_step`).
#[allow(dead_code)]
pub fn take_volume_steps() -> i32 {
    VOLUME_STEPS.swap(0, Ordering::Relaxed)
}

/// The status and navigation bar icons: dark over the app's light theme, light over the dark
/// one. Only told to Java when the theme changes; the icons keep their colour while the
/// player hides the bars. Set from the app's view/poll.
#[allow(dead_code)]
pub fn set_light_system_bars(light: bool) {
    let mut last = LIGHT_BARS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if *last == Some(light) {
        return;
    }
    *last = Some(light);
    drop(last);
    player::android::light_system_bars(light);
}

/// Registers this module's natives on `MainActivity`. Called from `JNI_OnLoad` (`lib.rs`),
/// on the main thread, where `FindClass` sees the app's classes.
///
/// # Safety
/// `env` is a valid `JNIEnv` for the calling thread.
pub unsafe fn register_natives(env: *mut JNIEnv) -> i32 {
    // SAFETY: `env` is valid per the caller; the class name is a NUL-terminated literal.
    unsafe {
        let f = &**env;
        let class = (f.v1_1.FindClass)(env, c"io/github/lgpy/tabbyfin/MainActivity".as_ptr());
        if class.is_null() {
            if (f.v1_2.ExceptionCheck)(env) {
                (f.v1_1.ExceptionDescribe)(env);
                (f.v1_1.ExceptionClear)(env);
            }
            return JNI_ERR;
        }
        let methods = [
            jni_sys::JNINativeMethod {
                name: c"nativeInitTabbyfin".as_ptr() as *mut _,
                signature: c"(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V".as_ptr() as *mut _,
                fnPtr: native_init_tabbyfin as *mut c_void,
            },
            jni_sys::JNINativeMethod {
                name: c"nativeUnmetered".as_ptr() as *mut _,
                signature: c"(Z)V".as_ptr() as *mut _,
                fnPtr: native_unmetered as *mut c_void,
            },
            jni_sys::JNINativeMethod {
                name: c"nativeCastVolume".as_ptr() as *mut _,
                signature: c"(I)Z".as_ptr() as *mut _,
                fnPtr: native_cast_volume as *mut c_void,
            },
        ];
        let rc = (f.v1_1.RegisterNatives)(env, class, methods.as_ptr(), methods.len() as jint);
        (f.v1_1.DeleteLocalRef)(env, class);
        if rc != JNI_OK && (f.v1_2.ExceptionCheck)(env) {
            (f.v1_1.ExceptionDescribe)(env);
            (f.v1_1.ExceptionClear)(env);
            return JNI_ERR;
        }
        rc
    }
}

/// A Java string's contents (modified UTF-8, as `GetStringUTFChars` gives it).
///
/// # Safety
/// `env` is this thread's and `s` a valid string or null.
unsafe fn string(env: *mut JNIEnv, s: jstring) -> String {
    if s.is_null() {
        return String::new();
    }
    // SAFETY: as above.
    unsafe {
        let f = &**env;
        let chars = (f.v1_1.GetStringUTFChars)(env, s, std::ptr::null_mut());
        if chars.is_null() {
            return String::new();
        }
        let text = CStr::from_ptr(chars).to_string_lossy().into_owned();
        (f.v1_1.ReleaseStringUTFChars)(env, s, chars);
        text
    }
}

/// `MainActivity`'s first call, before `super.onCreate`: the app's directories, from which
/// the environment and the player's context are set (see the module docs).
extern "system" fn native_init_tabbyfin(
    env: *mut JNIEnv,
    this: jobject,
    internal: jstring,
    external: jstring,
    cache: jstring,
) {
    let internal = unsafe { string(env, internal) };
    let external = unsafe { string(env, external) };
    let cache = unsafe { string(env, cache) };
    // SAFETY: `env` and `this` are the activity's, on the main thread.
    unsafe { init(env, this, &internal, &external, &cache) };
}

/// Whether an unmetered network (Wi-Fi, Ethernet) is there, from the activity's network
/// callback: what *Download over Wi-Fi only* waits for.
extern "system" fn native_unmetered(_env: *mut JNIEnv, _this: jobject, unmetered: u8) {
    if crate::downloads::set_unmetered(unmetered != 0) {
        tracing::info!(unmetered = unmetered != 0, "network");
    }
}

/// A volume key pressed while casting: `direction` is 1 for up and -1 for down, and a held
/// key's repeats each come as a press. Answers whether the app took it, so Java knows
/// whether to show its own volume UI.
extern "system" fn native_cast_volume(_env: *mut JNIEnv, _this: jobject, direction: jint) -> u8 {
    tracing::debug!(direction, casting = CASTING.load(Ordering::Relaxed), "cast: volume key");
    if !CASTING.load(Ordering::Relaxed) {
        return 0;
    }
    VOLUME_STEPS.fetch_add(direction.signum(), Ordering::Relaxed);
    1
}
