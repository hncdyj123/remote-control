package com.rc.server.handler;

import com.rc.server.common.dto.AccessClaimsDTO;
import com.rc.server.service.AuthStoreService;
import java.net.InetSocketAddress;
import java.net.URI;
import java.net.URLDecoder;
import java.nio.charset.StandardCharsets;
import java.util.List;
import java.util.Map;
import lombok.extern.slf4j.Slf4j;
import org.springframework.http.HttpHeaders;
import org.springframework.http.HttpStatus;
import org.springframework.http.server.ServerHttpRequest;
import org.springframework.http.server.ServerHttpResponse;
import org.springframework.web.socket.WebSocketHandler;
import org.springframework.web.socket.server.HandshakeInterceptor;

/**
 * WebSocket 握手鉴权拦截器（在建立本地桥接前校验来源 IP 与访问令牌）.
 *
 * @author rc-team
 * @since 2026/12/28
 */
@Slf4j
public class WsAuthHandshakeInterceptor implements HandshakeInterceptor {

    private static final String BEARER_PREFIX = "Bearer ";
    private static final String TOKEN_PARAM = "token";

    private final AuthStoreService authStoreService;

    /**
     * 构造 WebSocket 握手鉴权拦截器.
     *
     * @param authStoreService 鉴权与防扫描服务
     */
    public WsAuthHandshakeInterceptor(AuthStoreService authStoreService) {
        this.authStoreService = authStoreService;
    }

    @Override
    public boolean beforeHandshake(
            ServerHttpRequest request,
            ServerHttpResponse response,
            WebSocketHandler wsHandler,
            Map<String, Object> attributes) {
        String clientIp = extractClientIp(request);
        if (authStoreService.isIpBanned(clientIp)) {
            response.setStatusCode(HttpStatus.FORBIDDEN);
            return false;
        }

        String rawToken = extractToken(request);
        AccessClaimsDTO claims = authStoreService.verifyAccessToken(rawToken);
        if (claims == null) {
            authStoreService.recordAuthFailure(clientIp);
            log.warn("WebSocket 握手鉴权失败，拒绝连接: ip={}, path={}", clientIp, request.getURI().getPath());
            response.setStatusCode(HttpStatus.UNAUTHORIZED);
            return false;
        }
        attributes.put("wsClientIp", clientIp);
        attributes.put("wsUsername", claims.getUsername());
        return true;
    }

    @Override
    public void afterHandshake(
            ServerHttpRequest request,
            ServerHttpResponse response,
            WebSocketHandler wsHandler,
            Exception exception) {
        // 握手完成后由 WsTcpBridgeHandler 接管连接生命周期
    }

    private String extractClientIp(ServerHttpRequest request) {
        InetSocketAddress remote = request.getRemoteAddress();
        if (remote == null) {
            return "";
        }
        if (remote.getAddress() != null) {
            return remote.getAddress().getHostAddress();
        }
        return remote.getHostString();
    }

    private String extractToken(ServerHttpRequest request) {
        URI uri = request.getURI();
        String query = uri.getRawQuery();
        if (query != null && !query.isEmpty()) {
            String[] pairs = query.split("&");
            for (String pair : pairs) {
                int eq = pair.indexOf('=');
                if (eq > 0 && TOKEN_PARAM.equals(pair.substring(0, eq))) {
                    return URLDecoder.decode(pair.substring(eq + 1), StandardCharsets.UTF_8).trim();
                }
            }
        }
        List<String> authList = request.getHeaders().get(HttpHeaders.AUTHORIZATION);
        if (authList != null && !authList.isEmpty()) {
            String hdr = authList.get(0);
            if (hdr != null) {
                String trimmed = hdr.trim();
                if (trimmed.regionMatches(true, 0, BEARER_PREFIX, 0, BEARER_PREFIX.length())) {
                    return trimmed.substring(BEARER_PREFIX.length()).trim();
                }
                return trimmed;
            }
        }
        return "";
    }
}
