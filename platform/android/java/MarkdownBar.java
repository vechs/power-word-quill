package dev.gpui.mobile;

import android.content.Context;
import android.text.Editable;
import android.widget.Button;
import android.widget.EditText;
import android.widget.HorizontalScrollView;
import android.widget.LinearLayout;
import android.widget.Toast;
import org.json.JSONArray;
import org.json.JSONException;

/** Selection tools for private journal entries and authorised server note drafts only. */
final class MarkdownBar {
    static final int MARKDOWN_LIMIT = 1024 * 1024;
    private final EditText input;
    private final JSONArray labels;
    private final JSONArray tools;
    private static native String nativeFormat(String action, String selection, String placeholder);
    private final Context context;

    MarkdownBar(EditText input, String messages) {
        this.input = input;
        context = input.getContext();
        try {
            labels = new JSONArray(messages);
            tools = labels.getJSONArray(1);
        } catch (JSONException invalid) {
            throw new IllegalArgumentException("Invalid label array");
        }
    }

    String title() { return labels.optString(0, "Markdown"); }

    LinearLayout panel() {
        LinearLayout column = new LinearLayout(context);
        column.setOrientation(LinearLayout.VERTICAL);
        HorizontalScrollView scroll = new HorizontalScrollView(context);
        LinearLayout tools = new LinearLayout(context);
        int size = (int) Math.ceil(48 * context.getResources().getDisplayMetrics().density);
        for (int i = 0; i < this.tools.length(); ++i) {
            JSONArray descriptor = this.tools.optJSONArray(i);
            if (descriptor == null) continue;
            String action = descriptor.optString(0);
            String label = descriptor.optString(1);
            Button button = new Button(context, null, android.R.attr.borderlessButtonStyle);
            button.setAllCaps(false);
            button.setContentDescription(label);
            button.setTooltipText(label);
            button.setPadding(0, 0, 0, 0);
            button.setMinWidth(size);
            button.setTextSize(19);
            switch (action) {
                case "heading": button.setText("H"); break;
                case "bold":
                    button.setTypeface(android.graphics.Typeface.DEFAULT_BOLD);
                    button.setText("B"); break;
                case "italic":
                    button.setTypeface(android.graphics.Typeface.SERIF, android.graphics.Typeface.ITALIC);
                    button.setText("I"); break;
                case "list": button.setText("• —"); break;
                case "quote": button.setText("❝"); break;
                case "task": button.setText("☑"); break;
                case "table": button.setText("▦"); break;
                case "undo": button.setText("↶"); break;
                case "redo": button.setText("↷"); break;
                default: button.setText(label);
            }
            button.setOnClickListener(v -> apply(action));
            tools.addView(button, size, size);
        }
        scroll.addView(tools);
        column.addView(scroll);
        column.addView(input, LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT);
        return column;
    }

    void apply(String action) {
        input.requestFocus();
        if (action.equals("undo") || action.equals("redo")) {
            input.onTextContextMenuItem(action.equals("undo") ? android.R.id.undo : android.R.id.redo);
            return;
        }
        Editable text = input.getText();
        int start = Math.min(input.getSelectionStart(), input.getSelectionEnd());
        int end = Math.max(input.getSelectionStart(), input.getSelectionEnd());
        if (start < 0 || end > text.length()) return;
        // UTF-16 indices come from Android. Do not split a surrogate pair.
        if (start > 0 && start < text.length() && Character.isLowSurrogate(text.charAt(start))) --start;
        if (end > 0 && end < text.length() && Character.isLowSurrogate(text.charAt(end))) ++end;
        boolean inline = action.equals("bold") || action.equals("italic");
        // Do not rewrite a placement marker, including when the selection
        // covers only part of the reserved line.
        int first = start;
        int last = end;
        while (first > 0 && text.charAt(first - 1) != '\n') --first;
        if (last > first && text.charAt(last - 1) == '\n') --last;
        else while (last < text.length() && text.charAt(last) != '\n') ++last;
        if (android.text.TextUtils.indexOf(text, "![[image:", first, last) >= 0) {
            Toast.makeText(context, labels.optString(4), Toast.LENGTH_SHORT).show();
            return;
        }
        boolean starter = action.equals("table") && start == end;
        if (starter) {
            // Pass an empty range rather than converting the current line.
            // Do not split a table already surrounding the caret.
            if (last < text.length() - 1 && text.charAt(last + 1) == '|'
                    && first < last && text.charAt(first) == '|') return;
            start = end = last;
        } else if (action.equals("table")) {
            if (first != start || (end != last && end != last + 1)) return;
            end = last;
        } else if (!inline) {
            start = first;
            end = last;
        } else if (end > start && text.charAt(end - 1) == '\n') {
            --end;
        }
        // Only the selected fragment crosses JNI. Rust owns the formatting
        // rules, including cycling a task between open, done and plain text.
        String selection = text.subSequence(start, end).toString();
        String placeholder = labels.optString(2, "Text");
        String formatted = nativeFormat(action, selection, placeholder);
        if (formatted.equals(selection)) return;
        if (action.equals("table")) {
            if (starter && first != last) formatted = "\n" + formatted;
            if (first > 1 && text.charAt(first - 2) == '|' && (!starter || first == last)
                    || starter && first < last && text.charAt(last - 1) == '|') {
                formatted = "\n" + formatted;
            }
            if (last < text.length() - 1 && text.charAt(last + 1) == '|') formatted += "\n";
        }
        // LengthFilter truncation would leave a partial delimiter or delete
        // existing text. Fail without modifying the selection instead.
        if (text.length() - (end - start) + formatted.length() > MARKDOWN_LIMIT) {
            Toast.makeText(context, labels.optString(3), Toast.LENGTH_SHORT).show();
            return;
        }
        input.beginBatchEdit();
        try {
            text.replace(start, end, formatted);
            int insertion = selection.isEmpty() ? formatted.indexOf(placeholder) : -1;
            if (insertion >= 0) {
                input.setSelection(start + insertion, start + insertion + placeholder.length());
            } else {
                input.setSelection(start, start + formatted.length());
            }
        } finally {
            input.endBatchEdit();
        }
    }
}
