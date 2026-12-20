package com.rc.server.handler;

import com.fasterxml.jackson.core.JsonProcessingException;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.rc.server.common.constant.SignalConstant;
import com.rc.server.common.dto.AccessClaimsDTO;
import com.rc.server.common.dto.DeviceSessionDTO;
import com.rc.server.common.dto.SignalFrameDTO;
import com.rc.server.common.enums.RelayRoleEnum;
import com.rc.server.common.enums.SignalTypeEnum;
import com.rc.server.common.exception.ServiceException;
import com.rc.server.common.util.DeviceIdUtil;
import com.rc.server.common.util.SocketAddrUtil;
import com.rc.server.config.ServerProperties;
import com.rc.server.service.AuthStoreService;
import com.rc.server.service.DeviceRegistryService;
import com.rc.server.service.RelaySessionService;
import io.netty.buffer.ByteBuf;
import io.netty.buffer.Unpooled;
import io.netty.channel.Channel;
import io.netty.channel.ChannelHandlerContext;
import io.netty.channel.SimpleChannelInboundHandler;
import io.netty.handler.timeout.IdleStateEvent;
import io.netty.handler.timeout.IdleStateHandler;
import java.net.InetSocketAddress;
import java.net.SocketAddress;
import java.nio.charset.StandardCharsets;
import java.util.Collections;
import java.util.List;
import java.util.Map;
import lombok.extern.slf4j.Slf4j;

/**
 * TCP 信令通道处理器（强制首包令牌鉴权，协议与 Rust 版服务端完全对齐）.
 *
 * @author rc-team
 * @since 2026/11/27
 */
@Slf4j
public class SignalChannelHandler extends SimpleChannelInboundHandler<ByteBuf> {

    private static final int SIGNAL_IDLE_SEC = 90;

    private final ObjectMapper objectMapper;
    private final ServerProperties serverProperties;
    private final AuthStoreService authStoreService;
    private final DeviceRegistryService deviceRegistryService;
    private final RelaySessionService relaySessionService;
    private final long connSeq;

    private String registeredDeviceId;
    private String ownerUsername;
    private String remoteIp;

    /**
     * 构造信令通道处理器.
     *
     * @param objectMapper          JSON 序列化器
     * @param serverProperties      服务端配置
     * @param authStoreService      鉴权与防扫描服务
     * @param deviceRegistryService 设备注册服务
     * @param relaySessionService   中继会话服务
     * @param connSeq               当前连接序号
     */
    public SignalChannelHandler(
            ObjectMapper objectMapper,
            ServerProperties serverProperties,
            AuthStoreService authStoreService,
            DeviceRegistryService deviceRegistryService,
            RelaySessionService relaySessionService,
            long connSeq) {
        this.objectMapper = objectMapper;
        this.serverProperties = serverProperties;
        this.authStoreService = authStoreService;
        this.deviceRegistryService = deviceRegistryService;
        this.relaySessionService = relaySessionService;
        this.connSeq = connSeq;
    }

    @Override
    public void channelActive(ChannelHandlerContext ctx) {
        this.remoteIp = extractIp(ctx.channel().remoteAddress());
        if (authStoreService.isIpBanned(remoteIp)) {
            ctx.close();
            return;
        }
        ctx.fireChannelActive();
    }

    @Override
    protected void channelRead0(ChannelHandlerContext ctx, ByteBuf msg) {
        String json = msg.toString(StandardCharsets.UTF_8);
        SignalFrameDTO frame;
        try {
            frame = objectMapper.readValue(json, SignalFrameDTO.class);
        } catch (JsonProcessingException ex) {
            authStoreService.recordAuthFailure(remoteIp);
            sendFrameAndClose(ctx.channel(), SignalConstant.AUTH_FAILED_PREFIX + "信令 JSON 格式解析失败");
            return;
        }
        SignalTypeEnum typeEnum = SignalTypeEnum.fromCode(frame.getType());
        if (typeEnum == null) {
            if (registeredDeviceId == null) {
                authStoreService.recordAuthFailure(remoteIp);
                sendFrameAndClose(ctx.channel(), SignalConstant.AUTH_FAILED_PREFIX + "未认证连接");
            }
            return;
        }
        if (registeredDeviceId == null && typeEnum != SignalTypeEnum.REGISTER) {
            authStoreService.recordAuthFailure(remoteIp);
            sendFrameAndClose(ctx.channel(), SignalConstant.AUTH_FAILED_PREFIX + "首包必须为 REGISTER 鉴权帧");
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
        String authToken = frame.getAuthToken();
        AccessClaimsDTO claims = authStoreService.verifyAccessToken(authToken);
        if (claims == null) {
            authStoreService.recordAuthFailure(remoteIp);
            sendFrameAndClose(ch, SignalConstant.AUTH_FAILED_PREFIX + "登录凭证无效或已过期，请重新登录");
            return;
        }
        String tcpAddr = SocketAddrUtil.format(ch.remoteAddress());
        try {
            authStoreService.authorizeAndRecordDevice(
                    frame.getDeviceId(),
                    frame.getDeviceName(),
                    frame.getOsName(),
                    claims.getUsername(),
                    claims.getRole(),
                    remoteIp);
            String normId = deviceRegistryService.registerDevice(
                    frame,
                    tcpAddr,
                    claims.getUsername(),
                    authToken,
                    connSeq,
                    outFrame -> sendFrame(ch, outFrame),
                    ch::close);
            this.registeredDeviceId = normId;
            this.ownerUsername = claims.getUsername();
            if (ctx.pipeline().get(NettyGatewayBootstrap.IDLE_HANDLER_NAME) != null) {
                ctx.pipeline().replace(
                        NettyGatewayBootstrap.IDLE_HANDLER_NAME,
                        NettyGatewayBootstrap.IDLE_HANDLER_NAME,
                        new IdleStateHandler(SIGNAL_IDLE_SEC, 0, 0));
            }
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
            authStoreService.recordAuthFailure(remoteIp);
            sendFrameAndClose(ch, SignalConstant.AUTH_FAILED_PREFIX + ex.getMessage());
        }
    }

    private void handleHeartbeat(ChannelHandlerContext ctx, SignalFrameDTO frame) {
        String pubUdp = deviceRegistryService.refreshHeartbeat(registeredDeviceId, frame.getLocalAddrs());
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
        String fromNorm = registeredDeviceId;
        String targetNorm = DeviceIdUtil.normalize(frame.getTargetDeviceId());
        String ctrlPubUdp = deviceRegistryService.getPublicUdpAddr(fromNorm);
        List<String> enrichedCtrlCands = DeviceIdUtil.mergeCandidates(frame.getControllerCandidates(), ctrlPubUdp);
        boolean forceRelayFlag = Boolean.TRUE.equals(frame.getForceRelay());
        String targetOwner = deviceRegistryService.getOwnerUsername(targetNorm);
        boolean sameOwnerFlag = ownerUsername != null
                && !ownerUsername.isEmpty()
                && ownerUsername.equals(targetOwner);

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
                .sameOwner(sameOwnerFlag)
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
            String latestCtrlUdp = deviceRegistryService.getPublicUdpAddr(sess.getControllerId());
            List<String> enrichedControlledCands = DeviceIdUtil.mergeCandidates(
                    frame.getControlledCandidates(), controlledUdp);
            List<String> latestCtrlCands = DeviceIdUtil.mergeCandidates(
                    sess.getControllerCandidates(), latestCtrlUdp);
            String relaySecret = authStoreService.getRelaySecret();
            String controlledToken = relaySessionService.issueRelayToken(
                    relaySecret, frame.getSessionId(), sess.getControlledId(), RelayRoleEnum.CONTROLLED.getCode());
            String controllerToken = relaySessionService.issueRelayToken(
                    relaySecret, frame.getSessionId(), sess.getControllerId(), RelayRoleEnum.CONTROLLER.getCode());

            deviceRegistryService.sendToDevice(sess.getControlledId(), SignalFrameDTO.builder()
                    .type(SignalTypeEnum.RELAY_INFO.getCode())
                    .sessionId(frame.getSessionId())
                    .relayPort(serverProperties.getRelayPort())
                    .relayToken(controlledToken)
                    .controllerCandidates(latestCtrlCands)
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
                    .relayToken(controllerToken)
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

    private void sendFrameAndClose(Channel channel, String errorMsg) {
        if (!channel.isActive()) {
            return;
        }
        try {
            SignalFrameDTO err = SignalFrameDTO.builder()
                    .type(SignalTypeEnum.ERROR.getCode())
                    .message(errorMsg)
                    .build();
            byte[] bytes = objectMapper.writeValueAsBytes(err);
            channel.writeAndFlush(Unpooled.wrappedBuffer(bytes))
                    .addListener(future -> channel.close());
        } catch (JsonProcessingException ex) {
            channel.close();
        }
    }

    private String extractIp(SocketAddress addr) {
        if (addr instanceof InetSocketAddress inet && inet.getAddress() != null) {
            return inet.getAddress().getHostAddress();
        }
        return "";
    }

    @Override
    public void userEventTriggered(ChannelHandlerContext ctx, Object evt) {
        if (evt instanceof IdleStateEvent) {
            if (registeredDeviceId == null) {
                authStoreService.recordAuthFailure(remoteIp);
            }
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
