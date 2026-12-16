package com.paperlane.reader;

import android.content.Intent;
import android.database.Cursor;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Color;
import android.graphics.Insets;
import android.net.Uri;
import android.os.Bundle;
import android.provider.OpenableColumns;
import android.util.DisplayMetrics;
import android.view.View;
import android.view.WindowManager;

import androidx.activity.result.ActivityResult;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;
import androidx.core.view.WindowCompat;
import androidx.core.view.WindowInsetsCompat;
import androidx.core.view.WindowInsetsControllerCompat;

import com.google.androidgamesdk.GameActivity;

import java.io.ByteArrayOutputStream;
import java.io.InputStream;

/**
 * Hosts the Rust viewer (libpaperlane_core.so) and handles the Android side of opening PDFs:
 * the system document picker and "Open with" intents both hand the file's name and bytes
 * back to Rust through nativeOnPdfPicked. The camera scanner hands each photo back the same
 * way, through nativeOnScanPhoto.
 */
public class MainActivity extends GameActivity {

    static {
        System.loadLibrary("paperlane_core");
    }

    private static final int REQUEST_PDF = 4107;

    private static native void nativeOnPdfPicked(String name, byte[] data);

    private static native void nativeOnScanPhoto(String name, int width, int height, byte[] data);

    private static native void nativeOnSafeAreaInsets(float top, float left, float right, float bottom);

    /** Camera capture results arrive here; each JPEG is handed to Rust as it completes. */
    private ActivityResultLauncher<Intent> cameraLauncher;

    /**
     * Keeps the window edge to edge but transparent, so the reader still runs under the status
     * bar and camera cutout while the bars themselves stay visible. Whatever space they reach
     * is sent to Rust so the top and bottom bars can sit clear of them.
     */
    private void styleSystemUI() {
        getWindow().getAttributes().layoutInDisplayCutoutMode =
                WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS;
        getWindow().setStatusBarColor(Color.TRANSPARENT);
        getWindow().setNavigationBarColor(Color.TRANSPARENT);
        View decorView = getWindow().getDecorView();
        WindowInsetsControllerCompat controller =
                new WindowInsetsControllerCompat(getWindow(), decorView);
        controller.show(WindowInsetsCompat.Type.systemBars());
        controller.show(WindowInsetsCompat.Type.displayCutout());
        controller.setSystemBarsBehavior(
                WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
    }

    /** Converts pixel insets to egui points (1 point = 1 mdpi pixel) and hands them to Rust.
     *  The rounded screen corners and the gesture area are included, so the reader's bars
     *  sit clear of the round edges and the bottom controls stay reachable. */
    private void reportSafeArea(android.view.WindowInsets insets) {
        Insets pixels = insets.getInsets(
                WindowInsetsCompat.Type.systemBars()
                        | WindowInsetsCompat.Type.displayCutout()
                        | WindowInsetsCompat.Type.tappableElement());
        float ratio = 1f;
        try {
            DisplayMetrics metrics = new DisplayMetrics();
            getWindowManager().getDefaultDisplay().getMetrics(metrics);
            if (metrics.density > 0f) {
                ratio = metrics.density;
            }
        } catch (Exception ignored) {
            // Fall back to a 1:1 mapping; only the exact padding differs.
        }
        nativeOnSafeAreaInsets(
                pixels.top / ratio,
                pixels.left / ratio,
                pixels.right / ratio,
                pixels.bottom / ratio);
    }

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        WindowCompat.setDecorFitsSystemWindows(getWindow(), false);
        styleSystemUI();
        super.onCreate(savedInstanceState);
        getWindow().getDecorView().setOnApplyWindowInsetsListener((view, insets) -> {
            reportSafeArea(insets);
            return insets;
        });
        cameraLauncher = registerForActivityResult(
                new ActivityResultContracts.StartActivityForResult(), this::onCameraResult);
        handleIncomingIntent(getIntent());
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        handleIncomingIntent(intent);
    }

    @Override
    protected void onResume() {
        super.onResume();
        styleSystemUI();
        // Report the insets again: returning from the scanner or another app can change
        // them, and the bars must stay clear of the round corners and the controls.
        View decorView = getWindow().getDecorView();
        decorView.post(() -> reportSafeArea(decorView.getRootWindowInsets()));
    }

    /** Called from Rust when the person taps Open; shows Android's PDF document picker. */
    public void openPdfPicker() {
        runOnUiThread(() -> {
            try {
                Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
                intent.addCategory(Intent.CATEGORY_OPENABLE);
                intent.setType("application/pdf");
                intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
                startActivityForResult(intent, REQUEST_PDF);
            } catch (Exception first) {
                try {
                    Intent fallback = new Intent(Intent.ACTION_GET_CONTENT);
                    fallback.addCategory(Intent.CATEGORY_OPENABLE);
                    fallback.setType("application/pdf");
                    startActivityForResult(Intent.createChooser(fallback, "Open a PDF"), REQUEST_PDF);
                } catch (Exception ignored) {
                    // No document picker available on this device; nothing else to try.
                }
            }
        });
    }

    /** Called from Rust when the person taps the scan button: opens the phone's camera. */
    public void openCamera() {
        runOnUiThread(() -> {
            try {
                Intent intent = new Intent(this, CameraScanActivity.class);
                startActivity(intent);
            } catch (Exception ignored) {
                // No camera activity available; the reader simply carries on.
            }
        });
    }

    /** Hands a captured photo to the Rust reader through the JNI bridge. */
    static void deliverScan(String name, byte[] jpeg, int width, int height) {
        // The queue in android_bridge.rs takes it from here; the JNI export below is the
        // single entry point both the live scanner and the system camera use.
        nativeOnScanPhoto(name, width, height, jpeg);
    }

    /** Called from Rust when the person taps "Open download page" in the Updates dialog. */
    public void openReleasePage(String url) {
        runOnUiThread(() -> {
            try {
                if (url != null && url.startsWith("https://")) {
                    Intent browser = new Intent(Intent.ACTION_VIEW, Uri.parse(url));
                    browser.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
                    startActivity(browser);
                }
            } catch (Exception ignored) {
                // No browser available; the release address is still shown in the dialog.
            }
        });
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (requestCode == REQUEST_PDF && resultCode == RESULT_OK && data != null) {
            Uri uri = data.getData();
            if (uri != null) {
                deliverUri(uri);
            }
        }
    }

    /**
     * Receives the camera's answer. The photo comes back either as a full-size bitmap under
     * the data intent's extras or as a small thumbnail; whichever arrives, it is encoded as a
     * JPEG and handed to Rust, which turns scans into a PDF.
     */
    private void onCameraResult(ActivityResult result) {
        if (result.getResultCode() != RESULT_OK || result.getData() == null) {
            return;
        }
        Intent data = result.getData();
        Bundle extras = data.getExtras();
        Bitmap bitmap = null;
        if (extras != null) {
            Object image = extras.get("data");
            if (image instanceof Bitmap) {
                bitmap = (Bitmap) image;
            }
        }
        if (bitmap == null) {
            return;
        }
        Bitmap shot = bitmap;
        new Thread(() -> {
            try {
                ByteArrayOutputStream out = new ByteArrayOutputStream();
                shot.compress(Bitmap.CompressFormat.JPEG, 92, out);
                byte[] jpeg = out.toByteArray();
                String name = "Scan " + System.currentTimeMillis() / 1000 + ".pdf";
                nativeOnScanPhoto(name, shot.getWidth(), shot.getHeight(), jpeg);
            } catch (Exception ignored) {
                // A bad frame simply becomes no page; the reader carries on.
            }
        }).start();
    }

    private void handleIncomingIntent(Intent intent) {
        if (intent == null || !Intent.ACTION_VIEW.equals(intent.getAction())) {
            return;
        }
        Uri uri = intent.getData();
        if (uri != null) {
            deliverUri(uri);
        }
    }

    /** Reads the chosen PDF off the UI thread and hands its display name and bytes to Rust. */
    private void deliverUri(Uri uri) {
        new Thread(() -> {
            try (InputStream in = getContentResolver().openInputStream(uri);
                 ByteArrayOutputStream out = new ByteArrayOutputStream()) {
                if (in == null) {
                    return;
                }
                byte[] buffer = new byte[65536];
                int read;
                while ((read = in.read(buffer)) > 0) {
                    out.write(buffer, 0, read);
                }
                nativeOnPdfPicked(displayName(uri), out.toByteArray());
            } catch (Exception ignored) {
                // Unreadable or revoked document: the viewer simply stays on the current page.
            }
        }).start();
    }

    private String displayName(Uri uri) {
        String name = null;
        if ("content".equals(uri.getScheme())) {
            try (Cursor cursor = getContentResolver().query(
                    uri, new String[]{OpenableColumns.DISPLAY_NAME}, null, null, null)) {
                if (cursor != null && cursor.moveToFirst()) {
                    int index = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME);
                    if (index >= 0) {
                        name = cursor.getString(index);
                    }
                }
            } catch (Exception ignored) {
                // Fall back to the last path segment below.
            }
        }
        if (name == null || name.trim().isEmpty()) {
            String last = uri.getLastPathSegment();
            name = (last == null || last.trim().isEmpty()) ? "Document.pdf" : last;
        }
        return name;
    }
}