package com.rc.server.common.util;

import java.util.ArrayList;
import java.util.List;
import java.util.regex.Pattern;

/**
 * 设备识别码与候选地址工具类.
 *
 * @author rc-team
 * @since 2026/11/27
 */
public final class DeviceIdUtil {

    private static final Pattern NON_DIGIT_PATTERN = Pattern.compile("[^0-9]");
    private static final int SUFFIX_LEN = 4;

    private DeviceIdUtil() {
    }

    /**
     * 规范化设备识别码（仅保留数字）.
     *
     * @param rawId 原始识别码
     * @return 纯数字识别码
     */
    public static String normalize(String rawId) {
        if (rawId == null || rawId.isEmpty()) {
            return "";
        }
        return NON_DIGIT_PATTERN.matcher(rawId).replaceAll("");
    }

    /**
     * 生成默认设备名.
     *
     * @param normalizedId 纯数字识别码
     * @param rawName      上报的设备名称
     * @return 非空设备名称
     */
    public static String resolveDeviceName(String normalizedId, String rawName) {
        if (rawName != null && !rawName.trim().isEmpty()) {
            return rawName.trim();
        }
        if (normalizedId == null || normalizedId.length() <= SUFFIX_LEN) {
            return "设备-" + (normalizedId == null ? "" : normalizedId);
        }
        return "设备-" + normalizedId.substring(normalizedId.length() - SUFFIX_LEN);
    }

    /**
     * 合并候选地址并去重.
     *
     * @param baseCandidates 基础候选地址列表
     * @param extraAddr      服务端探测到的公网地址
     * @return 合并后的地址列表
     */
    public static List<String> mergeCandidates(List<String> baseCandidates, String extraAddr) {
        List<String> merged = new ArrayList<>(8);
        if (baseCandidates != null) {
            for (String item : baseCandidates) {
                if (item != null && !item.isEmpty() && !merged.contains(item)) {
                    merged.add(item);
                }
            }
        }
        if (extraAddr != null && !extraAddr.isEmpty() && !merged.contains(extraAddr)) {
            merged.add(extraAddr);
        }
        return merged;
    }
}
