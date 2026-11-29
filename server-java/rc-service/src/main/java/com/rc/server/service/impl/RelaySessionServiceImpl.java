package com.rc.server.service.impl;

import com.rc.server.common.util.RelayTokenUtil;
import com.rc.server.service.RelaySessionService;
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

    private final AtomicLong activeRelays = new AtomicLong(0L);

    @Override
    public String issueRelayToken(String secret, String sessionId) {
        return RelayTokenUtil.issueToken(secret, sessionId);
    }

    @Override
    public boolean verifyRelayToken(String secret, String sessionId, String token) {
        return RelayTokenUtil.verifyToken(secret, sessionId, token);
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
