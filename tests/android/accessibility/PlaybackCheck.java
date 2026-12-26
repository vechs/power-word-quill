package dev.gpui.mobile;

import android.app.Activity;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.Arrays;

/** Synthetic, silent PCM only. The debug APK supplies the actual player and decoder. */
public final class PlaybackCheck implements RecordingPlayer.Session {
    private volatile boolean active = true;
    private volatile boolean closed;
    private final byte[][] wav = {silence(8), silence(7), silence(2), silence(6), silence(9)};

    private static byte[] silence(int seconds) {
        int size = seconds * 32000;
        return ByteBuffer.allocate(44 + size).order(ByteOrder.LITTLE_ENDIAN)
                .putInt(0x46464952).putInt(size + 36).putInt(0x45564157)
                .putInt(0x20746d66).putInt(16).putShort((short)1).putShort((short)1)
                .putInt(16000).putInt(32000).putShort((short)2).putShort((short)16)
                .putInt(0x61746164).putInt(size).array();
    }

    public void show(Activity activity) { new RecordingPlayer(activity, this, "{}").show(); }
    public String tracks() {
        return "[[\"Lark\",256044,1],[\"Kite\",224044,1],[\"Finch\",64044,1],"
                + "[\"Robin\",192044,2],[\"Sparrow\",288044,0]]";
    }
    public boolean valid() { return active && !closed; }
    public byte[] read(int index, long offset) {
        if (!valid()) throw new AssertionError("Read after revocation");
        return Arrays.copyOfRange(wav[index], (int)offset, Math.min((int)offset + 16384, wav[index].length));
    }
    public void close() { closed = true; }
    public void revoke() { active = false; }
    public boolean isClosed() { return closed; }
}
