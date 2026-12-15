#include "CallWhisper.h"

#include <algorithm>
#include <cstdlib>
#include <cstring>
#include <string>
#include <thread>
#include <ggml-backend.h>
#include <whisper.h>

// whisper.cpp numbers GPU and integrated-GPU devices in registry order.
static ggml_backend_dev_t gpu_at(int32_t index) {
    for (size_t i = 0; i < ggml_backend_dev_count(); ++i) {
        auto device = ggml_backend_dev_get(i);
        auto type = ggml_backend_dev_type(device);
        if ((type == GGML_BACKEND_DEVICE_TYPE_GPU || type == GGML_BACKEND_DEVICE_TYPE_IGPU) && index-- == 0) {
            return device;
        }
    }
    return nullptr;
}

bool call_whisper_gpu_info(int32_t index, struct call_whisper_gpu *gpu) {
    auto device = gpu_at(index);
    if (!device) {
        return false;
    }
    gpu->backend = ggml_backend_reg_name(ggml_backend_dev_backend_reg(device));
    gpu->description = ggml_backend_dev_description(device);
    if (!gpu->description || !*gpu->description) {
        gpu->description = ggml_backend_dev_name(device);
    }
    gpu->integrated = ggml_backend_dev_type(device) == GGML_BACKEND_DEVICE_TYPE_IGPU;
    return true;
}

struct whisper_context *call_whisper_open(const char *path, int32_t gpu_index) {
    auto params = whisper_context_default_params();
    params.use_gpu = gpu_index >= 0;
    if (params.use_gpu) {
        auto device = gpu_at(gpu_index);
        auto probe = device ? ggml_backend_dev_init(device, nullptr) : nullptr;
        if (!probe) {
            return nullptr;
        }
        ggml_backend_free(probe);
        params.gpu_device = gpu_index;
    }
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
