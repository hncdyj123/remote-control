package com.rc.server.common.param;

import io.swagger.v3.oas.annotations.media.Schema;
import lombok.Data;

/**
 * 修改用户请求入参.
 *
 * @author rc-team
 * @since 2026/11/30
 */
@Data
@Schema(description = "修改用户入参")
public class UpdateUserParam {

    /**
     * 新密码（留空则不修改）.
     */
    @Schema(description = "新密码（留空则不修改）")
    private String password;

    /**
     * 是否启用.
     */
    @Schema(description = "是否启用")
    private Boolean enabled;

    /**
     * 备注信息.
     */
    @Schema(description = "备注信息")
    private String remark;
}
