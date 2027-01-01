package dev.gpui.mobile;

import android.Manifest;
import android.app.AlertDialog;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.os.Build;
import android.text.InputFilter;
import android.text.InputType;
import android.view.View;
import android.view.WindowManager;
import android.view.inputmethod.EditorInfo;
import android.widget.EditText;
import android.widget.Toast;
import android.widget.LinearLayout;

/** Native functions which require the Activity and its UI thread. */
public final class QuillActivity extends GpuiInputActivity {
    private static final int CAMERA = 75;
    private boolean active;
    private boolean linked;
    private boolean scanRequested;
    private boolean desktopScan;
    private RecordingPlayer player;
    private Nearby nearby;
    private PairScanner scanner;
    private final JournalInput journal = new JournalInput(this);

    static native void nativeBack();

    @Override public View gpuiA11yHost() {
        View host = super.gpuiA11yHost();
        // AccessKit posts events to the UI queue. The final service can detach
        // before delivery, when Android throws instead of accepting the event.
        // Leave the GPUI leaf and any existing parent delegate untouched.
        if (host != null && Build.VERSION.SDK_INT >= 29) runOnUiThread(() -> {
            if (!(host.getParent() instanceof android.view.ViewGroup)) return;
            android.view.ViewGroup parent = (android.view.ViewGroup) host.getParent();
            if (parent.getAccessibilityDelegate() != null) return;
            android.view.accessibility.AccessibilityManager manager =
                    getSystemService(android.view.accessibility.AccessibilityManager.class);
            if (manager == null) return;
            parent.setAccessibilityDelegate(new View.AccessibilityDelegate() {
                @Override public boolean onRequestSendAccessibilityEvent(
                        android.view.ViewGroup group, View child,
                        android.view.accessibility.AccessibilityEvent event) {
                    if (child == host && !manager.isEnabled()) return false;
                    return super.onRequestSendAccessibilityEvent(group, child, event);
                }
            });
        });
        return host;
    }

    @Override public void onBackPressed() {
        if (linked) nativeBack();
        else moveTaskToBack(true);
    }

    public void leaveReader() {
        runOnUiThread(() -> moveTaskToBack(true));
    }

    public byte[] emojiIcon(String value) {
        android.graphics.Paint paint = new android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG);
        paint.setTextAlign(android.graphics.Paint.Align.CENTER);
        paint.setTextSize(50);
        if (!paint.hasGlyph(value)) return new byte[0];
        android.graphics.Bitmap icon = android.graphics.Bitmap.createBitmap(72, 72,
                android.graphics.Bitmap.Config.ARGB_8888);
        new android.graphics.Canvas(icon).drawText(value, 36,
                36 - (paint.ascent() + paint.descent()) / 2, paint);
        java.io.ByteArrayOutputStream png = new java.io.ByteArrayOutputStream();
        icon.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, png);
        icon.recycle();
        return png.toByteArray();
    }

    static native void nativeInput(long token, boolean success, String text, byte[] data);

    public void requestInput(long token, int operation, String title, String content) {
        runOnUiThread(() -> {
            if (active && !isFinishing() && !isDestroyed()) {
                journal.request(token, operation, title, content);
            } else {
                nativeInput(token, false, "", new byte[0]);
            }
        });
    }

    @Override protected void onActivityResult(int code, int result, Intent data) {
        if (!journal.receive(code, result, data)) super.onActivityResult(code, result, data);
    }

    @Override protected void onDestroy() {
        closePlayer();
        journal.cancel();
        super.onDestroy();
    }

    static native void nativeSignIn(String url, String username, String password, String factor, String method, String title);
    static native String nativeEditServer(String url, String title, boolean remove);
    static native void nativeApprove(String request);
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

    public String readerLanguage() {
        return getResources().getConfiguration().getLocales().get(0).getLanguage();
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
        closePlayer();
        refresh();
        if (scanner != null) scanner.dismiss();
        super.onPause();
    }

    public void openRecordings(long id, String labels) {
        runOnUiThread(() -> {
            if (!active || isFinishing() || isDestroyed()) {
                RecordingPlayer.nativeClose(id);
                return;
            }
            closePlayer();
            player = new RecordingPlayer(this, id, labels);
            player.show();
        });
    }

    private void closePlayer() {
        if (player != null) player.close();
        player = null;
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

    public void scanDesktop() {
        requestScan(true, true);
    }

    public void enterInvitation(boolean scan) {
        requestScan(scan, false);
    }

    private void requestScan(boolean scan, boolean desktop) {
        runOnUiThread(() -> {
            if (!active || isFinishing()) return;
            desktopScan = desktop;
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
        Toast.makeText(this, desktopScan ? "Camera unavailable." : "Camera unavailable. Choose Enter pairing code instead.",
                Toast.LENGTH_LONG).show();
    }

    private android.widget.Spinner choices(String... options) {
        android.widget.Spinner picker = new android.widget.Spinner(this);
        android.widget.ArrayAdapter<String> adapter = new android.widget.ArrayAdapter<>(
            this, android.R.layout.simple_spinner_item, options);
        adapter.setDropDownViewResource(android.R.layout.simple_spinner_dropdown_item);
        picker.setAdapter(adapter);
        picker.setSaveEnabled(false);
        return picker;
    }

    private void changed(android.widget.Spinner picker, Runnable action) {
        picker.setOnItemSelectedListener(new android.widget.AdapterView.OnItemSelectedListener() {
            public void onItemSelected(android.widget.AdapterView<?> view, View v, int i, long id) { action.run(); }
            public void onNothingSelected(android.widget.AdapterView<?> view) {}
        });
    }

    public void openSignIn(String url) {
        runOnUiThread(() -> {
            if (!active || isFinishing() || isDestroyed()) return;
            try {
                startActivity(new android.content.Intent(android.content.Intent.ACTION_VIEW, android.net.Uri.parse(url)));
            } catch (android.content.ActivityNotFoundException e) {
                Toast.makeText(this, "No browser available.", Toast.LENGTH_LONG).show();
            }
        });
    }

    // The phone uses the narrow browser tour, isolated from the reader and
    // without a JavaScript bridge, local files, device permissions or tokens.
    private void openDemo(String base) {
        android.app.Dialog tour = new android.app.Dialog(this, android.R.style.Theme_Material_NoActionBar);
        android.webkit.WebView web = new android.webkit.WebView(this);
        web.getSettings().setAllowFileAccess(false);
        web.getSettings().setAllowContentAccess(false);
        web.getSettings().setDomStorageEnabled(true);
        web.getSettings().setJavaScriptEnabled(true);
        web.setWebViewClient(new android.webkit.WebViewClient() {
            @Override public boolean shouldOverrideUrlLoading(android.webkit.WebView view, android.webkit.WebResourceRequest request) {
                return !base.equals(request.getUrl().buildUpon().fragment(null).build().toString());
            }
        });
        LinearLayout body = new LinearLayout(this);
        body.setOrientation(LinearLayout.VERTICAL);
        android.widget.TextView banner = new android.widget.TextView(this);
        banner.setText("Connected to Demo. Local campaign temporarily disabled.");
        banner.setGravity(android.view.Gravity.CENTER);
        banner.setBackgroundColor(0xffffd66b); // Mobile Original Gold D20
        banner.setTextColor(0xff281925);
        int padding = Math.round(10 * getResources().getDisplayMetrics().density);
        banner.setPadding(padding, padding, padding, padding);
        body.addView(banner, new LinearLayout.LayoutParams(-1, -2));
        android.widget.Button close = new android.widget.Button(this);
        close.setText("Close demo");
        close.setOnClickListener(v -> tour.dismiss());
        body.addView(close);
        body.addView(web, new LinearLayout.LayoutParams(-1, 0, 1));
        tour.setContentView(body);
        tour.setOnDismissListener(d -> {
            body.removeView(web);
            web.destroy();
        });
        tour.show();
        tour.getWindow().setLayout(WindowManager.LayoutParams.MATCH_PARENT, WindowManager.LayoutParams.MATCH_PARENT);
        web.loadUrl(base + "#pwq-demo");
    }

    // Keep the encrypted address book off the UI thread. Rebuild from the
    // canonical Rust snapshot so a deleted destination cannot receive a login.
    private void editServer(AlertDialog form, String base, String name, boolean remove) {
        if (!form.isShowing() || !active || !form.getButton(AlertDialog.BUTTON_POSITIVE).isEnabled()) return;
        form.getButton(AlertDialog.BUTTON_POSITIVE).setEnabled(false);
        new Thread(() -> {
            String next = nativeEditServer(base, name, remove);
            runOnUiThread(() -> {
                if (!form.isShowing() || isFinishing() || isDestroyed()) return;
                form.getButton(AlertDialog.BUTTON_POSITIVE).setEnabled(true);
                if (next == null) {
                    Toast.makeText(this, "Check the self-hosted server URL and try again.", Toast.LENGTH_LONG).show();
                    return;
                }
                form.dismiss();
                enterServer(next);
            });
        }, "pwq-addresses").start();
    }

    private void pickServer(AlertDialog form, String[] names, String[] urls, int custom,
                            int[] selection, Runnable update) {
        if (!form.getButton(AlertDialog.BUTTON_POSITIVE).isEnabled()) return;
        int tap = Math.round(48 * getResources().getDisplayMetrics().density);
        LinearLayout rows = new LinearLayout(this);
        rows.setOrientation(LinearLayout.VERTICAL);
        android.widget.ScrollView scroll = new android.widget.ScrollView(this);
        scroll.addView(rows);
        AlertDialog picker = new AlertDialog.Builder(this).setTitle("Server").setView(scroll)
            .setNegativeButton("Cancel", null).create();
        picker.getWindow().addFlags(WindowManager.LayoutParams.FLAG_SECURE);
        for (int i = 0; i < names.length; i++) {
            final int index = i;
            if (i == custom) {
                View line = new View(this);
                line.setBackgroundColor(0x70888888);
                rows.addView(line, new LinearLayout.LayoutParams(-1, 1));
            }
            android.widget.FrameLayout row = new android.widget.FrameLayout(this);
            android.widget.TextView label = new android.widget.TextView(this);
            label.setText(names[i]);
            label.setGravity(android.view.Gravity.CENTER_VERTICAL);
            label.setMinHeight(tap);
            label.setPadding(tap / 2, tap / 6, tap / 4, tap / 6);
            label.setSelected(selection[0] == i);
            label.setTypeface(null, selection[0] == i ? android.graphics.Typeface.BOLD : android.graphics.Typeface.NORMAL);
            label.setOnClickListener(v -> {
                picker.dismiss();
                if (selection[0] != index) {
                    selection[0] = index;
                    update.run();
                }
            });
            android.widget.FrameLayout.LayoutParams text = new android.widget.FrameLayout.LayoutParams(-1, -2);
            if (i >= custom) text.setMarginEnd(tap);
            row.addView(label, text);
            if (i >= custom) {
                android.widget.ImageButton bin = new android.widget.ImageButton(this);
                bin.setImageResource(android.R.drawable.ic_menu_delete);
                bin.setContentDescription("Remove saved server " + names[i]);
                bin.setBackgroundColor(android.graphics.Color.TRANSPARENT);
                bin.setOnClickListener(v -> {
                    picker.dismiss();
                    editServer(form, urls[index], "", true);
                });
                row.addView(bin, new android.widget.FrameLayout.LayoutParams(tap, tap,
                    android.view.Gravity.END | android.view.Gravity.CENTER_VERTICAL));
            }
            rows.addView(row);
        }
        picker.show();
    }

    public void enterServer(String locations) {
        runOnUiThread(() -> {
            if (!active || isFinishing()) return;
            LinearLayout form = new LinearLayout(this);
            form.setOrientation(LinearLayout.VERTICAL);
            int inset = (int) (20 * getResources().getDisplayMetrics().density);
            form.setPadding(inset, inset/2, inset, 0);
            final String[] labels, urls;
            final boolean[] browserOnly, demo;
            final int custom;
            final int[] selection = {0};
            try {
                org.json.JSONObject config = new org.json.JSONObject(locations);
                org.json.JSONArray entries = config.getJSONArray("builtins");
                org.json.JSONArray saved = config.getJSONArray("saved");
                custom = entries.length() + 1;
                labels = new String[custom + saved.length()];
                urls = new String[labels.length];
                browserOnly = new boolean[labels.length];
                demo = new boolean[labels.length];
                labels[custom - 1] = "Self-hosted";
                for (int i = 0; i < labels.length; i++) {
                    if (i == custom - 1) continue;
                    org.json.JSONObject entry = i < custom ? entries.getJSONObject(i) : saved.getJSONObject(i - custom);
                    urls[i] = entry.getString("url");
                    labels[i] = entry.getString("name");
                    if (!labels[i].equals(urls[i])) labels[i] += " · " + urls[i];
                    demo[i] = entry.getString("kind").equals("demo");
                    browserOnly[i] = entry.getString("kind").equals("browser");
                    if (urls[i].equals(config.optString("selected"))) selection[0] = i;
                }
            } catch (org.json.JSONException invalid) {
                Toast.makeText(this, "Could not load sign-in locations.", Toast.LENGTH_LONG).show();
                return;
            }
            android.widget.Button server = new android.widget.Button(this);
            server.setAllCaps(false);
            EditText title = serverInput("Server Name (optional)", InputType.TYPE_TEXT_VARIATION_NORMAL);
            android.widget.Button save = new android.widget.Button(this);
            save.setText("Save server");
            save.setAllCaps(false);
            android.widget.Spinner method = choices("Username and password", "Sign in with browser", "Device token");
            EditText url = serverInput("Server URL · https://quill.example.org", InputType.TYPE_TEXT_VARIATION_URI);
            EditText user = serverInput("Username", InputType.TYPE_TEXT_VARIATION_NORMAL);
            EditText password = serverInput("Password", InputType.TYPE_TEXT_VARIATION_PASSWORD);
            form.addView(server);
            form.addView(title);
            form.addView(url);
            form.addView(save);
            form.addView(method);
            form.addView(user);
            form.addView(password);
            EditText factor = serverInput("Authenticator or recovery code (optional)", InputType.TYPE_TEXT_VARIATION_PASSWORD);
            form.addView(factor);
            android.widget.ScrollView fields = new android.widget.ScrollView(this);
            fields.addView(form);
            AlertDialog dialog = new AlertDialog.Builder(this)
                    .setTitle("Sign in to PWQ Server")
                    .setView(fields)
                    .setNegativeButton("Cancel", null)
                    .setPositiveButton("Sign in", (d, button) -> {
                        if (!active || isFinishing()) return;
                        int index = method.getSelectedItemPosition();
                        int selected = selection[0];
                        if (demo[selected]) {
                            openDemo(urls[selected]);
                            return;
                        }
                        if (browserOnly[selected]) {
                            openSignIn(urls[selected]);
                            return;
                        }
                        String base = urls[selected] == null ? url.getText().toString().trim() : urls[selected];
                        for (int i = 0; i < urls.length; i++) {
                            if (demo[i] && (base.equals(urls[i]) || base.equals(urls[i] + "/"))) {
                                openDemo(urls[i]);
                                return;
                            }
                        }
                        nativeSignIn(base, user.getText().toString().trim(), password.getText().toString(),
                            index==0 ? factor.getText().toString().trim() : "",
                            index==0 ? "password" : index==1 ? "browser" : "token",
                            urls[selected] == null ? title.getText().toString() : "");
                    }).create();
            dialog.getWindow().addFlags(WindowManager.LayoutParams.FLAG_SECURE);
            dialog.setOnDismissListener(d -> { password.getText().clear(); factor.getText().clear(); });
            dialog.show();
            Runnable update = () -> {
                int selected = selection[0];
                int index = method.getSelectedItemPosition();
                boolean web = browserOnly[selected] || demo[selected];
                dialog.getButton(AlertDialog.BUTTON_POSITIVE).setText(demo[selected] ? "Sign in to Demo Instance" : web ? "Open in Browser" : "Sign in");
                server.setText(labels[selected] + "  ▾");
                int visible = urls[selected] == null ? View.VISIBLE : View.GONE;
                title.setVisibility(visible);
                url.setVisibility(visible);
                save.setVisibility(visible);
                method.setVisibility(web ? View.GONE : View.VISIBLE);
                user.setVisibility(!web && index == 0 ? View.VISIBLE : View.GONE);
                factor.setVisibility(!web && index == 0 ? View.VISIBLE : View.GONE);
                factor.getText().clear();
                password.setVisibility(web || index == 1 ? View.GONE : View.VISIBLE);
                password.setHint(index == 2 ? "Device token" : "Password");
                password.getText().clear();
            };
            server.setOnClickListener(v -> pickServer(dialog, labels, urls, custom, selection, () -> {
                user.getText().clear();
                title.getText().clear();
                url.getText().clear();
                update.run();
            }));
            save.setOnClickListener(v -> editServer(dialog, url.getText().toString(), title.getText().toString(), false));
            changed(method, update);
            update.run();
        });
    }

    private EditText serverInput(String hint, int variation) {
        EditText input = new EditText(this);
        input.setImportantForAutofill(View.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS);
        input.setSaveEnabled(false);
        input.setHint(hint);
        input.setSingleLine();
        input.setInputType(InputType.TYPE_CLASS_TEXT | variation);
        input.setImeOptions(EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING);
        input.setFilters(new InputFilter[]{new InputFilter.LengthFilter(4096)});
        return input;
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
        if (!active || isFinishing()) return;
        if (!desktopScan) {
            nativePair(code.trim(), Build.MODEL);
            return;
        }
        desktopScan = false;
        String[] fields = code.split("[|]", -1);
        if (fields.length != 3 || !fields[0].equals("pwq-desktop-v1")
                || !fields[1].matches("https://[a-zA-Z0-9.:\\[\\]-]+(?:/[a-zA-Z0-9._~-]+)*")
                || !fields[2].matches("[a-f0-9]{8}(-[a-f0-9]{4}){3}-[a-f0-9]{12}")) {
            Toast.makeText(this, "Scan a desktop sign-in QR from PWQ Server.", Toast.LENGTH_LONG).show();
            return;
        }
        String check = fields[2].substring(0,8).toUpperCase(java.util.Locale.ROOT);
        new AlertDialog.Builder(this).setTitle("Authorise desktop sign-in?")
            .setMessage(fields[1] + "\n\n" + check + "\n\nCheck this code on your own desktop. This gives it access to your server workspaces.")
            .setNegativeButton("Cancel", null)
            .setPositiveButton("Authorise", (d,b) -> { if (active && !isFinishing()) nativeApprove(code); })
            .show();
    }
}
