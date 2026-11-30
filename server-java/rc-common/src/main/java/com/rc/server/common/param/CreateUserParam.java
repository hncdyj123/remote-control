package com.rc.server.common.param;

import io.swagger.v3.oas.annotations.media.Schema;
import jakarta.validation.constraints.NotBlank;
import lombok.Data;

/**
 * 新增用户请求入参.
 *
 * @author rc-team
 * @since 2026/11/30
 */
@Data
@Schema(description = "新增用户入参")
public class CreateUserParam {

    /**
     * 用户名（2~32 位字母数字下划线横线）.
     */
    @NotBlank(message = "用户名不能为空")
    @Schema(description = "用户名", requiredMode = Schema.RequiredMode.REQUIRED, example = "alice")
    private String username;

    /**
     * 初始密码（6~64 位）.
     */
    @NotBlank(message = "初始密码不能为空")
    @Schema(description = "初始密码", requiredMode = Schema.RequiredMode.REQUIRED)
    private String password;

    /**
     * 角色（admin / user）.
     */
    @Schema(description = "角色（admin 或 user，默认 user）", example = "user")
    private String role;

    /**
     * 备注信息.
     */
    @Schema(description = "备注信息")
    private String remark;
}
