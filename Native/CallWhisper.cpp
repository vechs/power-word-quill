#include "CallWhisper.h"

#include <algorithm>
#include <cmath>
#include <cstdlib>
#include <cstring>
#include <string>
#include <thread>
#include <vector>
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

static whisper_full_params decode_params(whisper_sampling_strategy strategy) {
    auto params = whisper_full_default_params(strategy);
    params.language = "en";
    params.n_threads = std::clamp(std::thread::hardware_concurrency(), 1u, 6u);
    params.no_context = true;
    params.no_timestamps = true;
    params.print_progress = false;
    params.print_realtime = false;
    params.print_timestamps = false;
    return params;
}

static char *decode(struct whisper_context *context, const float *audio, int32_t count,
                    whisper_full_params params, float *confidence = nullptr) {
    if (whisper_full(context, params, audio, count) != 0) {
        return nullptr;
    }

    std::string transcript;
    double log_probability = 0;
    int tokens = 0;
    for (int i = 0; i < whisper_full_n_segments(context); ++i) {
        transcript += whisper_full_get_segment_text(context, i);
        if (confidence) {
            for (int j = 0; j < whisper_full_n_tokens(context, i); ++j) {
                const auto token = whisper_full_get_token_data(context, i, j);
                if (token.id < whisper_token_eot(context) && std::isfinite(token.plog)) {
                    log_probability += token.plog;
                    ++tokens;
                }
            }
        }
    }
    if (confidence && tokens > 0) {
        if (params.max_tokens > 0 && tokens >= params.max_tokens) {
            return nullptr;
        }
        *confidence = static_cast<float>(log_probability / tokens);
    }
    return strdup(transcript.c_str());
}

char *call_whisper_decode(struct whisper_context *context, const float *audio, int32_t count, const char *prompt) {
    auto params = decode_params(WHISPER_SAMPLING_GREEDY);
    params.initial_prompt = prompt;
    return decode(context, audio, count, params);
}

static std::vector<whisper_token> tokenize(struct whisper_context *context, const char *text) {
    std::vector<whisper_token> tokens(std::strlen(text) + 1);
    const int count = whisper_tokenize(context, text, tokens.data(), tokens.size());
    if (count <= 0) {
        return {};
    }
    tokens.resize(count);
    const auto end_of_text = whisper_token_eot(context);
    tokens.erase(std::remove_if(tokens.begin(), tokens.end(), [end_of_text](whisper_token token) {
        return token >= end_of_text;
    }), tokens.end());
    return tokens;
}

char *call_whisper_rewhisper_pass(struct whisper_context *context, const float *audio, int32_t count,
                                const char *before, const char *after, int32_t beam_size, float *confidence) {
    auto params = decode_params(beam_size > 1 ? WHISPER_SAMPLING_BEAM_SEARCH : WHISPER_SAMPLING_GREEDY);
    params.beam_search.beam_size = beam_size;
    params.temperature_inc = 0;
    const float seconds = static_cast<float>(count) / WHISPER_SAMPLE_RATE;
    params.max_tokens = static_cast<int>(std::ceil(seconds * 12)) + 5;

    auto previous = tokenize(context, before);
    auto following = tokenize(context, after);
    auto earlier_label = tokenize(context, "\nEarlier dialogue: ");
    auto later_label = tokenize(context, "Later dialogue: ");
    const int model_budget = std::max(0, whisper_n_text_ctx(context) / 2 - 1
        - static_cast<int>(earlier_label.size() + later_label.size()));
    // A long dialogue prefix can overwhelm the acoustic evidence in short clips.
    const int budget = std::min(model_budget, static_cast<int>(std::ceil(seconds * 24)));
    const int before_count = std::min<int>(previous.size(), budget - std::min<int>(following.size(), budget / 2));
    const int after_count = std::min<int>(following.size(), budget - before_count);
    std::vector<whisper_token> prompt;
    // Keep the nearest tokens on both sides, with earlier dialogue closest to the decode.
    if (after_count > 0) {
        prompt = later_label;
        prompt.insert(prompt.end(), following.begin(), following.begin() + after_count);
    }
    if (before_count > 0) {
        if (!prompt.empty()) {
            prompt.insert(prompt.end(), earlier_label.begin(), earlier_label.end());
        }
        prompt.insert(prompt.end(), previous.end() - before_count, previous.end());
    }
    if (!prompt.empty()) {
        params.prompt_tokens = prompt.data();
        params.prompt_n_tokens = static_cast<int>(prompt.size());
        params.carry_initial_prompt = true;
    }
    return decode(context, audio, count, params, confidence);
}

void call_whisper_close(struct whisper_context *context) {
    whisper_free(context);
}

void call_whisper_free_text(char *text) {
    free(text);
}
