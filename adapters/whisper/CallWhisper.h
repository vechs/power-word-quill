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
struct call_whisper_token_data {
    int64_t start;
    int64_t end;
    int32_t id;
    float logp;
};
// Times use whisper.cpp's 10 ms ticks. The caller copies token bytes before
// the next decode. A token may be only part of a UTF-8 code point.
const char *call_whisper_token(struct whisper_context *context, int32_t segment,
                               int32_t index, struct call_whisper_token_data *out);
#ifdef __cplusplus
}
#endif
