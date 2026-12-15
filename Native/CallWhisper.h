#pragma once
#include <stdbool.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif
struct whisper_context;
struct whisper_context *call_whisper_open(const char *path, bool use_gpu);
char *call_whisper_decode(struct whisper_context *context, const float *audio, int32_t count, const char *prompt);
void call_whisper_close(struct whisper_context *context);
void call_whisper_free_text(char *text);
#ifdef __cplusplus
}
#endif
