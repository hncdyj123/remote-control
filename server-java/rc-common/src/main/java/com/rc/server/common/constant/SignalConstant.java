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
     * 中继令牌有效期毫秒数（2 分钟，一次性消费）.
     */
    public static final long RELAY_TOKEN_TTL_MS = 120_000L;

    /**
     * 访问令牌有效期毫秒数（30 天）.
     */
    public static final long ACCESS_TOKEN_TTL_MS = 30L * 24L * 3600L * 1000L;

    /**
     * UDP 探测时间戳允许偏差毫秒数（±120 秒）.
     */
    public static final long UDP_PROBE_SKEW_MS = 120_000L;

    /**
     * 首包鉴权握手超时秒数（5 秒）.
     */
    public static final int HANDSHAKE_TIMEOUT_SEC = 5;

    /**
     * 单次 QUERY_ONLINE 最大查询设备数.
     */
    public static final int MAX_QUERY_ONLINE_SIZE = 50;

    /**
     * 鉴权失败错误消息前缀.
     */
    public static final String AUTH_FAILED_PREFIX = "AUTH_FAILED: ";

    /**
     * 管理员角色标识.
     */
    public static final String ROLE_ADMIN = "admin";

    /**
     * 普通用户角色标识.
     */
    public static final String ROLE_USER = "user";

    /**
     * 默认管理员用户名.
     */
    public static final String DEFAULT_ADMIN_USERNAME = "admin";

    /**
     * HTTP 400 参数错误状态码.
     */
    public static final int HTTP_BAD_REQUEST = 400;

    /**
     * HTTP 401 未认证状态码.
     */
    public static final int HTTP_UNAUTHORIZED = 401;

    /**
     * HTTP 403 无权限状态码.
     */
    public static final int HTTP_FORBIDDEN = 403;

    /**
     * HTTP 429 频率限制状态码.
     */
    public static final int HTTP_TOO_MANY_REQUESTS = 429;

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
