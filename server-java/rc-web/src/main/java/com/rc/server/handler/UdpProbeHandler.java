package com.rc.server.handler;

import com.fasterxml.jackson.core.JsonProcessingException;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.rc.server.common.constant.SignalConstant;
import com.rc.server.common.dto.SignalFrameDTO;
import com.rc.server.common.util.DeviceIdUtil;
import com.rc.server.common.util.RelayTokenUtil;
import com.rc.server.common.util.SocketAddrUtil;
import com.rc.server.service.AuthStoreService;
import com.rc.server.service.DeviceRegistryService;
import io.netty.buffer.Unpooled;
import io.netty.channel.ChannelHandler;
import io.netty.channel.ChannelHandlerContext;
import io.netty.channel.SimpleChannelInboundHandler;
import io.netty.channel.socket.DatagramPacket;
import java.net.InetSocketAddress;
import java.nio.charset.StandardCharsets;
import lombok.extern.slf4j.Slf4j;

/**
 * UDP NAT 反射地址探测处理器（带 HMAC-SHA256 签名校验与静默防扫描）.
 *
 * @author rc-team
 * @since 2026/11/27
 */
@Slf4j
@ChannelHandler.Sharable
public class UdpProbeHandler extends SimpleChannelInboundHandler<DatagramPacket> {

    private final ObjectMapper objectMapper;
    private final AuthStoreService authStoreService;
    private final DeviceRegistryService deviceRegistryService;

    /**
     * 构造 UDP 探测处理器.
     *
     * @param objectMapper          JSON 序列化器
     * @param authStoreService      鉴权与防扫描服务
     * @param deviceRegistryService 设备注册表服务
     */
    public UdpProbeHandler(
            ObjectMapper objectMapper,
            AuthStoreService authStoreService,
            DeviceRegistryService deviceRegistryService) {
        this.objectMapper = objectMapper;
        this.authStoreService = authStoreService;
        this.deviceRegistryService = deviceRegistryService;
    }

    @Override
    protected void channelRead0(ChannelHandlerContext ctx, DatagramPacket packet) {
        InetSocketAddress sender = packet.sender();
        String senderIp = sender != null && sender.getAddress() != null
                ? sender.getAddress().getHostAddress()
                : "";
        if (authStoreService.isIpBanned(senderIp)) {
            return;
        }
        String raw = packet.content().toString(StandardCharsets.UTF_8);
        SignalFrameDTO req;
        try {
            req = objectMapper.readValue(raw, SignalFrameDTO.class);
        } catch (JsonProcessingException ex) {
            authStoreService.recordAuthFailure(senderIp);
            return;
        }
        if (!SignalConstant.TYPE_UDP_PROBE.equals(req.getType())) {
            authStoreService.recordAuthFailure(senderIp);
            return;
        }
        String normId = DeviceIdUtil.normalize(req.getDeviceId());
        String authToken = deviceRegistryService.getAuthToken(normId);
        if (authToken == null
                || req.getTs() == null
                || !RelayTokenUtil.verifyUdpProbe(authToken, normId, req.getTs(), req.getSig())) {
            authStoreService.recordAuthFailure(senderIp);
            return;
        }

        String publicUdpAddr = SocketAddrUtil.format(sender);
        deviceRegistryService.updatePublicUdpAddr(normId, publicUdpAddr);

        SignalFrameDTO ack = SignalFrameDTO.builder()
                .type(SignalConstant.TYPE_UDP_PROBE_ACK)
                .deviceId(normId)
                .publicUdpAddr(publicUdpAddr)
                .build();
        try {
            byte[] bytes = objectMapper.writeValueAsBytes(ack);
            ctx.writeAndFlush(new DatagramPacket(Unpooled.wrappedBuffer(bytes), sender));
        } catch (JsonProcessingException ex) {
            log.warn("序列化 UDP 探测响应失败: {}", ex.getMessage());
        }
    }

    @Override
    public void exceptionCaught(ChannelHandlerContext ctx, Throwable cause) {
        if (log.isDebugEnabled()) {
            log.debug("UDP 探测通道忽略异常包: {}", cause.getMessage());
        }
    }
}
