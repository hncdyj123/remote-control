package com.rc.server.common.vo;

import java.util.List;
import lombok.AllArgsConstructor;
import lombok.Builder;
import lombok.Data;
import lombok.NoArgsConstructor;

/**
 * 在线设备信息视图对象 VO.
 *
 * @author rc-team
 * @since 2026/11/27
 */
@Data
@Builder
@NoArgsConstructor
@AllArgsConstructor
public class OnlineDeviceVO {

    /**
     * 设备识别码.
     */
    private String deviceId;

    /**
     * 设备名称.
     */
    private String deviceName;

    /**
     * 操作系统描述.
     */
    private String osName;

    /**
     * 公网 TCP 连接地址.
     */
    private String publicTcpAddr;

    /**
     * 公网 UDP 反射地址.
     */
    private String publicUdpAddr;

    /**
     * 局域网地址列表.
     */
    private List<String> localAddrs;
}
