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
import android.widget.ScrollView;
import android.widget.TextView;

import java.io.IOException;
import java.util.HashMap;
import java.util.Locale;
import java.util.Map;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/** One foreground server session. The decoder only sees authenticated ranges. */
final class RecordingPlayer {
    private static native String nativeTracks(long id);
    private static native boolean nativeValid(long id);
    private static native byte[] nativeRead(long id, int track, long offset);
    static native void nativeClose(long id);

    private final Activity activity;
    interface Session {
        String tracks();
        boolean valid();
        byte[] read(int index, long offset);
        void close();
    }

    private final Session session;
    private final JSONObject labels;
    private final TextView hint;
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
    private boolean buffering;
    private int preparedIndex = -1;
    private int clock;
    private int resumeAt;
    private static final AudioAttributes SPEECH = new AudioAttributes.Builder()
            .setUsage(AudioAttributes.USAGE_MEDIA)
            .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH).build();

    RecordingPlayer(Activity activity, long id, String labels) {
        this(activity, new Session() {
            public String tracks() { return nativeTracks(id); }
            public boolean valid() { return nativeValid(id); }
            public byte[] read(int i, long offset) { return nativeRead(id, i, offset); }
            public void close() { nativeClose(id); }
        }, labels);
    }

    private String tr(String text) { return labels.optString(text, text); }

    private static JSONObject translations(String labels) {
        try { return new JSONObject(labels); }
        catch (JSONException invalid) { return new JSONObject(); }
    }

    RecordingPlayer(Activity activity, Session session, String labels) {
        this.activity = activity;
        this.session = session;
        this.labels = translations(labels);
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
        track.setContentDescription(tr("Audio track"));
        track.setVisibility(View.GONE);
        hint = new TextView(activity);
        hint.setVisibility(View.GONE);
        time = new TextView(activity);
        seek = new SeekBar(activity);
        seek.setContentDescription(tr("Recording position"));
        toggle = new Button(activity);
        body.addView(track);
        body.addView(hint);
        body.addView(time);
        body.addView(seek);
        body.addView(toggle);
        disabled("Looking for shared audio…");
        ScrollView scroll = new ScrollView(activity);
        scroll.addView(body);
        dialog = new AlertDialog.Builder(activity).setTitle(tr("Session audio")).setView(scroll)
                .setNegativeButton(tr("Close"), null).setOnDismissListener(d -> close()).create();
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
                JSONArray tracks = new JSONArray(session.tracks());
                String[] names = new String[tracks.length()];
                long[] sizes = new long[tracks.length()];
                int[] rooms = new int[tracks.length()];
                Map<Integer, Integer> counts = new HashMap<>();
                for (int i = 0; i < names.length; ++i) {
                    JSONArray row = tracks.getJSONArray(i);
                    rooms[i] = row.getInt(2);
                    counts.merge(rooms[i], 1, Integer::sum);
                    String room = rooms[i] > 0 ? " · " + tr("Microphone room") + " " + rooms[i] : "";
                    names[i] = (i + 1) + " · " + row.getString(0) + room;
                    sizes[i] = row.getLong(1);
                }
                if (!session.valid()) { activity.runOnUiThread(this::close); return; }
                activity.runOnUiThread(() -> select(names, sizes, rooms, counts));
            } catch (JSONException e) {
                activity.runOnUiThread(() -> disabled("Audio unavailable. Check access and reopen."));
            }
        });
    }

    private void select(String[] names, long[] sizes, int[] rooms, Map<Integer, Integer> counts) {
        if (closed) return;
        if (names.length == 0) {
            disabled("No audio has been shared for this session.");
            return;
        }
        // Also dismiss a paused, failed or still-preparing player after
        // revocation. This checks the local handle and never polls the server.
        worker.post(tick);
        track.setVisibility(View.VISIBLE);
        track.setOnItemSelectedListener(new AdapterView.OnItemSelectedListener() {
            public void onNothingSelected(AdapterView<?> parent) {}
            public void onItemSelected(AdapterView<?> parent, View item, int index, long key) {
                if (closed || index == selected) return;
                selected = index;
                dragging = false;
                disabled("Loading audio…");
                boolean aligned = rooms[index] > 0 && counts.get(rooms[index]) > 1;
                hint.setVisibility(aligned ? View.VISIBLE : View.GONE);
                hint.setText(tr("Switching tracks in this room keeps your position."));
                worker.post(() -> prepare(index, sizes[index], rooms[index]));
            }
        });
        track.setAdapter(new ArrayAdapter<>(activity, android.R.layout.simple_spinner_dropdown_item, names));
    }

    private void disabled(String message) {
        time.setText(tr(message));
        seek.setEnabled(false);
        seek.setProgress(0);
        toggle.setEnabled(false);
        toggle.setText(tr("Play"));
    }

    private void prepare(int index, long size, int room) {
        if (closed) return;
        if (!session.valid()) { activity.runOnUiThread(this::close); return; }
        try {
            // Only server-aligned takes share a clock. A switch is always
            // paused, including when the prior take was playing.
            if (room == 0 || clock != room) resumeAt = 0;
            else if (ready) resumeAt = Math.max(0, player.getCurrentPosition());
            clock = room;
            release();
            if (index != selected) return;
            preparedIndex = index;
            player = new MediaPlayer();
            player.setAudioAttributes(SPEECH);
            player.setOnInfoListener((p, what, extra) -> {
                if (closed || p != player || index != selected) return false;
                if (what == MediaPlayer.MEDIA_INFO_BUFFERING_START) buffering = true;
                else if (what == MediaPlayer.MEDIA_INFO_BUFFERING_END) buffering = false;
                else return false;
                return true;
            });
            player.setOnPreparedListener(p -> {
                if (p != player || closed || index != selected) return;
                if (!session.valid()) { activity.runOnUiThread(this::close); return; }
                int duration = p.getDuration();
                if (resumeAt > 0 && resumeAt < duration) {
                    p.setOnSeekCompleteListener(restored -> {
                        if (restored != player || closed || index != selected) return;
                        restored.setOnSeekCompleteListener(null);
                        ready = true;
                    });
                    p.seekTo(resumeAt, MediaPlayer.SEEK_CLOSEST);
                } else {
                    if (resumeAt > 0) activity.runOnUiThread(() -> {
                        if (!closed && selected == index)
                            hint.setText(tr("This take ends earlier. Starting at the beginning."));
                    });
                    resumeAt = 0;
                    ready = true;
                }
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
        if (!ready || closed || selected != preparedIndex) return;
        if (!session.valid()) { failed(); return; }
        if (player.isPlaying()) {
            pause();
        } else if (audio.requestAudioFocus(focus) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED) {
            player.start();
        } else {
            activity.runOnUiThread(() -> android.widget.Toast.makeText(activity,
                    tr("Audio is in use. Try again."), android.widget.Toast.LENGTH_SHORT).show());
        }
    }

    private void pause() {
        if (player.isPlaying()) player.pause();
        audio.abandonAudioFocusRequest(focus);
    }

    private void seekTo(int pos) {
        worker.post(() -> {
            if (ready && !closed && selected == preparedIndex && session.valid())
                player.seekTo(pos, MediaPlayer.SEEK_CLOSEST);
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
            if (closed) return;
            if (!session.valid()) { activity.runOnUiThread(RecordingPlayer.this::close); return; }
            worker.postDelayed(this, 300);
            if (!ready || selected != preparedIndex) return;
            int index = preparedIndex;
            int duration = player.getDuration();
            int pos = player.getCurrentPosition();
            boolean playing = player.isPlaying();
            boolean waiting = playing && buffering;
            activity.runOnUiThread(() -> {
                if (closed || index != selected) return;
                toggle.setEnabled(true);
                toggle.setText(tr(playing ? "Pause" : "Play"));
                if (!dragging) {
                    time.setText(waiting ? tr("Buffering…") : position(pos, duration));
                    seek.setEnabled(duration > 0);
                    seek.setMax(Math.max(0, duration));
                    seek.setProgress(pos);
                }
            });
        }
    };

    private void failed() {
        int index = preparedIndex;
        release();
        clock = 0;
        activity.runOnUiThread(() -> {
            if (!closed && index == selected)
                disabled("Cannot play this track. Check access or try another format.");
        });
    }

    private void release() {
        ready = false;
        buffering = false;
        preparedIndex = -1;
        if (player != null) {
            player.release();
            player = null;
            audio.abandonAudioFocusRequest(focus);
        }
    }

    void close() {
        if (closed) return;
        closed = true;
        session.close();
        dialog.dismiss();
        worker.post(() -> {
            worker.removeCallbacks(tick);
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
            if (closed || index != selected || !session.valid() || offset < 0) throw new IOException();
            if (count == 0) return 0;
            if (offset >= size) return -1;
            if (bytes == null || offset < start || offset >= start + bytes.length) {
                bytes = session.read(index, offset);
                if (bytes == null || closed || index != selected || !session.valid()) throw new IOException();
                start = offset;
            }
            int pos = (int)(offset - start);
            int length = Math.min(count, bytes.length - pos);
            System.arraycopy(bytes, pos, dest, destOffset, length);
            return length;
        }
    }
}
