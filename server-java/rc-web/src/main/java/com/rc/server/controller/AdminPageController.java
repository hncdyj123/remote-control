package com.rc.server.controller;

import org.springframework.stereotype.Controller;
import org.springframework.web.bind.annotation.GetMapping;

/**
 * 轻量管理后台页面路由控制器.
 *
 * @author rc-team
 * @since 2026/11/30
 */
@Controller
public class AdminPageController {

    /**
     * 将根路径与 /admin 转发至内置管理后台单页.
     *
     * @return 静态页面转发路径
     */
    @GetMapping({"/", "/admin"})
    public String adminPage() {
        return "forward:/admin.html";
    }
}
