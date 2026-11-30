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
     * 持久化数据目录.
     */
    private String dataDir;

    /**
     * 访问令牌 HMAC 密钥（留空自动生成并持久化）.
     */
    private String authSecret;

    /**
     * 中继令牌 HMAC 密钥（留空自动生成并持久化）.
     */
    private String relaySecret;

    /**
     * 默认管理员初始密码（留空首次启动自动生成并打印）.
     */
    private String adminPassword;

    /**
     * Netty 工作线程数.
     */
    private Integer workerThreads;
}
