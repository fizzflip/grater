import 'dart:math';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';
import 'package:shared_preferences/shared_preferences.dart';

import 'app_shell.dart';
import 'bridge/bridge.dart' as rust_api;
import 'bridge/frb_generated.dart';
import 'core/app_constants.dart';
import 'features/bootstrap/bootstrap_screens.dart';
import 'features/onboarding/onboarding_flow.dart';
import 'platform/platform_services.dart';
import 'state/providers.dart';
import 'theme/grater_theme.dart';

export 'app_shell.dart';
export 'features/bootstrap/bootstrap_screens.dart';

void main() {
  WidgetsFlutterBinding.ensureInitialized();
  runApp(const GraterBootstrapApp());
}

/// Immediately paints a Material shell so cold-start extraction of the small
/// text-only content.db never leaves a blank black window before first frame.
class GraterBootstrapApp extends StatefulWidget {
  const GraterBootstrapApp({super.key});

  @override
  State<GraterBootstrapApp> createState() => _GraterBootstrapAppState();
}

class _GraterBootstrapAppState extends State<GraterBootstrapApp> {
  final PlatformServices _platform = createDefaultPlatformServices();
  bool _ready = false;
  bool _showOnboarding = false;
  String? _error;
  AppDbPaths? _paths;
  ProviderContainer? _container;

  @override
  void initState() {
    super.initState();
    _bootstrap();
  }

  @override
  void dispose() {
    _container?.dispose();
    super.dispose();
  }

  ThemeMode _parseThemeMode(String? raw) => switch (decodeJsonStringPref(raw)) {
    'light' => ThemeMode.light,
    'dark' => ThemeMode.dark,
    'system' => ThemeMode.system,
    _ => ThemeMode.system,
  };

  Future<void> _bootstrap() async {
    try {
      if (_error != null && mounted) setState(() => _error = null);
      // Overlap independent native init, path resolution, and SharedPreferences load.
      late final AppDbPaths paths;
      late final SharedPreferences prefs;
      await Future.wait([
        RustLib.init(),
        _platform.resolveDbPaths().then((p) => paths = p),
        SharedPreferences.getInstance().then((p) => prefs = p),
      ]);
      _paths = paths;

      if (!paths.contentDbBundledInPlace) {
        await _platform.extractor.ensureContentDbExtracted(
          contentDbPath: paths.contentDbPath,
          prefs: prefs,
        );
      }
      final assetsLoc = await _platform.extractor.resolveAssetsPackLocation();
      final assetsPath = assetsLoc?.$1 ?? paths.assetsPackPath;
      final assetsOffset = assetsLoc?.$2 ?? paths.assetsPackOffset;
      final assetsLen = assetsLoc?.$3 ?? paths.assetsPackLen;

      var deviceId = prefs.getString('device_id');
      if (deviceId == null || deviceId.isEmpty) {
        deviceId =
            '${paths.deviceIdPrefix}'
            '${DateTime.now().microsecondsSinceEpoch}_'
            '${Random.secure().nextInt(1 << 30)}';
        await prefs.setString('device_id', deviceId);
      }

      // Empty examDateIso = load persisted user pref (or no date if unset).
      await rust_api.initEngine(
        userDbPath: paths.userDbPath,
        contentDbPath: paths.contentDbPath,
        assetsPackPath: assetsPath,
        assetsPackOffset: assetsOffset,
        assetsPackLen: assetsLen,
        deviceId: deviceId,
        examDateIso: '',
      );

      const bridge = RustGraterBridge();
      final userPrefs = await bridge.getUserPrefs();
      final map = <String, String>{
        for (final row in userPrefs) row.key: row.valJson,
      };
      var onboardingDone = map['onboarding_done'] == 'true';
      // One-time migration from legacy SharedPreferences flag into Rust user_prefs.
      if (!onboardingDone && (prefs.getBool('onboarding_done') ?? false)) {
        await bridge.setUserPref(key: 'onboarding_done', valJson: 'true');
        map['onboarding_done'] = 'true';
        onboardingDone = true;
      }
      if (prefs.containsKey('onboarding_done')) {
        await prefs.remove('onboarding_done');
      }

      final restoredContainer = ProviderContainer(
        overrides: [
          bridgeProvider.overrideWithValue(bridge),
          platformServicesProvider.overrideWithValue(_platform),
          userPrefsProvider.overrideWith((_) async => Map.of(map)),
          if (int.tryParse(map['budget_mins'] ?? '') case final int budget?)
            budgetMinsProvider.overrideWith(() => IntSettingNotifier(budget)),
          themeModeProvider.overrideWith(
            () => ThemeModeNotifier(_parseThemeMode(map['theme_mode'])),
          ),
          showStopwatchProvider.overrideWith(
            () => BoolSettingNotifier(map['show_stopwatch'] != 'false'),
          ),
          hapticsEnabledProvider.overrideWith(
            () => BoolSettingNotifier(map['haptics_enabled'] != 'false'),
          ),
          soundEnabledProvider.overrideWith(
            () => BoolSettingNotifier(map['sound_enabled'] == 'true'),
          ),
        ],
      );
      if (!mounted) {
        restoredContainer.dispose();
        return;
      }
      _container?.dispose();
      setState(() {
        _container = restoredContainer;
        _showOnboarding = !onboardingDone;
        _ready = true;
      });
    } catch (e) {
      if (!mounted) return;
      setState(() => _error = '$e');
    }
  }

  @override
  Widget build(BuildContext context) {
    if (_ready) {
      return UncontrolledProviderScope(
        container: _container!,
        child: GraterApp(
          showOnboarding: _showOnboarding,
          onOnboardingFinished: () => setState(() => _showOnboarding = false),
        ),
      );
    }
    if (_error != null) {
      return MaterialApp(
        title: 'grater · Startup Error',
        debugShowCheckedModeBanner: false,
        theme: graterLightTheme,
        darkTheme: graterDarkTheme,
        themeMode: ThemeMode.system,
        home: StartupErrorScreen(
          error: _error!,
          userDbPath: _paths?.userDbPath,
          contentDbPath: _paths?.contentDbPath,
          onRetry: _bootstrap,
        ),
      );
    }
    return MaterialApp(
      title: 'grater · Starting',
      debugShowCheckedModeBanner: false,
      theme: graterLightTheme,
      darkTheme: graterDarkTheme,
      themeMode: ThemeMode.system,
      home: const BootstrapLoadingScreen(),
    );
  }
}

class GraterApp extends ConsumerWidget {
  final bool showOnboarding;
  final VoidCallback? onOnboardingFinished;
  const GraterApp({
    super.key,
    this.showOnboarding = false,
    this.onOnboardingFinished,
  });

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final themeMode = ref.watch(themeModeProvider);
    return MaterialApp(
      title: 'grater · GATE CS 2027',
      debugShowCheckedModeBanner: false,
      theme: graterLightTheme,
      darkTheme: graterDarkTheme,
      themeMode: themeMode,
      home: showOnboarding
          ? OnboardingFlow(onFinished: onOnboardingFinished)
          : const AppShell(),
    );
  }
}
