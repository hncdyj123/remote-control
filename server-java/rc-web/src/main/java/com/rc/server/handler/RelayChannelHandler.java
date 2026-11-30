package com.rc.server.handler;

import com.fasterxml.jackson.core.JsonProcessingException;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.rc.server.common.constant.SignalConstant;
import com.rc.server.common.dto.RelayBindDTO;
import com.rc.server.common.enums.RelayRoleEnum;
import com.rc.server.common.util.DeviceIdUtil;
import com.rc.server.service.AuthStoreService;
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
import java.util.Map;
import java.util.concurrent.atomic.AtomicBoolean;
import lombok.extern.slf4j.Slf4j;

/**
 * TCP 中继配对与零拷贝密文透传处理器（一次性角色绑定令牌校验 + 防扫描）.
 *
 * @author rc-team
 * @since 2026/11/27
 */
@Slf4j
public class RelayChannelHandler extends SimpleChannelInboundHandler<ByteBuf> {

    private static final int RELAY_IDLE_SEC = 120;

    private final ObjectMapper objectMapper;
    private final AuthStoreService authStoreService;
    private final RelaySessionService relaySessionService;
    private final Map<String, PendingRelaySlot> pendingSlots;

    private volatile Channel peerChannel;
    private volatile RelayChannelHandler peerHandler;
    private volatile String boundSessionId;
    private AtomicBoolean activeCounterOwner;
    private String remoteIp;

    /**
     * 构造中继通道处理器.
     *
     * @param objectMapper        JSON 序列化器
     * @param authStoreService    鉴权与防扫描服务
     * @param relaySessionService 中继服务
     * @param pendingSlots        待配对半连接表
     */
    public RelayChannelHandler(
            ObjectMapper objectMapper,
            AuthStoreService authStoreService,
            RelaySessionService relaySessionService,
            Map<String, PendingRelaySlot> pendingSlots) {
        this.objectMapper = objectMapper;
        this.authStoreService = authStoreService;
        this.relaySessionService = relaySessionService;
        this.pendingSlots = pendingSlots;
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
        Channel target = this.peerChannel;
        if (target != null) {
            if (target.isActive()) {
                target.writeAndFlush(msg.retain());
            }
            return;
        }
        handleHandshake(ctx, msg);
    }

    private void handleHandshake(ChannelHandlerContext ctx, ByteBuf msg) {
        String rawJson = msg.toString(StandardCharsets.UTF_8);
        RelayBindDTO bindDTO;
        try {
            bindDTO = objectMapper.readValue(rawJson, RelayBindDTO.class);
        } catch (JsonProcessingException ex) {
            authStoreService.recordAuthFailure(remoteIp);
            ctx.close();
            return;
        }
        if (!SignalConstant.TYPE_RELAY_BIND.equals(bindDTO.getType())) {
            authStoreService.recordAuthFailure(remoteIp);
            ctx.close();
            return;
        }
        RelayRoleEnum role = RelayRoleEnum.fromCode(bindDTO.getRole());
        String normDeviceId = DeviceIdUtil.normalize(bindDTO.getDeviceId());
        if (role == null
                || bindDTO.getSessionId() == null
                || bindDTO.getSessionId().isEmpty()
                || normDeviceId.isEmpty()) {
            authStoreService.recordAuthFailure(remoteIp);
            ctx.close();
            return;
        }
        boolean valid = relaySessionService.verifyAndConsumeRelayToken(
                authStoreService.getRelaySecret(),
                bindDTO.getSessionId(),
                normDeviceId,
                role.getCode(),
                bindDTO.getRelayToken());
        if (!valid) {
            authStoreService.recordAuthFailure(remoteIp);
            log.warn("中继令牌校验失败，拒绝绑定: sessionId={}, deviceId={}", bindDTO.getSessionId(), normDeviceId);
            ctx.close();
            return;
        }

        if (ctx.pipeline().get(NettyGatewayBootstrap.IDLE_HANDLER_NAME) != null) {
            ctx.pipeline().replace(
                    NettyGatewayBootstrap.IDLE_HANDLER_NAME,
                    NettyGatewayBootstrap.IDLE_HANDLER_NAME,
                    new IdleStateHandler(0, 0, RELAY_IDLE_SEC));
        }

        String sessionId = bindDTO.getSessionId();
        this.boundSessionId = sessionId;
        Channel myChannel = ctx.channel();

        synchronized (pendingSlots) {
            PendingRelaySlot waiting = pendingSlots.remove(sessionId);
            if (waiting != null && waiting.channel.isActive() && waiting.role != role) {
                pairChannels(sessionId, waiting.channel, waiting.handler, myChannel, this);
            } else {
                if (waiting != null && waiting.channel.isActive()) {
                    waiting.channel.close();
                }
                pendingSlots.put(sessionId, new PendingRelaySlot(
                        role, myChannel, this, System.currentTimeMillis()));
            }
        }
    }

    private void pairChannels(
            String sessionId,
            Channel chA,
            RelayChannelHandler handlerA,
            Channel chB,
            RelayChannelHandler handlerB) {
        AtomicBoolean sharedFlag = new AtomicBoolean(true);
        handlerA.peerChannel = chB;
        handlerA.peerHandler = handlerB;
        handlerA.activeCounterOwner = sharedFlag;

        handlerB.peerChannel = chA;
        handlerB.peerHandler = handlerA;
        handlerB.activeCounterOwner = sharedFlag;

        relaySessionService.incrementActiveRelay();
        if (log.isInfoEnabled()) {
            log.info("中继双向通道配对成功: sessionId={}", sessionId);
        }

        RelayBindDTO ready = RelayBindDTO.builder()
                .type(SignalConstant.TYPE_RELAY_READY)
                .sessionId(sessionId)
                .build();
        try {
            byte[] readyBytes = objectMapper.writeValueAsBytes(ready);
            chA.writeAndFlush(Unpooled.wrappedBuffer(readyBytes));
            chB.writeAndFlush(Unpooled.wrappedBuffer(readyBytes));
        } catch (JsonProcessingException ex) {
            log.warn("发送中继就绪帧失败: {}", ex.getMessage());
            chA.close();
            chB.close();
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
            if (boundSessionId == null) {
                authStoreService.recordAuthFailure(remoteIp);
            }
            ctx.close();
            return;
        }
        ctx.fireUserEventTriggered(evt);
    }

    @Override
    public void channelInactive(ChannelHandlerContext ctx) {
        if (boundSessionId != null) {
            synchronized (pendingSlots) {
                PendingRelaySlot slot = pendingSlots.get(boundSessionId);
                if (slot != null && slot.channel.id().equals(ctx.channel().id())) {
                    pendingSlots.remove(boundSessionId);
                }
            }
        }
        if (activeCounterOwner != null && activeCounterOwner.compareAndSet(true, false)) {
            relaySessionService.decrementActiveRelay();
        }
        Channel other = this.peerChannel;
        if (other != null) {
            this.peerChannel = null;
            if (peerHandler != null) {
                peerHandler.peerChannel = null;
            }
            if (other.isActive()) {
                other.close();
            }
        }
        ctx.fireChannelInactive();
    }

    @Override
    public void exceptionCaught(ChannelHandlerContext ctx, Throwable cause) {
        if (log.isDebugEnabled()) {
            log.debug("中继连接关闭: {}", cause.getMessage());
        }
        ctx.close();
    }

    /**
     * 待配对的中继半连接槽位.
     */
    public static final class PendingRelaySlot {
        private final RelayRoleEnum role;
        private final Channel channel;
        private final RelayChannelHandler handler;
        private final long createdAtMs;

        /**
         * 构造半连接槽位.
         *
         * @param role        端角色
         * @param channel     Netty 通道
         * @param handler     通道处理器
         * @param createdAtMs 创建毫秒时间
         */
        public PendingRelaySlot(
                RelayRoleEnum role,
                Channel channel,
                RelayChannelHandler handler,
                long createdAtMs) {
            this.role = role;
            this.channel = channel;
            this.handler = handler;
            this.createdAtMs = createdAtMs;
        }

        /**
         * 判断槽位是否已过期并关闭底层通道.
         *
         * @param nowMs 当前毫秒时间戳
         * @return 过期返回 true
         */
        public boolean closeIfExpired(long nowMs) {
            boolean expired = nowMs - createdAtMs > SignalConstant.PENDING_RELAY_EXPIRE_MS;
            if (expired && channel.isActive()) {
                channel.close();
            }
            return expired;
        }
    }
}
