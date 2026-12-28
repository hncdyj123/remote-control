package com.rc.server.handler;

import com.rc.server.common.constant.SignalConstant;
import io.netty.bootstrap.Bootstrap;
import io.netty.buffer.ByteBuf;
import io.netty.buffer.Unpooled;
import io.netty.channel.Channel;
import io.netty.channel.ChannelFuture;
import io.netty.channel.ChannelHandlerContext;
import io.netty.channel.ChannelInitializer;
import io.netty.channel.ChannelOption;
import io.netty.channel.EventLoopGroup;
import io.netty.channel.SimpleChannelInboundHandler;
import io.netty.channel.socket.SocketChannel;
import io.netty.channel.socket.nio.NioSocketChannel;
import io.netty.handler.codec.LengthFieldBasedFrameDecoder;
import io.netty.handler.codec.LengthFieldPrepender;
import java.io.IOException;
import java.net.InetAddress;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import lombok.extern.slf4j.Slf4j;
import org.springframework.web.socket.BinaryMessage;
import org.springframework.web.socket.CloseStatus;
import org.springframework.web.socket.TextMessage;
import org.springframework.web.socket.WebSocketSession;
import org.springframework.web.socket.handler.AbstractWebSocketHandler;

/**
 * WebSocket 与本地 TCP 长度前缀帧通道的异步桥接处理器.
 *
 * @author rc-team
 * @since 2026/12/28
 */
@Slf4j
public class WsTcpBridgeHandler extends AbstractWebSocketHandler {

    private static final String ATTR_TCP_CHANNEL = "rcBridgeTcpChannel";
    private static final int CONNECT_TIMEOUT_MS = 5000;

    private final EventLoopGroup bridgeGroup;
    private final int targetPort;
    private final int maxFrameBytes;
    private final boolean sendAsText;
    private final String bridgeLabel;

    /**
     * 构造 WebSocket 到本地 TCP 的桥接处理器.
     *
     * @param bridgeGroup   共享 Netty 客户端事件循环组
     * @param targetPort    本地目标 TCP 端口（信令或中继）
     * @param maxFrameBytes 单帧最大字节数
     * @param sendAsText    下行发往浏览器是否使用文本帧
     * @param bridgeLabel   日志标签（signal / relay）
     */
    public WsTcpBridgeHandler(
            EventLoopGroup bridgeGroup,
            int targetPort,
            int maxFrameBytes,
            boolean sendAsText,
            String bridgeLabel) {
        this.bridgeGroup = bridgeGroup;
        this.targetPort = targetPort;
        this.maxFrameBytes = maxFrameBytes;
        this.sendAsText = sendAsText;
        this.bridgeLabel = bridgeLabel;
    }

    @Override
    public void afterConnectionEstablished(WebSocketSession session) {
        Bootstrap bootstrap = new Bootstrap()
                .group(bridgeGroup)
                .channel(NioSocketChannel.class)
                .option(ChannelOption.TCP_NODELAY, Boolean.TRUE)
                .option(ChannelOption.CONNECT_TIMEOUT_MILLIS, CONNECT_TIMEOUT_MS)
                .handler(new ChannelInitializer<SocketChannel>() {
                    @Override
                    protected void initChannel(SocketChannel ch) {
                        ch.pipeline()
                                .addLast(new LengthFieldBasedFrameDecoder(
                                        maxFrameBytes,
                                        0,
                                        SignalConstant.LENGTH_FIELD_BYTES,
                                        0,
                                        SignalConstant.LENGTH_FIELD_BYTES))
                                .addLast(new LengthFieldPrepender(SignalConstant.LENGTH_FIELD_BYTES))
                                .addLast(new TcpToWsInboundHandler(session, sendAsText, bridgeLabel));
                    }
                });

        try {
            InetAddress loopback = InetAddress.getLoopbackAddress();
            ChannelFuture future = bootstrap.connect(loopback, targetPort).sync();
            Channel tcpChannel = future.channel();
            session.getAttributes().put(ATTR_TCP_CHANNEL, tcpChannel);
            if (log.isInfoEnabled()) {
                log.info("WebSocket 桥接已建立 [{}]: wsId={}, target={}:{}",
                        bridgeLabel, session.getId(), loopback.getHostAddress(), targetPort);
            }
        } catch (InterruptedException ex) {
            Thread.currentThread().interrupt();
            closeWebSocketQuietly(session, CloseStatus.SERVER_ERROR);
        } catch (RuntimeException ex) {
            log.warn("WebSocket 桥接连接本地端口失败 [{}]: port={}, err={}",
                    bridgeLabel, targetPort, ex.getMessage());
            closeWebSocketQuietly(session, CloseStatus.SERVER_ERROR);
        }
    }

    @Override
    protected void handleBinaryMessage(WebSocketSession session, BinaryMessage message) {
        ByteBuffer payload = message.getPayload();
        byte[] bytes = new byte[payload.remaining()];
        payload.get(bytes);
        forwardToTcp(session, bytes);
    }

    @Override
    protected void handleTextMessage(WebSocketSession session, TextMessage message) {
        byte[] bytes = message.getPayload().getBytes(StandardCharsets.UTF_8);
        forwardToTcp(session, bytes);
    }

    @Override
    public void handleTransportError(WebSocketSession session, Throwable exception) {
        if (log.isDebugEnabled()) {
            log.debug("WebSocket 传输异常 [{}]: wsId={}, err={}",
                    bridgeLabel, session.getId(), exception.getMessage());
        }
        closeTcpChannel(session);
        closeWebSocketQuietly(session, CloseStatus.SERVER_ERROR);
    }

    @Override
    public void afterConnectionClosed(WebSocketSession session, CloseStatus status) {
        closeTcpChannel(session);
        if (log.isInfoEnabled()) {
            log.info("WebSocket 桥接已关闭 [{}]: wsId={}, status={}", bridgeLabel, session.getId(), status);
        }
    }

    private void forwardToTcp(WebSocketSession session, byte[] bytes) {
        if (bytes.length == 0 || bytes.length > maxFrameBytes) {
            closeWebSocketQuietly(session, CloseStatus.TOO_BIG_TO_PROCESS);
            return;
        }
        Object attr = session.getAttributes().get(ATTR_TCP_CHANNEL);
        if (attr instanceof Channel tcpChannel && tcpChannel.isActive()) {
            tcpChannel.writeAndFlush(Unpooled.wrappedBuffer(bytes));
        } else {
            closeWebSocketQuietly(session, CloseStatus.GOING_AWAY);
        }
    }

    private void closeTcpChannel(WebSocketSession session) {
        Object attr = session.getAttributes().remove(ATTR_TCP_CHANNEL);
        if (attr instanceof Channel tcpChannel && tcpChannel.isOpen()) {
            tcpChannel.close();
        }
    }

    private static void closeWebSocketQuietly(WebSocketSession session, CloseStatus status) {
        if (session == null || !session.isOpen()) {
            return;
        }
        synchronized (session) {
            if (!session.isOpen()) {
                return;
            }
            try {
                session.close(status);
            } catch (IOException ex) {
                if (log.isDebugEnabled()) {
                    log.debug("关闭 WebSocket 会话时忽略异常: {}", ex.getMessage());
                }
            }
        }
    }

    /**
     * 将本地 TCP 拆帧后的负载转发至 WebSocket 会话的入站处理器.
     */
    private static final class TcpToWsInboundHandler extends SimpleChannelInboundHandler<ByteBuf> {

        private final WebSocketSession wsSession;
        private final boolean sendAsText;
        private final String bridgeLabel;

        private TcpToWsInboundHandler(WebSocketSession wsSession, boolean sendAsText, String bridgeLabel) {
            this.wsSession = wsSession;
            this.sendAsText = sendAsText;
            this.bridgeLabel = bridgeLabel;
        }

        @Override
        protected void channelRead0(ChannelHandlerContext ctx, ByteBuf msg) {
            if (!wsSession.isOpen()) {
                ctx.close();
                return;
            }
            byte[] bytes = new byte[msg.readableBytes()];
            msg.readBytes(bytes);
            synchronized (wsSession) {
                if (!wsSession.isOpen()) {
                    ctx.close();
                    return;
                }
                try {
                    if (sendAsText) {
                        wsSession.sendMessage(new TextMessage(new String(bytes, StandardCharsets.UTF_8)));
                    } else {
                        wsSession.sendMessage(new BinaryMessage(bytes));
                    }
                } catch (IOException ex) {
                    if (log.isDebugEnabled()) {
                        log.debug("转发帧至 WebSocket 失败 [{}]: {}", bridgeLabel, ex.getMessage());
                    }
                    ctx.close();
                }
            }
        }

        @Override
        public void channelInactive(ChannelHandlerContext ctx) {
            closeWebSocketQuietly(wsSession, CloseStatus.NORMAL);
        }

        @Override
        public void exceptionCaught(ChannelHandlerContext ctx, Throwable cause) {
            if (log.isDebugEnabled()) {
                log.debug("本地桥接 TCP 通道异常 [{}]: {}", bridgeLabel, cause.getMessage());
            }
            ctx.close();
            closeWebSocketQuietly(wsSession, CloseStatus.SERVER_ERROR);
        }
    }
}
