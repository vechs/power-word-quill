package dev.gpui.mobile;

import android.app.Activity;
import android.widget.EditText;

/** Exercise the installed editor tools without saving any note or opening an account. */
public final class MarkdownCheck {
    public static void run(Activity activity) {
        EditText input = new EditText(activity);
        MarkdownBar tools = new MarkdownBar(input,
                "[\"Markdown\",\"Heading\",\"Bold\",\"Italic\",\"List\",\"Callout\",\"Undo\",\"Redo\",\"Text\"]");
        tools.panel();
        input.setText("🔦 Light");
        input.setSelection(3, 8);
        tools.apply(2);
        check(input, "🔦 **Light**", "bold selection");
        tools.apply(6);
        check(input, "🔦 Light", "undo");
        tools.apply(7);
        check(input, "🔦 **Light**", "redo");
        input.setText("One\nTwo\nThree");
        input.setSelection(1, 8);
        tools.apply(4);
        check(input, "- One\n- Two\nThree", "list paragraphs");
        input.setText("");
        input.setSelection(0);
        tools.apply(3);
        check(input, "*Text*", "italic placeholder");
        if (input.getSelectionStart() != 1 || input.getSelectionEnd() != 5)
            throw new AssertionError("Placeholder was not selected");
        input.setText("First\nLast");
        input.setSelection(7);
        tools.apply(1);
        check(input, "First\n## Last", "heading");
        input.setSelection(0);
        tools.apply(5);
        check(input, "> First\n## Last", "callout");
        input.setText("![[image:synthetic]]");
        input.setSelection(4);
        tools.apply(2);
        check(input, "![[image:synthetic]]", "image placement");
    }

    private static void check(EditText input, String expected, String label) {
        if (!expected.contentEquals(input.getText())) throw new AssertionError("Failed " + label);
    }
}
