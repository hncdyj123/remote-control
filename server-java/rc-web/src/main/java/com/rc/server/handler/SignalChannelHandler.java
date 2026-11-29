package com.rc.server.handler;

import com.fasterxml.jackson.core.JsonProcessingException;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.rc.server.common.constant.SignalConstant;
import com.rc.server.common.dto.DeviceSessionDTO;
import com.rc.server.common.dto.SignalFrameDTO;
import com.rc.server.common.enums.SignalTypeEnum;
import com.rc.server.common.exception.ServiceException;
import com.rc.server.common.util.DeviceIdUtil;
import com.rc.server.common.util.SocketAddrUtil;
import com.rc.server.config.ServerProperties;
import com.rc.server.service.DeviceRegistryService;
import com.rc.server.service.RelaySessionService;
import io.netty.buffer.ByteBuf;
import io.netty.buffer.Unpooled;
import io.netty.channel.Channel;
import io.netty.channel.ChannelHandlerContext;
import io.netty.channel.SimpleChannelInboundHandler;
import io.netty.handler.timeout.IdleStateEvent;
import java.nio.charset.StandardCharsets;
import java.util.Collections;
import java.util.List;
import java.util.Map;
import lombok.extern.slf4j.Slf4j;

/**
 * TCP 信令通道处理器（协议与 Rust 版服务端完全对齐）.
 *
 * @author rc-team
 * @since 2026/11/27
 */
@Slf4j
public class SignalChannelHandler extends SimpleChannelInboundHandler<ByteBuf> {

    private final ObjectMapper objectMapper;
    private final ServerProperties serverProperties;
    private final DeviceRegistryService deviceRegistryService;
    private final RelaySessionService relaySessionService;
    private final long connSeq;

    private String registeredDeviceId;

    /**
     * 构造信令通道处理器.
     *
     * @param objectMapper          JSON 序列化器
     * @param serverProperties      服务端配置
     * @param deviceRegistryService 设备注册服务
     * @param relaySessionService   中继会话服务
     * @param connSeq               当前连接序号
     */
    public SignalChannelHandler(
            ObjectMapper objectMapper,
            ServerProperties serverProperties,
            DeviceRegistryService deviceRegistryService,
            RelaySessionService relaySessionService,
            long connSeq) {
        this.objectMapper = objectMapper;
        this.serverProperties = serverProperties;
        this.deviceRegistryService = deviceRegistryService;
        this.relaySessionService = relaySessionService;
        this.connSeq = connSeq;
    }

    @Override
    protected void channelRead0(ChannelHandlerContext ctx, ByteBuf msg) {
        String json = msg.toString(StandardCharsets.UTF_8);
        SignalFrameDTO frame;
        try {
            frame = objectMapper.readValue(json, SignalFrameDTO.class);
        } catch (JsonProcessingException ex) {
            sendFrame(ctx.channel(), SignalFrameDTO.builder()
                    .type(SignalTypeEnum.ERROR.getCode())
                    .message("信令 JSON 格式解析失败")
                    .build());
            return;
        }
        SignalTypeEnum typeEnum = SignalTypeEnum.fromCode(frame.getType());
        if (typeEnum == null) {
            return;
        }
        switch (typeEnum) {
            case REGISTER:
                handleRegister(ctx, frame);
                break;
            case HEARTBEAT:
                handleHeartbeat(ctx, frame);
                break;
            case QUERY_ONLINE:
                handleQueryOnline(ctx, frame);
                break;
            case CONNECT_REQ:
                handleConnectReq(ctx, frame);
                break;
            case CONNECT_RESP:
                handleConnectResp(frame);
                break;
            case SWITCH_RELAY:
                handleSwitchRelay(frame);
                break;
            case SESSION_END:
                handleSessionEnd(frame);
                break;
            default:
                break;
        }
    }

    private void handleRegister(ChannelHandlerContext ctx, SignalFrameDTO frame) {
        Channel ch = ctx.channel();
        String tcpAddr = SocketAddrUtil.format(ch.remoteAddress());
        try {
            String normId = deviceRegistryService.registerDevice(
                    frame,
                    tcpAddr,
                    connSeq,
                    outFrame -> sendFrame(ch, outFrame),
                    ch::close);
            this.registeredDeviceId = normId;
            String pubUdp = deviceRegistryService.getPublicUdpAddr(normId);
            sendFrame(ch, SignalFrameDTO.builder()
                    .type(SignalTypeEnum.REGISTER_ACK.getCode())
                    .deviceId(normId)
                    .publicTcpAddr(tcpAddr)
                    .publicUdpAddr(pubUdp)
                    .udpProbePort(serverProperties.getSignalPort())
                    .relayPort(serverProperties.getRelayPort())
                    .serverImpl(SignalConstant.SERVER_IMPL_JAVA)
                    .build());
        } catch (ServiceException ex) {
            sendFrame(ch, SignalFrameDTO.builder()
                    .type(SignalTypeEnum.ERROR.getCode())
                    .message(ex.getMessage())
                    .build());
        }
    }

    private void handleHeartbeat(ChannelHandlerContext ctx, SignalFrameDTO frame) {
        String pubUdp = deviceRegistryService.refreshHeartbeat(frame.getDeviceId(), frame.getLocalAddrs());
        sendFrame(ctx.channel(), SignalFrameDTO.builder()
                .type(SignalTypeEnum.HEARTBEAT_ACK.getCode())
                .publicUdpAddr(pubUdp)
                .serverTimeMs(System.currentTimeMillis())
                .build());
    }

    private void handleQueryOnline(ChannelHandlerContext ctx, SignalFrameDTO frame) {
        Map<String, String> onlineMap = deviceRegistryService.queryOnlineMap(frame.getDeviceIds());
        sendFrame(ctx.channel(), SignalFrameDTO.builder()
                .type(SignalTypeEnum.QUERY_ONLINE_ACK.getCode())
                .onlineDevices(onlineMap)
                .build());
    }

    private void handleConnectReq(ChannelHandlerContext ctx, SignalFrameDTO frame) {
        String fromNorm = DeviceIdUtil.normalize(frame.getFromDeviceId());
        String targetNorm = DeviceIdUtil.normalize(frame.getTargetDeviceId());
        String ctrlPubUdp = deviceRegistryService.getPublicUdpAddr(fromNorm);
        List<String> enrichedCtrlCands = DeviceIdUtil.mergeCandidates(frame.getControllerCandidates(), ctrlPubUdp);
        boolean forceRelayFlag = Boolean.TRUE.equals(frame.getForceRelay());

        DeviceSessionDTO sessionDTO = DeviceSessionDTO.builder()
                .sessionId(frame.getSessionId())
                .controllerId(fromNorm)
                .controlledId(targetNorm)
                .controllerCandidates(enrichedCtrlCands)
                .forceRelay(forceRelayFlag)
                .createdAtMs(System.currentTimeMillis())
                .build();
        deviceRegistryService.saveSession(sessionDTO);

        SignalFrameDTO forwardReq = SignalFrameDTO.builder()
                .type(SignalTypeEnum.CONNECT_REQ.getCode())
                .sessionId(frame.getSessionId())
                .fromDeviceId(fromNorm)
                .fromDeviceName(frame.getFromDeviceName())
                .targetDeviceId(targetNorm)
                .authProof(frame.getAuthProof())
                .controllerPublicKey(frame.getControllerPublicKey())
                .controllerCandidates(enrichedCtrlCands)
                .forceRelay(forceRelayFlag)
                .build();

        boolean delivered = deviceRegistryService.sendToDevice(targetNorm, forwardReq);
        if (!delivered) {
            deviceRegistryService.removeSession(frame.getSessionId());
            sendFrame(ctx.channel(), SignalFrameDTO.builder()
                    .type(SignalTypeEnum.CONNECT_RESP.getCode())
                    .sessionId(frame.getSessionId())
                    .accepted(Boolean.FALSE)
                    .reason("目标设备不在线或识别码不存在")
                    .authType("")
                    .controlledDeviceId(targetNorm)
                    .controlledDeviceName("")
                    .controlledPublicKey("")
                    .controlledCandidates(Collections.emptyList())
                    .screenWidth(0)
                    .screenHeight(0)
                    .build());
        }
    }

    private void handleConnectResp(SignalFrameDTO frame) {
        DeviceSessionDTO sess = deviceRegistryService.getSession(frame.getSessionId());
        if (sess == null) {
            return;
        }
        if (Boolean.TRUE.equals(frame.getAccepted())) {
            String controlledUdp = deviceRegistryService.getPublicUdpAddr(sess.getControlledId());
            List<String> enrichedControlledCands = DeviceIdUtil.mergeCandidates(
                    frame.getControlledCandidates(), controlledUdp);
            String relayToken = relaySessionService.issueRelayToken(
                    serverProperties.getRelaySecret(), frame.getSessionId());

            deviceRegistryService.sendToDevice(sess.getControlledId(), SignalFrameDTO.builder()
                    .type(SignalTypeEnum.RELAY_INFO.getCode())
                    .sessionId(frame.getSessionId())
                    .relayPort(serverProperties.getRelayPort())
                    .relayToken(relayToken)
                    .controllerCandidates(sess.getControllerCandidates())
                    .forceRelay(Boolean.TRUE.equals(sess.getForceRelay()))
                    .build());

            deviceRegistryService.sendToDevice(sess.getControllerId(), SignalFrameDTO.builder()
                    .type(SignalTypeEnum.CONNECT_RESP.getCode())
                    .sessionId(frame.getSessionId())
                    .accepted(Boolean.TRUE)
                    .reason(frame.getReason() == null ? "OK" : frame.getReason())
                    .authType(frame.getAuthType() == null ? "" : frame.getAuthType())
                    .controlledDeviceId(DeviceIdUtil.normalize(frame.getControlledDeviceId()))
                    .controlledDeviceName(frame.getControlledDeviceName() == null ? "" : frame.getControlledDeviceName())
                    .controlledPublicKey(frame.getControlledPublicKey() == null ? "" : frame.getControlledPublicKey())
                    .controlledCandidates(enrichedControlledCands)
                    .screenWidth(frame.getScreenWidth() == null ? 0 : frame.getScreenWidth())
                    .screenHeight(frame.getScreenHeight() == null ? 0 : frame.getScreenHeight())
                    .relayPort(serverProperties.getRelayPort())
                    .relayToken(relayToken)
                    .build());
        } else {
            deviceRegistryService.removeSession(frame.getSessionId());
            deviceRegistryService.sendToDevice(sess.getControllerId(), SignalFrameDTO.builder()
                    .type(SignalTypeEnum.CONNECT_RESP.getCode())
                    .sessionId(frame.getSessionId())
                    .accepted(Boolean.FALSE)
                    .reason(frame.getReason() == null ? "被控端拒绝连接" : frame.getReason())
                    .authType("")
                    .controlledDeviceId(DeviceIdUtil.normalize(frame.getControlledDeviceId()))
                    .controlledDeviceName(frame.getControlledDeviceName() == null ? "" : frame.getControlledDeviceName())
                    .controlledPublicKey("")
                    .controlledCandidates(Collections.emptyList())
                    .screenWidth(0)
                    .screenHeight(0)
                    .build());
        }
    }

    private void handleSwitchRelay(SignalFrameDTO frame) {
        DeviceSessionDTO sess = deviceRegistryService.getSession(frame.getSessionId());
        if (sess == null) {
            return;
        }
        String peerId = resolvePeerId(sess);
        deviceRegistryService.sendToDevice(peerId, SignalFrameDTO.builder()
                .type(SignalTypeEnum.SWITCH_RELAY.getCode())
                .sessionId(frame.getSessionId())
                .reason(frame.getReason() == null ? "" : frame.getReason())
                .build());
    }

    private void handleSessionEnd(SignalFrameDTO frame) {
        DeviceSessionDTO sess = deviceRegistryService.removeSession(frame.getSessionId());
        if (sess == null) {
            return;
        }
        String peerId = resolvePeerId(sess);
        deviceRegistryService.sendToDevice(peerId, SignalFrameDTO.builder()
                .type(SignalTypeEnum.SESSION_END.getCode())
                .sessionId(frame.getSessionId())
                .reason(frame.getReason() == null ? "" : frame.getReason())
                .build());
    }

    private String resolvePeerId(DeviceSessionDTO sess) {
        if (registeredDeviceId != null && registeredDeviceId.equals(sess.getControllerId())) {
            return sess.getControlledId();
        }
        return sess.getControllerId();
    }

    private void sendFrame(Channel channel, SignalFrameDTO frame) {
        if (!channel.isActive()) {
            return;
        }
        try {
            byte[] bytes = objectMapper.writeValueAsBytes(frame);
            channel.writeAndFlush(Unpooled.wrappedBuffer(bytes));
        } catch (JsonProcessingException ex) {
            log.warn("序列化信令下行帧失败: {}", ex.getMessage());
        }
    }

    @Override
    public void userEventTriggered(ChannelHandlerContext ctx, Object evt) {
        if (evt instanceof IdleStateEvent) {
            ctx.close();
            return;
        }
        ctx.fireUserEventTriggered(evt);
    }

    @Override
    public void channelInactive(ChannelHandlerContext ctx) {
        deviceRegistryService.unregisterIfMatch(registeredDeviceId, connSeq);
        ctx.fireChannelInactive();
    }

    @Override
    public void exceptionCaught(ChannelHandlerContext ctx, Throwable cause) {
        if (log.isDebugEnabled()) {
            log.debug("信令连接异常关闭: {}", cause.getMessage());
        }
        ctx.close();
    }
}
