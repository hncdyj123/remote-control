package com.rc.server.controller;

import com.rc.server.common.constant.SignalConstant;
import com.rc.server.common.core.AjaxResult;
import com.rc.server.common.param.KickDeviceParam;
import com.rc.server.common.vo.OnlineDeviceVO;
import com.rc.server.common.vo.ServerStatusVO;
import com.rc.server.config.ServerProperties;
import com.rc.server.service.DeviceRegistryService;
import com.rc.server.service.RelaySessionService;
import io.swagger.v3.oas.annotations.Operation;
import io.swagger.v3.oas.annotations.tags.Tag;
import jakarta.annotation.Resource;
import java.lang.management.ManagementFactory;
import java.util.List;
import org.springframework.validation.annotation.Validated;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.PostMapping;
import org.springframework.web.bind.annotation.RequestBody;
import org.springframework.web.bind.annotation.RequestMapping;
import org.springframework.web.bind.annotation.RestController;

/**
 * 信令与中继服务器状态与设备管理控制器.
 *
 * @author rc-team
 * @since 2026/11/27
 */
@Validated
@RestController
@RequestMapping("/api/server")
@Tag(name = "服务端管理", description = "监控在线设备与中继运行指标")
public class ServerManageController {

    private static final long MILLIS_PER_SECOND = 1000L;

    @Resource
    private ServerProperties serverProperties;

    @Resource
    private DeviceRegistryService deviceRegistryService;

    @Resource
    private RelaySessionService relaySessionService;

    /**
     * 查询服务端实时运行状态.
     *
     * @return 运行状态视图
     */
    @GetMapping("/status")
    @Operation(summary = "查询服务端状态")
    public AjaxResult<ServerStatusVO> getStatus() {
        long uptimeSec = ManagementFactory.getRuntimeMXBean().getUptime() / MILLIS_PER_SECOND;
        ServerStatusVO statusVO = ServerStatusVO.builder()
                .serverImpl(SignalConstant.SERVER_IMPL_JAVA)
                .signalPort(serverProperties.getSignalPort())
                .relayPort(serverProperties.getRelayPort())
                .onlineDeviceCount(deviceRegistryService.countOnlineDevices())
                .activeRelayCount(relaySessionService.getActiveRelayCount())
                .uptimeSeconds(uptimeSec)
                .build();
        return AjaxResult.success(statusVO);
    }

    /**
     * 查询当前所有在线设备列表.
     *
     * @return 在线设备列表
     */
    @GetMapping("/devices")
    @Operation(summary = "查询在线设备列表")
    public AjaxResult<List<OnlineDeviceVO>> listDevices() {
        return AjaxResult.success(deviceRegistryService.listOnlineDevices());
    }

    /**
     * 强制指定识别码设备断开下线.
     *
     * @param param 下线入参
     * @return 操作结果
     */
    @PostMapping("/kick")
    @Operation(summary = "强制下线设备")
    public AjaxResult<Boolean> kickDevice(@Validated @RequestBody KickDeviceParam param) {
        boolean kicked = deviceRegistryService.kickDevice(param.getDeviceId());
        return AjaxResult.success(kicked);
    }
}
