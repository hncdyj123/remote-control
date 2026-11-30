package com.rc.server.common.dto;

import java.util.Map;
import lombok.AllArgsConstructor;
import lombok.Builder;
import lombok.Data;
import lombok.NoArgsConstructor;

/**
 * 服务端本地 JSON 持久化存储结构 DTO.
 *
 * @author rc-team
 * @since 2026/11/30
 */
@Data
@Builder
@NoArgsConstructor
@AllArgsConstructor
public class PersistedStoreDTO {

    /**
     * 访问令牌 HMAC 密钥.
     */
    private String authSecret;

    /**
     * 中继令牌 HMAC 密钥.
     */
    private String relaySecret;

    /**
     * 用户表（username -> UserRecordDTO）.
     */
    private Map<String, UserRecordDTO> users;

    /**
     * 设备表（deviceId -> DeviceRecordDTO）.
     */
    private Map<String, DeviceRecordDTO> devices;
}
