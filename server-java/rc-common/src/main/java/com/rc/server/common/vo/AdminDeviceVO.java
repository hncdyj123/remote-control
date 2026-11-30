package com.rc.server.common.vo;

import lombok.AllArgsConstructor;
import lombok.Builder;
import lombok.Data;
import lombok.NoArgsConstructor;

/**
 * 后台管理设备视图对象 VO（融合持久化记录与实时在线状态）.
 *
 * @author rc-team
 * @since 2026/11/30
 */
@Data
@Builder
@NoArgsConstructor
@AllArgsConstructor
public class AdminDeviceVO {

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
     * 当前是否在线.
     */
    private Boolean online;

    /**
     * 当前公网 TCP 地址（在线时有值）.
     */
    private String publicTcpAddr;

    /**
     * 当前公网 UDP 反射地址（在线时有值）.
     */
    private String publicUdpAddr;

    /**
     * 最近一次上线公网 IP.
     */
    private String lastPublicIp;

    /**
     * 最近在线毫秒时间戳.
     */
    private Long lastSeenMs;

    /**
     * 备注信息.
     */
    private String remark;
}
