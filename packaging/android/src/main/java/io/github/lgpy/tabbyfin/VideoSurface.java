package io.github.lgpy.tabbyfin;

import android.app.Activity;
import android.content.Context;
import android.content.pm.ActivityInfo;
import android.provider.Settings;
import android.view.Gravity;
import android.view.Surface;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import android.view.View;
import android.view.ViewGroup;
import android.view.Window;
import android.view.WindowManager;
import android.widget.FrameLayout;
import androidx.core.view.WindowCompat;
import androidx.core.view.WindowInsetsCompat;
import androidx.core.view.WindowInsetsControllerCompat;

/**
 * The SurfaceView the player draws into: under the app's own surface, which stays transparent
 * over it (MainActivity makes GameActivity's surface a translucent media overlay). There's one,
 * shown while a player plays; Rust places it where the player page shows the video
 * (`crates/player/src/android.rs`) and is told when its surface comes and goes.
 *
 * Everything runs on the UI thread, in the order Rust asked for it: a player's hide and the next
 * one's show can come back to back.
 */
final class VideoSurface implements SurfaceHolder.Callback {
    private static Activity activity;
    private static VideoSurface shown;
    /** Where it goes, in window pixels: left, top, width, height. Kept across show/hide. */
    private static int[] place = {0, 0, 1, 1};
    /** How the picture is fitted into the place when Media3 draws into this surface. */
    static final int ASPECT_FIT = 0, ASPECT_FILL = 1, ASPECT_STRETCH = 2, ASPECT_WIDESCREEN = 3, ASPECT_STANDARD = 4;
    /** The source video's display size in pixels, its pixel ratio and rotation applied; 0 until Media3 reports it. */
    private static int videoWidth, videoHeight;
    private static int aspectMode = ASPECT_FIT;
    /** Whether the activity is in picture-in-picture: the surface lays out in that window's content. */
    private static boolean pip;

    private final SurfaceView view;
    private final ViewGroup parent;
    private final View.OnLayoutChangeListener parentLayout = (v, left, top, right, bottom, oldLeft, oldTop, oldRight, oldBottom) -> {
        if (pip) relayout();
    };

    private VideoSurface() {
        view = new SurfaceView(activity);
        view.getHolder().addCallback(this);
        View content = activity.findViewById(android.R.id.content);
        parent = content instanceof ViewGroup ? (ViewGroup) content : null;
        if (parent != null) {
            parent.addOnLayoutChangeListener(parentLayout);
        }
        activity.addContentView(view, layout());
    }

    /**
     * Shows the surface. Called by Rust, on any thread. When it's already up (the previous
     * player hasn't hidden it yet, as one skipped to the next item is dropped after its
     * successor starts), the new player is handed the surface that exists, since no
     * `surfaceCreated` is coming for it.
     */
    static void show(Context context) {
        Activity activity = (Activity) context;
        VideoSurface.activity = activity;
        activity.runOnUiThread(() -> {
            // A new player starts at Fit, with no video size yet and no fixed buffer left over.
            videoWidth = 0;
            videoHeight = 0;
            aspectMode = ASPECT_FIT;
            if (shown == null) {
                shown = new VideoSurface();
                return;
            }
            applyBufferSize();
            relayout();
            SurfaceHolder holder = shown.view.getHolder();
            if (!holder.getSurface().isValid()) return;
            nativeSurface(holder.getSurface());
            nativeSurfaceSize(holder.getSurfaceFrame().width(), holder.getSurfaceFrame().height());
        });
    }

    /** Takes it away; the player is told the surface is gone first. Called by Rust, for the player the surface is shown for. */
    static void hide() {
        if (activity == null) return;
        activity.runOnUiThread(() -> {
            videoWidth = 0;
            videoHeight = 0;
            aspectMode = ASPECT_FIT;
            pip = false;
            if (shown == null) return;
            applyBufferSize();
            if (shown.parent != null) {
                shown.parent.removeOnLayoutChangeListener(shown.parentLayout);
            }
            if (shown.view.getParent() instanceof ViewGroup) {
                ((ViewGroup) shown.view.getParent()).removeView(shown.view);
            }
            shown = null;
        });
    }

    /**
     * The window while the player page is open (`on`), from its first item to its last: the
     * screen kept on, landscape (either way up, by the sensor) and the system bars hidden until
     * swiped in. Closing it undoes that and gives the brightness back to the system. Called by
     * Rust.
     */
    static void watching(Activity activity, boolean on) {
        VideoSurface.activity = activity;
        activity.runOnUiThread(() -> {
            Window window = activity.getWindow();
            WindowInsetsControllerCompat bars = WindowCompat.getInsetsController(window, window.getDecorView());
            if (on) {
                window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
                activity.setRequestedOrientation(ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE);
                bars.setSystemBarsBehavior(WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
                bars.hide(WindowInsetsCompat.Type.systemBars());
                cutout(window, WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES);
            } else {
                cutout(window, WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_DEFAULT);
                window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
                activity.setRequestedOrientation(ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED);
                // The icons' own light or dark appearance (MainActivity.setLightSystemBars) is
                // the window's, and stays as it was across hiding and showing the bars.
                bars.show(WindowInsetsCompat.Type.systemBars());
                applyBrightness(window, WindowManager.LayoutParams.BRIGHTNESS_OVERRIDE_NONE);
            }
        });
    }

    /**
     * Whether the window draws into the display cutout: the player's video runs under it in
     * landscape (`SHORT_EDGES`), while its controls keep to the insets Rust is told of. Android
     * 15 and newer always draw there at this target SDK; 9 to 14 need asking, and 8 has no
     * cutouts.
     */
    private static void cutout(Window window, int mode) {
        if (android.os.Build.VERSION.SDK_INT < android.os.Build.VERSION_CODES.P) return;
        WindowManager.LayoutParams attributes = window.getAttributes();
        attributes.layoutInDisplayCutoutMode = mode;
        window.setAttributes(attributes);
    }

    /**
     * The window's brightness from 0 to 1: its own while the player set one, else the system's
     * (its 0–255 setting, which on most phones maps to the panel along a curve, so a drag
     * starting from it may jump a little). Called by Rust.
     */
    static float brightness(Activity activity) {
        float own = activity.getWindow().getAttributes().screenBrightness;
        if (own >= 0) return own;
        try {
            return Settings.System.getInt(activity.getContentResolver(), Settings.System.SCREEN_BRIGHTNESS) / 255f;
        } catch (Settings.SettingNotFoundException e) {
            return 0.5f;
        }
    }

    /** Sets the window's brightness, from 0 to 1, until the player closes. Called by Rust. */
    static void setBrightness(Activity activity, float value) {
        activity.runOnUiThread(() -> applyBrightness(activity.getWindow(), value));
    }

    private static void applyBrightness(Window window, float value) {
        WindowManager.LayoutParams attributes = window.getAttributes();
        attributes.screenBrightness = value;
        window.setAttributes(attributes);
    }

    /** Puts it at this rectangle of the window, in pixels. Called by Rust. */
    static void place(int left, int top, int width, int height) {
        if (activity == null) return;
        activity.runOnUiThread(() -> {
            place = new int[] {left, top, Math.max(width, 1), Math.max(height, 1)};
            relayout();
        });
    }

    /** The source video's display size in pixels, pixel ratio and rotation applied. Called by Media3Bridge. */
    static void setVideoSize(int width, int height) {
        if (activity == null) return;
        activity.runOnUiThread(() -> {
            videoWidth = width;
            videoHeight = height;
            applyBufferSize();
            relayout();
        });
    }

    /** The aspect mode Fit, Fill, Stretch, Widescreen or Standard. Called by Media3Bridge. */
    static void setAspectMode(int mode) {
        if (activity == null) return;
        activity.runOnUiThread(() -> {
            aspectMode = mode;
            applyBufferSize();
            relayout();
        });
    }

    /** The activity entered or left picture-in-picture. Called by MainActivity. */
    static void setPip(boolean on) {
        if (activity == null) {
            pip = on;
            return;
        }
        activity.runOnUiThread(() -> {
            pip = on;
            relayout();
        });
    }

    /** The width over height the surface is fitted at, or 0 to fill the whole place. */
    private static float targetAspect() {
        switch (aspectMode) {
            case ASPECT_FIT:
                return videoHeight > 0 ? videoWidth / (float) videoHeight : 0;
            case ASPECT_WIDESCREEN:
                return 16f / 9f;
            case ASPECT_STANDARD:
                return 4f / 3f;
            default:
                return 0f;
        }
    }

    /**
     * The buffer Media3 scales the picture into. The modes that stretch the picture to the
     * view's shape (Stretch, and the forced 16:9 and 4:3) keep the buffer at the video's own
     * size: ScaleToFit then fills the buffer exactly, and the compositor's scaling of the
     * buffer to the view does the stretching. With the buffer at the view's size instead,
     * ScaleToFit would fit the picture into the view's shape and letterbox it, which is what
     * put bars inside the picture-in-picture window. Fit and Fill keep the buffer at the
     * view's size: Fit's view already has the video's shape, and Fill crops in the buffer.
     * mpv sets no mode and reports no size, so its buffer stays the view's and it fits the
     * picture itself, as before.
     */
    private static void applyBufferSize() {
        if (shown == null) return;
        SurfaceHolder holder = shown.view.getHolder();
        boolean stretches = aspectMode == ASPECT_STRETCH || aspectMode == ASPECT_WIDESCREEN
                || aspectMode == ASPECT_STANDARD;
        if (stretches && videoWidth > 0 && videoHeight > 0) {
            holder.setFixedSize(videoWidth, videoHeight);
        } else {
            holder.setSizeFromLayout();
        }
    }

    private static void relayout() {
        if (shown != null) shown.view.setLayoutParams(layout());
    }

    /** The place, or the largest rectangle of the chosen aspect centred in it. */
    private static FrameLayout.LayoutParams layout() {
        int left = 0, top = 0, width, height;
        if (pip && shown != null && shown.parent != null
                && shown.parent.getWidth() > 0 && shown.parent.getHeight() > 0) {
            // The picture window sizes itself, not through Rust's place: fill its content, then
            // fit the chosen aspect inside it.
            width = shown.parent.getWidth();
            height = shown.parent.getHeight();
        } else if (pip) {
            return new FrameLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT);
        } else {
            left = place[0];
            top = place[1];
            width = place[2];
            height = place[3];
        }
        float aspect = targetAspect();
        if (aspect > 0) {
            if (width > height * aspect) {
                int fitted = Math.max(Math.round(height * aspect), 1);
                left += (width - fitted) / 2;
                width = fitted;
            } else {
                int fitted = Math.max(Math.round(width / aspect), 1);
                top += (height - fitted) / 2;
                height = fitted;
            }
        }
        FrameLayout.LayoutParams params = new FrameLayout.LayoutParams(width, height, Gravity.TOP | Gravity.START);
        params.leftMargin = left;
        params.topMargin = top;
        return params;
    }

    @Override
    public void surfaceCreated(SurfaceHolder holder) {
        nativeSurface(holder.getSurface());
    }

    @Override
    public void surfaceChanged(SurfaceHolder holder, int format, int width, int height) {
        nativeSurfaceSize(width, height);
    }

    @Override
    public void surfaceDestroyed(SurfaceHolder holder) {
        nativeSurface(null);
    }

    /** The surface exists, or (null) is going away: the player stops drawing before this returns. */
    private static native void nativeSurface(Surface surface);

    /** The surface's size now: mpv has to be told, or its picture is squashed into the new shape. */
    private static native void nativeSurfaceSize(int width, int height);
}
