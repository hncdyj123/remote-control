package com.rc.server.controller;

import org.springframework.stereotype.Controller;
import org.springframework.web.bind.annotation.GetMapping;

/**
 * 轻量管理后台与网页版客户端页面路由控制器.
 *
 * @author rc-team
 * @since 2026/11/30
 */
@Controller
public class AdminPageController {

    /**
     * 将 /admin 转发至内置管理后台单页.
     *
     * @return 静态页面转发路径
     */
    @GetMapping({"/admin", "/admin/"})
    public String adminPage() {
        return "forward:/admin.html";
    }

    /**
     * 将根路径 / 与 /web 转发至内置网页版远程控制客户端（PWA）.
     *
     * @return 静态页面转发路径
     */
    @GetMapping({"/", "/web", "/web/"})
    public String webClientPage() {
        return "forward:/web/index.html";
    }
}
