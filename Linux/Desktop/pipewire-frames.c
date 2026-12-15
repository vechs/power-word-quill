// Reads the portal-authorized node passed by the desktop. Frames are written
// as packed RGB at 1440×900 and kept in memory by the caller.
#include <errno.h>
#include <limits.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#include <pipewire/pipewire.h>
#include <spa/param/buffers.h>
#include <spa/param/video/format-utils.h>
#include <spa/pod/builder.h>

enum { WIDTH = 1440, HEIGHT = 900 };

struct capture {
    struct pw_main_loop *loop;
    struct pw_stream *stream;
    struct spa_video_info_raw format;
    uint8_t *pixels;
    uint64_t last_frame_ms;
    int failed;
};

static uint64_t monotonic_ms(void) {
    struct timespec now;
    clock_gettime(CLOCK_MONOTONIC, &now);
    return (uint64_t)now.tv_sec * 1000 + (uint64_t)now.tv_nsec / 1000000;
}

static void state_changed(void *data, enum pw_stream_state old,
                          enum pw_stream_state state, const char *error) {
    (void)old;
    struct capture *capture = data;
    if (state == PW_STREAM_STATE_ERROR || state == PW_STREAM_STATE_UNCONNECTED) {
        if (error) fprintf(stderr, "PipeWire screen stream: %s\n", error);
        capture->failed = state == PW_STREAM_STATE_ERROR;
        pw_main_loop_quit(capture->loop);
    }
}

static void format_changed(void *data, uint32_t id, const struct spa_pod *parameter) {
    struct capture *capture = data;
    if (id != SPA_PARAM_Format || parameter == NULL) return;
    if (spa_format_video_raw_parse(parameter, &capture->format) < 0) {
        fprintf(stderr, "PipeWire did not negotiate packed video\n");
        capture->failed = 1;
        pw_main_loop_quit(capture->loop);
        return;
    }
    int format = capture->format.format;
    unsigned pixel_size = format == SPA_VIDEO_FORMAT_RGB || format == SPA_VIDEO_FORMAT_BGR ? 3 : 4;
    uint64_t stride = (uint64_t)capture->format.size.width * pixel_size;
    uint64_t size = stride * capture->format.size.height;
    if (size == 0 || size > INT32_MAX) {
        fprintf(stderr, "PipeWire negotiated an unsupported frame size\n");
        capture->failed = 1;
        pw_main_loop_quit(capture->loop);
        return;
    }
    uint8_t storage[1024];
    struct spa_pod_builder builder = SPA_POD_BUILDER_INIT(storage, sizeof(storage));
    const struct spa_pod *buffers = spa_pod_builder_add_object(
        &builder, SPA_TYPE_OBJECT_ParamBuffers, SPA_PARAM_Buffers,
        SPA_PARAM_BUFFERS_buffers, SPA_POD_CHOICE_RANGE_Int(6, 2, 32),
        SPA_PARAM_BUFFERS_blocks, SPA_POD_Int(1),
        SPA_PARAM_BUFFERS_size, SPA_POD_Int((int32_t)size),
        SPA_PARAM_BUFFERS_stride, SPA_POD_Int((int32_t)stride),
        SPA_PARAM_BUFFERS_dataType, SPA_POD_CHOICE_FLAGS_Int((1 << SPA_DATA_MemFd) | (1 << SPA_DATA_MemPtr)));
    pw_stream_update_params(capture->stream, &buffers, 1);
}

static void process_frame(void *data) {
    struct capture *capture = data;
    struct pw_buffer *buffer = pw_stream_dequeue_buffer(capture->stream);
    if (buffer == NULL) return;
    uint64_t now = monotonic_ms();
    const struct spa_buffer *source = buffer->buffer;
    unsigned w = capture->format.size.width, h = capture->format.size.height;
    if (now - capture->last_frame_ms < 170 || source->n_datas == 0 || w == 0 || h == 0) goto done;
    const struct spa_data *plane = &source->datas[0];
    if (plane->data == NULL || plane->chunk == NULL || plane->chunk->size == 0) goto done;
    int format = capture->format.format;
    int bgr = format == SPA_VIDEO_FORMAT_BGR || format == SPA_VIDEO_FORMAT_BGRx || format == SPA_VIDEO_FORMAT_BGRA;
    unsigned bytes = format == SPA_VIDEO_FORMAT_RGB || format == SPA_VIDEO_FORMAT_BGR ? 3 : 4;
    int32_t stride = plane->chunk->stride;
    if (stride == 0) stride = (int32_t)(w * bytes);
    if (stride < 0 || (unsigned)stride < w * bytes || plane->maxsize == 0) goto done;
    unsigned offset = plane->chunk->offset % plane->maxsize;
    uint64_t needed = (uint64_t)(h - 1) * (unsigned)stride + (uint64_t)w * bytes;
    if (needed > plane->maxsize - offset || needed > plane->chunk->size) goto done;
    const uint8_t *input = (const uint8_t *)plane->data + offset;
    unsigned out_w = WIDTH, out_h = HEIGHT;
    if ((uint64_t)w * HEIGHT > (uint64_t)h * WIDTH) out_h = WIDTH * h / w;
    else out_w = HEIGHT * w / h;
    if (out_w == 0 || out_h == 0) goto done;
    unsigned left = (WIDTH - out_w) / 2, top = (HEIGHT - out_h) / 2;
    if (out_w != WIDTH || out_h != HEIGHT) memset(capture->pixels, 0, WIDTH * HEIGHT * 3);
    for (unsigned y = 0; y < out_h; ++y) {
        const uint8_t *row = input + (uint64_t)(y * h / out_h) * (unsigned)stride;
        uint8_t *out = capture->pixels + ((size_t)(y + top) * WIDTH + left) * 3;
        for (unsigned x = 0; x < out_w; ++x) {
            const uint8_t *pixel = row + (x * w / out_w) * bytes;
            *out++ = pixel[bgr ? 2 : 0];
            *out++ = pixel[1];
            *out++ = pixel[bgr ? 0 : 2];
        }
    }
    capture->last_frame_ms = now;
    if (fwrite(capture->pixels, WIDTH * 3, HEIGHT, stdout) != HEIGHT || fflush(stdout) != 0) {
        pw_main_loop_quit(capture->loop);
    }
done:
    pw_stream_queue_buffer(capture->stream, buffer);
}

static const struct pw_stream_events events = {
    PW_VERSION_STREAM_EVENTS,
    .state_changed = state_changed,
    .param_changed = format_changed,
    .process = process_frame,
};

int main(int argc, char **argv) {
    if (argc != 2) {
        fputs("Expected the portal's PipeWire node ID and its connection on descriptor 3\n", stderr);
        return 2;
    }
    char *end = NULL;
    errno = 0;
    unsigned long node = strtoul(argv[1], &end, 10);
    if (errno || end == argv[1] || *end || node >= UINT32_MAX) return 2;
    pw_init(NULL, NULL);
    struct capture capture = {0};
    capture.pixels = malloc(WIDTH * HEIGHT * 3);
    capture.loop = pw_main_loop_new(NULL);
    if (!capture.loop || !capture.pixels) return 1;
    struct pw_context *context = pw_context_new(pw_main_loop_get_loop(capture.loop), NULL, 0);
    if (!context) return 1;
    struct pw_core *core = pw_context_connect_fd(context, 3, NULL, 0);
    if (!core) {
        perror("Connect to the portal PipeWire remote");
        return 1;
    }
    capture.stream = pw_stream_new(core, "Call Notes speaking indicators", pw_properties_new(
        PW_KEY_MEDIA_TYPE, "Video", PW_KEY_MEDIA_CATEGORY, "Capture", PW_KEY_MEDIA_ROLE, "Screen", NULL));
    if (!capture.stream) return 1;
    pw_stream_add_listener(capture.stream, &(struct spa_hook){0}, &events, &capture);
    uint8_t storage[1024];
    struct spa_pod_builder builder = SPA_POD_BUILDER_INIT(storage, sizeof(storage));
    const struct spa_pod *format = spa_pod_builder_add_object(
        &builder, SPA_TYPE_OBJECT_Format, SPA_PARAM_EnumFormat,
        SPA_FORMAT_mediaType, SPA_POD_Id(SPA_MEDIA_TYPE_video),
        SPA_FORMAT_mediaSubtype, SPA_POD_Id(SPA_MEDIA_SUBTYPE_raw),
        SPA_FORMAT_VIDEO_format, SPA_POD_CHOICE_ENUM_Id(7, SPA_VIDEO_FORMAT_BGRx,
            SPA_VIDEO_FORMAT_BGRx, SPA_VIDEO_FORMAT_RGBx, SPA_VIDEO_FORMAT_BGRA,
            SPA_VIDEO_FORMAT_RGBA, SPA_VIDEO_FORMAT_RGB, SPA_VIDEO_FORMAT_BGR),
        SPA_FORMAT_VIDEO_size, SPA_POD_CHOICE_RANGE_Rectangle(
            &SPA_RECTANGLE(1920, 1080), &SPA_RECTANGLE(16, 16), &SPA_RECTANGLE(16384, 16384)),
        SPA_FORMAT_VIDEO_framerate, SPA_POD_CHOICE_RANGE_Fraction(
            &SPA_FRACTION(30, 1), &SPA_FRACTION(0, 1), &SPA_FRACTION(240, 1)));
    int connected = pw_stream_connect(capture.stream, PW_DIRECTION_INPUT, (uint32_t)node,
        PW_STREAM_FLAG_AUTOCONNECT | PW_STREAM_FLAG_MAP_BUFFERS | PW_STREAM_FLAG_DONT_RECONNECT,
        &format, 1);
    if (connected < 0) {
        fprintf(stderr, "Connect to PipeWire video node: %s\n", strerror(-connected));
        capture.failed = 1;
    } else {
        pw_main_loop_run(capture.loop);
    }
    pw_stream_destroy(capture.stream);
    pw_core_disconnect(core);
    pw_context_destroy(context);
    pw_main_loop_destroy(capture.loop);
    free(capture.pixels);
    pw_deinit();
    return capture.failed;
}
