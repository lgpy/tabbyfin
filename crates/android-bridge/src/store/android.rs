//! The Android Keystore backend — raw JNI against the `AndroidKeyStore`
//! provider — plus the one-time ndk-context init export Kotlin calls.
//!
//! ## Why raw JNI
//!
//! The UniFFI spike (refs/vibe/reaped/uniffi-android-bridge-spike-a91747177cab)
//! proved a Keystore design on `keyring-core` + `android-native-keyring-store`,
//! but that store crate is NOT in this workspace's Cargo.lock and adding it
//! would change the registry package set, which breaks the Flatpak gate
//! (`packaging/flatpak/cargo-sources.json` must match Cargo.lock). `jni`
//! 0.22.4 and `ndk-context` 0.1.1 ARE already locked (via
//! `android-activity`/`webbrowser`), so this module talks to Android directly
//! through them — zero new registry packages.
//!
//! ## Design
//!
//! - One AES/GCM key per account in the `AndroidKeyStore` provider, generated
//!   lazily on first store with `KeyGenParameterSpec` (purposes
//!   ENCRYPT|DECRYPT, block mode GCM, no padding, no user-auth requirement so
//!   background restore works). The key never leaves the Keystore.
//! - The key alias is `codec::keystore_alias(service, account)` =
//!   `"{service}/{account}"`; the account key is core's
//!   `config::account_key` (`"{server_id}/{user_id}"`), passed through
//!   unchanged.
//! - The ciphertext blob — `base64(iv || ciphertext || tag)` (see `codec`) —
//!   lives in a SharedPreferences file named after the service, under the
//!   raw account key. Base64 keeps the blob a plain String; no byte arrays
//!   cross JNI as strings.
//! - The plaintext file fallback lives at `{filesDir}/tokens/<sanitized
//!   account>` via core's `fallback_path_in`/`read_fallback`/`write_private`
//!   — byte-identical to the legacy app's fallback location, so older
//!   installs' plaintext tokens keep reading (and migrate on the next
//!   successful Keystore store). `filesDir` is captured once at init from the
//!   application context.
//! - Every JNI failure maps to a static-tag `StoreError`; Java exception
//!   messages are never forwarded (they could echo key material) and pending
//!   exceptions are cleared before returning, so nothing leaks across the
//!   FFI and no secret reaches a log line.
//!
//! ## Kotlin contract (the later shell slice must honor this)
//!
//! ```kotlin
//! package io.github.lgpy.tabbyfin.bridge
//!
//! class NdkContext {
//!     companion object {
//!         private val done = java.util.concurrent.atomic.AtomicBoolean(false)
//!         init { System.loadLibrary("tabbyfin_android_bridge") }
//!         external fun initialize(context: android.content.Context)
//!         fun initOnce(context: android.content.Context) {
//!             if (done.compareAndSet(false, true)) initialize(context.applicationContext)
//!         }
//!     }
//! }
//! ```
//!
//! `initOnce(applicationContext)` must run BEFORE the bridge is constructed
//! (ndk-context asserts on repeat init and panics when read uninitialized;
//! the export below guards both). The `external fun initialize` resolves to
//! the `Java_io_github_lgpy_tabbyfin_bridge_NdkContext_00024Companion_initialize`
//! export below (`$` in the companion name escapes to `_00024`).
//!
//! ## Boundaries
//!
//! Compile-checked for aarch64-linux-android (`cargo ndk -t arm64-v8a
//! --platform 26 check`) and host-tested only through the generic composite
//! (`hybrid`) and the pure codec (`codec`). NO emulator, NO on-device
//! Keystore behavior is claimed by this slice.

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use jni::objects::{Global, JClass, JObject, JObjectArray, JString, Reference};
use jni::sys::jobject;
use jni::{Env, EnvUnowned, JValue, JavaVM};
use jni::{jni_sig, jni_str};

use super::codec::{GCM_TAG_LEN, decode_blob, encode_blob, keystore_alias, pack_blob, unpack_blob};
use super::hybrid::{KeystoreBackend, StoreError};

/// Maps a jni result to a static-tag `StoreError` — never forwarding the
/// jni error (Java exception messages could echo key material).
macro_rules! jni {
    ($expr:expr, $site:literal) => {
        $expr.map_err(|_| StoreError::Jni($site))
    };
}

const KEYSTORE_PROVIDER: &str = "AndroidKeyStore";
const KEY_ALGORITHM_AES: &str = "AES";
const CIPHER_TRANSFORMATION: &str = "AES/GCM/NoPadding";
/// javax.crypto.Cipher.ENCRYPT_MODE / DECRYPT_MODE (JCA constant values).
const CIPHER_ENCRYPT_MODE: i32 = 1;
const CIPHER_DECRYPT_MODE: i32 = 2;
/// android.security.keystore.KeyProperties.PURPOSE_ENCRYPT / PURPOSE_DECRYPT.
const PURPOSE_ENCRYPT: i32 = 1;
const PURPOSE_DECRYPT: i32 = 2;
/// GCM authentication tag length in bits, for GCMParameterSpec.
const GCM_TAG_BITS: i32 = (GCM_TAG_LEN * 8) as i32;
/// android.content.Context.MODE_PRIVATE.
const MODE_PRIVATE: i32 = 0;

// ---------------------------------------------------------------------------
// One-time ndk-context init (Kotlin calls the export below, once).
// ---------------------------------------------------------------------------

/// True once Kotlin has called `NdkContext.initOnce(applicationContext)`.
pub(crate) static NDK_CONTEXT_INITIALIZED: AtomicBool = AtomicBool::new(false);

pub(crate) fn ndk_context_initialized() -> bool {
    NDK_CONTEXT_INITIALIZED.load(Ordering::SeqCst)
}

/// The application files dir, captured once at init; the plaintext fallback
/// root (`{filesDir}/tokens/…`).
static FILES_DIR: OnceLock<PathBuf> = OnceLock::new();

pub(crate) fn files_dir() -> Option<&'static Path> {
    FILES_DIR.get().map(PathBuf::as_path)
}

/// Process-lifetime global reference to the application context. `None` means
/// the first init attempt failed and the initialized flag stays false.
/// Function-local-static style, mirroring the spike's must-fix: the Global is
/// never dropped (Global's Drop would delete the global ref ndk-context still
/// points at), and a JNI LOCAL ref must never be handed to ndk-context — it
/// dies when the native method returns while ndk-context dereferences it from
/// arbitrary attached threads later (the spike's use-after-free).
static CONTEXT_GLOBAL_REF: OnceLock<Option<Global<JObject<'static>>>> = OnceLock::new();

/// JNI export for Kotlin `io.github.lgpy.tabbyfin.bridge.NdkContext.Companion.initialize`.
/// See the module doc for the Kotlin contract and the local-ref lifetime bug
/// this pattern exists to avoid.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_lgpy_tabbyfin_bridge_NdkContext_00024Companion_initialize<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
    context: JObject<'caller>,
) {
    let outcome = unowned_env.with_env(|env| -> jni::errors::Result<()> {
        // get_or_init runs the closure EXACTLY ONCE, even under concurrent
        // calls — this is also the repeat-initialization guard (ndk-context
        // asserts on a second initialize_android_context call).
        CONTEXT_GLOBAL_REF.get_or_init(|| match initialize_locked(env, context) {
            Ok(global) => Some(global),
            Err(err) => {
                // Never let a pending exception leak into Kotlin's frame.
                env.exception_clear();
                tracing::error!("ndk-context init failed: {err}");
                None
            }
        });
        Ok(())
    });
    match outcome.into_outcome() {
        jni::Outcome::Ok(()) => {}
        jni::Outcome::Err(err) => tracing::error!("ndk-context init env failure: {err}"),
        jni::Outcome::Panic(payload) => tracing::error!("ndk-context init panicked: {payload:?}"),
    }
}

/// The once-only init body: capture the files dir, create the process-lifetime
/// global ref, hand both pointers to ndk-context, and set the initialized flag
/// only after everything succeeded.
fn initialize_locked<'local>(
    env: &mut Env<'local>,
    context: JObject<'local>,
) -> jni::errors::Result<Global<JObject<'static>>> {
    // Files dir first, through the local ref (valid for this call).
    let files = env
        .call_method(&context, jni_str!("getFilesDir"), jni_sig!("()Ljava/io/File;"), &[])?
        .l()?;
    let path = env
        .call_method(
            &files,
            jni_str!("getAbsolutePath"),
            jni_sig!("()Ljava/lang/String;"),
            &[],
        )?
        .l()?;
    let path = env.as_cast::<JString>(&path)?;
    let dir = PathBuf::from(path.try_to_string(env)?);

    let global = env.new_global_ref(context)?;
    let vm = env.get_java_vm()?;
    let vm_ptr = vm.get_raw() as *mut c_void;
    let context_ptr = global.as_obj().as_raw() as *mut c_void;
    // SAFETY: runs exactly once (the caller's OnceLock serializes callers);
    // both pointers stay valid for the process lifetime — the VM is never
    // destroyed and the Global is moved into CONTEXT_GLOBAL_REF immediately
    // after and never dropped.
    unsafe { ndk_context::initialize_android_context(vm_ptr, context_ptr) };
    // SAFETY: as above.
    unsafe { player::android::init(vm_ptr, context_ptr) };
    let _ = FILES_DIR.set(dir);
    NDK_CONTEXT_INITIALIZED.store(true, Ordering::SeqCst);
    Ok(global)
}

// ---------------------------------------------------------------------------
// The Keystore backend.
// ---------------------------------------------------------------------------

/// The raw-JNI `AndroidKeyStore` backend. Stateless: every operation reads the
/// VM and application context from ndk-context and attaches the current thread
/// for the scope of the call, so it is `Send + Sync` and safe to call from the
/// bridge's runtime threads (sign-in stores) and Kotlin coroutine threads
/// (restore loads) alike.
pub(crate) struct AndroidKeystoreBackend {
    service: String,
}

impl AndroidKeystoreBackend {
    pub(crate) fn new(service: &str) -> Self {
        Self {
            service: service.to_owned(),
        }
    }

    fn alias(&self, account: &str) -> String {
        keystore_alias(&self.service, account)
    }

    /// Runs `f` with a JNI env and the application context, attaching the
    /// current thread for the scope of the call. Every failure maps to a
    /// static-tag `StoreError`; any pending Java exception is cleared before
    /// returning so nothing leaks into the caller's JNI frame.
    fn with_jni<T>(&self, f: impl FnOnce(&mut Env, &JObject) -> Result<T, StoreError>) -> Result<T, StoreError> {
        if !ndk_context_initialized() {
            return Err(StoreError::ContextNotInitialized);
        }
        // android_context() panics when uninitialized; the flag check above
        // makes that unreachable — catch_unwind is belt-and-braces.
        let ctx =
            std::panic::catch_unwind(ndk_context::android_context).map_err(|_| StoreError::ContextNotInitialized)?;
        // SAFETY: ctx.vm() is the process JavaVM pointer, initialized exactly
        // once by the init export; from_raw registers (or returns) the
        // singleton, and JavaVM has no Drop that would destroy the VM.
        let vm = unsafe { JavaVM::from_raw(ctx.vm() as *mut jni::sys::JavaVM) };
        vm.attach_current_thread_for_scope(|env| {
            // SAFETY: ctx.context() is the application-context global ref
            // created and leaked (process lifetime) by the init export;
            // JObject has no Drop side effects, so this wrapper never deletes
            // the global ref.
            let context = unsafe { JObject::from_raw(env, ctx.context() as jobject) };
            let result = f(env, &context);
            if result.is_err() {
                env.exception_clear();
            }
            result
        })
    }
}

impl KeystoreBackend for AndroidKeystoreBackend {
    fn load(&self, account: &str) -> Result<Option<String>, StoreError> {
        self.with_jni(|env, context| {
            let alias = jstring(env, &self.alias(account))?;
            let key_store = key_store(env)?;
            if !contains_alias(env, &key_store, &alias)? {
                // NoEntry — the composite falls through to the plaintext fallback.
                return Ok(None);
            }
            let prefs = shared_prefs(env, context, &self.service)?;
            let Some(encoded) = prefs_get(env, &prefs, account)? else {
                // Key present but no ciphertext entry: unrecoverable here;
                // treated as NoEntry so the plaintext fallback is consulted.
                return Ok(None);
            };
            let blob = decode_blob(&encoded)?;
            let (iv, ciphertext) = unpack_blob(&blob)?;
            let key = get_key(env, &key_store, &alias)?;
            let plain = decrypt(env, &key, iv, ciphertext)?;
            let token = String::from_utf8(plain).map_err(|_| StoreError::Crypto("token-not-utf8"))?;
            Ok(Some(token))
        })
    }

    fn store(&self, account: &str, token: &str) -> Result<(), StoreError> {
        self.with_jni(|env, context| {
            let alias = jstring(env, &self.alias(account))?;
            let key_store = key_store(env)?;
            let key = ensure_key(env, &key_store, &alias)?;
            let (iv, ciphertext) = encrypt(env, &key, token.as_bytes())?;
            let encoded = encode_blob(&pack_blob(&iv, &ciphertext));
            let prefs = shared_prefs(env, context, &self.service)?;
            prefs_put(env, &prefs, account, &encoded)
        })
    }

    fn delete(&self, account: &str) -> Result<(), StoreError> {
        self.with_jni(|env, context| {
            let alias = jstring(env, &self.alias(account))?;
            let key_store = key_store(env)?;
            let prefs = shared_prefs(env, context, &self.service)?;
            // Best-effort within the backend too (production raw_delete):
            // attempt both removals, then report the first failure.
            let mut first_error = None;
            if contains_alias(env, &key_store, &alias)?
                && let Err(err) = delete_entry(env, &key_store, &alias)
            {
                first_error = Some(err);
            }
            if let Err(err) = prefs_remove(env, &prefs, account)
                && first_error.is_none()
            {
                first_error = Some(err);
            }
            match first_error {
                Some(err) => Err(err),
                None => Ok(()),
            }
        })
    }
}

// ---------------------------------------------------------------------------
// JNI helpers. Each maps its own failures to a static site tag.
// ---------------------------------------------------------------------------

fn jstring<'local>(env: &mut Env<'local>, value: &str) -> Result<JString<'local>, StoreError> {
    jni!(env.new_string(value), "new-string")
}

/// `KeyStore.getInstance("AndroidKeyStore")` + `load(null, null)`.
fn key_store<'local>(env: &mut Env<'local>) -> Result<JObject<'local>, StoreError> {
    let provider = jstring(env, KEYSTORE_PROVIDER)?;
    let store = jni!(
        env.call_static_method(
            jni_str!("java/security/KeyStore"),
            jni_str!("getInstance"),
            jni_sig!("(Ljava/lang/String;)Ljava/security/KeyStore;"),
            &[JValue::from(&provider)],
        ),
        "keystore-get-instance"
    )?;
    let store = jni!(store.l(), "keystore-get-instance")?;
    let null = JObject::null();
    jni!(
        env.call_method(
            &store,
            jni_str!("load"),
            jni_sig!("(Ljava/io/InputStream;[C)V"),
            &[JValue::Object(&null), JValue::Object(&null)],
        ),
        "keystore-load"
    )?;
    Ok(store)
}

fn contains_alias(env: &mut Env, key_store: &JObject, alias: &JString) -> Result<bool, StoreError> {
    let result = jni!(
        env.call_method(
            key_store,
            jni_str!("containsAlias"),
            jni_sig!("(Ljava/lang/String;)Z"),
            &[JValue::from(alias)],
        ),
        "keystore-contains-alias"
    )?;
    jni!(result.z(), "keystore-contains-alias")
}

fn get_key<'local>(env: &mut Env<'local>, key_store: &JObject, alias: &JString) -> Result<JObject<'local>, StoreError> {
    let null = JObject::null();
    let result = jni!(
        env.call_method(
            key_store,
            jni_str!("getKey"),
            jni_sig!("(Ljava/lang/String;[C)Ljava/security/Key;"),
            &[JValue::from(alias), JValue::Object(&null)],
        ),
        "keystore-get-key"
    )?;
    jni!(result.l(), "keystore-get-key")
}

fn delete_entry(env: &mut Env, key_store: &JObject, alias: &JString) -> Result<(), StoreError> {
    jni!(
        env.call_method(
            key_store,
            jni_str!("deleteEntry"),
            jni_sig!("(Ljava/lang/String;)V"),
            &[JValue::from(alias)],
        ),
        "keystore-delete-entry"
    )?;
    Ok(())
}

/// Returns the account's key, generating it on first use.
fn ensure_key<'local>(
    env: &mut Env<'local>,
    key_store: &JObject,
    alias: &JString,
) -> Result<JObject<'local>, StoreError> {
    if contains_alias(env, key_store, alias)? {
        return get_key(env, key_store, alias);
    }
    generate_key(env, alias)
}

/// Generates the account's AES/GCM key in the AndroidKeyStore provider.
fn generate_key<'local>(env: &mut Env<'local>, alias: &JString) -> Result<JObject<'local>, StoreError> {
    let aes = jstring(env, KEY_ALGORITHM_AES)?;
    let provider = jstring(env, KEYSTORE_PROVIDER)?;
    let generator = jni!(
        env.call_static_method(
            jni_str!("javax/crypto/KeyGenerator"),
            jni_str!("getInstance"),
            jni_sig!("(Ljava/lang/String;Ljava/lang/String;)Ljavax/crypto/KeyGenerator;"),
            &[JValue::from(&aes), JValue::from(&provider)],
        ),
        "key-generate"
    )?;
    let generator = jni!(generator.l(), "key-generate")?;
    let builder = jni!(
        env.new_object(
            jni_str!("android/security/keystore/KeyGenParameterSpec$Builder"),
            jni_sig!("(Ljava/lang/String;I)V"),
            &[JValue::from(alias), JValue::Int(PURPOSE_ENCRYPT | PURPOSE_DECRYPT),],
        ),
        "key-generate"
    )?;
    let block_modes = string_array(env, &["GCM"])?;
    let builder = jni!(
        env.call_method(
            &builder,
            jni_str!("setBlockModes"),
            jni_sig!("([Ljava/lang/String;)Landroid/security/keystore/KeyGenParameterSpec$Builder;"),
            &[JValue::from(&block_modes)],
        ),
        "key-generate"
    )?;
    let builder = jni!(builder.l(), "key-generate")?;
    let paddings = string_array(env, &["NoPadding"])?;
    let builder = jni!(
        env.call_method(
            &builder,
            jni_str!("setEncryptionPaddings"),
            jni_sig!("([Ljava/lang/String;)Landroid/security/keystore/KeyGenParameterSpec$Builder;"),
            &[JValue::from(&paddings)],
        ),
        "key-generate"
    )?;
    let builder = jni!(builder.l(), "key-generate")?;
    let spec = jni!(
        env.call_method(
            &builder,
            jni_str!("build"),
            jni_sig!("()Landroid/security/keystore/KeyGenParameterSpec;"),
            &[],
        ),
        "key-generate"
    )?;
    let spec = jni!(spec.l(), "key-generate")?;
    jni!(
        env.call_method(
            &generator,
            jni_str!("init"),
            jni_sig!("(Ljava/security/spec/AlgorithmParameterSpec;)V"),
            &[JValue::from(&spec)],
        ),
        "key-generate"
    )?;
    let key = jni!(
        env.call_method(
            &generator,
            jni_str!("generateKey"),
            jni_sig!("()Ljavax/crypto/SecretKey;"),
            &[],
        ),
        "key-generate"
    )?;
    jni!(key.l(), "key-generate")
}

/// Builds a `String[]` (for varargs parameters like `setBlockModes`).
fn string_array<'local>(env: &mut Env<'local>, values: &[&str]) -> Result<JObjectArray<'local>, StoreError> {
    let array = jni!(
        env.new_object_array(values.len() as i32, jni_str!("java/lang/String"), JObject::null()),
        "string-array"
    )?;
    for (index, value) in values.iter().enumerate() {
        let value = jstring(env, value)?;
        jni!(array.set_element(env, index, &value), "string-array")?;
    }
    Ok(array)
}

/// `Cipher.getInstance("AES/GCM/NoPadding")`.
fn cipher<'local>(env: &mut Env<'local>) -> Result<JObject<'local>, StoreError> {
    let transformation = jstring(env, CIPHER_TRANSFORMATION)?;
    let cipher = jni!(
        env.call_static_method(
            jni_str!("javax/crypto/Cipher"),
            jni_str!("getInstance"),
            jni_sig!("(Ljava/lang/String;)Ljavax/crypto/Cipher;"),
            &[JValue::from(&transformation)],
        ),
        "cipher-get-instance"
    )?;
    jni!(cipher.l(), "cipher-get-instance")
}

/// Encrypts `plaintext`, returning `(iv, ciphertext||tag)`. The IV is the
/// fresh random nonce the provider generated at encrypt-mode init.
fn encrypt(env: &mut Env, key: &JObject, plaintext: &[u8]) -> Result<(Vec<u8>, Vec<u8>), StoreError> {
    let cipher = cipher(env)?;
    jni!(
        env.call_method(
            &cipher,
            jni_str!("init"),
            jni_sig!("(ILjava/security/Key;)V"),
            &[JValue::Int(CIPHER_ENCRYPT_MODE), JValue::from(key)],
        ),
        "cipher-encrypt-init"
    )?;
    let iv = jni!(
        env.call_method(&cipher, jni_str!("getIV"), jni_sig!("()[B"), &[]),
        "cipher-encrypt-iv"
    )?;
    let iv = jni!(iv.l(), "cipher-encrypt-iv")?;
    let iv = byte_array(env, &iv)?;
    let plain = jni!(env.byte_array_from_slice(plaintext), "cipher-encrypt-input")?;
    let out = jni!(
        env.call_method(
            &cipher,
            jni_str!("doFinal"),
            jni_sig!("([B)[B"),
            &[JValue::from(&plain)],
        ),
        "cipher-encrypt-final"
    )?;
    let out = jni!(out.l(), "cipher-encrypt-final")?;
    let ciphertext = byte_array(env, &out)?;
    Ok((iv, ciphertext))
}

/// Decrypts `ciphertext||tag` with the given `iv`.
fn decrypt(env: &mut Env, key: &JObject, iv: &[u8], ciphertext: &[u8]) -> Result<Vec<u8>, StoreError> {
    let cipher = cipher(env)?;
    let iv_array = jni!(env.byte_array_from_slice(iv), "cipher-decrypt-iv")?;
    let spec = jni!(
        env.new_object(
            jni_str!("javax/crypto/spec/GCMParameterSpec"),
            jni_sig!("(I[B)V"),
            &[JValue::Int(GCM_TAG_BITS), JValue::from(&iv_array)],
        ),
        "cipher-decrypt-spec"
    )?;
    jni!(
        env.call_method(
            &cipher,
            jni_str!("init"),
            jni_sig!("(ILjava/security/Key;Ljava/security/spec/AlgorithmParameterSpec;)V"),
            &[JValue::Int(CIPHER_DECRYPT_MODE), JValue::from(key), JValue::from(&spec),],
        ),
        "cipher-decrypt-init"
    )?;
    let input = jni!(env.byte_array_from_slice(ciphertext), "cipher-decrypt-input")?;
    let out = jni!(
        env.call_method(
            &cipher,
            jni_str!("doFinal"),
            jni_sig!("([B)[B"),
            &[JValue::from(&input)],
        ),
        "cipher-decrypt-final"
    )?;
    let out = jni!(out.l(), "cipher-decrypt-final")?;
    byte_array(env, &out)
}

/// Reads a Java `byte[]` into a Rust vector.
fn byte_array(env: &Env, array: &JObject) -> Result<Vec<u8>, StoreError> {
    let array = jni!(env.as_cast::<jni::objects::JByteArray>(array), "byte-array-cast")?;
    jni!(env.convert_byte_array(&*array), "byte-array-read")
}

/// `context.getSharedPreferences(service, MODE_PRIVATE)`.
fn shared_prefs<'local>(
    env: &mut Env<'local>,
    context: &JObject,
    service: &str,
) -> Result<JObject<'local>, StoreError> {
    let name = jstring(env, service)?;
    let prefs = jni!(
        env.call_method(
            context,
            jni_str!("getSharedPreferences"),
            jni_sig!("(Ljava/lang/String;I)Landroid/content/SharedPreferences;"),
            &[JValue::from(&name), JValue::Int(MODE_PRIVATE)],
        ),
        "prefs-open"
    )?;
    jni!(prefs.l(), "prefs-open")
}

/// `prefs.getString(account, null)` — `Ok(None)` when the entry is absent.
fn prefs_get(env: &mut Env, prefs: &JObject, account: &str) -> Result<Option<String>, StoreError> {
    let key = jstring(env, account)?;
    let null = JObject::null();
    let value = jni!(
        env.call_method(
            prefs,
            jni_str!("getString"),
            jni_sig!("(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;"),
            &[JValue::from(&key), JValue::Object(&null)],
        ),
        "prefs-get"
    )?;
    let value = jni!(value.l(), "prefs-get")?;
    if value.is_null() {
        return Ok(None);
    }
    let value = jni!(env.as_cast::<JString>(&value), "prefs-get")?;
    let encoded = jni!(value.try_to_string(env), "prefs-get")?;
    Ok(Some(encoded))
}

/// `prefs.edit().putString(account, value).commit()` — a rejected commit is an
/// error (the blocking store contract wants a durable answer).
fn prefs_put(env: &mut Env, prefs: &JObject, account: &str, value: &str) -> Result<(), StoreError> {
    let editor = jni!(
        env.call_method(
            prefs,
            jni_str!("edit"),
            jni_sig!("()Landroid/content/SharedPreferences$Editor;"),
            &[],
        ),
        "prefs-put"
    )?;
    let editor = jni!(editor.l(), "prefs-put")?;
    let key = jstring(env, account)?;
    let value = jstring(env, value)?;
    let editor = jni!(
        env.call_method(
            &editor,
            jni_str!("putString"),
            jni_sig!("(Ljava/lang/String;Ljava/lang/String;)Landroid/content/SharedPreferences$Editor;"),
            &[JValue::from(&key), JValue::from(&value)],
        ),
        "prefs-put"
    )?;
    let editor = jni!(editor.l(), "prefs-put")?;
    let committed = jni!(
        env.call_method(&editor, jni_str!("commit"), jni_sig!("()Z"), &[]),
        "prefs-put"
    )?;
    let committed = jni!(committed.z(), "prefs-put")?;
    if !committed {
        return Err(StoreError::Jni("prefs-commit-rejected"));
    }
    Ok(())
}

/// `prefs.edit().remove(account).commit()`.
fn prefs_remove(env: &mut Env, prefs: &JObject, account: &str) -> Result<(), StoreError> {
    let editor = jni!(
        env.call_method(
            prefs,
            jni_str!("edit"),
            jni_sig!("()Landroid/content/SharedPreferences$Editor;"),
            &[],
        ),
        "prefs-remove"
    )?;
    let editor = jni!(editor.l(), "prefs-remove")?;
    let key = jstring(env, account)?;
    let editor = jni!(
        env.call_method(
            &editor,
            jni_str!("remove"),
            jni_sig!("(Ljava/lang/String;)Landroid/content/SharedPreferences$Editor;"),
            &[JValue::from(&key)],
        ),
        "prefs-remove"
    )?;
    let editor = jni!(editor.l(), "prefs-remove")?;
    let committed = jni!(
        env.call_method(&editor, jni_str!("commit"), jni_sig!("()Z"), &[]),
        "prefs-remove"
    )?;
    let committed = jni!(committed.z(), "prefs-remove")?;
    if !committed {
        return Err(StoreError::Jni("prefs-commit-rejected"));
    }
    Ok(())
}
