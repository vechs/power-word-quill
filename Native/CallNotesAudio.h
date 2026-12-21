#pragma once
#include <stdbool.h>
#include <stddef.h>

typedef struct CallNotesHealth CallNotesHealth;
CallNotesHealth *call_notes_health_new(void);
char *call_notes_health_tick(CallNotesHealth *monitor, double offset, bool mic_receiving,
                            bool recent_frames, bool remote_speaking, bool remote_audio);
void call_notes_health_free(CallNotesHealth *monitor);

typedef struct CallNotesSpeechGate CallNotesSpeechGate;
typedef struct CallNotesSpeechPacket CallNotesSpeechPacket;
typedef struct CallNotesWhisper CallNotesWhisper;

float call_notes_speech_threshold(bool microphone);
CallNotesSpeechGate *call_notes_gate_new(void);
void call_notes_gate_free(CallNotesSpeechGate *gate);
CallNotesSpeechPacket *call_notes_gate_ingest(CallNotesSpeechGate *gate, const float *samples, size_t count,
                                            double time, bool microphone, const char *names_json,
                                            float rms, bool remote_present);
CallNotesSpeechPacket *call_notes_gate_finish(CallNotesSpeechGate *gate, bool microphone);
char *call_notes_packet_metadata(const CallNotesSpeechPacket *packet);
const float *call_notes_packet_samples(const CallNotesSpeechPacket *packet, size_t *length);
void call_notes_packet_free(CallNotesSpeechPacket *packet);

CallNotesWhisper *call_notes_whisper_open(const char *path, bool use_gpu);
int call_notes_whisper_vault(CallNotesWhisper *context, const char *path);
char *call_notes_whisper_decode(CallNotesWhisper *context, const float *audio, size_t count);
void call_notes_whisper_close(CallNotesWhisper *context);
void call_notes_audio_text_free(char *text);

typedef struct CallNotesRecorder CallNotesRecorder;
CallNotesRecorder *call_notes_recording_open(const char *path, double host_start, char **error);
void call_notes_recording_ingest(CallNotesRecorder *recorder, const float *samples, size_t count,
                                bool microphone, double host_time);
char *call_notes_recording_flush(CallNotesRecorder *recorder, double host_time);
char *call_notes_recording_finish(CallNotesRecorder *recorder, bool *published);
void call_notes_recording_free(CallNotesRecorder *recorder);
