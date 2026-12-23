//! Android glue: the app's JavaVM and activity, and the SurfaceView the player draws into.
//!
//! The video doesn't go through the UI on Android: the player draws into a SurfaceView under the
//! app's own (`VideoSurface.kt`), which places it. The player is told when the surface comes and goes.
//!
//! JNI goes through raw `jni-sys`. App classes are loaded through the activity's class loader,
//! since a native thread's `FindClass` only sees the system's.

use std::ffi::{CStr, c_void};
use std::ptr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use jni_sys::{JNI_OK, JNI_VERSION_1_6, JNIEnv, JavaVM, jclass, jint, jobject, jvalue};

use crate::{Error, Result};

/// The JavaVM and a global reference to the activity, as addresses.
static CONTEXT: OnceLock<(usize, usize)> = OnceLock::new();

/// Sets the app's JavaVM and activity (for the Kotlin app, its application, which is a `Context`
/// too: it only shows the surface and plays). Called once, before any player starts.
///
/// # Safety
/// Both are valid for the life of the process; `activity` is a JNI global reference.
pub unsafe fn init(vm: *mut c_void, activity: *mut c_void) {
    let _ = CONTEXT.set((vm as usize, activity as usize));
}

pub(crate) fn vm() -> Option<*mut JavaVM> {
    CONTEXT.get().map(|&(vm, _)| vm as *mut JavaVM)
}

fn context() -> Result<(*mut JavaVM, jobject)> {
    CONTEXT
        .get()
        .map(|&(vm, activity)| (vm as *mut JavaVM, activity as jobject))
        .ok_or_else(|| Error::Host("the Android context isn't set".into()))
}

/// Detaches this thread when it goes, however the call around it ends, so a panic in the closure
/// doesn't leave a pooled thread attached (ART aborts when an attached native thread exits).
struct Detach(*mut JavaVM);

impl Drop for Detach {
    fn drop(&mut self) {
        // SAFETY: a valid JavaVM, and this thread is attached to it.
        unsafe { ((**self.0).v1_1.DetachCurrentThread)(self.0) };
    }
}

/// Runs `f` with this thread's JNIEnv, attaching the thread for the call if it isn't (ART aborts
/// when an attached native thread exits, so it's detached again after, even on a panic).
pub(crate) fn with_env<T>(f: impl FnOnce(*mut JNIEnv, jobject) -> Result<T>) -> Result<T> {
    let (vm, activity) = context()?;
    // SAFETY: a valid JavaVM; the env is only used on this thread.
    unsafe {
        let mut env: *mut c_void = ptr::null_mut();
        let attached = ((**vm).v1_2.GetEnv)(vm, &mut env, JNI_VERSION_1_6) == JNI_OK;
        if !attached && ((**vm).v1_1.AttachCurrentThread)(vm, &mut env, ptr::null_mut()) != JNI_OK {
            return Err(Error::Host("couldn't attach to the JavaVM".into()));
        }
        let _detach = (!attached).then(|| Detach(vm));
        f(env as *mut JNIEnv, activity)
    }
}

/// A lock on one of the statics below.
///
/// A panic elsewhere leaves these poisoned. What they hold is replaced whole, never edited into
/// an inconsistent half-state, so recovering the guard beats failing (or panicking on) the call.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Turns a pending Java exception into an error (and describes it in logcat).
pub(crate) unsafe fn check(env: *mut JNIEnv, what: &str) -> Result<()> {
    // SAFETY: a valid env for this thread.
    unsafe {
        if ((**env).v1_2.ExceptionCheck)(env) {
            ((**env).v1_1.ExceptionDescribe)(env);
            ((**env).v1_1.ExceptionClear)(env);
            return Err(Error::Host(format!("{what} threw")));
        }
    }
    Ok(())
}

/// One of the app's classes, through the activity's class loader. A local reference.
///
/// Every lookup here can come back null (a name or signature the class doesn't have), and calling
/// through a null id or class takes the process with it, so each is checked. The local references
/// made on the way are deleted before an error returns: they last until the thread detaches, and
/// this one goes on to do other work.
pub(crate) unsafe fn load_class(env: *mut JNIEnv, activity: jobject, name: &CStr) -> Result<jclass> {
    // SAFETY: a valid env for this thread and a valid activity reference.
    unsafe {
        let f = &**env;
        // A lookup that came back null: clear (and describe) the exception it left, and say which
        // one it was.
        let null = |what: &str| -> Error {
            let _ = check(env, what);
            Error::Host(format!("{what} came back null"))
        };

        let activity_class = (f.v1_1.GetObjectClass)(env, activity);
        if activity_class.is_null() {
            return Err(null("the activity's class"));
        }
        let mut locals = vec![activity_class];
        let result = (|| -> Result<jclass> {
            let get_loader = (f.v1_1.GetMethodID)(
                env,
                activity_class,
                c"getClassLoader".as_ptr(),
                c"()Ljava/lang/ClassLoader;".as_ptr(),
            );
            if get_loader.is_null() {
                return Err(null("Class.getClassLoader"));
            }
            let loader = (f.v1_1.CallObjectMethodA)(env, activity, get_loader, ptr::null());
            if loader.is_null() {
                return Err(null("getClassLoader's result"));
            }
            locals.push(loader);
            let loader_class = (f.v1_1.GetObjectClass)(env, loader);
            if loader_class.is_null() {
                return Err(null("the class loader's class"));
            }
            locals.push(loader_class);
            let load = (f.v1_1.GetMethodID)(
                env,
                loader_class,
                c"loadClass".as_ptr(),
                c"(Ljava/lang/String;)Ljava/lang/Class;".as_ptr(),
            );
            if load.is_null() {
                return Err(null("ClassLoader.loadClass"));
            }
            let jname = (f.v1_1.NewStringUTF)(env, name.as_ptr());
            if jname.is_null() {
                return Err(null("the class name"));
            }
            locals.push(jname);
            let class = (f.v1_1.CallObjectMethodA)(env, loader, load, [jvalue { l: jname }].as_ptr()) as jclass;
            if class.is_null() {
                return Err(null("ClassLoader.loadClass's result"));
            }
            Ok(class)
        })();
        for local in locals {
            (f.v1_1.DeleteLocalRef)(env, local);
        }
        result
    }
}

/// Runs `f` with `VideoSurface`'s class (its natives registered) and the activity.
fn with_video_surface<T>(f: impl FnOnce(*mut JNIEnv, jclass, jobject) -> Result<T>) -> Result<T> {
    with_env(|env, activity| unsafe {
        let class = load_class(env, activity, c"io.github.lgpy.tabbyfin.VideoSurface")?;
        let result = register_natives(env, class).and_then(|()| f(env, class, activity));
        ((**env).v1_1.DeleteLocalRef)(env, class);
        result
    })
}

/// Calls a static `void` method of `VideoSurface`.
fn call_video_surface(method: &CStr, signature: &CStr, args: &[jvalue]) -> Result<()> {
    with_video_surface(|env, class, _| unsafe {
        let f = &**env;
        let id = (f.v1_1.GetStaticMethodID)(env, class, method.as_ptr(), signature.as_ptr());
        // A method the class doesn't have leaves it null, and calling through null takes the
        // process with it.
        if id.is_null() {
            let _ = check(env, "VideoSurface method lookup");
            return Err(Error::Host(format!("VideoSurface has no {}", method.to_string_lossy())));
        }
        (f.v1_1.CallStaticVoidMethodA)(env, class, id, args.as_ptr());
        check(env, "VideoSurface")
    })
}

/// A JNI global reference to an `android.view.Surface`, as an address: what mpv takes as `wid`.
pub(crate) type SurfaceRef = i64;

/// What happens to the video surface, on the UI thread.
#[derive(Clone, Copy)]
pub(crate) enum SurfaceChange {
    Here(SurfaceRef),
    /// Its size in pixels, after it comes and whenever it changes (turning the phone,
    /// picture-in-picture).
    Sized(i32, i32),
    /// The player must stop drawing into it before returning; the reference is deleted after.
    Gone,
}

type Sink = Arc<dyn Fn(SurfaceChange) + Send + Sync>;

/// The player the surface goes to (one at a time), and the reference it was last given.
static SINK: Mutex<Option<Sink>> = Mutex::new(None);
static CURRENT: Mutex<SurfaceRef> = Mutex::new(0);
/// The token of the player that showed the surface last, 0 when none has or it was hidden. Held
/// across the call into Java so a show and a hide reach the UI thread in the order they were checked.
static OWNER: Mutex<u64> = Mutex::new(0);
static TOKENS: AtomicU64 = AtomicU64::new(1);

/// Shows the video surface (at the last place it was put) and hands it to `sink` whenever it
/// exists. Replaces the previous player's sink, which is told the surface is gone first (a player
/// skipped to the next item is dropped only after its successor has started, and two can't draw
/// into one surface). Returns the token [`hide_surface`] needs: only the player that showed the
/// surface last may hide it.
pub(crate) fn show_surface(sink: impl Fn(SurfaceChange) + Send + Sync + 'static) -> Result<u64> {
    let (_, activity) = context()?;
    // The previous player's sink is told the surface is gone before the new one takes it, with no
    // lock held: it's a player's callback, it can take its time (Media3 waits on its own thread to
    // let go), and it can call back in here.
    let old = lock(&SINK).replace(Arc::new(sink));
    if let Some(old) = old {
        old(SurfaceChange::Gone);
    }
    let token = TOKENS.fetch_add(1, Ordering::Relaxed);
    // Held across the call into Java: a show and a hide reach the UI thread in the order they were
    // checked, so a hide for the old player can't land after this one's show. Nothing Java calls
    // back into (`native_surface`) takes this lock.
    let mut owner = lock(&OWNER);
    *owner = token;
    // If the view is already up (the previous player's), `show` hands its surface to the new sink.
    call_video_surface(c"show", c"(Landroid/content/Context;)V", &[jvalue { l: activity }])?;
    Ok(token)
}

/// Takes the video surface away, if `owner` (what [`show_surface`] returned) is still the player
/// it's shown for; the sink is told first. A player replaced by the next one hides nothing.
pub(crate) fn hide_surface(owner: u64) {
    // Held across `hide`, for the ordering `show_surface` describes.
    let mut current = lock(&OWNER);
    if *current != owner {
        return;
    }
    *current = 0;
    if let Err(err) = call_video_surface(c"hide", c"()V", &[]) {
        tracing::warn!("couldn't hide the video surface: {err}");
    }
}

unsafe fn register_natives(env: *mut JNIEnv, class: jclass) -> Result<()> {
    static REGISTERED: OnceLock<()> = OnceLock::new();
    if REGISTERED.get().is_some() {
        return Ok(());
    }
    let methods = [
        jni_sys::JNINativeMethod {
            name: c"nativeSurface".as_ptr() as *mut _,
            signature: c"(Landroid/view/Surface;)V".as_ptr() as *mut _,
            fnPtr: native_surface as *mut c_void,
        },
        jni_sys::JNINativeMethod {
            name: c"nativeSurfaceSize".as_ptr() as *mut _,
            signature: c"(II)V".as_ptr() as *mut _,
            fnPtr: native_surface_size as *mut c_void,
        },
    ];
    // SAFETY: the signatures match the functions.
    unsafe {
        ((**env).v1_1.RegisterNatives)(env, class, methods.as_ptr(), methods.len() as jint);
        check(env, "RegisterNatives(VideoSurface)")?;
    }
    let _ = REGISTERED.set(());
    Ok(())
}

/// The surface was created (or is going away: `surface` null). On the UI thread.
extern "system" fn native_surface(env: *mut JNIEnv, _class: jclass, surface: jobject) {
    // SAFETY: `env` is this thread's; `surface` a valid local reference or null.
    let f = unsafe { &**env };
    let new = if surface.is_null() {
        0
    } else {
        let new = unsafe { (f.v1_1.NewGlobalRef)(env, surface) as SurfaceRef };
        if new == 0 {
            // OOM leaves a pending exception on this thread: describe and clear it before
            // returning to the Java UI thread, as the app's own NewGlobalRef does.
            if let Err(err) = unsafe { check(env, "NewGlobalRef(VideoSurface)") } {
                tracing::warn!("couldn't keep the video surface: {err}");
            }
        }
        new
    };
    // The sink is cloned out and called with no lock held: it hands the surface to the player
    // (a JNI call, for Media3, which can wait on its own thread) and mustn't stop the UI thread's
    // next surface event or a player swapping its sink.
    if let Some(sink) = lock(&SINK).clone() {
        sink(if new == 0 {
            SurfaceChange::Gone
        } else {
            SurfaceChange::Here(new)
        });
    }
    let old = std::mem::replace(&mut *lock(&CURRENT), new);
    if old != 0 {
        unsafe { (f.v1_1.DeleteGlobalRef)(env, old as jobject) };
    }
}

/// The surface has this size now. On the UI thread.
extern "system" fn native_surface_size(_env: *mut JNIEnv, _class: jclass, width: jint, height: jint) {
    // Cloned out, as in `native_surface`.
    if let Some(sink) = lock(&SINK).clone() {
        sink(SurfaceChange::Sized(width, height));
    }
}
