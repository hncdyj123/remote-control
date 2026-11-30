package com.rc.server.common.dto;

import lombok.AllArgsConstructor;
import lombok.Builder;
import lombok.Data;
import lombok.NoArgsConstructor;

/**
 * 持久化设备记录 DTO.
 *
 * @author rc-team
 * @since 2026/11/30
 */
@Data
@Builder
@NoArgsConstructor
@AllArgsConstructor
public class DeviceRecordDTO {

    /**
     * 规范化设备识别码.
     */
    private String deviceId;

    /**
     * 设备名称.
     */
    private String deviceName;

    /**
     * 操作系统名称.
     */
    private String osName;

    /**
     * 归属用户名.
     */
    private String ownerUsername;

    /**
     * 是否允许上线.
     */
    private Boolean enabled;

    /**
     * 备注信息.
     */
    private String remark;

    /**
     * 最近一次公网 IP.
     */
    private String lastPublicIp;

    /**
     * 最近在线毫秒时间戳.
     */
    private Long lastSeenMs;

    /**
     * 首次登记毫秒时间戳.
     */
    private Long createdAtMs;
}
