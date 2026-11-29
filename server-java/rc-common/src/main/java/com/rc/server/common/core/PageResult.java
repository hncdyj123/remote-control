package com.rc.server.common.core;

import java.util.Collections;
import java.util.List;
import lombok.AllArgsConstructor;
import lombok.Data;
import lombok.NoArgsConstructor;

/**
 * 统一分页响应结果.
 *
 * @param <T> 行数据类型
 * @author rc-team
 * @since 2026/11/27
 */
@Data
@NoArgsConstructor
@AllArgsConstructor
public class PageResult<T> {

    /**
     * 空总数常量.
     */
    private static final long ZERO_TOTAL = 0L;

    /**
     * 总记录数.
     */
    private Long total;

    /**
     * 当前页数据列表.
     */
    private List<T> rows;

    /**
     * 构建空分页结果.
     *
     * @param <T> 元素类型
     * @return 空分页对象
     */
    public static <T> PageResult<T> empty() {
        return new PageResult<>(ZERO_TOTAL, Collections.emptyList());
    }

    /**
     * 构建分页结果.
     *
     * @param total 总条数
     * @param rows  行列表
     * @param <T>   元素类型
     * @return 分页对象
     */
    public static <T> PageResult<T> of(long total, List<T> rows) {
        List<T> safeRows = rows == null ? Collections.emptyList() : rows;
        return new PageResult<>(total, safeRows);
    }
}
