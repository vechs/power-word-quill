package dev.gpui.mobile;

import android.app.Dialog;
import android.graphics.ImageFormat;
import android.graphics.SurfaceTexture;
import android.hardware.camera2.CameraCaptureSession;
import android.hardware.camera2.CameraCharacteristics;
import android.hardware.camera2.CameraDevice;
import android.hardware.camera2.CameraManager;
import android.hardware.camera2.CaptureRequest;
import android.media.Image;
import android.media.ImageReader;
import android.os.Handler;
import android.os.HandlerThread;
import android.util.Size;
import android.view.Surface;
import android.view.TextureView;
import android.view.WindowManager;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.TextView;
import com.google.zxing.BinaryBitmap;
import com.google.zxing.PlanarYUVLuminanceSource;
import com.google.zxing.ReaderException;
import com.google.zxing.common.HybridBinarizer;
import com.google.zxing.qrcode.QRCodeReader;
import java.nio.ByteBuffer;
import java.util.Arrays;
import java.util.Comparator;

/** A short-lived, foreground-only preview. Never record or transmit frames. */
final class PairScanner extends Dialog implements TextureView.SurfaceTextureListener {
    private final QuillActivity activity;
    private final HandlerThread worker = new HandlerThread("PWQ QR");
    private final Handler handler;
    private final QRCodeReader decoder = new QRCodeReader();
    private CameraDevice device;
    private Surface preview;
    private ImageReader frames;
    private boolean done;
    private long lastFrame;

    PairScanner(QuillActivity activity) {
        super(activity);
        this.activity = activity;
        worker.start();
        handler = new Handler(worker.getLooper());
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_SECURE);
        int width = Math.min(activity.getResources().getDisplayMetrics().widthPixels * 4 / 5,
                activity.getResources().getDisplayMetrics().heightPixels / 2);
        LinearLayout contents = new LinearLayout(activity);
        contents.setOrientation(LinearLayout.VERTICAL);
        TextView title = new TextView(activity);
        title.setPadding(24, 24, 24, 24);
        title.setText("Scan the QR code in Connected Devices on your desktop");
        contents.addView(title, width, -2);
        TextureView texture = new TextureView(activity);
        texture.setSurfaceTextureListener(this);
        contents.addView(texture, width, width);
        Button cancel = new Button(activity);
        cancel.setText(android.R.string.cancel);
        cancel.setOnClickListener(view -> dismiss());
        contents.addView(cancel, width, -2);
        setContentView(contents);
    }

    @Override public void onSurfaceTextureAvailable(SurfaceTexture texture, int width, int height) {
        handler.post(() -> open(texture));
    }
    @Override public void onSurfaceTextureSizeChanged(SurfaceTexture t, int w, int h) {}
    @Override public void onSurfaceTextureUpdated(SurfaceTexture t) {}
    @Override public boolean onSurfaceTextureDestroyed(SurfaceTexture t) {
        dismiss();
        return true;
    }

    @Override protected void onStop() {
        // Finish any in-flight open callback before quitting its looper.
        handler.post(() -> {
            done = true;
            if (device != null) device.close();
            if (frames != null) frames.close();
            if (preview != null) preview.release();
            if (!opening) worker.quitSafely();
        });
        super.onStop();
    }

    private boolean opening;

    private void open(SurfaceTexture texture) {
        if (done) return;
        try {
            CameraManager cameras = activity.getSystemService(CameraManager.class);
            for (String id : cameras.getCameraIdList()) {
                CameraCharacteristics info = cameras.getCameraCharacteristics(id);
                if (!Integer.valueOf(CameraCharacteristics.LENS_FACING_BACK).equals(
                        info.get(CameraCharacteristics.LENS_FACING))) continue;
                Size size = Arrays.stream(info.get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP)
                                .getOutputSizes(ImageFormat.YUV_420_888))
                        .filter(s -> s.getWidth() <= 1280 && s.getHeight() <= 960)
                        .max(Comparator.comparingInt(s -> s.getWidth() * s.getHeight()))
                        .orElse(null);
                if (size == null) continue;
                texture.setDefaultBufferSize(size.getWidth(), size.getHeight());
                preview = new Surface(texture);
                frames = ImageReader.newInstance(size.getWidth(), size.getHeight(),
                        ImageFormat.YUV_420_888, 2);
                frames.setOnImageAvailableListener(this::decode, handler);
                cameras.openCamera(id, new CameraDevice.StateCallback() {
                    @Override public void onOpened(CameraDevice camera) {
                        opening = false;
                        if (done) {
                            camera.close();
                            worker.quitSafely();
                        } else {
                            start(camera);
                        }
                    }
                    @Override public void onDisconnected(CameraDevice camera) { onError(camera, 0); }
                    @Override public void onError(CameraDevice camera, int error) {
                        opening = false;
                        camera.close();
                        if (done) worker.quitSafely();
                        else finish(null);
                    }
                }, handler);
                opening = true;
                return;
            }
        } catch (Exception failure) {
            // Includes unavailable cameras and permission revocation.
        }
        finish(null);
    }

    @SuppressWarnings("deprecation") // createCaptureSession(SessionConfiguration) requires API 28.
    private void start(CameraDevice camera) {
        device = camera;
        try {
            CaptureRequest.Builder request = camera.createCaptureRequest(CameraDevice.TEMPLATE_PREVIEW);
            request.addTarget(preview);
            request.addTarget(frames.getSurface());
            camera.createCaptureSession(Arrays.asList(preview, frames.getSurface()),
                    new CameraCaptureSession.StateCallback() {
                @Override public void onConfigured(CameraCaptureSession session) {
                    if (done) return;
                    try {
                        session.setRepeatingRequest(request.build(), null, handler);
                    } catch (Exception failure) {
                        finish(null);
                    }
                }
                @Override public void onConfigureFailed(CameraCaptureSession session) { finish(null); }
            }, handler);
        } catch (Exception failure) {
            finish(null);
        }
    }

    private void decode(ImageReader reader) {
        if (done) return;
        try (Image image = reader.acquireLatestImage()) {
            if (image == null || image.getTimestamp() - lastFrame < 150_000_000L) return;
            lastFrame = image.getTimestamp();
            Image.Plane plane = image.getPlanes()[0];
            ByteBuffer buffer = plane.getBuffer();
            byte[] y = new byte[buffer.remaining()];
            buffer.get(y);
            PlanarYUVLuminanceSource source = new PlanarYUVLuminanceSource(y, plane.getRowStride(),
                    image.getHeight(), 0, 0, image.getWidth(), image.getHeight(), false);
            String text = decoder.decode(new BinaryBitmap(new HybridBinarizer(source))).getText();
            if (text.length() <= 2048) finish(text);
        } catch (ReaderException noCode) {
            // Continue the live preview until a readable QR code appears.
        } catch (RuntimeException failure) {
            finish(null);
        }
    }

    private void finish(String code) {
        if (done) return;
        done = true;
        activity.runOnUiThread(() -> {
            if (!isShowing()) return;
            dismiss();
            if (code == null) activity.cameraUnavailable();
            else activity.pair(code);
        });
    }
}
