import 'dart:convert';
import 'dart:io';
import 'dart:math';

import 'package:material_ui/material_ui.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:path_provider/path_provider.dart';
import 'package:phosphoricons_flutter/phosphoricons_flutter.dart';
import 'package:shared_preferences/shared_preferences.dart';

import 'bridge/api.dart' as rust_api;
import 'bridge/frb_generated.dart';
import 'features/analytics/analytics_screen.dart';
import 'features/onboarding/onboarding_flow.dart';
import 'features/search/search_screen.dart';
import 'features/sprint/sprint_runner_screen.dart';
import 'features/today/today_screen.dart';
import 'state/providers.dart';
import 'theme/grater_theme.dart';
import 'widgets/grater_widgets.dart';

const _contentShaPrefKey = 'content_db_sha256';
const _contentLenPrefKey = 'content_db_bytes';
const _contentChannel = MethodChannel('com.grater.grater/content_asset');
const _audioChannel = MethodChannel('com.grater.grater/audio');

void _tryDelete(File? file) {
  if (file == null) return;
  try {
    if (file.existsSync()) file.deleteSync();
  } on FileSystemException {
    // Best-effort cleanup; never mask the original extraction error.
  }
}

/// Streams the bundled asset to `<contentDb>.tmp` via Android's AssetManager
/// or Linux desktop's on-disk flutter_assets copy (constant RAM); falls back
/// to rootBundle.load when neither is available (e.g. tests or Android debug).
Future<(File, int)> _stageContentDb(
  File contentDb, {
  required AssetBundle bundle,
  required MethodChannel channel,
  required bool useAndroidChannel,
  required File? desktopAssetFile,
  required int? expectedBytes,
  required String? expectedSha,
}) async {
  final tmpFile = File('${contentDb.path}.tmp');
  _tryDelete(tmpFile);
  if (useAndroidChannel) {
    final staged = await channel.invokeMethod<String>('extractContentDb', {
      'destPath': contentDb.path,
      'expectedBytes': ?expectedBytes,
      'expectedSha256': ?expectedSha,
    });
    if (staged != null) {
      final stagedFile = File(staged);
      return (stagedFile, stagedFile.lengthSync());
    }
  }
  if (desktopAssetFile != null && desktopAssetFile.existsSync()) {
    final sink = tmpFile.openWrite();
    var total = 0;
    try {
      await for (final chunk in desktopAssetFile.openRead()) {
        sink.add(chunk);
        total += chunk.length;
      }
      await sink.flush();
    } finally {
      await sink.close();
    }
    return (tmpFile, total);
  }
  final data = await bundle.load('assets/content.db');
  final bundled = data.buffer.asUint8List(
    data.offsetInBytes,
    data.lengthInBytes,
  );
  await tmpFile.writeAsBytes(bundled, flush: true);
  return (tmpFile, bundled.length);
}

/// Extracts `assets/content.db` when missing or stale vs `pack_manifest.json`.
@visibleForTesting
Future<void> ensureContentDbExtracted(
  File contentDb,
  SharedPreferences prefs, {
  AssetBundle? bundle,
  MethodChannel? channel,
  bool? useAndroidChannel,
  File? bundledAssetFile,
}) async {
  final assetBundle = bundle ?? rootBundle;
  final manifestRaw = await assetBundle.loadString('assets/pack_manifest.json');
  final manifest = jsonDecode(manifestRaw) as Map<String, dynamic>;
  final expectedSha = manifest['db_sha256'] as String?;
  final expectedBytes = (manifest['db_bytes'] as num?)?.toInt();

  final alreadyCurrent =
      contentDb.existsSync() &&
      expectedSha != null &&
      expectedBytes != null &&
      prefs.getString(_contentShaPrefKey) == expectedSha &&
      prefs.getInt(_contentLenPrefKey) == expectedBytes &&
      contentDb.lengthSync() == expectedBytes;
  if (alreadyCurrent) return;

  await contentDb.parent.create(recursive: true);
  final tmpFile = File('${contentDb.path}.tmp');
  final desktopAsset =
      bundledAssetFile ??
      (Platform.isLinux
          ? File(
              '${File(Platform.resolvedExecutable).parent.path}/data/flutter_assets/assets/content.db',
            )
          : null);
  File? stagedFile;
  var renamed = false;
  try {
    final (file, stagedBytes) = await _stageContentDb(
      contentDb,
      bundle: assetBundle,
      channel: channel ?? _contentChannel,
      useAndroidChannel: useAndroidChannel ?? Platform.isAndroid,
      desktopAssetFile: desktopAsset,
      expectedBytes: expectedBytes,
      expectedSha: expectedSha,
    );
    stagedFile = file;
    if (expectedBytes != null && stagedBytes != expectedBytes) {
      _tryDelete(stagedFile);
      throw StateError('Extracted content.db size mismatch');
    }
    await stagedFile.rename(contentDb.path);
    renamed = true;

    if (expectedSha != null) {
      await prefs.setString(_contentShaPrefKey, expectedSha);
    }
    await prefs.setInt(_contentLenPrefKey, stagedBytes);
  } catch (_) {
    if (!renamed) {
      _tryDelete(stagedFile);
      _tryDelete(tmpFile);
    }
    rethrow;
  }
}

void _wireFeedback() {
  Haptics.overrideTap = HapticFeedback.selectionClick;
  Haptics.overrideSuccess = HapticFeedback.mediumImpact;
  Sounds.overridePlay = (name) async {
    if (!Platform.isAndroid) return;
    try {
      await _audioChannel.invokeMethod<void>('play', {'name': name});
    } catch (_) {
      // Silent no-op when the audio backend is unavailable.
    }
  };
}

void main() {
  WidgetsFlutterBinding.ensureInitialized();
  _wireFeedback();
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
  bool _ready = false;
  bool _showOnboarding = false;
  String? _error;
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

  Future<void> _bootstrap() async {
    try {
      if (mounted) setState(() => _error = null);
      await RustLib.init();

      final supportDir = await getApplicationSupportDirectory();
      await supportDir.create(recursive: true);
      final userDb = File('${supportDir.path}/user_state.db');
      final contentDb = File('${supportDir.path}/content.db');
      final prefs = await SharedPreferences.getInstance();

      await ensureContentDbExtracted(contentDb, prefs);

      var deviceId = prefs.getString('device_id');
      if (deviceId == null || deviceId.isEmpty) {
        deviceId =
            'dev_${Platform.operatingSystem}_'
            '${DateTime.now().microsecondsSinceEpoch}_'
            '${Random.secure().nextInt(1 << 30)}';
        await prefs.setString('device_id', deviceId);
      }

      // Empty examDateIso = load persisted user pref (or no date if unset).
      await rust_api.initEngine(
        userDbPath: userDb.path,
        contentDbPath: contentDb.path,
        deviceId: deviceId,
        examDateIso: '',
      );

      final userPrefs = await rust_api.getUserPrefs();
      final onboardingDone =
          (prefs.getBool('onboarding_done') ?? false) ||
          userPrefs.any(
            (p) => p.key == 'onboarding_done' && p.valJson == 'true',
          );
      final map = <String, String>{
        for (final row in userPrefs) row.key: row.valJson,
      };
      final restoredContainer = ProviderContainer(
        overrides: [
          if (int.tryParse(map['budget_mins'] ?? '') case final int budget?)
            budgetMinsProvider.overrideWith(() => IntSettingNotifier(budget)),
          themeModeProvider.overrideWith(
            () => ThemeModeNotifier(switch (map['theme_mode']) {
              'light' => ThemeMode.light,
              'dark' => ThemeMode.dark,
              'system' => ThemeMode.system,
              _ => ThemeMode.system,
            }),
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
      return StartupErrorScreen(error: _error!, onRetry: _bootstrap);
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
  final VoidCallback? onRetry;
  const StartupErrorScreen({super.key, required this.error, this.onRetry});

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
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
                      'store: local://grater_v1.db\n'
                      'corpus: gate_cs_2027_bundle.sqlite',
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
