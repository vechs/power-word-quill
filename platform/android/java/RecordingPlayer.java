package dev.gpui.mobile;

import android.app.Activity;
import android.app.AlertDialog;
import android.media.AudioAttributes;
import android.media.AudioFocusRequest;
import android.media.AudioManager;
import android.media.MediaDataSource;
import android.media.MediaPlayer;
import android.os.Handler;
import android.os.HandlerThread;
import android.view.View;
import android.widget.AdapterView;
import android.widget.ArrayAdapter;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.SeekBar;
import android.widget.Spinner;
import android.widget.TextView;

import java.io.IOException;
import java.util.Locale;
import org.json.JSONArray;
import org.json.JSONException;

/** One foreground server session. The decoder only sees authenticated ranges. */
final class RecordingPlayer {
    private static native String nativeTracks(long id);
    private static native boolean nativeValid(long id);
    private static native byte[] nativeRead(long id, int track, long offset);
    static native void nativeClose(long id);

    private final Activity activity;
    private final long id;
    private final AudioManager audio;
    private final AudioFocusRequest focus;
    private final HandlerThread decoder = new HandlerThread("pwq-recording");
    private final Handler worker;
    private final AlertDialog dialog;
    private final TextView time;
    private final Button toggle;
    private final SeekBar seek;
    private final Spinner track;
    private volatile boolean closed;
    private volatile int selected = -1;
    private boolean dragging;
    // Only accessed from decoder's Looper.
    private MediaPlayer player;
    private boolean ready;
    private static final AudioAttributes SPEECH = new AudioAttributes.Builder()
            .setUsage(AudioAttributes.USAGE_MEDIA)
            .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH).build();

    RecordingPlayer(Activity activity, long id) {
        this.activity = activity;
        this.id = id;
        decoder.start();
        worker = new Handler(decoder.getLooper());
        audio = activity.getSystemService(AudioManager.class);
        focus = new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
                .setAudioAttributes(SPEECH).setWillPauseWhenDucked(true)
                .setOnAudioFocusChangeListener(change -> {
                    if (change < 0 && ready) pause();
                }, worker).build();
        LinearLayout body = new LinearLayout(activity);
        body.setOrientation(LinearLayout.VERTICAL);
        int pad = (int)(20 * activity.getResources().getDisplayMetrics().density);
        body.setPadding(pad, pad, pad, 0);
        track = new Spinner(activity);
        track.setContentDescription("Audio track");
        track.setVisibility(View.GONE);
        time = new TextView(activity);
        seek = new SeekBar(activity);
        seek.setContentDescription("Recording position");
        toggle = new Button(activity);
        body.addView(track);
        body.addView(time);
        body.addView(seek);
        body.addView(toggle);
        disabled("Looking for shared audio…");
        dialog = new AlertDialog.Builder(activity).setTitle("Session audio").setView(body)
                .setNegativeButton("Close", null).setOnDismissListener(d -> close()).create();
        toggle.setOnClickListener(v -> worker.post(this::togglePlay));
        seek.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener() {
            public void onStartTrackingTouch(SeekBar bar) { dragging = true; }
            public void onStopTrackingTouch(SeekBar bar) {
                dragging = false;
                seekTo(bar.getProgress());
            }
            public void onProgressChanged(SeekBar bar, int pos, boolean user) {
                if (!user) return;
                time.setText(position(pos, bar.getMax()));
                if (!dragging) seekTo(pos); // Keyboard or accessibility action.
            }
        });
    }

    void show() {
        dialog.show();
        worker.post(() -> {
            try {
                JSONArray tracks = new JSONArray(nativeTracks(id));
                String[] names = new String[tracks.length()];
                long[] sizes = new long[tracks.length()];
                for (int i = 0; i < names.length; ++i) {
                    JSONArray row = tracks.getJSONArray(i);
                    names[i] = row.getString(0);
                    sizes[i] = row.getLong(1);
                }
                activity.runOnUiThread(() -> select(names, sizes));
            } catch (JSONException e) {
                activity.runOnUiThread(() -> disabled("Audio unavailable. Check access and reopen."));
            }
        });
    }

    private void select(String[] names, long[] sizes) {
        if (closed) return;
        if (names.length == 0) {
            disabled("No audio has been shared for this session.");
            return;
        }
        track.setVisibility(View.VISIBLE);
        track.setOnItemSelectedListener(new AdapterView.OnItemSelectedListener() {
            public void onNothingSelected(AdapterView<?> parent) {}
            public void onItemSelected(AdapterView<?> parent, View item, int index, long key) {
                selected = index;
                disabled("Loading audio…");
                worker.post(() -> prepare(index, sizes[index]));
            }
        });
        track.setAdapter(new ArrayAdapter<>(activity, android.R.layout.simple_spinner_dropdown_item, names));
    }

    private void disabled(String message) {
        time.setText(message);
        seek.setEnabled(false);
        seek.setProgress(0);
        toggle.setEnabled(false);
        toggle.setText("Play");
    }

    private void prepare(int index, long size) {
        release();
        if (closed || index != selected) return;
        try {
            player = new MediaPlayer();
            player.setAudioAttributes(SPEECH);
            player.setOnPreparedListener(p -> {
                if (p != player || closed || index != selected) return;
                ready = true;
                tick.run();
            });
            player.setOnCompletionListener(p -> {
                if (p == player) audio.abandonAudioFocusRequest(focus);
            });
            player.setOnErrorListener((p, what, extra) -> {
                if (p == player) failed();
                return true;
            });
            player.setDataSource(new Source(index, size));
            player.prepareAsync();
        } catch (RuntimeException e) {
            failed();
        }
    }

    private void togglePlay() {
        if (!ready || closed) return;
        if (!nativeValid(id)) { failed(); return; }
        if (player.isPlaying()) {
            pause();
        } else if (audio.requestAudioFocus(focus) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED) {
            player.start();
        } else {
            activity.runOnUiThread(() -> android.widget.Toast.makeText(activity,
                    "Audio is in use. Try again.", android.widget.Toast.LENGTH_SHORT).show());
        }
    }

    private void pause() {
        if (player.isPlaying()) player.pause();
        audio.abandonAudioFocusRequest(focus);
    }

    private void seekTo(int pos) {
        worker.post(() -> {
            if (ready && !closed) player.seekTo(pos, MediaPlayer.SEEK_CLOSEST);
        });
    }

    private static String stamp(int ms) {
        int s = Math.max(ms, 0) / 1000;
        return String.format(Locale.ROOT, "%d:%02d:%02d", s / 3600, (s / 60) % 60, s % 60);
    }

    private static String position(int pos, int duration) {
        return duration > 0 ? stamp(pos) + " / " + stamp(duration) : stamp(pos);
    }

    private final Runnable tick = new Runnable() {
        public void run() {
            if (closed || !ready) return;
            if (!nativeValid(id)) { failed(); return; }
            int index = selected;
            int duration = player.getDuration();
            int pos = player.getCurrentPosition();
            boolean playing = player.isPlaying();
            activity.runOnUiThread(() -> {
                if (closed || index != selected) return;
                toggle.setEnabled(true);
                toggle.setText(playing ? "Pause" : "Play");
                if (!dragging) {
                    time.setText(position(pos, duration));
                    seek.setEnabled(duration > 0);
                    seek.setMax(Math.max(0, duration));
                    seek.setProgress(pos);
                }
            });
            worker.postDelayed(this, 300);
        }
    };

    private void failed() {
        release();
        activity.runOnUiThread(() -> disabled("Cannot play this track. Check access or try another format."));
    }

    private void release() {
        worker.removeCallbacks(tick);
        ready = false;
        if (player != null) {
            player.release();
            player = null;
            audio.abandonAudioFocusRequest(focus);
        }
    }

    void close() {
        if (closed) return;
        closed = true;
        nativeClose(id);
        dialog.dismiss();
        worker.post(() -> {
            release();
            decoder.quitSafely();
        });
    }

    /** MediaDataSource serialises framework calls. No files or long-lived audio cache. */
    private final class Source extends MediaDataSource {
        private final int index;
        private final long size;
        private long start;
        private byte[] bytes;

        Source(int index, long size) {
            this.index = index;
            this.size = size;
        }

        @Override public long getSize() { return size; }
        @Override public void close() { bytes = null; }

        @Override public int readAt(long offset, byte[] dest, int destOffset, int count) throws IOException {
            if (closed || index != selected || !nativeValid(id) || offset < 0) throw new IOException();
            if (count == 0) return 0;
            if (offset >= size) return -1;
            if (bytes == null || offset < start || offset >= start + bytes.length) {
                bytes = nativeRead(id, index, offset);
                if (bytes == null || closed || index != selected) throw new IOException();
                start = offset;
            }
            int pos = (int)(offset - start);
            int length = Math.min(count, bytes.length - pos);
            System.arraycopy(bytes, pos, dest, destOffset, length);
            return length;
        }
    }
}
