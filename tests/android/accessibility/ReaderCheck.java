package local.powerwordquill.accesscheck;

import android.app.Activity;
import android.app.Instrumentation;
import dev.gpui.mobile.PlaybackCheck;
import dev.gpui.mobile.MarkdownCheck;
import android.content.Intent;
import android.os.Bundle;
import android.os.SystemClock;
import android.view.KeyEvent;
import android.view.accessibility.AccessibilityNodeInfo;

/** Exercise actual Android accessibility actions on a disposable English-language emulator. */
public final class ReaderCheck extends Instrumentation {
    private static final String READER = "local.powerwordquill.prototype";

    @Override public void onCreate(Bundle input) {
        super.onCreate(input);
        start();
    }

    private AccessibilityNodeInfo find(AccessibilityNodeInfo node, String expected) {
        if (node == null || !READER.equals(String.valueOf(node.getPackageName()))) return null;
        if (node.isVisibleToUser() &&
                (String.valueOf(node.getContentDescription()).contains(expected)
                || String.valueOf(node.getText()).contains(expected)
                || String.valueOf(node.getText()).equalsIgnoreCase(expected))) return node;
        for (int i = 0; i < node.getChildCount(); i++) {
            AccessibilityNodeInfo match = find(node.getChild(i), expected);
            if (match != null) return match;
        }
        return null;
    }

    private AccessibilityNodeInfo expect(String name, boolean click) {
        long deadline = SystemClock.uptimeMillis() + 7000;
        while (SystemClock.uptimeMillis() < deadline) {
            AccessibilityNodeInfo node = find(getUiAutomation().getRootInActiveWindow(), name);
            if (node != null) {
                if (click && !node.performAction(AccessibilityNodeInfo.ACTION_CLICK)) {
                    throw new AssertionError("Click failed for " + name);
                }
                return node;
            }
            SystemClock.sleep(100);
        }
        // Only report static test labels. Never dump a device's accessibility tree.
        throw new AssertionError("Missing node " + name);
    }

    private void seek() {
        Bundle args = new Bundle();
        args.putFloat(AccessibilityNodeInfo.ACTION_ARGUMENT_PROGRESS_VALUE, 4500);
        if (!expect("Recording position", false).performAction(
                AccessibilityNodeInfo.AccessibilityAction.ACTION_SET_PROGRESS.getId(), args)) {
            throw new AssertionError("Seek failed");
        }
        expect("0:00:04 /", false);
    }

    private void select(String name, String expectedTime) {
        expect("Audio track", true);
        expect(name, true);
        expect(expectedTime, false);
    }

    private void checkPlayback(Activity activity) {
        PlaybackCheck session = new PlaybackCheck();
        runOnMainSync(() -> session.show(activity));
        expect("Switching tracks in this room", false);
        expect("0:00:00 / 0:00:08", false);
        seek();
        select("Kite", "0:00:04 / 0:00:07");
        select("Finch", "0:00:00 / 0:00:02");
        expect("This take ends earlier", false);
        select("Lark", "0:00:00 / 0:00:08");
        seek();
        select("Robin", "0:00:00 / 0:00:06");
        seek();
        select("Sparrow", "0:00:00 / 0:00:09");
        expect("Play", true);
        expect("Pause", false);
        session.revoke();
        expect("Captain Lark raises", false);
        if (!session.isClosed()) throw new AssertionError("Player did not close after revocation");
    }

    @Override public void onStart() {
        Bundle result = new Bundle();
        try {
            Activity activity = startActivitySync(new Intent()
                    .setClassName(READER, "dev.gpui.mobile.QuillActivity")
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
            expect("Open Knowledge on this phone", true);
            expect("On this phone", false);
            expect("A Light at Dusk", true);
            expect("Captain Lark raises", false);
            expect("Settings", true);
            expect("100%", false);
            expect("Zoom in", true);
            expect("113%", false);
            expect("Zoom out", true);
            expect("100%", false);
            sendKeyDownUpSync(KeyEvent.KEYCODE_BACK);
            expect("Captain Lark raises", false);
            expect("Use as template", true);
            expect("Enter title", false);
            expect("Captain Lark raises", false);
            expect("Discard", true);
            expect("Use as template", false);
            expect("New entry", true);
            // Wait for the editor. "Quest" also occurs on the outgoing journal card.
            expect("Enter title", false);
            expect("Save entry", false);
            expect("Quest", true);
            // Await the new collection's accessibility tree. The old button
            // may still be visible briefly and belongs to a different outline.
            expect("Insert outline · Quest", true);
            expect("## Objectives", false);
            expect("Discard", true);
            expect("Captain Lark raises", false);
            String[] error = {null};
            runOnMainSync(() -> {
                try { MarkdownCheck.run(activity); }
                catch (AssertionError e) { error[0] = e.getMessage(); }
            });
            if (error[0] != null) throw new AssertionError(error[0]);
            checkPlayback(activity);
            result.putString("result", "PASS");
            finish(-1, result);
        } catch (AssertionError failure) {
            result.putString("result", failure.getMessage());
            finish(0, result);
        }
    }
}
