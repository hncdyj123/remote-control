package com.rc.server.service;

/**
 * 中继令牌管理与活跃会话统计服务接口.
 *
 * @author rc-team
 * @since 2026/11/27
 */
public interface RelaySessionService {

    /**
     * 为指定会话签发中继令牌.
     *
     * @param secret    HMAC 密钥
     * @param sessionId 会话 ID
     * @return 签名令牌
     */
    String issueRelayToken(String secret, String sessionId);

    /**
     * 校验客户端中继令牌.
     *
     * @param secret    HMAC 密钥
     * @param sessionId 会话 ID
     * @param token     待校验令牌
     * @return 校验通过返回 true
     */
    boolean verifyRelayToken(String secret, String sessionId, String token);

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
