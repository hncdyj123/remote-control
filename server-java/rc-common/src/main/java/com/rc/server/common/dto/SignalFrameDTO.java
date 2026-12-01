package com.rc.server.common.dto;

import com.fasterxml.jackson.annotation.JsonInclude;
import java.util.List;
import java.util.Map;
import lombok.AllArgsConstructor;
import lombok.Builder;
import lombok.Data;
import lombok.NoArgsConstructor;

/**
 * 信令层统一 JSON 传输帧 DTO（字段名与 Rust 服务端/客户端严格对齐）.
 *
 * @author rc-team
 * @since 2026/11/27
 */
@Data
@Builder
@NoArgsConstructor
@AllArgsConstructor
@JsonInclude(JsonInclude.Include.NON_NULL)
public class SignalFrameDTO {

    /**
     * 信令消息类型.
     */
    private String type;

    /**
     * 设备识别码.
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
     * 局域网地址列表.
     */
    private List<String> localAddrs;

    /**
     * 客户端版本号.
     */
    private String version;

    /**
     * 公网 TCP 地址.
     */
    private String publicTcpAddr;

    /**
     * 公网 UDP 反射地址.
     */
    private String publicUdpAddr;

    /**
     * UDP 探测端口.
     */
    private Integer udpProbePort;

    /**
     * TCP 中继端口.
     */
    private Integer relayPort;

    /**
     * 服务端实现类型（java / rust）.
     */
    private String serverImpl;

    /**
     * 服务端当前毫秒时间戳.
     */
    private Long serverTimeMs;

    /**
     * 待查询在线状态的设备 ID 列表.
     */
    private List<String> deviceIds;

    /**
     * 在线设备映射（deviceId -> deviceName）.
     */
    private Map<String, String> onlineDevices;

    /**
     * 会话唯一标识.
     */
    private String sessionId;

    /**
     * 主控端识别码.
     */
    private String fromDeviceId;

    /**
     * 主控端设备名称.
     */
    private String fromDeviceName;

    /**
     * 目标被控端识别码.
     */
    private String targetDeviceId;

    /**
     * 验证码挑战哈希证明.
     */
    private String authProof;

    /**
     * 主控端 X25519 公钥（Hex）.
     */
    private String controllerPublicKey;

    /**
     * 主控端候选地址列表.
     */
    private List<String> controllerCandidates;

    /**
     * 是否强制走中继模式.
     */
    private Boolean forceRelay;

    /**
     * 是否为同一账号下设备发起的连接（由服务端可信注入）.
     */
    private Boolean sameOwner;

    /**
     * 被控端是否接受连接.
     */
    private Boolean accepted;

    /**
     * 结果说明或拒绝原因.
     */
    private String reason;

    /**
     * 命中的验证方式（ONE_TIME / PERMANENT）.
     */
    private String authType;

    /**
     * 被控端识别码.
     */
    private String controlledDeviceId;

    /**
     * 被控端设备名称.
     */
    private String controlledDeviceName;

    /**
     * 被控端 X25519 公钥（Hex）.
     */
    private String controlledPublicKey;

    /**
     * 被控端候选地址列表.
     */
    private List<String> controlledCandidates;

    /**
     * 被控端屏幕宽度.
     */
    private Integer screenWidth;

    /**
     * 被控端屏幕高度.
     */
    private Integer screenHeight;

    /**
     * 服务端签发的中继访问令牌.
     */
    private String relayToken;

    /**
     * 客户端登录获取的访问令牌（REGISTER 帧携带）.
     */
    private String authToken;

    /**
     * UDP 探测时间戳（毫秒）.
     */
    private Long ts;

    /**
     * UDP 探测 HMAC-SHA256 截断签名.
     */
    private String sig;

    /**
     * 错误消息描述.
     */
    private String message;
}
