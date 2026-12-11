import 'package:flutter/material.dart';

/// Shared color tokens aligned with the Windows desktop client (`client-rust/src/ui.rs`).
class RcColors {
  RcColors._();

  // Desktop Light Theme rose-pink accent palette
  static const Color accent = Color(0xFFE03B56); // rgb(224, 59, 86)
  static const Color accentHover = Color(0xFFCA2E48); // rgb(202, 46, 72)
  static const Color accentDisabled = Color(0xFFF3C6CF); // rgb(243, 198, 207)
  static const Color accentTint = Color(0xFFFDEEF1); // rgb(253, 238, 241)

  // Dark-mode rose-pink companion tokens (high contrast on dark canvas)
  static const Color accentDark = Color(0xFFF05A74);
  static const Color accentDarkHover = Color(0xFFE03B56);
  static const Color accentDarkTint = Color(0xFF47232B);
  static const Color accentLight = Color(0xFFF78DA0);

  // Desktop Light neutrals
  static const Color lightSidebarBg = Color(0xFFF5F6F8);
  static const Color lightCanvasBg = Color(0xFFFFFFFF);
  static const Color lightSurfaceSubtle = Color(0xFFF2F3F5);
  static const Color lightBorder = Color(0xFFEBEDF0);
  static const Color lightInputBorder = Color(0xFFDCDFE6);
  static const Color lightTextPrimary = Color(0xFF1F2329);
  static const Color lightTextSecondary = Color(0xFF646A73);
  static const Color lightTextMuted = Color(0xFF9AA0AA);

  // Desktop Dark neutrals
  static const Color darkCanvasBg = Color(0xFF1E1F22);
  static const Color darkSurfaceBg = Color(0xFF2B2D30);
  static const Color darkSurfaceHigh = Color(0xFF393B40);
  static const Color darkBorder = Color(0xFF393B40);
  static const Color darkInputBorder = Color(0xFF4E5157);
  static const Color darkTextPrimary = Color(0xFFDFE1E5);
  static const Color darkTextSecondary = Color(0xFF9DA0A8);

  // Semantic status colors (matching desktop ThemePalette)
  static const Color ok = Color(0xFF22A861);
  static const Color okBg = Color(0xFFE2F6EA);
  static const Color warn = Color(0xFFD97706);
  static const Color warnBg = Color(0xFFFEF3C7);
  static const Color danger = Color(0xFFDC2626);
  static const Color dangerBg = Color(0xFFFEEBEC);
  static const Color dangerDark = Color(0xFFF75464);
  static const Color dangerDarkBg = Color(0xFF402528);
}

class RcAppTheme {
  RcAppTheme._();

  static ThemeData light() {
    final base = ColorScheme.fromSeed(
      seedColor: RcColors.accent,
      brightness: Brightness.light,
    );
    final scheme = base.copyWith(
      primary: RcColors.accent,
      onPrimary: Colors.white,
      primaryContainer: RcColors.accentTint,
      onPrimaryContainer: RcColors.accentHover,
      secondary: RcColors.accentHover,
      onSecondary: Colors.white,
      secondaryContainer: RcColors.accentTint,
      onSecondaryContainer: RcColors.accent,
      surface: RcColors.lightCanvasBg,
      surfaceContainerLowest: RcColors.lightCanvasBg,
      surfaceContainerLow: RcColors.lightSidebarBg,
      surfaceContainer: RcColors.lightSurfaceSubtle,
      surfaceContainerHigh: const Color(0xFFEBECEF),
      onSurface: RcColors.lightTextPrimary,
      onSurfaceVariant: RcColors.lightTextSecondary,
      outline: RcColors.lightInputBorder,
      outlineVariant: RcColors.lightBorder,
      error: RcColors.danger,
      onError: Colors.white,
      errorContainer: RcColors.dangerBg,
      onErrorContainer: RcColors.danger,
    );

    return ThemeData(
      useMaterial3: true,
      colorScheme: scheme,
      scaffoldBackgroundColor: RcColors.lightCanvasBg,
      appBarTheme: const AppBarTheme(
        backgroundColor: RcColors.lightCanvasBg,
        foregroundColor: RcColors.lightTextPrimary,
        surfaceTintColor: Colors.transparent,
        elevation: 0,
        scrolledUnderElevation: 0.5,
      ),
      cardTheme: CardThemeData(
        color: RcColors.lightSidebarBg,
        surfaceTintColor: Colors.transparent,
        elevation: 0,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(14),
          side: const BorderSide(color: RcColors.lightBorder),
        ),
      ),
      navigationBarTheme: NavigationBarThemeData(
        backgroundColor: RcColors.lightSidebarBg,
        surfaceTintColor: Colors.transparent,
        indicatorColor: RcColors.accentTint,
        iconTheme: WidgetStateProperty.resolveWith((states) {
          if (states.contains(WidgetState.selected)) {
            return const IconThemeData(color: RcColors.accent);
          }
          return const IconThemeData(color: RcColors.lightTextSecondary);
        }),
        labelTextStyle: WidgetStateProperty.resolveWith((states) {
          if (states.contains(WidgetState.selected)) {
            return const TextStyle(
              color: RcColors.accent,
              fontSize: 12,
              fontWeight: FontWeight.w600,
            );
          }
          return const TextStyle(
            color: RcColors.lightTextSecondary,
            fontSize: 12,
          );
        }),
      ),
      filledButtonTheme: FilledButtonThemeData(
        style: FilledButton.styleFrom(
          backgroundColor: RcColors.accent,
          foregroundColor: Colors.white,
          disabledBackgroundColor: RcColors.accentDisabled,
          disabledForegroundColor: Colors.white,
          shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(12),
          ),
        ),
      ),
      outlinedButtonTheme: OutlinedButtonThemeData(
        style: OutlinedButton.styleFrom(
          foregroundColor: RcColors.accent,
          side: const BorderSide(color: RcColors.accentDisabled),
          shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(12),
          ),
        ),
      ),
      textButtonTheme: TextButtonThemeData(
        style: TextButton.styleFrom(
          foregroundColor: RcColors.accent,
        ),
      ),
      inputDecorationTheme: InputDecorationTheme(
        filled: true,
        fillColor: RcColors.lightCanvasBg,
        border: OutlineInputBorder(
          borderRadius: BorderRadius.circular(10),
          borderSide: const BorderSide(color: RcColors.lightInputBorder),
        ),
        enabledBorder: OutlineInputBorder(
          borderRadius: BorderRadius.circular(10),
          borderSide: const BorderSide(color: RcColors.lightInputBorder),
        ),
        focusedBorder: OutlineInputBorder(
          borderRadius: BorderRadius.circular(10),
          borderSide: const BorderSide(color: RcColors.accent, width: 1.6),
        ),
      ),
      switchTheme: SwitchThemeData(
        thumbColor: WidgetStateProperty.resolveWith((states) {
          if (states.contains(WidgetState.selected)) {
            return Colors.white;
          }
          return RcColors.lightTextMuted;
        }),
        trackColor: WidgetStateProperty.resolveWith((states) {
          if (states.contains(WidgetState.selected)) {
            return RcColors.accent;
          }
          return RcColors.lightBorder;
        }),
      ),
      segmentedButtonTheme: SegmentedButtonThemeData(
        style: ButtonStyle(
          backgroundColor: WidgetStateProperty.resolveWith((states) {
            if (states.contains(WidgetState.selected)) {
              return RcColors.accentTint;
            }
            return RcColors.lightCanvasBg;
          }),
          foregroundColor: WidgetStateProperty.resolveWith((states) {
            if (states.contains(WidgetState.selected)) {
              return RcColors.accent;
            }
            return RcColors.lightTextPrimary;
          }),
          side: const WidgetStatePropertyAll(
            BorderSide(color: RcColors.lightInputBorder),
          ),
        ),
      ),
      chipTheme: const ChipThemeData(
        selectedColor: RcColors.accentTint,
        backgroundColor: RcColors.lightSurfaceSubtle,
        side: BorderSide(color: RcColors.lightBorder),
        labelStyle: TextStyle(color: RcColors.lightTextPrimary),
        secondaryLabelStyle: TextStyle(
          color: RcColors.accent,
          fontWeight: FontWeight.w600,
        ),
        checkmarkColor: RcColors.accent,
      ),
      progressIndicatorTheme: const ProgressIndicatorThemeData(
        color: RcColors.accent,
      ),
      dividerTheme: const DividerThemeData(
        color: RcColors.lightBorder,
        thickness: 1,
      ),
    );
  }

  static ThemeData dark() {
    final base = ColorScheme.fromSeed(
      seedColor: RcColors.accent,
      brightness: Brightness.dark,
    );
    final scheme = base.copyWith(
      primary: RcColors.accentDark,
      onPrimary: Colors.white,
      primaryContainer: RcColors.accentDarkTint,
      onPrimaryContainer: RcColors.accentLight,
      secondary: RcColors.accentLight,
      onSecondary: RcColors.darkCanvasBg,
      secondaryContainer: RcColors.accentDarkTint,
      onSecondaryContainer: RcColors.accentLight,
      surface: RcColors.darkCanvasBg,
      surfaceContainerLowest: RcColors.darkCanvasBg,
      surfaceContainerLow: RcColors.darkSurfaceBg,
      surfaceContainer: RcColors.darkSurfaceBg,
      surfaceContainerHigh: RcColors.darkSurfaceHigh,
      onSurface: RcColors.darkTextPrimary,
      onSurfaceVariant: RcColors.darkTextSecondary,
      outline: RcColors.darkInputBorder,
      outlineVariant: RcColors.darkBorder,
      error: RcColors.dangerDark,
      onError: Colors.white,
      errorContainer: RcColors.dangerDarkBg,
      onErrorContainer: RcColors.dangerDark,
    );

    return ThemeData(
      useMaterial3: true,
      colorScheme: scheme,
      scaffoldBackgroundColor: RcColors.darkCanvasBg,
      appBarTheme: const AppBarTheme(
        backgroundColor: RcColors.darkCanvasBg,
        foregroundColor: RcColors.darkTextPrimary,
        surfaceTintColor: Colors.transparent,
        elevation: 0,
        scrolledUnderElevation: 0.5,
      ),
      cardTheme: CardThemeData(
        color: RcColors.darkSurfaceBg,
        surfaceTintColor: Colors.transparent,
        elevation: 0,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(14),
          side: const BorderSide(color: RcColors.darkBorder),
        ),
      ),
      navigationBarTheme: NavigationBarThemeData(
        backgroundColor: RcColors.darkSurfaceBg,
        surfaceTintColor: Colors.transparent,
        indicatorColor: RcColors.accentDarkTint,
        iconTheme: WidgetStateProperty.resolveWith((states) {
          if (states.contains(WidgetState.selected)) {
            return const IconThemeData(color: RcColors.accentLight);
          }
          return const IconThemeData(color: RcColors.darkTextSecondary);
        }),
        labelTextStyle: WidgetStateProperty.resolveWith((states) {
          if (states.contains(WidgetState.selected)) {
            return const TextStyle(
              color: RcColors.accentLight,
              fontSize: 12,
              fontWeight: FontWeight.w600,
            );
          }
          return const TextStyle(
            color: RcColors.darkTextSecondary,
            fontSize: 12,
          );
        }),
      ),
      filledButtonTheme: FilledButtonThemeData(
        style: FilledButton.styleFrom(
          backgroundColor: RcColors.accentDark,
          foregroundColor: Colors.white,
          shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(12),
          ),
        ),
      ),
      outlinedButtonTheme: OutlinedButtonThemeData(
        style: OutlinedButton.styleFrom(
          foregroundColor: RcColors.accentLight,
          side: const BorderSide(color: RcColors.accentDarkTint),
          shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(12),
          ),
        ),
      ),
      textButtonTheme: TextButtonThemeData(
        style: TextButton.styleFrom(
          foregroundColor: RcColors.accentLight,
        ),
      ),
      inputDecorationTheme: InputDecorationTheme(
        filled: true,
        fillColor: RcColors.darkCanvasBg,
        border: OutlineInputBorder(
          borderRadius: BorderRadius.circular(10),
          borderSide: const BorderSide(color: RcColors.darkInputBorder),
        ),
        enabledBorder: OutlineInputBorder(
          borderRadius: BorderRadius.circular(10),
          borderSide: const BorderSide(color: RcColors.darkInputBorder),
        ),
        focusedBorder: OutlineInputBorder(
          borderRadius: BorderRadius.circular(10),
          borderSide: const BorderSide(color: RcColors.accentDark, width: 1.6),
        ),
      ),
      switchTheme: SwitchThemeData(
        thumbColor: WidgetStateProperty.resolveWith((states) {
          if (states.contains(WidgetState.selected)) {
            return Colors.white;
          }
          return RcColors.darkTextSecondary;
        }),
        trackColor: WidgetStateProperty.resolveWith((states) {
          if (states.contains(WidgetState.selected)) {
            return RcColors.accentDark;
          }
          return RcColors.darkSurfaceHigh;
        }),
      ),
      segmentedButtonTheme: SegmentedButtonThemeData(
        style: ButtonStyle(
          backgroundColor: WidgetStateProperty.resolveWith((states) {
            if (states.contains(WidgetState.selected)) {
              return RcColors.accentDarkTint;
            }
            return RcColors.darkSurfaceBg;
          }),
          foregroundColor: WidgetStateProperty.resolveWith((states) {
            if (states.contains(WidgetState.selected)) {
              return RcColors.accentLight;
            }
            return RcColors.darkTextPrimary;
          }),
          side: const WidgetStatePropertyAll(
            BorderSide(color: RcColors.darkInputBorder),
          ),
        ),
      ),
      chipTheme: const ChipThemeData(
        selectedColor: RcColors.accentDarkTint,
        backgroundColor: RcColors.darkSurfaceHigh,
        side: BorderSide(color: RcColors.darkBorder),
        labelStyle: TextStyle(color: RcColors.darkTextPrimary),
        secondaryLabelStyle: TextStyle(
          color: RcColors.accentLight,
          fontWeight: FontWeight.w600,
        ),
        checkmarkColor: RcColors.accentLight,
      ),
      progressIndicatorTheme: const ProgressIndicatorThemeData(
        color: RcColors.accentDark,
      ),
      dividerTheme: const DividerThemeData(
        color: RcColors.darkBorder,
        thickness: 1,
      ),
    );
  }
}
