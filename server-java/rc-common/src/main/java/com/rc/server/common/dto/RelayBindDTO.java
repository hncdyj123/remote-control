package com.rc.server.common.dto;

import com.fasterxml.jackson.annotation.JsonInclude;
import lombok.AllArgsConstructor;
import lombok.Builder;
import lombok.Data;
import lombok.NoArgsConstructor;

/**
 * TCP 中继通道握手绑定帧 DTO.
 *
 * @author rc-team
 * @since 2026/11/27
 */
@Data
@Builder
@NoArgsConstructor
@AllArgsConstructor
@JsonInclude(JsonInclude.Include.NON_NULL)
public class RelayBindDTO {

    /**
     * 帧类型（RELAY_BIND / RELAY_READY）.
     */
    private String type;

    /**
     * 会话 ID.
     */
    private String sessionId;

    /**
     * 设备识别码.
     */
    private String deviceId;

    /**
     * 角色（CONTROLLER / CONTROLLED）.
     */
    private String role;

    /**
     * 服务端签发的中继令牌.
     */
    private String relayToken;
}
