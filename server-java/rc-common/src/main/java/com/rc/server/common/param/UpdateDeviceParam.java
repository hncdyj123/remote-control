package com.rc.server.common.param;

import io.swagger.v3.oas.annotations.media.Schema;
import lombok.Data;

/**
 * 后台编辑设备请求入参.
 *
 * @author rc-team
 * @since 2026/11/30
 */
@Data
@Schema(description = "后台编辑设备入参")
public class UpdateDeviceParam {

    /**
     * 归属用户名.
     */
    @Schema(description = "归属用户名")
    private String ownerUsername;

    /**
     * 是否允许上线.
     */
    @Schema(description = "是否允许上线")
    private Boolean enabled;

    /**
     * 备注信息.
     */
    @Schema(description = "备注信息")
    private String remark;
}
