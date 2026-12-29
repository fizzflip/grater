import 'package:material_ui/material_ui.dart';

/// Design tokens copied from the Stitch "grater — Material 3 Indigo" design system.
abstract final class GraterTokens {
  static const pageMargin = 16.0;
  static const section = 32.0;
  static const xs = 4.0;
  static const sm = 8.0;
  static const md = 12.0;
  static const lg = 16.0;
  static const xl = 24.0;

  static const radius = 8.0;
  static const radiusMd = 12.0;
  static const radiusLg = 16.0;
  static const radiusFull = 9999.0;

  static const stateChange = Duration(milliseconds: 250);
  static const motionCurve = Cubic(0.22, 1, 0.36, 1);

  static const cropPaper = Color(0xFFFFFFFF);
  static const fastWrong = Color(0xFFE65100);
  static Color fastWrongColor(bool dark) =>
      Color(dark ? 0xFFFF9E66 : 0xFFE65100);
  static const compactMaxWidth = 480.0;
  static const readingMaxWidth = 760.0;
  static const dashboardMaxWidth = 920.0;
  static const sprintMaxWidth = readingMaxWidth;
  static const wideBreakpoint = 900.0;

  static Color success(bool dark) => Color(dark ? 0xFF86D996 : 0xFF146C2E);
  static Color onSuccess(bool dark) => Color(dark ? 0xFF003915 : 0xFFFFFFFF);
  static Color successContainer(bool dark) =>
      Color(dark ? 0xFF145225 : 0xFFD3F2D9);
  static Color onSuccessContainer(bool dark) =>
      Color(dark ? 0xFFD3F2D9 : 0xFF0B3D1A);
  static Color warning(bool dark) => Color(dark ? 0xFFF5C056 : 0xFF7A4F01);
  static Color onWarning(bool dark) => Color(dark ? 0xFF3D2600 : 0xFFFFFFFF);
  static Color warningContainer(bool dark) =>
      Color(dark ? 0xFF5C3C00 : 0xFFFFE8B8);
  static Color onWarningContainer(bool dark) =>
      Color(dark ? 0xFFFFE8B8 : 0xFF3D2600);

  static const fontDisplay = 'Manrope';
  static const fontMono = 'Geist Mono';

  static TextStyle mono({
    double size = 14,
    FontWeight weight = FontWeight.w500,
  }) => TextStyle(
    fontFamily: fontMono,
    fontSize: size,
    fontWeight: weight,
    fontFeatures: const [FontFeature.tabularFigures()],
  );

  static const TextStyle captionMono = TextStyle(
    fontFamily: fontMono,
    fontSize: 12,
    fontWeight: FontWeight.w500,
    fontFeatures: [FontFeature.tabularFigures()],
  );
}

final ThemeData graterLightTheme = graterTheme(Brightness.light);
final ThemeData graterDarkTheme = graterTheme(Brightness.dark);

ThemeData graterTheme(Brightness brightness) {
  final dark = brightness == Brightness.dark;
  final scheme = ColorScheme(
    brightness: brightness,
    primary: Color(dark ? 0xFFBAC3FF : 0xFF24389C),
    onPrimary: Color(dark ? 0xFF08218A : 0xFFFFFFFF),
    primaryContainer: const Color(0xFF3F51B5),
    onPrimaryContainer: const Color(0xFFFFFFFF),
    secondary: Color(dark ? 0xFFBEC4F2 : 0xFF565C84),
    onSecondary: Color(dark ? 0xFF12183D : 0xFFFFFFFF),
    secondaryContainer: Color(dark ? 0xFF3E446B : 0xFFC9CFFD),
    onSecondaryContainer: Color(dark ? 0xFFDEE0FF : 0xFF12183D),
    tertiary: Color(dark ? 0xFFFFB784 : 0xFF6C3400),
    onTertiary: Color(dark ? 0xFF301400 : 0xFFFFFFFF),
    tertiaryContainer: const Color(0xFF8F4700),
    onTertiaryContainer: const Color(0xFFFFFFFF),
    error: Color(dark ? 0xFFFFB4AB : 0xFFBA1A1A),
    onError: Color(dark ? 0xFF410002 : 0xFFFFFFFF),
    errorContainer: Color(dark ? 0xFF93000A : 0xFFFFDAD6),
    onErrorContainer: Color(dark ? 0xFFFFDAD6 : 0xFF410002),
    surface: Color(dark ? 0xFF121319 : 0xFFFBF8FF),
    onSurface: Color(dark ? 0xFFE3E1EA : 0xFF1A1B22),
    surfaceDim: Color(dark ? 0xFF121319 : 0xFFDBD9E2),
    surfaceBright: Color(dark ? 0xFF383940 : 0xFFFBF8FF),
    surfaceContainerLowest: Color(dark ? 0xFF0D0E14 : 0xFFFFFFFF),
    surfaceContainerLow: Color(dark ? 0xFF1A1B22 : 0xFFF4F2FC),
    surfaceContainer: Color(dark ? 0xFF1F1F26 : 0xFFEFEDF6),
    surfaceContainerHigh: Color(dark ? 0xFF292930 : 0xFFE9E7F0),
    surfaceContainerHighest: Color(dark ? 0xFF34343B : 0xFFE3E1EA),
    onSurfaceVariant: Color(dark ? 0xFFC5C5D4 : 0xFF454652),
    outline: Color(dark ? 0xFF8F909E : 0xFF757684),
    outlineVariant: Color(dark ? 0xFF454652 : 0xFFC5C5D4),
    inverseSurface: Color(dark ? 0xFFE3E1EA : 0xFF1A1B22),
    onInverseSurface: Color(dark ? 0xFF1A1B22 : 0xFFE3E1EA),
    inversePrimary: Color(dark ? 0xFF24389C : 0xFFBAC3FF),
    scrim: const Color(0xFF000000),
    shadow: const Color(0xFF000000),
  );

  return ThemeData(
    colorScheme: scheme,
    scaffoldBackgroundColor: scheme.surface,
    useMaterial3: true,
    fontFamily: GraterTokens.fontDisplay,
    visualDensity: VisualDensity.standard,
    splashFactory: InkSparkle.splashFactory,
    appBarTheme: AppBarTheme(
      backgroundColor: scheme.surface,
      foregroundColor: scheme.onSurface,
      surfaceTintColor: Colors.transparent,
      centerTitle: false,
      shape: Border(bottom: BorderSide(color: scheme.outlineVariant)),
      titleTextStyle: TextStyle(
        fontFamily: GraterTokens.fontDisplay,
        fontSize: 20,
        fontWeight: FontWeight.w600,
        color: scheme.onSurface,
      ),
    ),
    navigationBarTheme: NavigationBarThemeData(
      backgroundColor: scheme.surfaceContainerLow,
      indicatorColor: scheme.secondaryContainer,
      labelTextStyle: WidgetStateProperty.resolveWith(
        (states) => TextStyle(
          fontFamily: GraterTokens.fontDisplay,
          fontSize: 12,
          fontWeight: states.contains(WidgetState.selected)
              ? FontWeight.w600
              : FontWeight.w500,
          color: states.contains(WidgetState.selected)
              ? scheme.onSecondaryContainer
              : scheme.onSurfaceVariant,
        ),
      ),
    ),
    navigationRailTheme: NavigationRailThemeData(
      backgroundColor: scheme.surfaceContainerLow,
      indicatorColor: scheme.secondaryContainer,
      selectedIconTheme: IconThemeData(color: scheme.onSecondaryContainer),
      unselectedIconTheme: IconThemeData(color: scheme.onSurfaceVariant),
      selectedLabelTextStyle: TextStyle(
        fontFamily: GraterTokens.fontDisplay,
        fontSize: 12,
        fontWeight: FontWeight.w600,
        color: scheme.onSecondaryContainer,
      ),
      unselectedLabelTextStyle: TextStyle(
        fontFamily: GraterTokens.fontDisplay,
        fontSize: 12,
        color: scheme.onSurfaceVariant,
      ),
    ),
    cardTheme: CardThemeData(
      color: scheme.surfaceContainerLow,
      surfaceTintColor: Colors.transparent,
      elevation: 0,
      margin: EdgeInsets.zero,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(GraterTokens.radiusLg),
        side: BorderSide(color: scheme.outlineVariant),
      ),
    ),
    filledButtonTheme: FilledButtonThemeData(
      style: FilledButton.styleFrom(
        backgroundColor: scheme.primary,
        foregroundColor: scheme.onPrimary,
        textStyle: const TextStyle(fontSize: 14, fontWeight: FontWeight.w600),
        padding: const EdgeInsets.symmetric(
          horizontal: GraterTokens.xl,
          vertical: GraterTokens.md,
        ),
        shape: const StadiumBorder(),
      ),
    ),
    outlinedButtonTheme: OutlinedButtonThemeData(
      style: OutlinedButton.styleFrom(
        foregroundColor: scheme.primary,
        side: BorderSide(color: scheme.outline),
        textStyle: const TextStyle(fontSize: 14, fontWeight: FontWeight.w600),
        padding: const EdgeInsets.symmetric(
          horizontal: GraterTokens.lg,
          vertical: GraterTokens.md,
        ),
        shape: const StadiumBorder(),
      ),
    ),
    chipTheme: ChipThemeData(
      backgroundColor: scheme.surfaceContainer,
      selectedColor: scheme.secondaryContainer,
      labelStyle: TextStyle(
        fontFamily: GraterTokens.fontDisplay,
        fontSize: 12,
        fontWeight: FontWeight.w600,
        color: scheme.onSurface,
      ),
      side: BorderSide(color: scheme.outlineVariant),
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(9999)),
      padding: const EdgeInsets.symmetric(horizontal: GraterTokens.md),
    ),
    inputDecorationTheme: InputDecorationTheme(
      filled: true,
      fillColor: scheme.surfaceContainerLow,
      contentPadding: const EdgeInsets.symmetric(
        horizontal: GraterTokens.lg,
        vertical: GraterTokens.md,
      ),
      border: OutlineInputBorder(
        borderRadius: BorderRadius.circular(GraterTokens.radiusMd),
        borderSide: BorderSide(color: scheme.outlineVariant),
      ),
      enabledBorder: OutlineInputBorder(
        borderRadius: BorderRadius.circular(GraterTokens.radiusMd),
        borderSide: BorderSide(color: scheme.outlineVariant),
      ),
      focusedBorder: OutlineInputBorder(
        borderRadius: BorderRadius.circular(GraterTokens.radiusMd),
        borderSide: BorderSide(color: scheme.primary, width: 2),
      ),
    ),
    textTheme: TextTheme(
      displayLarge: TextStyle(
        fontSize: 36,
        height: 40 / 36,
        fontWeight: FontWeight.w700,
        letterSpacing: -0.5,
        fontFeatures: const [FontFeature.tabularFigures()],
      ),
      displayMedium: TextStyle(
        fontSize: 30,
        height: 36 / 30,
        fontWeight: FontWeight.w700,
        letterSpacing: -0.25,
        fontFeatures: const [FontFeature.tabularFigures()],
      ),
      headlineLarge: TextStyle(
        fontSize: 24,
        height: 32 / 24,
        fontWeight: FontWeight.w600,
        letterSpacing: -0.25,
      ),
      headlineMedium: const TextStyle(
        fontSize: 20,
        height: 28 / 20,
        fontWeight: FontWeight.w600,
      ),
      headlineSmall: const TextStyle(
        fontSize: 18,
        height: 24 / 18,
        fontWeight: FontWeight.w600,
      ),
      titleLarge: const TextStyle(
        fontSize: 18,
        height: 24 / 18,
        fontWeight: FontWeight.w600,
      ),
      titleMedium: const TextStyle(
        fontSize: 16,
        height: 24 / 16,
        fontWeight: FontWeight.w600,
      ),
      titleSmall: const TextStyle(
        fontSize: 14,
        height: 20 / 14,
        fontWeight: FontWeight.w600,
      ),
      bodyLarge: const TextStyle(fontSize: 16, height: 24 / 16),
      bodyMedium: const TextStyle(fontSize: 14, height: 20 / 14),
      bodySmall: TextStyle(
        fontSize: 12,
        height: 16 / 12,
        color: scheme.onSurfaceVariant,
      ),
      labelLarge: const TextStyle(
        fontSize: 14,
        height: 20 / 14,
        fontWeight: FontWeight.w600,
      ),
      labelMedium: const TextStyle(
        fontSize: 12,
        height: 16 / 12,
        fontWeight: FontWeight.w600,
      ),
      labelSmall: const TextStyle(
        fontSize: 12,
        height: 16 / 12,
        fontWeight: FontWeight.w500,
      ),
    ),
    dialogTheme: DialogThemeData(
      backgroundColor: scheme.surfaceContainerLow,
      surfaceTintColor: Colors.transparent,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(GraterTokens.radiusLg),
        side: BorderSide(color: scheme.outlineVariant),
      ),
    ),
    dividerTheme: DividerThemeData(
      color: scheme.outlineVariant,
      space: 1,
      thickness: 1,
    ),
    tabBarTheme: TabBarThemeData(
      labelColor: scheme.primary,
      unselectedLabelColor: scheme.onSurfaceVariant,
      indicatorColor: scheme.primary,
      labelStyle: const TextStyle(fontSize: 14, fontWeight: FontWeight.w600),
      unselectedLabelStyle: const TextStyle(
        fontSize: 14,
        fontWeight: FontWeight.w500,
      ),
    ),
  );
}
