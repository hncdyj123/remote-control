package com.rc.server.common.enums;

/**
 * 信令消息类型枚举.
 *
 * @author rc-team
 * @since 2026/11/27
 */
public enum SignalTypeEnum {

    /**
     * 设备上线注册.
     */
    REGISTER("REGISTER"),

    /**
     * 设备上线注册确认.
     */
    REGISTER_ACK("REGISTER_ACK"),

    /**
     * 心跳上报.
     */
    HEARTBEAT("HEARTBEAT"),

    /**
     * 心跳确认.
     */
    HEARTBEAT_ACK("HEARTBEAT_ACK"),

    /**
     * 批量查询在线设备.
     */
    QUERY_ONLINE("QUERY_ONLINE"),

    /**
     * 在线设备查询响应.
     */
    QUERY_ONLINE_ACK("QUERY_ONLINE_ACK"),

    /**
     * 控制端发起远控连接请求.
     */
    CONNECT_REQ("CONNECT_REQ"),

    /**
     * 被控端返回远控鉴权结果.
     */
    CONNECT_RESP("CONNECT_RESP"),

    /**
     * 下发给被控端的中继与打洞参数.
     */
    RELAY_INFO("RELAY_INFO"),

    /**
     * 通知对端切换至中继模式.
     */
    SWITCH_RELAY("SWITCH_RELAY"),

    /**
     * 会话结束通知.
     */
    SESSION_END("SESSION_END"),

    /**
     * 错误提示消息.
     */
    ERROR("ERROR");

    private final String code;

    SignalTypeEnum(String code) {
        this.code = code;
    }

    /**
     * 获取协议字符串编码.
     *
     * @return 编码
     */
    public String getCode() {
        return code;
    }

    /**
     * 根据编码解析枚举.
     *
     * @param raw 原始类型字符串
     * @return 匹配的枚举，未匹配返回 null
     */
    public static SignalTypeEnum fromCode(String raw) {
        if (raw == null || raw.isEmpty()) {
            return null;
        }
        for (SignalTypeEnum item : values()) {
            if (item.code.equals(raw)) {
                return item;
            }
        }
        return null;
    }
}
