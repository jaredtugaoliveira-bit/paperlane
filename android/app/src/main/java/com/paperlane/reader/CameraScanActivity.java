package com.paperlane.reader;

import android.content.Intent;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.Rect;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.provider.MediaStore;
import android.util.DisplayMetrics;
import android.util.Size;
import android.view.View;
import android.view.WindowManager;

import androidx.activity.result.ActivityResult;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;
import androidx.annotation.NonNull;
import androidx.annotation.OptIn;
import androidx.appcompat.app.AppCompatActivity;
import androidx.camera.core.CameraSelector;
import androidx.camera.core.ExperimentalGetImage;
import androidx.camera.core.ImageAnalysis;
import androidx.camera.core.ImageCapture;
import androidx.camera.core.ImageCaptureException;
import androidx.camera.core.ImageProxy;
import androidx.camera.core.Preview;
import androidx.camera.lifecycle.ProcessCameraProvider;
import androidx.camera.view.PreviewView;
import androidx.core.content.ContextCompat;

import com.google.common.util.concurrent.ListenableFuture;

import java.io.ByteArrayOutputStream;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * The live scanner: shows the camera's preview, draws the detected paper's edge over it,
 * and takes the photo by itself once the detection is confident and steady. The captured
 * full-resolution JPEG is handed back to the reader through MainActivity's JNI bridge.
 */
public class CameraScanActivity extends AppCompatActivity {

    /** What the Rust side reports back for one preview frame. */
    private static class DetectionResult {
        final float[] corners = new float[8];
        final float confidence;
        final boolean found;
        final int frameWidth;
        final int frameHeight;

        DetectionResult(float[] corners, float confidence, boolean found, int frameWidth, int frameHeight) {
            System.arraycopy(corners, 0, this.corners, 0, 8);
            this.confidence = confidence;
            this.found = found;
            this.frameWidth = frameWidth;
            this.frameHeight = frameHeight;
        }
    }

    private PreviewView previewView;
    private EdgeOverlay overlay;
    private ImageCapture imageCapture;
    private final ExecutorService analysisExecutor = Executors.newSingleThreadExecutor();
    private final ExecutorService captureExecutor = Executors.newSingleThreadExecutor();
    private final Handler mainHandler = new Handler(Looper.getMainLooper());
    private ActivityResultLauncher<Intent> cameraLauncher;

    /** The last detection, read by the overlay each frame. */
    private volatile DetectionResult lastDetection =
            new DetectionResult(new float[8], 0f, false, 0, 0);

    /** How long the detection must stay confident before the photo is taken. */
    private static final long STABLE_MS = 700;
    /** The confidence at which auto-capture fires. */
    private static final float CONFIDENT = 0.55f;
    private Runnable autoCaptureTask;

    /** Asks for the camera permission once, then starts the preview. A denied permission
     *  falls back to the system camera, so the person is never stuck on a black screen. */
    private void ensureCameraPermission() {
        if (ContextCompat.checkSelfPermission(this, android.Manifest.permission.CAMERA)
                == android.content.pm.PackageManager.PERMISSION_GRANTED) {
            startCamera();
            return;
        }
        registerForActivityResult(
                new ActivityResultContracts.RequestPermission(),
                granted -> {
                    if (granted) {
                        startCamera();
                    } else {
                        // No camera permission: fall back to the system camera app.
                        try {
                            Intent intent = new Intent(MediaStore.ACTION_IMAGE_CAPTURE);
                            cameraLauncher.launch(intent);
                        } catch (Exception ignored) {
                            finish();
                        }
                    }
                })
            .launch(android.Manifest.permission.CAMERA);
    }

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);

        previewView = new PreviewView(this);
        previewView.setScaleType(PreviewView.ScaleType.FIT_CENTER);
        overlay = new EdgeOverlay(this);
        android.widget.FrameLayout root = new android.widget.FrameLayout(this);
        root.addView(previewView, new android.widget.FrameLayout.LayoutParams(
                android.widget.FrameLayout.LayoutParams.MATCH_PARENT,
                android.widget.FrameLayout.LayoutParams.MATCH_PARENT));
        root.addView(overlay, new android.widget.FrameLayout.LayoutParams(
                android.widget.FrameLayout.LayoutParams.MATCH_PARENT,
                android.widget.FrameLayout.LayoutParams.MATCH_PARENT));
        setContentView(root);

        cameraLauncher = registerForActivityResult(
                new ActivityResultContracts.StartActivityForResult(), this::onCaptureResult);

        ensureCameraPermission();
    }

    @OptIn(markerClass = ExperimentalGetImage.class)
    private void startCamera() {
        ListenableFuture<ProcessCameraProvider> providerFuture =
                ProcessCameraProvider.getInstance(this);
        providerFuture.addListener(() -> {
            try {
                ProcessCameraProvider provider = providerFuture.get();
                provider.unbindAll();

                // The live preview.
                Preview preview = new Preview.Builder().build();
                preview.setSurfaceProvider(previewView.getSurfaceProvider());

                // The still photo: full resolution, so the scan is never pixelated.
                imageCapture = new ImageCapture.Builder()
                        .setCaptureMode(ImageCapture.CAPTURE_MODE_MINIMIZE_LATENCY)
                        .build();

                // The analysis stream: small frames, each run through the Rust detector.
                ImageAnalysis analysis = new ImageAnalysis.Builder()
                        .setTargetResolution(new Size(640, 480))
                        .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
                        .build();
                analysis.setAnalyzer(analysisExecutor, this::analyseFrame);

                provider.bindToLifecycle(
                        this,
                        CameraSelector.DEFAULT_BACK_CAMERA,
                        preview,
                        imageCapture,
                        analysis);
            } catch (Exception ignored) {
                // No camera available; the button below still works through the system app.
            }
        }, ContextCompat.getMainExecutor(this));
    }

    /** Runs one preview frame through the Rust detector and updates the overlay. */
    private void analyseFrame(@NonNull ImageProxy frame) {
        Bitmap bitmap = frame.toBitmap();
        frame.close();
        if (bitmap == null) {
            return;
        }
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        bitmap.compress(Bitmap.CompressFormat.JPEG, 80, out);
        byte[] jpeg = out.toByteArray();

        float[] numbers = nativeDetectFrame(jpeg, bitmap.getWidth(), bitmap.getHeight());
        DetectionResult result;
        if (numbers != null && numbers.length >= 10 && numbers[0] > 0.5f) {
            float[] corners = new float[8];
            System.arraycopy(numbers, 1, corners, 0, 8);
            result = new DetectionResult(corners, numbers[9], true, bitmap.getWidth(), bitmap.getHeight());
        } else {
            result = new DetectionResult(new float[8], 0f, false, bitmap.getWidth(), bitmap.getHeight());
        }
        lastDetection = result;

        mainHandler.post(() -> {
            overlay.setDetection(result);
            overlay.invalidate();
            maybeAutoCapture(result);
        });
    }

    /**
     * Auto-capture: once the detection has been confident and steady for a moment, take
     * the full-resolution photo without being asked.
     */
    private void maybeAutoCapture(DetectionResult result) {
        if (!result.found || result.confidence < CONFIDENT) {
            if (autoCaptureTask != null) {
                mainHandler.removeCallbacks(autoCaptureTask);
                autoCaptureTask = null;
            }
            return;
        }
        if (autoCaptureTask != null) {
            return; // Already waiting; the timer is running.
        }
        autoCaptureTask = () -> {
            autoCaptureTask = null;
            if (imageCapture != null) {
                captureStill();
            }
        };
        mainHandler.postDelayed(autoCaptureTask, STABLE_MS);
    }

    /** Takes the still photo and returns it to the reader through MainActivity. */
    private void captureStill() {
        if (imageCapture == null) {
            return;
        }
        imageCapture.takePicture(captureExecutor, new ImageCapture.OnImageCapturedCallback() {
            @Override
            public void onCaptureSuccess(@NonNull ImageProxy image) {
                Bitmap bitmap = image.toBitmap();
                image.close();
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
                        MainActivity.deliverScan(name, jpeg, shot.getWidth(), shot.getHeight());
                    } catch (Exception ignored) {
                        // A bad frame simply becomes no page; the reader carries on.
                    }
                    finish();
                }).start();
            }

            @Override
            public void onError(@NonNull ImageCaptureException error) {
                // Fall back to the system camera so the person is never stuck.
                runOnUiThread(() -> {
                    try {
                        Intent intent = new Intent(MediaStore.ACTION_IMAGE_CAPTURE);
                        cameraLauncher.launch(intent);
                    } catch (Exception ignored) {
                        finish();
                    }
                });
            }
        });
    }

    /** The system camera's answer, when the fallback path is used. */
    private void onCaptureResult(ActivityResult result) {
        if (result.getResultCode() != RESULT_OK || result.getData() == null) {
            finish();
            return;
        }
        Bitmap bitmap = null;
        if (result.getData().getExtras() != null) {
            Object image = result.getData().getExtras().get("data");
            if (image instanceof Bitmap) {
                bitmap = (Bitmap) image;
            }
        }
        if (bitmap == null) {
            finish();
            return;
        }
        Bitmap shot = bitmap;
        new Thread(() -> {
            try {
                ByteArrayOutputStream out = new ByteArrayOutputStream();
                shot.compress(Bitmap.CompressFormat.JPEG, 92, out);
                byte[] jpeg = out.toByteArray();
                String name = "Scan " + System.currentTimeMillis() / 1000 + ".pdf";
                MainActivity.deliverScan(name, jpeg, shot.getWidth(), shot.getHeight());
            } catch (Exception ignored) {
                // A bad frame simply becomes no page; the reader carries on.
            }
            finish();
        }).start();
    }

    /**
     * Draws the detected paper's edge over the camera preview: a bright outline around
     * the four corners the Rust detector found, plus a soft fill while it is confident.
     */
    private static class EdgeOverlay extends View {
        private final Paint linePaint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint fillPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private DetectionResult detection;

        EdgeOverlay(android.content.Context context) {
            super(context);
            linePaint.setStyle(Paint.Style.STROKE);
            linePaint.setStrokeWidth(6f);
            linePaint.setColor(Color.argb(230, 255, 148, 56));
            fillPaint.setStyle(Paint.Style.FILL);
            fillPaint.setColor(Color.argb(40, 255, 148, 56));
        }

        void setDetection(DetectionResult detection) {
            this.detection = detection;
        }

        @Override
        protected void onDraw(Canvas canvas) {
            super.onDraw(canvas);
            DetectionResult current = detection;
            if (current == null || !current.found) {
                return;
            }
            // The detector reports corners in the analysis frame's pixels; map them onto
            // this view by scaling, so the line sits where the paper actually is.
            float frame_width = current.frameWidth <= 0 ? 1f : current.frameWidth;
            float frame_height = current.frameHeight <= 0 ? 1f : current.frameHeight;
            float scale_x = getWidth() / frame_width;
            float scale_y = getHeight() / frame_height;
            Path path = new Path();
            path.moveTo(current.corners[0] * scale_x, current.corners[1] * scale_y);
            path.lineTo(current.corners[2] * scale_x, current.corners[3] * scale_y);
            path.lineTo(current.corners[4] * scale_x, current.corners[5] * scale_y);
            path.lineTo(current.corners[6] * scale_x, current.corners[7] * scale_y);
            path.close();
            canvas.drawPath(path, fillPaint);
            canvas.drawPath(path, linePaint);
        }
    }

    @Override
    protected void onDestroy() {
        super.onDestroy();
        analysisExecutor.shutdown();
        captureExecutor.shutdown();
    }

    /** Called from Rust: the detector on one preview frame. Ten numbers: found flag,
     *  the four corners in the frame's pixels, and the confidence. */
    private static native float[] nativeDetectFrame(byte[] jpeg, int width, int height);
}