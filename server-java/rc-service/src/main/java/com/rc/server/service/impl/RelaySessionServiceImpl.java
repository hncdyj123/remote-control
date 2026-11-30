package com.rc.server.service.impl;

import com.rc.server.common.constant.SignalConstant;
import com.rc.server.common.util.RelayTokenUtil;
import com.rc.server.service.RelaySessionService;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicLong;
import org.springframework.stereotype.Service;

/**
 * 中继令牌管理与活跃会话统计服务实现.
 *
 * @author rc-team
 * @since 2026/11/27
 */
@Service
public class RelaySessionServiceImpl implements RelaySessionService {

    private static final int INITIAL_TOKEN_CAPACITY = 128;

    private final AtomicLong activeRelays = new AtomicLong(0L);
    private final Map<String, Long> consumedTokens = new ConcurrentHashMap<>(INITIAL_TOKEN_CAPACITY);

    @Override
    public String issueRelayToken(String secret, String sessionId, String deviceId, String role) {
        return RelayTokenUtil.issueToken(secret, sessionId, deviceId, role);
    }

    @Override
    public boolean verifyAndConsumeRelayToken(
            String secret, String sessionId, String deviceId, String role, String token) {
        if (!RelayTokenUtil.verifyToken(secret, sessionId, deviceId, role, token)) {
            return false;
        }
        long expireAt = System.currentTimeMillis() + SignalConstant.RELAY_TOKEN_TTL_MS;
        return consumedTokens.putIfAbsent(token, expireAt) == null;
    }

    @Override
    public void cleanExpiredTokens() {
        long now = System.currentTimeMillis();
        consumedTokens.entrySet().removeIf(entry -> entry.getValue() <= now);
    }

    @Override
    public void incrementActiveRelay() {
        activeRelays.incrementAndGet();
    }

    @Override
    public void decrementActiveRelay() {
        activeRelays.updateAndGet(cur -> cur > 0L ? cur - 1L : 0L);
    }

    @Override
    public long getActiveRelayCount() {
        return activeRelays.get();
    }
}
