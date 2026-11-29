package com.rc.server;

import org.springframework.boot.SpringApplication;
import org.springframework.boot.autoconfigure.SpringBootApplication;

/**
 * RemoteControl 信令与中继服务器（Java 版）启动入口.
 *
 * @author rc-team
 * @since 2026/11/27
 */
@SpringBootApplication
public class RcServerApplication {

    /**
     * 主函数入口.
     *
     * @param args 命令行参数
     */
    public static void main(String[] args) {
        SpringApplication.run(RcServerApplication.class, args);
    }
}
