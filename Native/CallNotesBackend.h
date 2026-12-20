#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif
char *call_notes_storage_request(const uint8_t *data, size_t length);
char *call_notes_storage_append(const char *path, const uint8_t *data, size_t length, bool journal);
void call_notes_storage_free(char *value);
char *cn_zip_export(const char *manifest);
void *call_notes_reference_index(const uint8_t *data, size_t length);
char *call_notes_reference_matches(const void *index, const char *text);
void call_notes_reference_index_free(void *index);
#ifdef __cplusplus
}
#endif
