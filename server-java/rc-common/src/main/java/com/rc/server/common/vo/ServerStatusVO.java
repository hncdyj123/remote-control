package com.rc.server.common.vo;

import lombok.AllArgsConstructor;
import lombok.Builder;
import lombok.Data;
import lombok.NoArgsConstructor;

/**
 * 服务端运行状态视图对象 VO.
 *
 * @author rc-team
 * @since 2026/11/27
 */
@Data
@Builder
@NoArgsConstructor
@AllArgsConstructor
public class ServerStatusVO {

    /**
     * 服务端实现（java）.
     */
    private String serverImpl;

    /**
     * 信令端口.
     */
    private Integer signalPort;

    /**
     * 中继端口.
     */
    private Integer relayPort;

    /**
     * 当前在线设备数量.
     */
    private Integer onlineDeviceCount;

    /**
     * 当前活跃中继会话数量.
     */
    private Long activeRelayCount;

    /**
     * 已运行秒数.
     */
    private Long uptimeSeconds;

    /**
     * 当前被防扫描拦截的 IP 数量.
     */
    private Integer bannedIpCount;
}
