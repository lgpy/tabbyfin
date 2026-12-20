package io.github.lgpy.tabbyfin;

import android.app.Activity;
import android.app.PendingIntent;
import android.app.PictureInPictureParams;
import android.app.RemoteAction;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.res.Configuration;
import android.database.ContentObserver;
import android.graphics.drawable.Icon;
import android.graphics.PixelFormat;
import android.media.AudioManager;
import android.net.ConnectivityManager;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.net.Uri;
import android.net.wifi.WifiManager;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.provider.Settings;
import android.text.Editable;
import android.text.Selection;
import android.util.Rational;
import android.view.KeyEvent;
import android.view.View;
import android.view.Window;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.InputMethodManager;
import androidx.activity.OnBackPressedCallback;
import androidx.core.content.ContextCompat;
import androidx.core.graphics.Insets;
import androidx.core.view.WindowCompat;
import androidx.core.view.WindowInsetsCompat;
import androidx.core.view.WindowInsetsControllerCompat;
import com.google.androidgamesdk.GameActivity;
import com.google.androidgamesdk.gametextinput.InputConnection;
import androidx.lifecycle.Lifecycle;
import com.google.androidgamesdk.gametextinput.State;
import java.util.ArrayList;
import java.util.List;

/**
 * The app's one activity. All of the app is Rust (`crates/app`), started from `android_main`;
 * this only passes on what winit 0.30 drops (`crates/app/src/android.rs`).
 */
public class MainActivity extends GameActivity {
    static {
        System.loadLibrary("tabbyfin");
    }

    /** The insets in pixels: the system bars and cutouts, and the soft keyboard. */
    private static native void nativeInsets(int left, int top, int right, int bottom, int keyboard);

    /** The soft keyboard's text changed; the app reads it on its next frame. */
    private static native void nativeTextChanged();

    /** The soft keyboard's action key (Done, Go, Next…) was pressed. */
    private static native void nativeEditorAction();

    /** Whether Back has somewhere to go in the app: a dialog or menu, the player, a page. */
    private static native boolean nativeGoesBack();

    /** Back was pressed, and the app takes it. */
    private static native void nativeBack();

    /** Whether an unmetered network (Wi-Fi, Ethernet) is there, for downloads over Wi-Fi only. */
    private static native void nativeUnmetered(boolean unmetered);

    /**
     * A volume key pressed while casting, `direction` 1 for up and -1 for down: the TV's volume
     * moves a step. Answers whether the app took the press, which is also whether it's casting.
     */
    private static native boolean nativeCastVolume(int direction);

    /**
     * The activity went into picture-in-picture (`inPip`) or came out of it; `dismissed` when
     * the user closed the picture rather than opening the app again.
     */
    private static native void nativePip(boolean inPip, boolean dismissed);

    /** One of the picture's buttons: 0 is play/pause, 1 back and 2 forward. */
    private static native void nativePipAction(int action);

    /** The phone's media stream volume changed, in percent 0–100. */
    private static native void nativeSystemVolume(int percent);

    /** The broadcast the picture's buttons send, to this app only. */
    private static final String PIP_ACTION = "io.github.lgpy.tabbyfin.PIP_ACTION";
    private static final String PIP_EXTRA = "action";

    /** What the player offers for picture-in-picture (`pipParams`): whether there's a video, its aspect, whether it plays. */
    private boolean pipEnabled;
    private Rational pipAspect = new Rational(16, 9);
    private boolean pipPlaying;
    /** The buttons' names, in the app's language: back, play, pause, forward. */
    private String[] pipNames = {"Back", "Play", "Pause", "Forward"};
    private BroadcastReceiver pipButtons;
    /** The app is closing the picture itself (`closePip`), which isn't the user dismissing it. */
    private boolean closingPip;

    private ConnectivityManager connectivity;
    private ConnectivityManager.NetworkCallback networks;
    /** Whether a volume key's press went to the TV, so its release goes there too. */
    private boolean castVolume;
    /** The media stream's volume, which local playback follows instead of its own. */
    private AudioManager audio;
    private ContentObserver volumeObserver;
    /** The Settings.System row family AudioManager persists STREAM_MUSIC's volume to; no public constant. */
    private static final String VOLUME_MUSIC_SETTING = "volume_music";

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        // The app's surface is translucent and over the video's (VideoSurface): the video shows
        // wherever the app draws nothing. A media overlay sits above other SurfaceViews and
        // below the window. Set before the view is attached, which is after onCreate.
        mSurfaceView.getHolder().setFormat(PixelFormat.TRANSLUCENT);
        mSurfaceView.setZOrderMediaOverlay(true);
        // The player draws its own feedback; nothing on the surface should buzz the phone.
        mSurfaceView.setHapticFeedbackEnabled(false);
        // The hardware volume keys adjust the media stream even before a player has focused it,
        // and the app's own controls move that same stream: no separate player volume.
        setVolumeControlStream(AudioManager.STREAM_MUSIC);
        audio = (AudioManager) getSystemService(Context.AUDIO_SERVICE);
        volumeObserver = new ContentObserver(new Handler(Looper.getMainLooper())) {
            @Override
            public void onChange(boolean selfChange, Uri uri) {
                // OEMs persist per-output-device rows (volume_music_speaker, _bt_a2dp, …), so
                // the whole volume_music family counts; any other settings change doesn't.
                String row = uri == null ? null : uri.getLastPathSegment();
                if (row != null && row.startsWith(VOLUME_MUSIC_SETTING)) {
                    reportSystemVolume();
                }
            }
        };
        getContentResolver().registerContentObserver(Settings.System.CONTENT_URI, true, volumeObserver);
        reportSystemVolume();
        // Back goes back in the app while there's somewhere to go, then puts the app in the
        // background instead of closing it (see onDestroy).
        getOnBackPressedDispatcher().addCallback(this, new OnBackPressedCallback(true) {
            @Override
            public void handleOnBackPressed() {
                if (nativeGoesBack()) {
                    nativeBack();
                } else {
                    moveTaskToBack(true);
                }
            }
        });
        mSurfaceView.setOnKeyListener(this::onSurfaceKey);

        // The network downloads may use: reported now, then as it changes (a phone that drops
        // Wi-Fi for mobile data mid-download).
        connectivity = (ConnectivityManager) getSystemService(Context.CONNECTIVITY_SERVICE);
        nativeUnmetered(unmeteredNow());
        networks = new ConnectivityManager.NetworkCallback() {
            @Override
            public void onCapabilitiesChanged(Network network, NetworkCapabilities caps) {
                nativeUnmetered(unmetered(caps));
            }

            @Override
            public void onLost(Network network) {
                nativeUnmetered(false);
            }
        };
        connectivity.registerDefaultNetworkCallback(networks);

        pipButtons = new BroadcastReceiver() {
            @Override
            public void onReceive(Context context, Intent intent) {
                int action = intent.getIntExtra(PIP_EXTRA, -1);
                // Flip the play/pause icon now, even if the app draws no frame while out of sight.
                if (action == 0) {
                    pipPlaying = !pipPlaying;
                    applyPipParams();
                }
                nativePipAction(action);
            }
        };
        ContextCompat.registerReceiver(this, pipButtons, new IntentFilter(PIP_ACTION),
                ContextCompat.RECEIVER_NOT_EXPORTED);
    }

    /**
     * What the player page offers for picture-in-picture, whenever it changes: `enabled` while
     * it shows a video, its aspect as `width` over `height`, and whether it plays, with the
     * picture's buttons' names. While it plays, Android 12 and newer go into a picture by
     * themselves when the user leaves the app (older ones through `onUserLeaveHint`). Called by
     * Rust (`crates/app/src/android.rs`).
     */
    static void pipParams(Activity activity, String back, String play, String pause, String forward,
            int enabled, int width, int height, int playing) {
        MainActivity main = (MainActivity) activity;
        main.runOnUiThread(() -> {
            main.pipNames = new String[] {back, play, pause, forward};
            main.pipEnabled = enabled != 0;
            // Android refuses a picture wider or taller than 2.39:1.
            float aspect = Math.max(1 / 2.39f, Math.min(2.39f, width / (float) Math.max(height, 1)));
            main.pipAspect = new Rational(Math.round(aspect * 1000), 1000);
            main.pipPlaying = playing != 0;
            main.applyPipParams();
        });
    }

    /**
     * Closes the picture, when the player closes while it's up (the video ended): the app's pages
     * don't belong in it. The app goes to the background, as it was before the picture opened.
     * Called by Rust.
     */
    static void closePip(Activity activity) {
        MainActivity main = (MainActivity) activity;
        main.runOnUiThread(() -> {
            if (!main.isInPictureInPictureMode()) return;
            main.closingPip = true;
            main.moveTaskToBack(true);
        });
    }

    /** Reports the media stream's volume to Rust, in percent 0–100. */
    private void reportSystemVolume() {
        if (audio == null) return;
        int max = audio.getStreamMaxVolume(AudioManager.STREAM_MUSIC);
        if (max <= 0) return;
        int level = audio.getStreamVolume(AudioManager.STREAM_MUSIC);
        nativeSystemVolume(Math.round(level * 100f / max));
    }

    /** Sets the media stream's volume from Rust: `percent` is 0–100. */
    static void setSystemVolume(Activity activity, int percent) {
        MainActivity main = (MainActivity) activity;
        main.runOnUiThread(() -> {
            if (main.audio == null) return;
            int max = main.audio.getStreamMaxVolume(AudioManager.STREAM_MUSIC);
            if (max <= 0) return;
            int level = Math.max(0, Math.min(max, Math.round(percent * max / 100f)));
            if (main.audio.getStreamVolume(AudioManager.STREAM_MUSIC) == level) return;
            main.audio.setStreamVolume(AudioManager.STREAM_MUSIC, level, 0);
            main.reportSystemVolume();
        });
    }

    /** Goes into a picture now: the player's button. Called by Rust. */
    static void enterPip(Activity activity) {
        MainActivity main = (MainActivity) activity;
        main.runOnUiThread(main::enterPipNow);
    }

    private PictureInPictureParams pipParamsNow() {
        PictureInPictureParams.Builder params = new PictureInPictureParams.Builder()
                .setAspectRatio(pipAspect)
                .setActions(pipActions());
        if (Build.VERSION.SDK_INT >= 31) {
            params.setAutoEnterEnabled(pipEnabled && pipPlaying);
            // A video's picture is redrawn at the new size; a crossfade would blur it.
            params.setSeamlessResizeEnabled(false);
        }
        return params.build();
    }

    private void applyPipParams() {
        try {
            setPictureInPictureParams(pipParamsNow());
        } catch (IllegalStateException | IllegalArgumentException e) {
            // A device without picture-in-picture, or one that turned it off for the app.
        }
    }

    private void enterPipNow() {
        if (!pipEnabled || isInPictureInPictureMode()) return;
        try {
            enterPictureInPictureMode(pipParamsNow());
        } catch (IllegalStateException | IllegalArgumentException e) {
            // As above: the picture just doesn't open.
        }
    }

    /** The picture's buttons: back, play or pause, forward, by the player's skip step. */
    private List<RemoteAction> pipActions() {
        List<RemoteAction> actions = new ArrayList<>();
        actions.add(pipAction(1, android.R.drawable.ic_media_rew, pipNames[0]));
        if (pipPlaying) {
            actions.add(pipAction(0, android.R.drawable.ic_media_pause, pipNames[2]));
        } else {
            actions.add(pipAction(0, android.R.drawable.ic_media_play, pipNames[1]));
        }
        actions.add(pipAction(2, android.R.drawable.ic_media_ff, pipNames[3]));
        return actions;
    }

    private RemoteAction pipAction(int action, int icon, String title) {
        Intent intent = new Intent(PIP_ACTION).setPackage(getPackageName()).putExtra(PIP_EXTRA, action);
        PendingIntent pending = PendingIntent.getBroadcast(this, action, intent,
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
        return new RemoteAction(Icon.createWithResource(this, icon), title, title, pending);
    }

    /** Leaving the app while a video plays, before Android 12 (which enters by itself). */
    @Override
    protected void onUserLeaveHint() {
        super.onUserLeaveHint();
        if (Build.VERSION.SDK_INT < 31 && pipEnabled && pipPlaying) {
            enterPipNow();
        }
    }

    /**
     * A picture pauses the activity, and winit stops drawing and hears no resize while it's
     * paused, so the app would stay laid out for the full screen with the system showing its
     * corner, and the picture's buttons would wait for the app to come back. The app is still on
     * screen in a picture: it's told it's running again.
     */
    @Override
    protected void onPause() {
        super.onPause();
        if (isInPictureInPictureMode()) {
            resumeNative();
        }
    }

    /**
     * Tells the Rust app the activity runs, as GameActivity's own onResume does. Through the
     * handle's field: GameActivity 4.4.0's `getGameActivityNativeHandle` answers 0 while the
     * native side is alive (its check is the wrong way round).
     */
    private void resumeNative() {
        try {
            java.lang.reflect.Field handle = GameActivity.class.getDeclaredField("nativeHandle");
            handle.setAccessible(true);
            long value = handle.getLong(null);
            if (value != 0) onResumeNative(value);
        } catch (ReflectiveOperationException e) {
            // A GameActivity without the field: the picture stays as the app last drew it.
        }
    }

    /**
     * Into a picture or out of it. Closing the picture stops the activity before it comes out,
     * where opening the app again resumes it first, which is how the two are told apart.
     */
    @Override
    public void onPictureInPictureModeChanged(boolean inPip, Configuration newConfig) {
        super.onPictureInPictureModeChanged(inPip, newConfig);
        VideoSurface.setPip(inPip);
        // Most devices pause before they report the picture, when onPause can't tell yet: the
        // app is told it's running again here. Telling an app that runs is harmless.
        if (inPip) {
            resumeNative();
        }
        boolean dismissed = !inPip && !closingPip
                && !getLifecycle().getCurrentState().isAtLeast(Lifecycle.State.STARTED);
        if (!inPip) closingPip = false;
        nativePip(inPip, dismissed);
    }

    /** Whether the network in use is unmetered now; no network counts as metered. */
    private boolean unmeteredNow() {
        Network network = connectivity.getActiveNetwork();
        return network != null && unmetered(connectivity.getNetworkCapabilities(network));
    }

    /** Whether `caps` is a network downloads may use when they're allowed only over Wi-Fi. */
    private static boolean unmetered(NetworkCapabilities caps) {
        return caps != null && (caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED)
                || (Build.VERSION.SDK_INT >= 30
                        && caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_TEMPORARILY_NOT_METERED)));
    }

    /**
     * Key presses while the soft keyboard is up, in place of GameTextInput's own listener, which
     * types them and then restarts the keyboard's input: keyboards that send digits and Backspace
     * as key presses (FUTO, AOSP's) then fall back to their letters after every key. A press that
     * types or deletes a character is applied here the way a keyboard's own text is, and the rest
     * (Enter's action, arrows, Backspace with nothing before the cursor, which the app takes as a
     * key) goes on to GameTextInput.
     */
    private boolean onSurfaceKey(View view, int keyCode, KeyEvent event) {
        InputConnection input = mSurfaceView.onCreateInputConnection(null);
        if (input == null) {
            return false;
        }
        Editable text = input.getEditable();
        int start = Selection.getSelectionStart(text);
        int end = Selection.getSelectionEnd(text);
        boolean delete = keyCode == KeyEvent.KEYCODE_DEL && (start != end || start > 0);
        int typed = keyCode == KeyEvent.KEYCODE_ENTER || keyCode == KeyEvent.KEYCODE_NUMPAD_ENTER
                || event.isCtrlPressed() || event.isMetaPressed() ? 0 : event.getUnicodeChar();
        if (!delete && typed == 0) {
            return input.onKey(view, keyCode, event);
        }
        // The press did it; its release has nothing left to do.
        if (event.getAction() != KeyEvent.ACTION_DOWN) {
            return true;
        }
        input.beginBatchEdit();
        input.finishComposingText();
        if (delete && start == end) {
            input.deleteSurroundingTextInCodePoints(1, 0);
        } else {
            input.commitText(delete ? "" : new String(Character.toChars(typed)), 1);
        }
        input.endBatchEdit();
        // The keyboard sent a key rather than text, so it learns where the cursor went from here.
        InputMethodManager keyboard = (InputMethodManager) getSystemService(Context.INPUT_METHOD_SERVICE);
        keyboard.updateSelection(view, Selection.getSelectionStart(text), Selection.getSelectionEnd(text),
                BaseInputConnection.getComposingSpanStart(text), BaseInputConnection.getComposingSpanEnd(text));
        return true;
    }

    /**
     * The volume keys while casting: they move the TV's volume instead of the phone's, and the
     * casting player's volume bar follows what the TV reports. Otherwise Android's own volume UI
     * has them, as it does for every other app.
     */
    @Override
    public boolean dispatchKeyEvent(KeyEvent event) {
        int keyCode = event.getKeyCode();
        if (keyCode != KeyEvent.KEYCODE_VOLUME_UP && keyCode != KeyEvent.KEYCODE_VOLUME_DOWN) {
            return super.dispatchKeyEvent(event);
        }
        if (event.getAction() == KeyEvent.ACTION_UP) {
            if (!castVolume) {
                return super.dispatchKeyEvent(event);
            }
            castVolume = false;
            return true;
        }
        if (event.getAction() != KeyEvent.ACTION_DOWN) {
            return super.dispatchKeyEvent(event);
        }
        // Held keys arrive as repeated presses: each one is a step, as on the player's volume.
        castVolume = nativeCastVolume(keyCode == KeyEvent.KEYCODE_VOLUME_UP ? 1 : -1);
        return castVolume || super.dispatchKeyEvent(event);
    }

    /**
     * The Rust app runs once per process: eframe can't start its event loop twice, and winit
     * doesn't end it when the activity goes, so a new activity in this process would never draw.
     * The process ends with the activity instead; the config and the session are saved as they
     * change, so the next launch starts afresh where this one was. A change of the system's
     * settings must not end it (the page stack and the playback would go with it), so the
     * manifest's `configChanges` lists what the app takes on itself and the activity isn't
     * recreated for those at all.
     *
     * No `super.onDestroy()`: GameActivity's waits for the native thread to end, which winit's
     * event loop never does, so the main thread would hang there and this exit never be reached.
     */
    @Override
    protected void onDestroy() {
        if (networks != null) connectivity.unregisterNetworkCallback(networks);
        networks = null;
        if (pipButtons != null) unregisterReceiver(pipButtons);
        pipButtons = null;
        if (volumeObserver != null) getContentResolver().unregisterContentObserver(volumeObserver);
        volumeObserver = null;
        System.exit(0);
    }

    @Override
    public WindowInsetsCompat onApplyWindowInsets(View view, WindowInsetsCompat insets) {
        WindowInsetsCompat result = super.onApplyWindowInsets(view, insets);
        Insets bars = insets.getInsets(
                WindowInsetsCompat.Type.systemBars() | WindowInsetsCompat.Type.displayCutout());
        Insets keyboard = insets.getInsets(WindowInsetsCompat.Type.ime());
        nativeInsets(bars.left, bars.top, bars.right, bars.bottom, keyboard.bottom);
        return result;
    }

    /**
     * Called through android-activity's `set_ime_editor_info` when the focused field's kind
     * changes (a password field). The keyboard reads the new kind only when its input restarts.
     */
    @Override
    public void setImeEditorInfoFields(int inputType, int actionId, int imeOptions) {
        super.setImeEditorInfoFields(inputType, actionId, imeOptions);
        runOnUiThread(() -> {
            InputMethodManager keyboard = (InputMethodManager) getSystemService(Context.INPUT_METHOD_SERVICE);
            keyboard.restartInput(mSurfaceView);
        });
    }

    @Override
    public void onEditorAction(int action) {
        super.onEditorAction(action);
        nativeEditorAction();
    }

    /** The Wi-Fi multicast lock discovery holds; null until the first browse. */
    private static WifiManager.MulticastLock multicast;

    /**
     * Takes the Wi-Fi multicast lock while the app browses for cast devices: without it Android
     * drops the multicast packets mDNS is made of, so no TV is ever found. Called by Rust when
     * discovery starts, and released when it ends (sign-in, sign-out, quitting).
     */
    static void acquireMulticastLock(Activity activity) {
        if (multicast == null) {
            WifiManager wifi = (WifiManager) activity.getApplicationContext()
                    .getSystemService(Context.WIFI_SERVICE);
            if (wifi == null) {
                return;
            }
            multicast = wifi.createMulticastLock("tabbyfin-cast");
            // Counted: each signed-in session holds it once, and two overlap while an account
            // is added or a session goes back online, so one letting go mustn't end the other's.
            multicast.setReferenceCounted(true);
        }
        multicast.acquire();
    }

    /** Gives back one session's hold; the lock goes when no session is discovering any more. */
    static void releaseMulticastLock(Activity activity) {
        if (multicast != null && multicast.isHeld()) {
            multicast.release();
        }
    }

    /**
     * The status and navigation bar icons: dark over the app's light theme, light over the dark
     * one. Called by Rust when the theme changes (`crates/app/src/android.rs`).
     */
    static void setLightSystemBars(Activity activity, boolean light) {
        activity.runOnUiThread(() -> {
            Window window = activity.getWindow();
            WindowInsetsControllerCompat bars = WindowCompat.getInsetsController(window, window.getDecorView());
            bars.setAppearanceLightStatusBars(light);
            bars.setAppearanceLightNavigationBars(light);
        });
    }

    @Override
    public void stateChanged(State newState, boolean dismissed) {
        super.stateChanged(newState, dismissed);
        nativeTextChanged();
    }
}
