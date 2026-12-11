import 'package:flutter/material.dart';

import 'controllers/rc_controller.dart';
import 'screens/home_screen.dart';
import 'screens/login_screen.dart';
import 'screens/remote_viewer_screen.dart';

void main() {
  WidgetsFlutterBinding.ensureInitialized();
  runApp(const RemoteControlMobileApp());
}

class RemoteControlMobileApp extends StatefulWidget {
  const RemoteControlMobileApp({super.key});

  @override
  State<RemoteControlMobileApp> createState() => _RemoteControlMobileAppState();
}

class _RemoteControlMobileAppState extends State<RemoteControlMobileApp> {
  final RcController _controller = RcController();
  final GlobalKey<ScaffoldMessengerState> _messengerKey =
      GlobalKey<ScaffoldMessengerState>();

  @override
  void initState() {
    super.initState();
    _controller.addListener(_onControllerChanged);
    _controller.initialize();
  }

  void _onControllerChanged() {
    final toast = _controller.consumePendingToast();
    if (toast != null && toast.isNotEmpty) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        _messengerKey.currentState
          ?..hideCurrentSnackBar()
          ..showSnackBar(
            SnackBar(
              content: Text(toast),
              behavior: SnackBarBehavior.floating,
              duration: const Duration(seconds: 2),
            ),
          );
      });
    }
  }

  @override
  void dispose() {
    _controller.removeListener(_onControllerChanged);
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return AnimatedBuilder(
      animation: _controller,
      builder: (context, _) {
        final st = _controller.state;
        Widget body;
        if (_controller.initError != null) {
          body = _InitErrorView(
            message: _controller.initError!,
            onRetry: _controller.initialize,
          );
        } else if (!_controller.initialized) {
          body = const Scaffold(
            body: Center(
              child: Column(
                mainAxisSize: MainAxisSize.min,
                children: [
                  CircularProgressIndicator(),
                  SizedBox(height: 14),
                  Text('正在启动 RemoteControl Rust 内核...'),
                ],
              ),
            ),
          );
        } else if (st.viewer != null) {
          body = RemoteViewerScreen(controller: _controller);
        } else if (!st.loggedIn) {
          body = LoginScreen(controller: _controller);
        } else {
          body = HomeScreen(controller: _controller);
        }

        return MaterialApp(
          title: 'RemoteControl',
          debugShowCheckedModeBanner: false,
          scaffoldMessengerKey: _messengerKey,
          themeMode: _controller.themeMode,
          theme: ThemeData(
            useMaterial3: true,
            colorScheme: ColorScheme.fromSeed(
              seedColor: const Color(0xFF0E78D5),
              brightness: Brightness.light,
            ),
          ),
          darkTheme: ThemeData(
            useMaterial3: true,
            colorScheme: ColorScheme.fromSeed(
              seedColor: const Color(0xFF38BDF8),
              brightness: Brightness.dark,
            ),
          ),
          home: body,
        );
      },
    );
  }
}

class _InitErrorView extends StatelessWidget {
  final String message;
  final VoidCallback onRetry;

  const _InitErrorView({
    required this.message,
    required this.onRetry,
  });

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      body: Center(
        child: Padding(
          padding: const EdgeInsets.all(24),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              const Icon(Icons.error_outline, size: 52, color: Colors.redAccent),
              const SizedBox(height: 12),
              const Text(
                '内核初始化失败',
                style: TextStyle(fontSize: 18, fontWeight: FontWeight.bold),
              ),
              const SizedBox(height: 8),
              Text(message, textAlign: TextAlign.center),
              const SizedBox(height: 18),
              FilledButton.icon(
                onPressed: onRetry,
                icon: const Icon(Icons.refresh),
                label: const Text('重试'),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
