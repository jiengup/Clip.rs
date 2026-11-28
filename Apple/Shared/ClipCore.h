#ifndef CLIP_CORE_H
#define CLIP_CORE_H

#include <stdbool.h>

/// Execute one JSON request against a SQLite history database.
/// Returns an owned UTF-8 JSON response. Free it with clip_core_free.
char *clip_core_call(const char *db_path, bool read_only, const char *request_json);
void clip_core_free(char *response);

#endif
