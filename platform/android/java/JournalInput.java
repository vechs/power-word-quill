package dev.gpui.mobile;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.ContentResolver;
import android.content.Intent;
import android.database.Cursor;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.net.Uri;
import android.os.Build;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;
import android.text.InputFilter;
import android.text.InputType;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowInsetsAnimation;
import android.view.WindowManager;
import android.view.inputmethod.EditorInfo;
import android.widget.EditText;
import android.widget.FrameLayout;

import java.io.ByteArrayOutputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.util.Locale;

/** One user-initiated edit or Storage Access Framework grant at a time. */
final class JournalInput {
    // Keep in sync with android/input.rs.
    private static final int SINGLE = 0, MULTI = 1, PASSWORD = 2, IMPORT = 3, EXPORT = 4, COVER = 5, MARKDOWN = 6;
    private static final int MARKDOWN_LIMIT = MarkdownBar.MARKDOWN_LIMIT;
    private static final int IMAGE_LIMIT = 10 * 1024 * 1024;
    private static final byte[] EMPTY = new byte[0];

    private final QuillActivity activity;
    private int requestCode = 4000;
    private int operation;
    private long token;
    private boolean pending;
    private String exportBody;
    private AlertDialog dialog;

    JournalInput(QuillActivity activity) {
        this.activity = activity;
    }

    void request(long id, int action, String title, String content) {
        if (pending) {
            QuillActivity.nativeInput(id, false, "Finish the current action first.", EMPTY);
            return;
        }
        token = id;
        pending = true;
        operation = action;
        try {
            if (action == SINGLE || action == MULTI || action == PASSWORD || action == MARKDOWN) {
                edit(title, content, action == MULTI || action == MARKDOWN);
                return;
            }
            Intent intent = new Intent(action == EXPORT
                    ? Intent.ACTION_CREATE_DOCUMENT : Intent.ACTION_OPEN_DOCUMENT);
            intent.addCategory(Intent.CATEGORY_OPENABLE);
            if (action == EXPORT) {
                exportBody = content;
                String name = title.replaceAll("[\\\\/:*?\"<>|\\p{Cntrl}]", "_").trim();
                if (name.isEmpty()) name = "Journal";
                if (!markdown(name)) name += ".md";
                intent.setType("text/markdown").putExtra(Intent.EXTRA_TITLE, name);
            } else {
                // Many document providers do not classify .md as text/markdown.
                intent.setType(action == COVER ? "image/png" : "*/*");
            }
            requestCode = requestCode == 65535 ? 4000 : requestCode + 1;
            activity.startActivityForResult(intent, requestCode);
        } catch (RuntimeException unavailable) {
            finish(id, false, "Could not open the editor or document picker.", EMPTY);
        }
    }

    private void edit(String title, String value, boolean multiline) {
        final long id = token;
        EditText input = new EditText(activity);
        MarkdownBar formatting = operation == MARKDOWN ? new MarkdownBar(input, title) : null;
        if (formatting != null) title = formatting.title();
        input.setImportantForAutofill(View.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS);
        input.setSaveEnabled(false);
        input.setSingleLine(!multiline);
        input.setInputType(InputType.TYPE_CLASS_TEXT
                | (operation == PASSWORD
                    ? InputType.TYPE_TEXT_VARIATION_PASSWORD | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
                    : multiline ? InputType.TYPE_TEXT_FLAG_MULTI_LINE : 0));
        input.setImeOptions(EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING
                | (multiline ? EditorInfo.IME_ACTION_NONE : EditorInfo.IME_ACTION_DONE));
        if (multiline) {
            input.setMinLines(4);
            input.setMaxLines(12);
            input.setGravity(android.view.Gravity.TOP | android.view.Gravity.START);
        }
        input.setHint(title);
        input.setText(value);
        input.setSelection(value.length());
        input.setFilters(new InputFilter[]{new InputFilter.LengthFilter(
                Math.max(value.length(), multiline ? MARKDOWN_LIMIT : 4096))});
        int inset = (int) (20 * activity.getResources().getDisplayMetrics().density);
        FrameLayout container = new FrameLayout(activity);
        container.setPadding(inset, inset / 2, inset, 0);
        View content = formatting == null ? input : formatting.panel();
        container.addView(content, FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.WRAP_CONTENT);
        dialog = new AlertDialog.Builder(activity).setTitle(title)
                .setView(container)
                .setNegativeButton(android.R.string.cancel, null)
                .setPositiveButton(android.R.string.ok, null)
                .create();
        dialog.getWindow().addFlags(WindowManager.LayoutParams.FLAG_SECURE);
        dialog.getWindow().setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_VISIBLE
                | WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE);
        dialog.setOnDismissListener(d -> {
            input.getText().clear();
            finish(id, false, "", EMPTY);
        });
        input.setOnEditorActionListener((v, action, event) -> {
            if (multiline || action != EditorInfo.IME_ACTION_DONE || dialog == null) return false;
            dialog.getButton(AlertDialog.BUTTON_POSITIVE).performClick();
            return true;
        });
        input.requestFocus();
        dialog.show();
        dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener(v -> closeEditor(id, input, true));
        dialog.getButton(AlertDialog.BUTTON_NEGATIVE).setOnClickListener(v -> closeEditor(id, input, false));
    }

    private void closeEditor(long id, EditText input, boolean accept) {
        AlertDialog editor = dialog;
        if (!pending || id != token || editor == null || !input.isEnabled()) return;
        Runnable close = () -> {
            if (editor != dialog || !editor.isShowing() || !pending || id != token) return;
            if (accept) finish(id, true, input.getText().toString(), EMPTY);
            editor.dismiss();
        };
        // Retiring a secure window mid-IME transition can leave the reader black
        // even after GPUI redraws. Keep FLAG_SECURE on the dialog until it closes.
        if (Build.VERSION.SDK_INT >= 30 && input.getWindowInsetsController() != null
                && input.getRootWindowInsets() != null
                && input.getRootWindowInsets().isVisible(WindowInsets.Type.ime())) {
            input.setWindowInsetsAnimationCallback(new WindowInsetsAnimation.Callback(
                    WindowInsetsAnimation.Callback.DISPATCH_MODE_CONTINUE_ON_SUBTREE) {
                @Override public WindowInsets onProgress(WindowInsets insets,
                        java.util.List<WindowInsetsAnimation> running) {
                    return insets;
                }
                @Override public void onEnd(WindowInsetsAnimation animation) {
                    if ((animation.getTypeMask() & WindowInsets.Type.ime()) != 0) {
                        input.removeCallbacks(close);
                        input.postOnAnimation(close);
                    }
                }
            });
            input.getWindowInsetsController().hide(WindowInsets.Type.ime());
            input.setEnabled(false);
            // Some keyboards skip animation callbacks entirely.
            input.postDelayed(close, 600);
        } else {
            close.run();
        }
    }

    void cancel() {
        if (dialog != null) dialog.dismiss();
        finish(token, false, "", EMPTY);
    }

    private void finish(long id, boolean success, String text, byte[] data) {
        if (!pending || id != token) return;
        pending = false;
        dialog = null;
        exportBody = null;
        QuillActivity.nativeInput(id, success, text, data);
    }

    boolean receive(int code, int result, Intent data) {
        if (!pending || code != requestCode
                || (operation != IMPORT && operation != EXPORT && operation != COVER)) return false;
        final long id = token;
        final int action = operation;
        final String body = exportBody;
        final Uri uri = data == null ? null : data.getData();
        if (result != Activity.RESULT_OK || uri == null) {
            finish(id, false, "", EMPTY);
        } else if (!ContentResolver.SCHEME_CONTENT.equals(uri.getScheme())) {
            finish(id, false, "Choose a document from the system file picker.", EMPTY);
        } else {
            // The provider may be backed by a remote drive. Never wait on the UI thread.
            new Thread(() -> {
                try {
                    ContentResolver resolver = activity.getContentResolver();
                    String name = displayName(resolver, uri);
                    if (action == EXPORT) {
                        if (!markdown(name)) throw new IOException();
                        export(resolver, uri, body);
                        activity.runOnUiThread(() -> finish(id, true, "", EMPTY));
                    } else {
                        if (action == IMPORT && !markdown(name)) throw new IOException();
                        byte[] bytes = read(resolver, uri, action == COVER ? IMAGE_LIMIT : MARKDOWN_LIMIT);
                        byte[] payload = action == COVER ? cover(bytes) : validateMarkdown(bytes);
                        activity.runOnUiThread(() -> finish(id, true, name, payload));
                    }
                } catch (IOException | RuntimeException failure) {
                    String error = action == COVER ? "Choose a valid PNG up to 10 MiB."
                            : action == EXPORT ? "Choose a new, writable .md file."
                            : "Choose a non-empty UTF-8 .md file up to 1 MiB.";
                    activity.runOnUiThread(() -> finish(id, false, error, EMPTY));
                }
            }, "pwq-journal-file").start();
        }
        return true;
    }

    private static String displayName(ContentResolver resolver, Uri uri) throws IOException {
        try (Cursor c = resolver.query(uri, new String[]{OpenableColumns.DISPLAY_NAME}, null, null, null)) {
            if (c == null || !c.moveToFirst()) throw new IOException();
            String name = c.getString(c.getColumnIndexOrThrow(OpenableColumns.DISPLAY_NAME));
            if (name == null || name.length() > 1024 || name.contains("/") || name.contains("\\")) {
                throw new IOException();
            }
            return name;
        }
    }

    private static boolean markdown(String name) {
        return name.toLowerCase(Locale.ROOT).endsWith(".md");
    }

    private static byte[] read(ContentResolver resolver, Uri uri, int limit) throws IOException {
        try (InputStream input = resolver.openInputStream(uri)) {
            if (input == null) throw new IOException();
            ByteArrayOutputStream output = new ByteArrayOutputStream();
            byte[] buffer = new byte[8192];
            for (int n; (n = input.read(buffer)) != -1;) {
                if (n <= 0 || output.size() + n > limit) throw new IOException();
                output.write(buffer, 0, n);
            }
            return output.toByteArray();
        }
    }

    private static byte[] validateMarkdown(byte[] bytes) throws IOException {
        String text = StandardCharsets.UTF_8.newDecoder().decode(ByteBuffer.wrap(bytes)).toString();
        if (text.trim().isEmpty() || text.indexOf(0) != -1) throw new IOException();
        return bytes;
    }

    private static void export(ContentResolver resolver, Uri uri, String body) throws IOException {
        // CREATE_DOCUMENT asks the provider to allocate a new file. Never use a
        // truncating open, and refuse both existing content and unknown lengths.
        ParcelFileDescriptor fd = resolver.openFileDescriptor(uri, "rw");
        if (fd == null) throw new IOException();
        try (FileOutputStream out = new ParcelFileDescriptor.AutoCloseOutputStream(fd)) {
            if (fd.getStatSize() != 0) throw new IOException();
            out.write(body.getBytes(StandardCharsets.UTF_8));
        }
    }

    private static byte[] cover(byte[] bytes) throws IOException {
        BitmapFactory.Options options = new BitmapFactory.Options();
        options.inJustDecodeBounds = true;
        BitmapFactory.decodeByteArray(bytes, 0, bytes.length, options);
        int w = options.outWidth, h = options.outHeight;
        if (!"image/png".equals(options.outMimeType) || w <= 0 || h <= 0
                || w > 16384 || h > 16384 || (long) w * h > 40000000) throw new IOException();
        options.inJustDecodeBounds = false;
        options.inSampleSize = 1;
        while (Math.max(w, h) / options.inSampleSize > 1280) options.inSampleSize *= 2;
        Bitmap image = BitmapFactory.decodeByteArray(bytes, 0, bytes.length, options);
        if (image == null) throw new IOException();
        // Re-encoding a bitmap strips attached file metadata and any trailing data.
        try {
            while (true) {
                ByteArrayOutputStream out = new ByteArrayOutputStream();
                if (!image.compress(Bitmap.CompressFormat.PNG, 100, out)) throw new IOException();
                if (out.size() <= 512 * 1024) return out.toByteArray();
                if (Math.max(image.getWidth(), image.getHeight()) < 256) throw new IOException();
                Bitmap smaller = Bitmap.createScaledBitmap(image, Math.max(1, image.getWidth() / 2),
                        Math.max(1, image.getHeight() / 2), true);
                image.recycle();
                image = smaller;
            }
        } finally {
            image.recycle();
        }
    }
}
