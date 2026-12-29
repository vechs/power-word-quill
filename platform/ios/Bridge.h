#include <stdbool.h>

// quill_mobile and the pinned gpui-mobile embedded UIKit interface.
void pwq_ios_register(void);
void pwq_ios_connect(const char *origin, const char *token);
void pwq_ios_close(void);
bool pwq_ios_current_frame(void);
void gpui_ios_set_embedded(void);
void gpui_ios_run_demo(void);
void *gpui_ios_get_window(void);
void *gpui_ios_view_controller(void *window);
void gpui_ios_layout_view(void *window);
bool gpui_ios_request_frame(void *window);
void gpui_ios_did_become_active(void *app);
void gpui_ios_will_resign_active(void *app);
