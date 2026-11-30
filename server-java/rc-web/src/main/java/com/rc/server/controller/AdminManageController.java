package com.rc.server.controller;

import com.rc.server.common.core.AjaxResult;
import com.rc.server.common.param.CreateUserParam;
import com.rc.server.common.param.UpdateDeviceParam;
import com.rc.server.common.param.UpdateUserParam;
import com.rc.server.common.vo.AdminDeviceVO;
import com.rc.server.common.vo.UserVO;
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
import org.springframework.web.bind.annotation.PostMapping;
import org.springframework.web.bind.annotation.PutMapping;
import org.springframework.web.bind.annotation.RequestBody;
import org.springframework.web.bind.annotation.RequestHeader;
import org.springframework.web.bind.annotation.RequestMapping;
import org.springframework.web.bind.annotation.RestController;

/**
 * 管理员后台用户管理与设备管理控制器.
 *
 * @author rc-team
 * @since 2026/11/30
 */
@Validated
@RestController
@RequestMapping("/api/admin")
@Tag(name = "后台管理", description = "管理员用户管理与设备权限管控")
public class AdminManageController {

    private static final String AUTHORIZATION_HEADER = "Authorization";

    @Resource
    private AuthStoreService authStoreService;

    @Resource
    private DeviceRegistryService deviceRegistryService;

    /**
     * 查询所有用户列表.
     *
     * @param authHeader 管理员 Bearer 令牌
     * @return 用户列表
     */
    @GetMapping("/users")
    @Operation(summary = "查询用户列表")
    public AjaxResult<List<UserVO>> listUsers(
            @RequestHeader(value = AUTHORIZATION_HEADER, required = false) String authHeader) {
        authStoreService.requireAdmin(authHeader);
        return AjaxResult.success(authStoreService.listUsers());
    }

    /**
     * 新增用户.
     *
     * @param authHeader 管理员 Bearer 令牌
     * @param param      新增用户入参
     * @return 新增用户视图
     */
    @PostMapping("/users")
    @Operation(summary = "新增用户")
    public AjaxResult<UserVO> createUser(
            @RequestHeader(value = AUTHORIZATION_HEADER, required = false) String authHeader,
            @Validated @RequestBody CreateUserParam param) {
        authStoreService.requireAdmin(authHeader);
        return AjaxResult.success(authStoreService.createUser(param));
    }

    /**
     * 修改用户信息（禁用时立即踢下线该用户所有在线设备）.
     *
     * @param authHeader 管理员 Bearer 令牌
     * @param username   目标用户名
     * @param param      修改入参
     * @return 更新后的用户视图
     */
    @PutMapping("/users/{username}")
    @Operation(summary = "修改用户")
    public AjaxResult<UserVO> updateUser(
            @RequestHeader(value = AUTHORIZATION_HEADER, required = false) String authHeader,
            @PathVariable("username") String username,
            @Validated @RequestBody UpdateUserParam param) {
        authStoreService.requireAdmin(authHeader);
        UserVO updated = authStoreService.updateUser(username, param);
        if (Boolean.FALSE.equals(updated.getEnabled())) {
            deviceRegistryService.kickDevicesByOwner(updated.getUsername());
        }
        return AjaxResult.success(updated);
    }

    /**
     * 删除用户并踢下线其所有在线设备.
     *
     * @param authHeader 管理员 Bearer 令牌
     * @param username   目标用户名
     * @return 操作结果
     */
    @DeleteMapping("/users/{username}")
    @Operation(summary = "删除用户")
    public AjaxResult<Boolean> deleteUser(
            @RequestHeader(value = AUTHORIZATION_HEADER, required = false) String authHeader,
            @PathVariable("username") String username) {
        authStoreService.requireAdmin(authHeader);
        authStoreService.deleteUser(username);
        deviceRegistryService.kickDevicesByOwner(username);
        return AjaxResult.success(Boolean.TRUE);
    }

    /**
     * 查询所有设备列表（融合持久化记录与实时在线状态）.
     *
     * @param authHeader 管理员 Bearer 令牌
     * @return 后台设备列表
     */
    @GetMapping("/devices")
    @Operation(summary = "查询设备列表")
    public AjaxResult<List<AdminDeviceVO>> listDevices(
            @RequestHeader(value = AUTHORIZATION_HEADER, required = false) String authHeader) {
        authStoreService.requireAdmin(authHeader);
        return AjaxResult.success(authStoreService.listDevices(deviceRegistryService.mapOnlineDevices()));
    }

    /**
     * 编辑设备归属、启停状态或备注（封禁时立即踢下线）.
     *
     * @param authHeader 管理员 Bearer 令牌
     * @param deviceId   设备识别码
     * @param param      编辑入参
     * @return 更新后的设备视图
     */
    @PutMapping("/devices/{deviceId}")
    @Operation(summary = "编辑设备")
    public AjaxResult<AdminDeviceVO> updateDevice(
            @RequestHeader(value = AUTHORIZATION_HEADER, required = false) String authHeader,
            @PathVariable("deviceId") String deviceId,
            @Validated @RequestBody UpdateDeviceParam param) {
        authStoreService.requireAdmin(authHeader);
        AdminDeviceVO updated = authStoreService.updateDevice(deviceId, param);
        if (Boolean.FALSE.equals(updated.getEnabled())) {
            deviceRegistryService.kickDevice(updated.getDeviceId());
        }
        return AjaxResult.success(updated);
    }

    /**
     * 强制踢下线指定设备.
     *
     * @param authHeader 管理员 Bearer 令牌
     * @param deviceId   设备识别码
     * @return 是否成功踢下线
     */
    @PostMapping("/devices/{deviceId}/kick")
    @Operation(summary = "强制踢下线设备")
    public AjaxResult<Boolean> kickDevice(
            @RequestHeader(value = AUTHORIZATION_HEADER, required = false) String authHeader,
            @PathVariable("deviceId") String deviceId) {
        authStoreService.requireAdmin(authHeader);
        return AjaxResult.success(deviceRegistryService.kickDevice(deviceId));
    }

    /**
     * 删除设备记录并断开其当前连接.
     *
     * @param authHeader 管理员 Bearer 令牌
     * @param deviceId   设备识别码
     * @return 是否删除成功
     */
    @DeleteMapping("/devices/{deviceId}")
    @Operation(summary = "删除设备")
    public AjaxResult<Boolean> deleteDevice(
            @RequestHeader(value = AUTHORIZATION_HEADER, required = false) String authHeader,
            @PathVariable("deviceId") String deviceId) {
        authStoreService.requireAdmin(authHeader);
        deviceRegistryService.kickDevice(deviceId);
        return AjaxResult.success(authStoreService.deleteDevice(deviceId));
    }
}
