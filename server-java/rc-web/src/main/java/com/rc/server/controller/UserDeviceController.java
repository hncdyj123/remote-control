package com.rc.server.controller;

import com.rc.server.common.core.AjaxResult;
import com.rc.server.common.dto.AccessClaimsDTO;
import com.rc.server.common.param.UpdateDeviceRemarkParam;
import com.rc.server.common.vo.AdminDeviceVO;
import com.rc.server.service.AuthStoreService;
import com.rc.server.service.DeviceRegistryService;
import io.swagger.v3.oas.annotations.Operation;
import io.swagger.v3.oas.annotations.tags.Tag;
import jakarta.annotation.Resource;
import java.util.List;
import org.springframework.validation.annotation.Validated;
import org.springframework.web.bind.annotation.DeleteMapping;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.PathVariable;
import org.springframework.web.bind.annotation.PutMapping;
import org.springframework.web.bind.annotation.RequestBody;
import org.springframework.web.bind.annotation.RequestHeader;
import org.springframework.web.bind.annotation.RequestMapping;
import org.springframework.web.bind.annotation.RestController;

/**
 * 当前登录用户名下设备自助管理控制器（列表查询、修改备注、解绑）.
 *
 * @author rc-team
 * @since 2026/12/01
 */
@Validated
@RestController
@RequestMapping("/api/user/devices")
@Tag(name = "个人设备", description = "当前账号名下设备查询、改备注与解绑")
public class UserDeviceController {

    private static final String AUTHORIZATION_HEADER = "Authorization";

    @Resource
    private AuthStoreService authStoreService;

    @Resource
    private DeviceRegistryService deviceRegistryService;

    /**
     * 查询当前登录用户名下的全部设备（仅归属本账号的设备，含实时在线状态）.
     *
     * @param authHeader Bearer 令牌
     * @return 个人设备列表
     */
    @GetMapping
    @Operation(summary = "查询本人名下设备列表")
    public AjaxResult<List<AdminDeviceVO>> listMyDevices(
            @RequestHeader(value = AUTHORIZATION_HEADER, required = false) String authHeader) {
        AccessClaimsDTO claims = authStoreService.verifyBearerHeader(authHeader);
        return AjaxResult.success(authStoreService.listUserDevices(
                claims.getUsername(), deviceRegistryService.mapOnlineDevices()));
    }

    /**
     * 修改本人名下指定设备的备注信息.
     *
     * @param authHeader Bearer 令牌
     * @param deviceId   设备识别码
     * @param param      备注入参
     * @return 更新后的设备视图
     */
    @PutMapping("/{deviceId}")
    @Operation(summary = "修改本人设备备注")
    public AjaxResult<AdminDeviceVO> updateMyDeviceRemark(
            @RequestHeader(value = AUTHORIZATION_HEADER, required = false) String authHeader,
            @PathVariable("deviceId") String deviceId,
            @Validated @RequestBody UpdateDeviceRemarkParam param) {
        AccessClaimsDTO claims = authStoreService.verifyBearerHeader(authHeader);
        return AjaxResult.success(authStoreService.updateUserDeviceRemark(
                claims.getUsername(), deviceId, param.getRemark()));
    }

    /**
     * 解绑本人名下指定设备（若当前在线则同步断开连接）.
     *
     * @param authHeader Bearer 令牌
     * @param deviceId   设备识别码
     * @return 解绑结果
     */
    @DeleteMapping("/{deviceId}")
    @Operation(summary = "解绑本人设备")
    public AjaxResult<Boolean> unbindMyDevice(
            @RequestHeader(value = AUTHORIZATION_HEADER, required = false) String authHeader,
            @PathVariable("deviceId") String deviceId) {
        AccessClaimsDTO claims = authStoreService.verifyBearerHeader(authHeader);
        boolean unbound = authStoreService.unbindUserDevice(claims.getUsername(), deviceId);
        if (unbound) {
            deviceRegistryService.kickDevice(deviceId);
        }
        return AjaxResult.success(unbound);
    }
}
