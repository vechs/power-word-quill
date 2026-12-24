#include "CallWhisper.h"

#include <algorithm>
#include <array>
#include <cmath>
#include <map>
#include <mutex>
#include <vector>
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

namespace {
// Whisper calls the logit filter from parallel beam workers. Retain only
// ranks, never the vocabulary-sized logit arrays. All storage belongs to one
// synchronous decode. Timestamp IDs are part of the prefix too, so we never
// substitute choices from a different beam, window or temperature retry.
using Prefix = std::vector<whisper_token>;
using Ranking = std::array<whisper_token, 4>;
struct Choices {
    call_whisper_choices *out;
    int capacity;
    std::mutex lock;
    std::map<Prefix, Ranking> ranks;
    Prefix emitted;
};

void observe(whisper_context *ctx, whisper_state *, const whisper_token_data *tokens,
             int n, float *logits, void *data) {
    auto &choices = *static_cast<Choices *>(data);
    if (!n) {
        // The initial call is made before the worker threads start. Only
        // timestamps are legal at step zero when timestamps are enabled.
        choices.ranks.clear();
        choices.emitted.clear();
        return;
    }
    if (!choices.capacity) return;
    Ranking top = {-1, -1, -1, -1};
    const int end = whisper_token_eot(ctx);
    for (int i = 0; i < end; ++i) {
        if ((top.back() >= 0 && logits[i] <= logits[top.back()]) || !std::isfinite(logits[i])) continue;
        size_t j = top.size() - 1;
        while (j && (top[j - 1] < 0 || logits[i] > logits[top[j - 1]])) {
            top[j] = top[j - 1];
            --j;
        }
        top[j] = i;
    }
    // Drop negligible candidates rather than filling every menu slot.
    for (auto &id : top) {
        if (id >= 0 && logits[id] < logits[top[0]] - 5.0f) id = -1;
    }
    Prefix prefix;
    prefix.reserve(n);
    for (int i = 0; i < n; ++i) prefix.push_back(tokens[i].id);
    std::lock_guard<std::mutex> guard(choices.lock);
    choices.ranks.emplace(std::move(prefix), top);
}

// Segment callbacks run after beam workers join. An unmatched prefix (e.g.
// omitted timestamp tokens between segments) simply has no alternatives.
void emit(whisper_context *ctx, whisper_state *state, int count, void *data) {
    auto &choices = *static_cast<Choices *>(data);
    const int end = whisper_full_n_segments_from_state(state);
    for (int s = end - count; s < end; ++s) {
        const int n = whisper_full_n_tokens_from_state(state, s);
        for (int i = 0; i < n; ++i) {
            if (!choices.capacity) return;
            auto token = whisper_full_get_token_data_from_state(state, s, i);
            if (token.id < whisper_token_eot(ctx)) {
                const auto it = choices.ranks.find(choices.emitted);
                if (it != choices.ranks.end()) {
                    call_whisper_choices row{s, i, {}};
                    int k = 0;
                    for (auto id : it->second) {
                        if (id >= 0 && id != token.id) row.tokens[k++] = whisper_token_to_str(ctx, id);
                    }
                    if (k) {
                        *choices.out++ = row;
                        --choices.capacity;
                    }
                }
            }
            choices.emitted.push_back(token.id);
        }
    }
}
} // namespace

bool call_whisper_decode(struct whisper_context *context, const float *audio, int32_t count,
                      const int32_t *prompt, int32_t prompt_count, int32_t beam_size, int32_t max_tokens,
                      struct call_whisper_choices *out, int32_t capacity) {
    Choices choices{out, capacity, {}, {}, {}};
    auto params = whisper_full_default_params(beam_size > 1 ? WHISPER_SAMPLING_BEAM_SEARCH : WHISPER_SAMPLING_GREEDY);
    params.language = "en";
    if (out && capacity > 0) {
        params.logits_filter_callback = observe;
        params.logits_filter_callback_user_data = &choices;
        params.new_segment_callback = emit;
        params.new_segment_callback_user_data = &choices;
    }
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
