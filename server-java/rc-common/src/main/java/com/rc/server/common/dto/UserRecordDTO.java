package com.rc.server.common.dto;

import lombok.AllArgsConstructor;
import lombok.Builder;
import lombok.Data;
import lombok.NoArgsConstructor;

/**
 * 持久化用户记录 DTO.
 *
 * @author rc-team
 * @since 2026/11/30
 */
@Data
@Builder
@NoArgsConstructor
@AllArgsConstructor
public class UserRecordDTO {

    /**
     * 用户名.
     */
    private String username;

    /**
     * 密码盐值（Hex）.
     */
    private String passwordSalt;

    /**
     * 密码哈希（Hex）.
     */
    private String passwordHash;

    /**
     * 角色（admin / user）.
     */
    private String role;

    /**
     * 是否启用.
     */
    private Boolean enabled;

    /**
     * 令牌版本号（改密或禁用时递增）.
     */
    private Long tokenVersion;

    /**
     * 备注信息.
     */
    private String remark;

    /**
     * 创建毫秒时间戳.
     */
    private Long createdAtMs;

    /**
     * 更新毫秒时间戳.
     */
    private Long updatedAtMs;
}
