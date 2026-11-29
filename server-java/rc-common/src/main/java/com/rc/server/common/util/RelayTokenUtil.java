package com.rc.server.common.util;

import com.rc.server.common.constant.SignalConstant;
import com.rc.server.common.exception.ServiceException;
import java.nio.charset.StandardCharsets;
import java.security.GeneralSecurityException;
import java.security.MessageDigest;
import java.util.HexFormat;
import javax.crypto.Mac;
import javax.crypto.spec.SecretKeySpec;

/**
 * 中继会话 HMAC 令牌签发与校验工具（与 Rust 版服务端算法严格一致）.
 *
 * @author rc-team
 * @since 2026/11/27
 */
public final class RelayTokenUtil {

    private static final String HMAC_SHA256 = "HmacSHA256";
    private static final char SEPARATOR = ':';
    private static final int INVALID_INDEX = -1;

    private RelayTokenUtil() {
    }

    /**
     * 签发指定会话的中继令牌.
     *
     * @param secret    服务端密钥
     * @param sessionId 会话 ID
     * @return 签名令牌（hexSig:expireEpochMs）
     */
    public static String issueToken(String secret, String sessionId) {
        long expireMs = System.currentTimeMillis() + SignalConstant.RELAY_TOKEN_TTL_MS;
        String payload = sessionId + SEPARATOR + expireMs;
        byte[] sig = computeHmac(secret, payload);
        return HexFormat.of().formatHex(sig) + SEPARATOR + expireMs;
    }

    /**
     * 校验中继令牌合法性与有效期.
     *
     * @param secret    服务端密钥
     * @param sessionId 会话 ID
     * @param token     客户端提交的令牌
     * @return 合法返回 true，否则 false
     */
    public static boolean verifyToken(String secret, String sessionId, String token) {
        if (secret == null || sessionId == null || token == null || token.isEmpty()) {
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
        byte[] actualSig;
        try {
            actualSig = HexFormat.of().parseHex(sigHex);
        } catch (IllegalArgumentException ex) {
            return false;
        }
        String payload = sessionId + SEPARATOR + expireMs;
        byte[] expectedSig = computeHmac(secret, payload);
        return MessageDigest.isEqual(expectedSig, actualSig);
    }

    private static byte[] computeHmac(String secret, String payload) {
        try {
            Mac mac = Mac.getInstance(HMAC_SHA256);
            SecretKeySpec keySpec = new SecretKeySpec(secret.getBytes(StandardCharsets.UTF_8), HMAC_SHA256);
            mac.init(keySpec);
            return mac.doFinal(payload.getBytes(StandardCharsets.UTF_8));
        } catch (GeneralSecurityException ex) {
            throw new ServiceException("计算中继令牌签名失败", ex);
        }
    }
}
