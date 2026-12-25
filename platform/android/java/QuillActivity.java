package dev.gpui.mobile;

import android.Manifest;
import android.app.AlertDialog;
import android.content.pm.PackageManager;
import android.os.Build;
import android.text.InputFilter;
import android.text.InputType;
import android.view.View;
import android.view.WindowManager;
import android.view.inputmethod.EditorInfo;
import android.widget.EditText;
import android.widget.Toast;

/** Native functions which require the Activity and its UI thread. */
public final class QuillActivity extends GpuiInputActivity {
    private static final int CAMERA = 75;
    private boolean active;
    private boolean linked;
    private boolean scanRequested;
    private Nearby nearby;
    private PairScanner scanner;

    static native void nativeActive(boolean active);
    static native void nativePair(String code, String device);
    static native void nativeNearby(String addresses);

    // Called by the GPUI thread only after the client can handle callbacks.
    public void attachReader() {
        runOnUiThread(() -> {
            linked = true;
            refresh();
        });
    }

    public int readerPreferences() {
        return getSharedPreferences("reader", MODE_PRIVATE).getInt("appearance", 0);
    }

    public void saveReaderPreferences(int appearance) {
        getSharedPreferences("reader", MODE_PRIVATE).edit().putInt("appearance", appearance).apply();
    }

    public byte[] localKey() {
        return DeviceKey.load(this);
    }

    @Override protected void onResume() {
        super.onResume();
        active = true;
        refresh();
        startScanIfReady();
    }

    @Override protected void onPause() {
        active = false;
        refresh();
        if (scanner != null) scanner.dismiss();
        super.onPause();
    }

    private void refresh() {
        if (!linked) return;
        nativeActive(active);
        if (active && nearby == null) {
            nearby = new Nearby(this);
            nearby.start();
        } else if (!active && nearby != null) {
            nearby.stop();
            nearby = null;
        }
    }

    public void enterInvitation(boolean scan) {
        runOnUiThread(() -> {
            if (!active || isFinishing()) return;
            if (!scan) {
                manual();
                return;
            }
            scanRequested = true;
            if (checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) {
                requestPermissions(new String[]{Manifest.permission.CAMERA}, CAMERA);
                return;
            }
            startScanIfReady();
        });
    }

    @Override public void onRequestPermissionsResult(int request, String[] permissions, int[] results) {
        super.onRequestPermissionsResult(request, permissions, results);
        if (request != CAMERA) return;
        if (results.length == 0 || results[0] != PackageManager.PERMISSION_GRANTED) {
            scanRequested = false;
            cameraUnavailable();
        } else {
            startScanIfReady();
        }
    }

    private void startScanIfReady() {
        if (!scanRequested || !active || scanner != null || isFinishing()
                || checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) return;
        scanRequested = false;
        scanner = new PairScanner(this);
        scanner.setOnDismissListener(dialog -> scanner = null);
        scanner.show();
    }

    void cameraUnavailable() {
        Toast.makeText(this, "Camera unavailable. Choose Enter pairing code instead.",
                Toast.LENGTH_LONG).show();
    }

    private void manual() {
        EditText input = new EditText(this);
        input.setImportantForAutofill(View.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS);
        input.setSaveEnabled(false);
        input.setHint("Paste the desktop pairing code");
        input.setSingleLine();
        input.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_PASSWORD);
        input.setImeOptions(EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING);
        input.setFilters(new InputFilter[]{new InputFilter.LengthFilter(2048)});
        AlertDialog dialog = new AlertDialog.Builder(this)
                .setTitle("Enter pairing code")
                .setView(input)
                .setNegativeButton("Cancel", null)
                .setPositiveButton("Pair", (d, button) -> pair(input.getText().toString()))
                .create();
        dialog.getWindow().addFlags(WindowManager.LayoutParams.FLAG_SECURE);
        dialog.setOnDismissListener(d -> input.setText(""));
        dialog.show();
    }

    void pair(String code) {
        if (active && !isFinishing()) nativePair(code.trim(), Build.MODEL);
    }
}
