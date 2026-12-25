import 'dart:convert';
import 'dart:io';
import 'dart:math';

import 'package:material_ui/material_ui.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:path_provider/path_provider.dart';
import 'package:shared_preferences/shared_preferences.dart';

import 'bridge/api.dart' as rust_api;
import 'bridge/frb_generated.dart';
import 'features/analytics/analytics_screen.dart';
import 'features/search/search_screen.dart';
import 'features/sprint/sprint_runner_screen.dart';
import 'features/today/today_screen.dart';
import 'state/providers.dart';

const _contentShaPrefKey = 'content_db_sha256';
const _contentLenPrefKey = 'content_db_bytes';
const _contentChannel = MethodChannel('com.grater.grater/content_asset');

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

ThemeData _graterTheme(Brightness brightness) => ThemeData(
  colorSchemeSeed: Colors.indigo,
  useMaterial3: true,
  brightness: brightness,
);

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
  bool _ready = false;
  String? _error;

  @override
  void initState() {
    super.initState();
    _bootstrap();
  }

  Future<void> _bootstrap() async {
    try {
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

      if (!mounted) return;
      setState(() => _ready = true);
    } catch (e) {
      if (!mounted) return;
      setState(() => _error = '$e');
    }
  }

  @override
  Widget build(BuildContext context) {
    if (_ready) {
      return const ProviderScope(child: GraterApp());
    }
    if (_error != null) {
      return _StartupErrorApp(error: _error!);
    }
    return MaterialApp(
      title: 'grater · GATE CS 2027',
      debugShowCheckedModeBanner: false,
      theme: _graterTheme(Brightness.light),
      darkTheme: _graterTheme(Brightness.dark),
      themeMode: ThemeMode.system,
      home: const Scaffold(
        body: Center(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              CircularProgressIndicator(),
              SizedBox(height: 16),
              Text('Preparing offline question bank…'),
            ],
          ),
        ),
      ),
    );
  }
}

class _StartupErrorApp extends StatelessWidget {
  final String error;
  const _StartupErrorApp({required this.error});

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: 'grater · Startup Error',
      debugShowCheckedModeBanner: false,
      theme: _graterTheme(Brightness.light),
      darkTheme: _graterTheme(Brightness.dark),
      themeMode: ThemeMode.system,
      home: Scaffold(
        appBar: AppBar(title: const Text('grater · Startup Error')),
        body: Padding(
          padding: const EdgeInsets.all(24),
          child: SelectableText(
            'Could not initialize grater offline engine:\n\n$error',
          ),
        ),
      ),
    );
  }
}

class GraterApp extends StatelessWidget {
  const GraterApp({super.key});

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: 'grater · GATE CS 2027',
      debugShowCheckedModeBanner: false,
      theme: _graterTheme(Brightness.light),
      darkTheme: _graterTheme(Brightness.dark),
      themeMode: ThemeMode.system,
      home: const AppShell(),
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
    (Icons.today, 'Today'),
    (Icons.quiz_outlined, 'Sprint'),
    (Icons.search, 'Search'),
    (Icons.insights, 'Analytics'),
  ];

  // Preserves tab state (stopwatch, selected answers, sprint index, scroll)
  // when resizing/rotating across the 900px NavigationRail/NavigationBar split.
  final GlobalKey _stackKey = GlobalKey();

  @override
  Widget build(BuildContext context) {
    final isWide = MediaQuery.sizeOf(context).width >= 900;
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
                  destinations: [
                    for (final (icon, label) in _destinations)
                      NavigationRailDestination(
                        icon: Icon(icon),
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
                  NavigationDestination(icon: Icon(icon), label: label),
              ],
            ),
    );
  }
}
