package local.powerwordquill.accesscheck;

import android.app.Instrumentation;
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
                || String.valueOf(node.getText()).contains(expected))) return node;
        for (int i = 0; i < node.getChildCount(); i++) {
            AccessibilityNodeInfo match = find(node.getChild(i), expected);
            if (match != null) return match;
        }
        return null;
    }

    private void expect(String name, boolean click) {
        long deadline = SystemClock.uptimeMillis() + 7000;
        while (SystemClock.uptimeMillis() < deadline) {
            AccessibilityNodeInfo node = find(getUiAutomation().getRootInActiveWindow(), name);
            if (node != null) {
                if (click && !node.performAction(AccessibilityNodeInfo.ACTION_CLICK)) {
                    throw new AssertionError("Click failed for " + name);
                }
                return;
            }
            SystemClock.sleep(100);
        }
        // Only report static test labels. Never dump a device's accessibility tree.
        throw new AssertionError("Missing node " + name);
    }

    @Override public void onStart() {
        Bundle result = new Bundle();
        try {
            startActivitySync(new Intent()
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
            result.putString("result", "PASS");
            finish(-1, result);
        } catch (AssertionError failure) {
            result.putString("result", failure.getMessage());
            finish(0, result);
        }
    }
}
