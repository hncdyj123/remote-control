package com.rc.server;

import com.rc.server.common.dto.AccessClaimsDTO;
import com.rc.server.common.exception.ServiceException;
import com.rc.server.common.param.CreateUserParam;
import com.rc.server.common.util.DeviceIdUtil;
import com.rc.server.common.util.RelayTokenUtil;
import com.rc.server.common.util.SocketAddrUtil;
import com.rc.server.common.vo.LoginVO;
import com.rc.server.service.impl.AuthStoreServiceImpl;
import com.rc.server.service.impl.RelaySessionServiceImpl;
import java.net.InetSocketAddress;
import java.nio.file.Path;
import java.util.List;
import org.junit.jupiter.api.Assertions;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

/**
 * 协议工具、令牌签发、UDP 探测签名与用户存储单元测试.
 *
 * @author rc-team
 * @since 2026/11/27
 */
class RelayTokenUtilTest {

    @Test
    void shouldIssueAndVerifyBoundRelayTokenOnce() {
        String secret = "unit-test-secret-2026";
        String sessionId = "sess-001";
        String deviceId = "123456789";
        RelaySessionServiceImpl relaySvc = new RelaySessionServiceImpl();
        String token = relaySvc.issueRelayToken(secret, sessionId, deviceId, "CONTROLLER");

        Assertions.assertFalse(relaySvc.verifyAndConsumeRelayToken(
                secret, sessionId, deviceId, "CONTROLLED", token));
        Assertions.assertFalse(relaySvc.verifyAndConsumeRelayToken(
                secret, sessionId, "987654321", "CONTROLLER", token));
        Assertions.assertTrue(relaySvc.verifyAndConsumeRelayToken(
                secret, sessionId, deviceId, "CONTROLLER", token));
        Assertions.assertFalse(relaySvc.verifyAndConsumeRelayToken(
                secret, sessionId, deviceId, "CONTROLLER", token));
    }

    @Test
    void shouldIssueAndVerifyAccessTokenAndUdpProbe() {
        String secret = "auth-secret-2026";
        String token = RelayTokenUtil.issueAccessToken(secret, "admin", "admin", 3L);
        AccessClaimsDTO claims = RelayTokenUtil.verifyAccessToken(secret, token);
        Assertions.assertNotNull(claims);
        Assertions.assertEquals("admin", claims.getUsername());
        Assertions.assertEquals("admin", claims.getRole());
        Assertions.assertEquals(3L, claims.getTokenVersion());
        Assertions.assertNull(RelayTokenUtil.verifyAccessToken("wrong-secret", token));

        long now = System.currentTimeMillis();
        String sig = RelayTokenUtil.signUdpProbe(token, "123456789", now);
        Assertions.assertEquals(32, sig.length());
        Assertions.assertTrue(RelayTokenUtil.verifyUdpProbe(token, "123456789", now, sig));
        Assertions.assertFalse(RelayTokenUtil.verifyUdpProbe(token, "999999999", now, sig));
    }

    @Test
    void shouldManageUsersAndDevicesInAuthStore(@TempDir Path tempDir) {
        AuthStoreServiceImpl store = new AuthStoreServiceImpl();
        store.initWithConfig(tempDir.toString(), "", "", "AdminPass123");

        LoginVO adminLogin = store.login("admin", "AdminPass123", "127.0.0.1", 21116, 21117);
        Assertions.assertEquals("admin", adminLogin.getRole());
        Assertions.assertNotNull(store.verifyAccessToken(adminLogin.getAccessToken()));

        CreateUserParam createParam = new CreateUserParam();
        createParam.setUsername("alice");
        createParam.setPassword("AlicePass123");
        createParam.setRole("user");
        createParam.setRemark("研发同事");
        store.createUser(createParam);

        LoginVO aliceLogin = store.login("alice", "AlicePass123", "127.0.0.1", 21116, 21117);
        Assertions.assertEquals("user", aliceLogin.getRole());

        store.authorizeAndRecordDevice("480 218 161", "Alice-PC", "Windows", "alice", "user", "1.2.3.4");
        Assertions.assertEquals(1, store.listDevices(null).size());
        Assertions.assertEquals(1, store.listUserDevices("alice", null).size());
        Assertions.assertEquals(0, store.listUserDevices("admin", null).size());

        store.updateUserDeviceRemark("alice", "480218161", "公司主力机");
        Assertions.assertEquals("公司主力机", store.listUserDevices("alice", null).get(0).getRemark());
        Assertions.assertThrows(
                ServiceException.class,
                () -> store.updateUserDeviceRemark("admin", "480218161", "越权修改"));
        Assertions.assertTrue(store.unbindUserDevice("alice", "480218161"));
        Assertions.assertEquals(0, store.listUserDevices("alice", null).size());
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
