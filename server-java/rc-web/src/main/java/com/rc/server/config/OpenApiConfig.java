package com.rc.server.config;

import io.swagger.v3.oas.models.OpenAPI;
import io.swagger.v3.oas.models.info.Info;
import org.springframework.context.annotation.Bean;
import org.springframework.context.annotation.Configuration;

/**
 * OpenAPI 接口文档配置.
 *
 * @author rc-team
 * @since 2026/11/27
 */
@Configuration
public class OpenApiConfig {

    /**
     * 构建 OpenAPI 元信息.
     *
     * @return OpenAPI 实例
     */
    @Bean
    public OpenAPI customOpenApi() {
        return new OpenAPI().info(new Info()
                .title("RemoteControl 信令与中继服务器管理接口")
                .version("1.0.0")
                .description("提供在线设备监控、中继状态查询与设备管理能力"));
    }
}
