package com.rc.server.common.dto;

import lombok.AllArgsConstructor;
import lombok.Builder;
import lombok.Data;
import lombok.NoArgsConstructor;

/**
 * 已校验通过的访问令牌声明 DTO.
 *
 * @author rc-team
 * @since 2026/11/30
 */
@Data
@Builder
@NoArgsConstructor
@AllArgsConstructor
public class AccessClaimsDTO {

    /**
     * 用户名.
     */
    private String username;

    /**
     * 角色（admin / user）.
     */
    private String role;

    /**
     * 令牌版本号.
     */
    private Long tokenVersion;

    /**
     * 过期毫秒时间戳.
     */
    private Long expiresAt;
}
