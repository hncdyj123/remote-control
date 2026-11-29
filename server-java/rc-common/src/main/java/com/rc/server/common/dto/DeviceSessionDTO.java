package com.rc.server.common.dto;

import java.util.List;
import lombok.AllArgsConstructor;
import lombok.Builder;
import lombok.Data;
import lombok.NoArgsConstructor;

/**
 * 远控协商会话上下文 DTO.
 *
 * @author rc-team
 * @since 2026/11/27
 */
@Data
@Builder
@NoArgsConstructor
@AllArgsConstructor
public class DeviceSessionDTO {

    /**
     * 会话 ID.
     */
    private String sessionId;

    /**
     * 主控端识别码.
     */
    private String controllerId;

    /**
     * 被控端识别码.
     */
    private String controlledId;

    /**
     * 主控端候选地址列表.
     */
    private List<String> controllerCandidates;

    /**
     * 是否强制中继.
     */
    private Boolean forceRelay;

    /**
     * 创建时间戳（毫秒）.
     */
    private Long createdAtMs;
}
