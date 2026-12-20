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
// A zero beam size selects the default live decoder. The prompt is borrowed
// for this call only. Read results from the context via the whisper C API.
bool call_whisper_run(struct whisper_context *context, const float *audio, int32_t count,
                      const int32_t *prompt, int32_t prompt_count, int32_t beam_size, int32_t max_tokens);
float call_whisper_token_logp(struct whisper_context *context, int32_t segment, int32_t index, int32_t *id);
#ifdef __cplusplus
}
#endif
