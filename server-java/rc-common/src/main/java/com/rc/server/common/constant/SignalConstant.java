package com.rc.server.common.constant;

/**
 * 信令与中继协议常量定义.
 *
 * @author rc-team
 * @since 2026/11/27
 */
public final class SignalConstant {

    /**
     * 服务端实现标识.
     */
    public static final String SERVER_IMPL_JAVA = "java";

    /**
     * 信令帧最大长度（1MB）.
     */
    public static final int MAX_SIGNAL_FRAME_BYTES = 1024 * 1024;

    /**
     * 中继帧最大长度（8MB）.
     */
    public static final int MAX_RELAY_FRAME_BYTES = 8 * 1024 * 1024;

    /**
     * 长度字段字节数.
     */
    public static final int LENGTH_FIELD_BYTES = 4;

    /**
     * 设备心跳超时毫秒数（90 秒）.
     */
    public static final long DEVICE_EXPIRE_MS = 90_000L;

    /**
     * 会话记录保留毫秒数（1 小时）.
     */
    public static final long SESSION_EXPIRE_MS = 3_600_000L;

    /**
     * 待配对中继连接超时毫秒数（20 秒）.
     */
    public static final long PENDING_RELAY_EXPIRE_MS = 20_000L;

    /**
     * 中继令牌有效期毫秒数（10 分钟）.
     */
    public static final long RELAY_TOKEN_TTL_MS = 600_000L;

    /**
     * UDP 探测消息类型.
     */
    public static final String TYPE_UDP_PROBE = "UDP_PROBE";

    /**
     * UDP 探测响应类型.
     */
    public static final String TYPE_UDP_PROBE_ACK = "UDP_PROBE_ACK";

    /**
     * 中继绑定请求类型.
     */
    public static final String TYPE_RELAY_BIND = "RELAY_BIND";

    /**
     * 中继就绪响应类型.
     */
    public static final String TYPE_RELAY_READY = "RELAY_READY";

    private SignalConstant() {
    }
}
