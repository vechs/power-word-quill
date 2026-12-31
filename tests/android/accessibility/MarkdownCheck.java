package dev.gpui.mobile;

import android.app.Activity;
import android.widget.EditText;

/** Exercise the installed editor tools without saving any note or opening an account. */
public final class MarkdownCheck {
    public static void run(Activity activity) {
        EditText input = new EditText(activity);
        MarkdownBar tools = new MarkdownBar(input,
                "[\"Markdown\",[[\"heading\",\"Heading\"],[\"task\",\"Task\"]],\"Text\"]");
        tools.panel();
        input.setText("🔦 Light");
        input.setSelection(3, 8);
        tools.apply("bold");
        check(input, "🔦 **Light**", "bold selection");
        tools.apply("undo");
        check(input, "🔦 Light", "undo");
        tools.apply("redo");
        check(input, "🔦 **Light**", "redo");
        input.setText("One\nTwo\nThree");
        input.setSelection(1, 8);
        tools.apply("list");
        check(input, "- One\n- Two\nThree", "list paragraphs");
        input.setText("");
        input.setSelection(0);
        tools.apply("italic");
        check(input, "*Text*", "italic placeholder");
        if (input.getSelectionStart() != 1 || input.getSelectionEnd() != 5)
            throw new AssertionError("Placeholder was not selected");
        input.setText("First\nLast");
        input.setSelection(7);
        tools.apply("heading");
        check(input, "First\n## Last", "heading");
        input.setSelection(0);
        tools.apply("quote");
        check(input, "> First\n## Last", "callout");
        input.setText("- Check the beacon");
        input.setSelection(3);
        tools.apply("task");
        check(input, "- [ ] Check the beacon", "new task");
        tools.apply("task");
        check(input, "- [x] Check the beacon", "completed task");
        tools.apply("task");
        check(input, "Check the beacon", "clear task");
        input.setSelection(0, input.length());
        tools.apply("bold");
        tools.apply("bold");
        check(input, "Check the beacon", "toggle emphasis");
        input.setText("North\nSouth");
        input.setSelection(1);
        tools.apply("table");
        check(input, "North\n| Text 1 | Text 2 |\n| --- | --- |\n|  |  |\nSouth", "table starter");
        input.setText("Rune\tCost\n🌊\t4");
        input.setSelection(0, input.length());
        tools.apply("table");
        check(input, "| Rune | Cost |\n| --- | --- |\n| 🌊 | 4 |", "table selection");
        input.setText("![[image:synthetic]]");
        input.setSelection(4);
        tools.apply("bold");
        check(input, "![[image:synthetic]]", "image placement");
    }

    private static void check(EditText input, String expected, String label) {
        if (!expected.contentEquals(input.getText())) throw new AssertionError("Failed " + label);
    }
}
