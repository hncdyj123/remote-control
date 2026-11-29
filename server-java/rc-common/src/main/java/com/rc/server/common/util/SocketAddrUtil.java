package com.rc.server.common.util;

import java.net.Inet6Address;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.SocketAddress;

/**
 * 网络套接字地址格式化工具（确保与 Rust SocketAddr 字符串格式完全一致）.
 *
 * @author rc-team
 * @since 2026/11/27
 */
public final class SocketAddrUtil {

    private SocketAddrUtil() {
    }

    /**
     * 将 SocketAddress 格式化为无斜杠前缀的 ip:port 字符串.
     *
     * @param socketAddress 套接字地址
     * @return 标准 ip:port 或 [ipv6]:port 字符串
     */
    public static String format(SocketAddress socketAddress) {
        if (!(socketAddress instanceof InetSocketAddress inetSocketAddress)) {
            return socketAddress == null ? "" : socketAddress.toString();
        }
        InetAddress address = inetSocketAddress.getAddress();
        String host = address == null
                ? inetSocketAddress.getHostString()
                : address.getHostAddress();
        int port = inetSocketAddress.getPort();
        if (address instanceof Inet6Address) {
            return "[" + host + "]:" + port;
        }
        return host + ":" + port;
    }
}
