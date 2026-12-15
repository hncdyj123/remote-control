#ifndef RC_MOBILE_FFI_H
#define RC_MOBILE_FFI_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct RcFrameHandle {
    uint32_t seq;
    uint32_t width;
    uint32_t height;
    size_t data_len;
    uint8_t *data_ptr;
    size_t capacity;
} RcFrameHandle;

int32_t rc_mobile_init(const char *data_dir, const char *os_name, const char *device_name);
void rc_mobile_free_string(char *ptr);
char *rc_mobile_get_state_json(void);

int32_t rc_mobile_login(
    const char *server_host,
    uint16_t http_port,
    uint16_t signal_port,
    const char *username,
    const char *password
);
int32_t rc_mobile_logout(void);
int32_t rc_mobile_update_network_config(
    const char *server_host,
    uint16_t http_port,
    int32_t force_relay,
    int32_t quality_preset
);

int32_t rc_mobile_refresh_devices(void);
int32_t rc_mobile_update_device_remark(const char *device_id, const char *remark);
int32_t rc_mobile_unbind_device(const char *device_id);
int32_t rc_mobile_remove_saved_device(const char *device_id);
int32_t rc_mobile_clear_history(void);

int32_t rc_mobile_connect(const char *target_id, const char *raw_code);
int32_t rc_mobile_disconnect(void);

int32_t rc_mobile_send_pointer_move(float norm_x, float norm_y);
int32_t rc_mobile_send_pointer_button(float norm_x, float norm_y, uint8_t button, int32_t pressed);
int32_t rc_mobile_send_pointer_wheel(int32_t delta_y);
int32_t rc_mobile_send_key_action(uint16_t vk_code, int32_t pressed);
int32_t rc_mobile_send_text_input(const char *text);
int32_t rc_mobile_send_ctrl_alt_del(void);
int32_t rc_mobile_send_lock_screen(void);
int32_t rc_mobile_set_quality(uint8_t preset_idx);
int32_t rc_mobile_set_local_ips(const char *ips_csv);
int32_t rc_mobile_set_frame_rate(uint8_t max_fps);
int32_t rc_mobile_set_cursor_overlay(int32_t show_dot);
int32_t rc_mobile_set_monitor(int32_t monitor_index);
int32_t rc_mobile_set_audio_enabled(int32_t enabled);
int32_t rc_mobile_take_audio_pcm(int16_t *out_samples, size_t max_samples);
int32_t rc_mobile_set_video_codec(int32_t prefer_h264);

int32_t rc_mobile_file_list_remote(const char *path);
int32_t rc_mobile_file_download(const char *remote_path, const char *local_dir);
int32_t rc_mobile_file_upload(const char *local_path, const char *remote_dir);
int32_t rc_mobile_file_cancel(uint32_t transfer_id);

int32_t rc_mobile_push_clipboard_text(const char *text);
char *rc_mobile_take_remote_clipboard_text(void);

int32_t rc_mobile_take_latest_frame(uint32_t last_seen_seq, RcFrameHandle *out_frame);
void rc_mobile_free_frame(RcFrameHandle *frame);

#ifdef __cplusplus
}
#endif

#endif /* RC_MOBILE_FFI_H */
