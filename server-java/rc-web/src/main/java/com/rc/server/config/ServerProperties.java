package com.rc.server.config;

import lombok.Data;
import org.springframework.boot.context.properties.ConfigurationProperties;
import org.springframework.stereotype.Component;

/**
 * 信令与中继服务端配置属性.
 *
 * @author rc-team
 * @since 2026/11/27
 */
@Data
@Component
@ConfigurationProperties(prefix = "rc.server")
public class ServerProperties {

    /**
     * 绑定网卡主机名（留空默认绑定全部网卡）.
     */
    private String bindHost;

    /**
     * TCP 信令与 UDP 探测端口.
     */
    private Integer signalPort;

    /**
     * TCP 中继转发端口.
     */
    private Integer relayPort;

    /**
     * 中继令牌 HMAC 密钥.
     */
    private String relaySecret;

    /**
     * Netty 工作线程数.
     */
    private Integer workerThreads;
}
