#include "CallWhisper.h"

#include <algorithm>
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

bool call_whisper_run(struct whisper_context *context, const float *audio, int32_t count,
                      const int32_t *prompt, int32_t prompt_count, int32_t beam_size, int32_t max_tokens) {
    auto params = whisper_full_default_params(beam_size > 1 ? WHISPER_SAMPLING_BEAM_SEARCH : WHISPER_SAMPLING_GREEDY);
    params.language = "en";
    params.n_threads = std::clamp(std::thread::hardware_concurrency(), 1u, 6u);
    params.no_context = true;
    params.no_timestamps = false;
    params.token_timestamps = true;
    params.print_progress = false;
    params.print_realtime = false;
    params.print_timestamps = false;
    if (beam_size > 0) {
        params.beam_search.beam_size = beam_size;
        params.temperature_inc = 0;
        params.max_tokens = max_tokens;
    }
    if (prompt_count > 0) {
        params.prompt_tokens = prompt;
        params.prompt_n_tokens = prompt_count;
        params.carry_initial_prompt = true;
    }
    return whisper_full(context, params, audio, count) == 0;
}

// Keep the version-specific whisper_token_data layout out of the Rust bindings.
const char *call_whisper_token(struct whisper_context *context, int32_t segment,
                               int32_t index, struct call_whisper_token_data *out) {
    const auto token = whisper_full_get_token_data(context, segment, index);
    *out = {token.t0, token.t1, token.id, token.plog};
    return whisper_full_get_token_text(context, segment, index);
}
