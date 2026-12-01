package com.rc.server.common.param;

import io.swagger.v3.oas.annotations.media.Schema;
import lombok.Data;

/**
 * 普通用户修改名下设备备注请求入参.
 *
 * @author rc-team
 * @since 2026/12/01
 */
@Data
@Schema(description = "修改本人设备备注入参")
public class UpdateDeviceRemarkParam {

    /**
     * 设备备注信息.
     */
    @Schema(description = "设备备注")
    private String remark;
}
