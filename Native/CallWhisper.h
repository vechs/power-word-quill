#pragma once
#include <stdbool.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif
struct whisper_context;
struct call_whisper_gpu {
    const char *backend;
    const char *description;
    bool integrated;
};
bool call_whisper_gpu_info(int32_t index, struct call_whisper_gpu *gpu);
struct whisper_context *call_whisper_open(const char *path, int32_t gpu_index);
char *call_whisper_decode(struct whisper_context *context, const float *audio, int32_t count, const char *prompt);
char *call_whisper_rewhisper_pass(struct whisper_context *context, const float *audio, int32_t count,
                                const char *before, const char *after, int32_t beam_size, float *confidence);
void call_whisper_close(struct whisper_context *context);
void call_whisper_free_text(char *text);
#ifdef __cplusplus
}
#endif
