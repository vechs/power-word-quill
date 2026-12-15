#include "CallWhisper.h"

#include <algorithm>
#include <cstdlib>
#include <cstring>
#include <string>
#include <thread>
#include <whisper.h>

struct whisper_context *call_whisper_open(const char *path, bool use_gpu) {
    auto params = whisper_context_default_params();
    params.use_gpu = use_gpu;
    return whisper_init_from_file_with_params(path, params);
}

char *call_whisper_decode(struct whisper_context *context, const float *audio, int32_t count, const char *prompt) {
    auto params = whisper_full_default_params(WHISPER_SAMPLING_GREEDY);
    params.language = "en";
    params.n_threads = std::clamp(std::thread::hardware_concurrency(), 1u, 6u);
    params.no_context = true;
    params.no_timestamps = true;
    params.print_progress = false;
    params.print_realtime = false;
    params.print_timestamps = false;
    params.initial_prompt = prompt;
    if (whisper_full(context, params, audio, count) != 0) {
        return nullptr;
    }

    std::string transcript;
    for (int i = 0; i < whisper_full_n_segments(context); ++i) {
        transcript += whisper_full_get_segment_text(context, i);
    }
    return strdup(transcript.c_str());
}

void call_whisper_close(struct whisper_context *context) {
    whisper_free(context);
}

void call_whisper_free_text(char *text) {
    free(text);
}
