package com.rc.server.common.util;

import com.rc.server.common.constant.SignalConstant;
import com.rc.server.common.dto.AccessClaimsDTO;
import com.rc.server.common.exception.ServiceException;
import java.nio.charset.StandardCharsets;
import java.security.GeneralSecurityException;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.security.SecureRandom;
import java.util.HexFormat;
import java.util.Locale;
import javax.crypto.Mac;
import javax.crypto.spec.SecretKeySpec;

/**
 * 鉴权令牌、中继令牌、UDP 探测签名与密码哈希工具（与 Rust 版服务端算法严格一致）.
 *
 * @author rc-team
 * @since 2026/11/27
 */
public final class RelayTokenUtil {

    private static final String HMAC_SHA256 = "HmacSHA256";
    private static final String SHA_256 = "SHA-256";
    private static final char SEPARATOR = ':';
    private static final int INVALID_INDEX = -1;
    private static final int ACCESS_TOKEN_PARTS = 5;
    private static final int UDP_SIG_HEX_LEN = 32;
    private static final int PWD_HASH_ROUNDS = 10_000;
    private static final String PWD_PREFIX = "rc-pwd-v1:";
    private static final String RANDOM_PWD_CHARSET =
            "ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnpqrstuvwxyz23456789";
    private static final SecureRandom SECURE_RANDOM = new SecureRandom();

    private RelayTokenUtil() {
    }

    /**
     * 签发绑定会话、设备与角色的一次性中继令牌.
     *
     * @param secret    服务端中继密钥
     * @param sessionId 会话 ID
     * @param deviceId  规范化设备识别码
     * @param role      角色（CONTROLLER / CONTROLLED）
     * @return 签名令牌（hexSig:expireEpochMs）
     */
    public static String issueToken(String secret, String sessionId, String deviceId, String role) {
        long expireMs = System.currentTimeMillis() + SignalConstant.RELAY_TOKEN_TTL_MS;
        String normRole = role == null ? "" : role.toUpperCase(Locale.ROOT);
        String payload = sessionId + SEPARATOR + deviceId + SEPARATOR + normRole + SEPARATOR + expireMs;
        byte[] sig = computeHmac(secret, payload);
        return HexFormat.of().formatHex(sig) + SEPARATOR + expireMs;
    }

    /**
     * 校验绑定会话、设备与角色的中继令牌合法性与有效期.
     *
     * @param secret    服务端中继密钥
     * @param sessionId 会话 ID
     * @param deviceId  规范化设备识别码
     * @param role      角色（CONTROLLER / CONTROLLED）
     * @param token     客户端提交的令牌
     * @return 合法返回 true，否则 false
     */
    public static boolean verifyToken(
            String secret, String sessionId, String deviceId, String role, String token) {
        if (isBlank(secret) || isBlank(sessionId) || isBlank(deviceId) || isBlank(role) || isBlank(token)) {
            return false;
        }
        int sepIdx = token.indexOf(SEPARATOR);
        if (sepIdx <= INVALID_INDEX) {
            return false;
        }
        String sigHex = token.substring(0, sepIdx);
        String expirePart = token.substring(sepIdx + 1);
        long expireMs;
        try {
            expireMs = Long.parseLong(expirePart);
        } catch (NumberFormatException ex) {
            return false;
        }
        if (System.currentTimeMillis() > expireMs) {
            return false;
        }
        byte[] actualSig = parseHexSafe(sigHex);
        if (actualSig == null) {
            return false;
        }
        String normRole = role.toUpperCase(Locale.ROOT);
        String payload = sessionId + SEPARATOR + deviceId + SEPARATOR + normRole + SEPARATOR + expireMs;
        byte[] expectedSig = computeHmac(secret, payload);
        return MessageDigest.isEqual(expectedSig, actualSig);
    }

    /**
     * 签发用户访问令牌（username:role:tokenVersion:expireMs:hmacHex）.
     *
     * @param secret       服务端访问令牌密钥
     * @param username     用户名
     * @param role         角色
     * @param tokenVersion 令牌版本号
     * @return 访问令牌字符串
     */
    public static String issueAccessToken(String secret, String username, String role, long tokenVersion) {
        long expireMs = System.currentTimeMillis() + SignalConstant.ACCESS_TOKEN_TTL_MS;
        String body = username + SEPARATOR + role + SEPARATOR + tokenVersion + SEPARATOR + expireMs;
        byte[] sig = computeHmac(secret, body);
        return body + SEPARATOR + HexFormat.of().formatHex(sig);
    }

    /**
     * 校验访问令牌并解析声明.
     *
     * @param secret 服务端访问令牌密钥
     * @param token  访问令牌
     * @return 校验通过返回声明对象，否则返回 null
     */
    public static AccessClaimsDTO verifyAccessToken(String secret, String token) {
        if (isBlank(secret) || isBlank(token)) {
            return null;
        }
        String[] parts = token.split(":", -1);
        if (parts.length != ACCESS_TOKEN_PARTS) {
            return null;
        }
        String username = parts[0];
        String role = parts[1];
        long tokenVersion;
        long expireMs;
        try {
            tokenVersion = Long.parseLong(parts[2]);
            expireMs = Long.parseLong(parts[3]);
        } catch (NumberFormatException ex) {
            return null;
        }
        if (System.currentTimeMillis() > expireMs) {
            return null;
        }
        byte[] actualSig = parseHexSafe(parts[4]);
        if (actualSig == null) {
            return null;
        }
        String body = username + SEPARATOR + role + SEPARATOR + tokenVersion + SEPARATOR + expireMs;
        byte[] expectedSig = computeHmac(secret, body);
        if (!MessageDigest.isEqual(expectedSig, actualSig)) {
            return null;
        }
        return AccessClaimsDTO.builder()
                .username(username)
                .role(role)
                .tokenVersion(tokenVersion)
                .expiresAt(expireMs)
                .build();
    }

    /**
     * 计算 UDP 探测帧的截断 HMAC-SHA256 签名（32 位小写十六进制）.
     *
     * @param authToken 会话鉴权令牌
     * @param deviceId  规范化设备识别码
     * @param tsMs      探测毫秒时间戳
     * @return 32 位十六进制签名
     */
    public static String signUdpProbe(String authToken, String deviceId, long tsMs) {
        String payload = "udp:" + deviceId + SEPARATOR + tsMs;
        String fullHex = HexFormat.of().formatHex(computeHmac(authToken, payload));
        return fullHex.substring(0, UDP_SIG_HEX_LEN);
    }

    /**
     * 校验 UDP 探测帧的时间窗与签名合法性.
     *
     * @param authToken 会话鉴权令牌
     * @param deviceId  规范化设备识别码
     * @param tsMs      探测毫秒时间戳
     * @param sig       客户端携带的签名
     * @return 合法返回 true，否则 false
     */
    public static boolean verifyUdpProbe(String authToken, String deviceId, long tsMs, String sig) {
        if (isBlank(authToken) || isBlank(deviceId) || isBlank(sig)) {
            return false;
        }
        long diff = Math.abs(System.currentTimeMillis() - tsMs);
        if (diff > SignalConstant.UDP_PROBE_SKEW_MS) {
            return false;
        }
        String expected = signUdpProbe(authToken, deviceId, tsMs);
        return MessageDigest.isEqual(
                expected.getBytes(StandardCharsets.UTF_8),
                sig.getBytes(StandardCharsets.UTF_8));
    }

    /**
     * 计算 10,000 轮加盐迭代 SHA-256 密码哈希（与 Rust 服务端保持一致）.
     *
     * @param salt        随机盐值
     * @param rawPassword 明文密码
     * @return 十六进制哈希字符串
     */
    public static String hashPassword(String salt, String rawPassword) {
        try {
            MessageDigest md = MessageDigest.getInstance(SHA_256);
            String firstInput = PWD_PREFIX + salt + SEPARATOR + rawPassword;
            byte[] digest = md.digest(firstInput.getBytes(StandardCharsets.UTF_8));
            byte[] saltBytes = salt.getBytes(StandardCharsets.UTF_8);
            for (int i = 1; i < PWD_HASH_ROUNDS; i++) {
                md.reset();
                md.update(digest);
                md.update(saltBytes);
                digest = md.digest();
            }
            return HexFormat.of().formatHex(digest);
        } catch (NoSuchAlgorithmException ex) {
            throw new ServiceException("SHA-256 密码哈希计算失败", ex);
        }
    }

    /**
     * 常量时间校验用户密码.
     *
     * @param salt        盐值
     * @param rawPassword 明文密码
     * @param expectedHex 存储的密码哈希
     * @return 匹配返回 true
     */
    public static boolean verifyPassword(String salt, String rawPassword, String expectedHex) {
        if (isBlank(salt) || rawPassword == null || isBlank(expectedHex)) {
            return false;
        }
        String actualHex = hashPassword(salt, rawPassword);
        return MessageDigest.isEqual(
                actualHex.getBytes(StandardCharsets.UTF_8),
                expectedHex.getBytes(StandardCharsets.UTF_8));
    }

    /**
     * 生成指定字节长度的密码学安全随机十六进制字符串.
     *
     * @param numBytes 随机字节数
     * @return 小写十六进制字符串
     */
    public static String randomHex(int numBytes) {
        byte[] bytes = new byte[numBytes];
        SECURE_RANDOM.nextBytes(bytes);
        return HexFormat.of().formatHex(bytes);
    }

    /**
     * 生成指定长度的随机初始密码（不含易混淆字符）.
     *
     * @param length 密码长度
     * @return 随机密码
     */
    public static String generateRandomPassword(int length) {
        StringBuilder sb = new StringBuilder(length);
        int poolLen = RANDOM_PWD_CHARSET.length();
        for (int i = 0; i < length; i++) {
            sb.append(RANDOM_PWD_CHARSET.charAt(SECURE_RANDOM.nextInt(poolLen)));
        }
        return sb.toString();
    }

    private static byte[] computeHmac(String secret, String payload) {
        try {
            Mac mac = Mac.getInstance(HMAC_SHA256);
            SecretKeySpec keySpec = new SecretKeySpec(secret.getBytes(StandardCharsets.UTF_8), HMAC_SHA256);
            mac.init(keySpec);
            return mac.doFinal(payload.getBytes(StandardCharsets.UTF_8));
        } catch (GeneralSecurityException ex) {
            throw new ServiceException("计算 HMAC-SHA256 签名失败", ex);
        }
    }

    private static byte[] parseHexSafe(String hex) {
        try {
            return HexFormat.of().parseHex(hex);
        } catch (IllegalArgumentException ex) {
            return null;
        }
    }

    private static boolean isBlank(String str) {
        return str == null || str.trim().isEmpty();
    }
}
