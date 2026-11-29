package com.rc.server;

import com.rc.server.common.util.DeviceIdUtil;
import com.rc.server.common.util.RelayTokenUtil;
import com.rc.server.common.util.SocketAddrUtil;
import java.net.InetSocketAddress;
import java.util.List;
import org.junit.jupiter.api.Assertions;
import org.junit.jupiter.api.Test;

/**
 * 协议工具与令牌签发单元测试.
 *
 * @author rc-team
 * @since 2026/11/27
 */
class RelayTokenUtilTest {

    @Test
    void shouldIssueAndVerifyRelayToken() {
        String secret = "unit-test-secret-2026";
        String sessionId = "sess-001";
        String token = RelayTokenUtil.issueToken(secret, sessionId);

        Assertions.assertTrue(RelayTokenUtil.verifyToken(secret, sessionId, token));
        Assertions.assertFalse(RelayTokenUtil.verifyToken(secret, "other-sess", token));
        Assertions.assertFalse(RelayTokenUtil.verifyToken("wrong-secret", sessionId, token));
    }

    @Test
    void shouldNormalizeDeviceIdAndFormatSocketAddr() {
        Assertions.assertEquals("123456789", DeviceIdUtil.normalize("123 456 789"));
        List<String> merged = DeviceIdUtil.mergeCandidates(List.of("192.168.1.5:5000"), "203.0.113.9:5000");
        Assertions.assertEquals(2, merged.size());

        InetSocketAddress addr = new InetSocketAddress("127.0.0.1", 21116);
        Assertions.assertEquals("127.0.0.1:21116", SocketAddrUtil.format(addr));
    }
}
