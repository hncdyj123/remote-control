package com.rc.server.common.vo;

import lombok.AllArgsConstructor;
import lombok.Builder;
import lombok.Data;
import lombok.NoArgsConstructor;

/**
 * 后台管理用户列表视图对象 VO.
 *
 * @author rc-team
 * @since 2026/11/30
 */
@Data
@Builder
@NoArgsConstructor
@AllArgsConstructor
public class UserVO {

    /**
     * 用户名.
     */
    private String username;

    /**
     * 角色（admin / user）.
     */
    private String role;

    /**
     * 是否启用.
     */
    private Boolean enabled;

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
