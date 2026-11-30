package com.rc.server.handler;

import com.fasterxml.jackson.databind.ObjectMapper;
import com.rc.server.common.constant.SignalConstant;
import com.rc.server.common.exception.ServiceException;
import com.rc.server.config.ServerProperties;
import com.rc.server.service.AuthStoreService;
import com.rc.server.service.DeviceRegistryService;
import com.rc.server.service.RelaySessionService;
import io.netty.bootstrap.Bootstrap;
import io.netty.bootstrap.ServerBootstrap;
import io.netty.channel.Channel;
import io.netty.channel.ChannelInitializer;
import io.netty.channel.ChannelOption;
import io.netty.channel.EventLoopGroup;
import io.netty.channel.nio.NioEventLoopGroup;
import io.netty.channel.socket.SocketChannel;
import io.netty.channel.socket.nio.NioDatagramChannel;
import io.netty.channel.socket.nio.NioServerSocketChannel;
import io.netty.handler.codec.LengthFieldBasedFrameDecoder;
import io.netty.handler.codec.LengthFieldPrepender;
import io.netty.handler.timeout.IdleStateHandler;
import io.netty.util.concurrent.DefaultThreadFactory;
import jakarta.annotation.Resource;
import java.net.InetSocketAddress;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ScheduledExecutorService;
import java.util.concurrent.ScheduledThreadPoolExecutor;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicLong;
import lombok.extern.slf4j.Slf4j;
import org.springframework.boot.autoconfigure.condition.ConditionalOnProperty;
import org.springframework.context.SmartLifecycle;
import org.springframework.stereotype.Component;

/**
 * Netty 信令、UDP 探测与 TCP 中继网关生命周期启动器.
 *
 * @author rc-team
 * @since 2026/11/27
 */
@Slf4j
@Component
@ConditionalOnProperty(prefix = "rc.server", name = "enabled", havingValue = "true", matchIfMissing = true)
public class NettyGatewayBootstrap implements SmartLifecycle {

    /**
     * 管道内空闲检测处理器名称.
     */
    public static final String IDLE_HANDLER_NAME = "idleHandler";

    private static final int BOSS_THREADS = 1;
    private static final int DEFAULT_WORKERS = 4;
    private static final int CLEANER_THREADS = 1;
    private static final long CLEAN_INTERVAL_SEC = 30L;
    private static final int INITIAL_SLOT_CAPACITY = 64;

    @Resource
    private ObjectMapper objectMapper;

    @Resource
    private ServerProperties serverProperties;

    @Resource
    private AuthStoreService authStoreService;

    @Resource
    private DeviceRegistryService deviceRegistryService;

    @Resource
    private RelaySessionService relaySessionService;

    private final AtomicLong connCounter = new AtomicLong(1L);
    private final Map<String, RelayChannelHandler.PendingRelaySlot> pendingSlots =
            new ConcurrentHashMap<>(INITIAL_SLOT_CAPACITY);

    private EventLoopGroup bossGroup;
    private EventLoopGroup workerGroup;
    private ScheduledExecutorService cleanerExecutor;
    private Channel signalTcpChannel;
    private Channel signalUdpChannel;
    private Channel relayTcpChannel;
    private volatile boolean running;

    @Override
    public void start() {
        if (running) {
            return;
        }
        int workers = serverProperties.getWorkerThreads() == null || serverProperties.getWorkerThreads() <= 0
                ? DEFAULT_WORKERS
                : serverProperties.getWorkerThreads();

        bossGroup = new NioEventLoopGroup(BOSS_THREADS, new DefaultThreadFactory("rc-boss"));
        workerGroup = new NioEventLoopGroup(workers, new DefaultThreadFactory("rc-worker"));
        cleanerExecutor = new ScheduledThreadPoolExecutor(
                CLEANER_THREADS, new DefaultThreadFactory("rc-cleaner"));

        try {
            InetSocketAddress signalBind = buildSocketAddress(serverProperties.getSignalPort());
            InetSocketAddress relayBind = buildSocketAddress(serverProperties.getRelayPort());

            ServerBootstrap signalBootstrap = new ServerBootstrap()
                    .group(bossGroup, workerGroup)
                    .channel(NioServerSocketChannel.class)
                    .childOption(ChannelOption.TCP_NODELAY, Boolean.TRUE)
                    .childOption(ChannelOption.SO_KEEPALIVE, Boolean.TRUE)
                    .childHandler(new ChannelInitializer<SocketChannel>() {
                        @Override
                        protected void initChannel(SocketChannel ch) {
                            ch.pipeline()
                                    .addLast(IDLE_HANDLER_NAME,
                                            new IdleStateHandler(SignalConstant.HANDSHAKE_TIMEOUT_SEC, 0, 0))
                                    .addLast(new LengthFieldBasedFrameDecoder(
                                            SignalConstant.MAX_SIGNAL_FRAME_BYTES,
                                            0,
                                            SignalConstant.LENGTH_FIELD_BYTES,
                                            0,
                                            SignalConstant.LENGTH_FIELD_BYTES))
                                    .addLast(new LengthFieldPrepender(SignalConstant.LENGTH_FIELD_BYTES))
                                    .addLast(new SignalChannelHandler(
                                            objectMapper,
                                            serverProperties,
                                            authStoreService,
                                            deviceRegistryService,
                                            relaySessionService,
                                            connCounter.getAndIncrement()));
                        }
                    });
            signalTcpChannel = signalBootstrap.bind(signalBind).sync().channel();

            UdpProbeHandler udpProbeHandler = new UdpProbeHandler(
                    objectMapper, authStoreService, deviceRegistryService);
            Bootstrap udpBootstrap = new Bootstrap()
                    .group(workerGroup)
                    .channel(NioDatagramChannel.class)
                    .handler(udpProbeHandler);
            signalUdpChannel = udpBootstrap.bind(signalBind).sync().channel();

            ServerBootstrap relayBootstrap = new ServerBootstrap()
                    .group(bossGroup, workerGroup)
                    .channel(NioServerSocketChannel.class)
                    .childOption(ChannelOption.TCP_NODELAY, Boolean.TRUE)
                    .childOption(ChannelOption.SO_KEEPALIVE, Boolean.TRUE)
                    .childHandler(new ChannelInitializer<SocketChannel>() {
                        @Override
                        protected void initChannel(SocketChannel ch) {
                            ch.pipeline()
                                    .addLast(IDLE_HANDLER_NAME,
                                            new IdleStateHandler(SignalConstant.HANDSHAKE_TIMEOUT_SEC, 0, 0))
                                    .addLast(new LengthFieldBasedFrameDecoder(
                                            SignalConstant.MAX_RELAY_FRAME_BYTES,
                                            0,
                                            SignalConstant.LENGTH_FIELD_BYTES,
                                            0,
                                            SignalConstant.LENGTH_FIELD_BYTES))
                                    .addLast(new LengthFieldPrepender(SignalConstant.LENGTH_FIELD_BYTES))
                                    .addLast(new RelayChannelHandler(
                                            objectMapper,
                                            authStoreService,
                                            relaySessionService,
                                            pendingSlots));
                        }
                    });
            relayTcpChannel = relayBootstrap.bind(relayBind).sync().channel();

            cleanerExecutor.scheduleAtFixedRate(
                    this::runPeriodicCleanup,
                    CLEAN_INTERVAL_SEC,
                    CLEAN_INTERVAL_SEC,
                    TimeUnit.SECONDS);

            running = true;
            if (log.isInfoEnabled()) {
                log.info("RemoteControl Java Server 启动成功（已开启全端口鉴权） | Signal TCP/UDP={} | Relay TCP={}",
                        serverProperties.getSignalPort(), serverProperties.getRelayPort());
            }
        } catch (InterruptedException ex) {
            Thread.currentThread().interrupt();
            stop();
            throw new ServiceException("Netty 网关启动被中断", ex);
        }
    }

    private InetSocketAddress buildSocketAddress(int port) {
        String host = serverProperties.getBindHost();
        if (host == null || host.trim().isEmpty()) {
            return new InetSocketAddress(port);
        }
        return new InetSocketAddress(host.trim(), port);
    }

    private void runPeriodicCleanup() {
        try {
            deviceRegistryService.cleanExpiredEntries();
            relaySessionService.cleanExpiredTokens();
            authStoreService.cleanupGuards();
            long now = System.currentTimeMillis();
            synchronized (pendingSlots) {
                pendingSlots.entrySet().removeIf(e -> e.getValue().closeIfExpired(now));
            }
        } catch (RuntimeException ex) {
            log.warn("定时清理任务执行异常: {}", ex.getMessage());
        }
    }

    @Override
    public void stop() {
        running = false;
        if (signalTcpChannel != null) {
            signalTcpChannel.close();
        }
        if (signalUdpChannel != null) {
            signalUdpChannel.close();
        }
        if (relayTcpChannel != null) {
            relayTcpChannel.close();
        }
        if (cleanerExecutor != null) {
            cleanerExecutor.shutdownNow();
        }
        if (workerGroup != null) {
            workerGroup.shutdownGracefully();
        }
        if (bossGroup != null) {
            bossGroup.shutdownGracefully();
        }
    }

    @Override
    public boolean isRunning() {
        return running;
    }
}
