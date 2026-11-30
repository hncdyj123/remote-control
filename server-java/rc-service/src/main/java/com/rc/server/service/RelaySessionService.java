package com.rc.server.service;

/**
 * 中继令牌管理与活跃会话统计服务接口.
 *
 * @author rc-team
 * @since 2026/11/27
 */
public interface RelaySessionService {

    /**
     * 为指定会话、设备与角色签发一次性中继令牌.
     *
     * @param secret    HMAC 密钥
     * @param sessionId 会话 ID
     * @param deviceId  规范化设备识别码
     * @param role      角色（CONTROLLER / CONTROLLED）
     * @return 签名令牌
     */
    String issueRelayToken(String secret, String sessionId, String deviceId, String role);

    /**
     * 校验并一次性消费客户端中继令牌.
     *
     * @param secret    HMAC 密钥
     * @param sessionId 会话 ID
     * @param deviceId  规范化设备识别码
     * @param role      角色（CONTROLLER / CONTROLLED）
     * @param token     待校验令牌
     * @return 校验通过且首次使用返回 true
     */
    boolean verifyAndConsumeRelayToken(
            String secret, String sessionId, String deviceId, String role, String token);

    /**
     * 清理已过期的消费令牌记录.
     */
    void cleanExpiredTokens();

    /**
     * 活跃中继会话计数加一.
     */
    void incrementActiveRelay();

    /**
     * 活跃中继会话计数减一.
     */
    void decrementActiveRelay();

    /**
     * 获取当前活跃中继会话数.
     *
     * @return 活跃中继数
     */
    long getActiveRelayCount();
}
