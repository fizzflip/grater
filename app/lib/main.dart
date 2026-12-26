import 'dart:math';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';
import 'package:phosphoricons_flutter/phosphoricons_flutter.dart';
import 'package:shared_preferences/shared_preferences.dart';

import 'bridge/api.dart' as rust_api;
import 'bridge/frb_generated.dart';
import 'core/app_constants.dart';
import 'features/analytics/analytics_screen.dart';
import 'features/onboarding/onboarding_flow.dart';
import 'features/search/search_screen.dart';
import 'features/sprint/sprint_runner_screen.dart';
import 'features/today/today_screen.dart';
import 'platform/platform_services.dart';
import 'state/providers.dart';
import 'theme/grater_theme.dart';
import 'widgets/grater_widgets.dart';

void main() {
  WidgetsFlutterBinding.ensureInitialized();
  runApp(const GraterBootstrapApp());
}

/// Immediately paints a Material shell so cold-start extraction of the bundled
/// 140.5 MB (134 MiB) content.db never leaves a blank black window before first frame.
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
      if (mounted) setState(() => _error = null);
      await RustLib.init();

      final paths = await _platform.resolveDbPaths();
      _paths = paths;
      final prefs = await SharedPreferences.getInstance();

      await _platform.extractor.ensureContentDbExtracted(
        contentDbPath: paths.contentDbPath,
        prefs: prefs,
      );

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
        deviceId: deviceId,
        examDateIso: '',
      );

      final userPrefs = await rust_api.getUserPrefs();
      final map = <String, String>{
        for (final row in userPrefs) row.key: row.valJson,
      };
      var onboardingDone = map['onboarding_done'] == 'true';
      // One-time migration from legacy SharedPreferences flag into Rust user_prefs.
      if (!onboardingDone && (prefs.getBool('onboarding_done') ?? false)) {
        await rust_api.setUserPref(key: 'onboarding_done', valJson: 'true');
        onboardingDone = true;
      }
      if (prefs.containsKey('onboarding_done')) {
        await prefs.remove('onboarding_done');
      }

      final restoredContainer = ProviderContainer(
        overrides: [
          platformServicesProvider.overrideWithValue(_platform),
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
      final container = _container;
      final app = GraterApp(
        showOnboarding: _showOnboarding,
        onOnboardingFinished: () => setState(() => _showOnboarding = false),
      );
      return container == null
          ? ProviderScope(child: app)
          : UncontrolledProviderScope(container: container, child: app);
    }
    if (_error != null) {
      return StartupErrorScreen(
        error: _error!,
        userDbPath: _paths?.userDbPath,
        contentDbPath: _paths?.contentDbPath,
        onRetry: _bootstrap,
      );
    }
    return MaterialApp(
      title: 'grater · Starting',
      debugShowCheckedModeBanner: false,
      theme: graterTheme(Brightness.light),
      darkTheme: graterTheme(Brightness.dark),
      themeMode: ThemeMode.system,
      home: const BootstrapLoadingScreen(),
    );
  }
}

/// First frame while the bundled offline corpus is copied into the app support dir.
class BootstrapLoadingScreen extends StatelessWidget {
  const BootstrapLoadingScreen({super.key});

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    return Scaffold(
      body: Center(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Text(
              'grater',
              style: tt.displayMedium?.copyWith(color: cs.primary),
            ),
            const SizedBox(height: GraterTokens.xl),
            const SizedBox(
              width: 28,
              height: 28,
              child: CircularProgressIndicator(strokeWidth: 2.5),
            ),
            const SizedBox(height: GraterTokens.lg),
            Text('Loading grater', style: tt.titleSmall),
            const SizedBox(height: GraterTokens.xs),
            Text('Preparing offline question bank…', style: tt.bodySmall),
          ],
        ),
      ),
    );
  }
}

class StartupErrorScreen extends StatelessWidget {
  final String error;
  final String? userDbPath;
  final String? contentDbPath;
  final VoidCallback? onRetry;
  const StartupErrorScreen({
    super.key,
    required this.error,
    this.userDbPath,
    this.contentDbPath,
    this.onRetry,
  });

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    final storeLine = userDbPath ?? 'unresolved';
    final corpusLine = contentDbPath ?? 'unresolved';
    return MaterialApp(
      title: 'grater · Startup Error',
      debugShowCheckedModeBanner: false,
      theme: graterTheme(Brightness.light),
      darkTheme: graterTheme(Brightness.dark),
      themeMode: ThemeMode.system,
      home: Scaffold(
        appBar: AppBar(title: const Text('Startup Error')),
        body: ResponsiveColumn(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              const SizedBox(height: GraterTokens.xl),
              PhosphorIcon(
                PhosphorIconsFill.warningCircle,
                size: 40,
                color: cs.error,
              ),
              const SizedBox(height: GraterTokens.lg),
              Text(
                'Could not open local study store',
                style: tt.headlineMedium,
              ),
              const SizedBox(height: GraterTokens.sm),
              Text(
                'The offline SQLite database or GATE CS question corpus failed to '
                'initialize on this device. Your existing revision history has not '
                'been modified.',
                style: tt.bodyMedium,
              ),
              const SizedBox(height: GraterTokens.lg),
              GraterCard(
                surfaceColor: cs.surfaceContainerHighest,
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text('Diagnostic log', style: tt.titleSmall),
                    const SizedBox(height: GraterTokens.sm),
                    SelectableText(
                      'ERR_CORPUS_INIT\n$error\n'
                      'store: $storeLine\n'
                      'corpus: $corpusLine',
                      style: GraterTokens.captionMono,
                    ),
                  ],
                ),
              ),
              const SizedBox(height: GraterTokens.lg),
              FilledButton.icon(
                onPressed: onRetry,
                icon: PhosphorIcon(PhosphorIconsFill.arrowClockwise, size: 18),
                label: const Text('Retry initialization'),
              ),
            ],
          ),
        ),
      ),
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
      theme: graterTheme(Brightness.light),
      darkTheme: graterTheme(Brightness.dark),
      themeMode: themeMode,
      home: showOnboarding
          ? OnboardingFlow(onFinished: onOnboardingFinished)
          : const AppShell(),
    );
  }
}

class AppShell extends ConsumerStatefulWidget {
  const AppShell({super.key});

  @override
  ConsumerState<AppShell> createState() => _AppShellState();
}

class _AppShellState extends ConsumerState<AppShell> {
  static const _destinations = [
    (PhosphorIconsFill.calendarBlank, 'Today'),
    (PhosphorIconsFill.listChecks, 'Sprint'),
    (PhosphorIconsFill.magnifyingGlass, 'Search'),
    (PhosphorIconsFill.chartBar, 'Progress'),
  ];

  // Preserves tab state (stopwatch, selected answers, sprint index, scroll)
  // when resizing/rotating across the 900px NavigationRail/NavigationBar split.
  final GlobalKey _stackKey = GlobalKey();

  @override
  Widget build(BuildContext context) {
    final isWide =
        MediaQuery.sizeOf(context).width >= GraterTokens.wideBreakpoint;
    final tab = ref.watch(tabIndexProvider);
    final queue = ref.watch(sprintQueueProvider);
    final startIdx = ref.watch(sprintStartIndexProvider);
    final pages = <Widget>[
      const TodayScreen(),
      SprintRunnerScreen(
        questionIds: queue,
        initialIndex: startIdx,
        isActive: tab == 1,
      ),
      const SearchScreen(),
      const AnalyticsScreen(),
    ];
    final stack = IndexedStack(key: _stackKey, index: tab, children: pages);

    return Scaffold(
      body: isWide
          ? Row(
              children: [
                NavigationRail(
                  selectedIndex: tab,
                  onDestinationSelected: (i) =>
                      ref.read(tabIndexProvider.notifier).set(i),
                  labelType: NavigationRailLabelType.all,
                  minWidth: 96,
                  destinations: [
                    for (final (icon, label) in _destinations)
                      NavigationRailDestination(
                        icon: PhosphorIcon(icon, size: 22),
                        label: Text(label),
                      ),
                  ],
                ),
                const VerticalDivider(width: 1),
                Expanded(child: stack),
              ],
            )
          : stack,
      bottomNavigationBar: isWide
          ? null
          : NavigationBar(
              selectedIndex: tab,
              onDestinationSelected: (i) =>
                  ref.read(tabIndexProvider.notifier).set(i),
              destinations: [
                for (final (icon, label) in _destinations)
                  NavigationDestination(
                    icon: PhosphorIcon(icon, size: 22),
                    label: label,
                  ),
              ],
            ),
    );
  }
}
