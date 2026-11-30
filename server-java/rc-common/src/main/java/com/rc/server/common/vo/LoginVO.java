package com.rc.server.common.vo;

import lombok.AllArgsConstructor;
import lombok.Builder;
import lombok.Data;
import lombok.NoArgsConstructor;

/**
 * 登录与令牌刷新响应视图对象 VO.
 *
 * @author rc-team
 * @since 2026/11/30
 */
@Data
@Builder
@NoArgsConstructor
@AllArgsConstructor
public class LoginVO {

    /**
     * 用户名.
     */
    private String username;

    /**
     * 角色（admin / user）.
     */
    private String role;

    /**
     * 访问令牌.
     */
    private String accessToken;

    /**
     * 令牌过期毫秒时间戳.
     */
    private Long expiresAt;

    /**
     * 信令端口.
     */
    private Integer signalPort;

    /**
     * 中继端口.
     */
    private Integer relayPort;
}
