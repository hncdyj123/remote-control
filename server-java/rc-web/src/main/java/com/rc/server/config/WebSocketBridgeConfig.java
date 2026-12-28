package com.rc.server.config;

import com.rc.server.common.constant.SignalConstant;
import com.rc.server.handler.WsAuthHandshakeInterceptor;
import com.rc.server.handler.WsTcpBridgeHandler;
import com.rc.server.service.AuthStoreService;
import io.netty.channel.EventLoopGroup;
import io.netty.channel.nio.NioEventLoopGroup;
import io.netty.util.concurrent.DefaultThreadFactory;
import jakarta.annotation.PreDestroy;
import jakarta.annotation.Resource;
import org.springframework.context.annotation.Bean;
import org.springframework.context.annotation.Configuration;
import org.springframework.web.socket.config.annotation.EnableWebSocket;
import org.springframework.web.socket.config.annotation.WebSocketConfigurer;
import org.springframework.web.socket.config.annotation.WebSocketHandlerRegistry;
import org.springframework.web.socket.server.standard.ServletServerContainerFactoryBean;

/**
 * 网页版客户端 WebSocket 信令与中继桥接配置.
 *
 * @author rc-team
 * @since 2026/12/28
 */
@Configuration
@EnableWebSocket
public class WebSocketBridgeConfig implements WebSocketConfigurer {

    private static final int BRIDGE_THREADS = 2;
    private static final int DEFAULT_SIGNAL_PORT = 21116;
    private static final int DEFAULT_RELAY_PORT = 21117;
    private static final long WS_IDLE_TIMEOUT_MS = 180_000L;

    @Resource
    private ServerProperties serverProperties;

    @Resource
    private AuthStoreService authStoreService;

    private final EventLoopGroup wsBridgeGroup =
            new NioEventLoopGroup(BRIDGE_THREADS, new DefaultThreadFactory("rc-ws-bridge"));

    @Override
    public void registerWebSocketHandlers(WebSocketHandlerRegistry registry) {
        int signalPort = serverProperties.getSignalPort() == null
                ? DEFAULT_SIGNAL_PORT
                : serverProperties.getSignalPort();
        int relayPort = serverProperties.getRelayPort() == null
                ? DEFAULT_RELAY_PORT
                : serverProperties.getRelayPort();

        WsAuthHandshakeInterceptor authInterceptor = new WsAuthHandshakeInterceptor(authStoreService);

        registry.addHandler(
                        new WsTcpBridgeHandler(
                                wsBridgeGroup,
                                signalPort,
                                SignalConstant.MAX_SIGNAL_FRAME_BYTES,
                                true,
                                "signal"),
                        "/ws/signal")
                .addInterceptors(authInterceptor)
                .setAllowedOriginPatterns("*");

        registry.addHandler(
                        new WsTcpBridgeHandler(
                                wsBridgeGroup,
                                relayPort,
                                SignalConstant.MAX_RELAY_FRAME_BYTES,
                                false,
                                "relay"),
                        "/ws/relay")
                .addInterceptors(authInterceptor)
                .setAllowedOriginPatterns("*");
    }

    /**
     * 配置 WebSocket 容器单帧缓存大小（支持 16MB 加密中继帧与 1MB 信令帧）.
     *
     * @return Servlet WebSocket 容器配置 Bean
     */
    @Bean
    public ServletServerContainerFactoryBean createWebSocketContainer() {
        ServletServerContainerFactoryBean container = new ServletServerContainerFactoryBean();
        container.setMaxTextMessageBufferSize(SignalConstant.MAX_SIGNAL_FRAME_BYTES);
        container.setMaxBinaryMessageBufferSize(SignalConstant.MAX_RELAY_FRAME_BYTES);
        container.setMaxSessionIdleTimeout(WS_IDLE_TIMEOUT_MS);
        return container;
    }

    /**
     * 容器关闭时优雅释放 WebSocket 桥接 Netty 线程池.
     */
    @PreDestroy
    public void destroyBridgeGroup() {
        wsBridgeGroup.shutdownGracefully();
    }
}
