package com.rc.server.common.param;

import io.swagger.v3.oas.annotations.media.Schema;
import jakarta.validation.constraints.NotBlank;
import lombok.Data;

/**
 * 修改当前用户密码请求入参.
 *
 * @author rc-team
 * @since 2026/11/30
 */
@Data
@Schema(description = "修改密码入参")
public class ChangePasswordParam {

    /**
     * 原密码.
     */
    @NotBlank(message = "原密码不能为空")
    @Schema(description = "原密码", requiredMode = Schema.RequiredMode.REQUIRED)
    private String oldPassword;

    /**
     * 新密码（6~64 位）.
     */
    @NotBlank(message = "新密码不能为空")
    @Schema(description = "新密码", requiredMode = Schema.RequiredMode.REQUIRED)
    private String newPassword;
}
