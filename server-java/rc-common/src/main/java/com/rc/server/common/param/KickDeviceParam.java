package com.rc.server.common.param;

import io.swagger.v3.oas.annotations.media.Schema;
import jakarta.validation.constraints.NotBlank;
import lombok.Data;

/**
 * 强制下线设备请求入参.
 *
 * @author rc-team
 * @since 2026/11/27
 */
@Data
@Schema(description = "强制下线设备入参")
public class KickDeviceParam {

    /**
     * 目标设备识别码.
     */
    @NotBlank(message = "设备识别码不能为空")
    @Schema(description = "设备识别码", requiredMode = Schema.RequiredMode.REQUIRED, example = "123456789")
    private String deviceId;
}
