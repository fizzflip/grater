import 'dart:convert';
import 'dart:io';
import 'dart:math';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:path_provider/path_provider.dart';
import 'package:shared_preferences/shared_preferences.dart';

import 'bridge/api.dart' as rust_api;
import 'bridge/frb_generated.dart';
import 'features/analytics/analytics_screen.dart';
import 'features/sprint/sprint_runner_screen.dart';
import 'features/today/today_screen.dart';
import 'state/providers.dart';

const _contentShaPrefKey = 'content_db_sha256';
const _contentLenPrefKey = 'content_db_bytes';

Future<void> _ensureContentDbExtracted(
  File contentDb,
  SharedPreferences prefs,
) async {
  final manifestRaw = await rootBundle.loadString('assets/pack_manifest.json');
  final manifest = jsonDecode(manifestRaw) as Map<String, dynamic>;
  final expectedSha = manifest['db_sha256'] as String?;
  final expectedBytes = (manifest['db_bytes'] as num?)?.toInt();

  final alreadyCurrent = contentDb.existsSync() &&
      expectedSha != null &&
      expectedBytes != null &&
      prefs.getString(_contentShaPrefKey) == expectedSha &&
      prefs.getInt(_contentLenPrefKey) == expectedBytes &&
      contentDb.lengthSync() == expectedBytes;
  if (alreadyCurrent) return;

  final data = await rootBundle.load('assets/content.db');
  final bundled =
      data.buffer.asUint8List(data.offsetInBytes, data.lengthInBytes);
  final tmpFile = File('${contentDb.path}.tmp');
  await tmpFile.writeAsBytes(bundled, flush: true);
  if (tmpFile.lengthSync() != bundled.length) {
    tmpFile.deleteSync();
    throw StateError('Extracted content.db size mismatch');
  }
  await tmpFile.rename(contentDb.path);

  if (expectedSha != null) {
    await prefs.setString(_contentShaPrefKey, expectedSha);
  }
  await prefs.setInt(_contentLenPrefKey, bundled.length);
}

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  try {
    await RustLib.init();

    final supportDir = await getApplicationSupportDirectory();
    await supportDir.create(recursive: true);
    final userDb = File('${supportDir.path}/user_state.db');
    final contentDb = File('${supportDir.path}/content.db');
    final prefs = await SharedPreferences.getInstance();

    await _ensureContentDbExtracted(contentDb, prefs);

    var deviceId = prefs.getString('device_id');
    if (deviceId == null || deviceId.isEmpty) {
      deviceId = 'dev_${Platform.operatingSystem}_'
          '${DateTime.now().microsecondsSinceEpoch}_'
          '${Random().nextInt(1 << 30)}';
      await prefs.setString('device_id', deviceId);
    }

    // Empty examDateIso = load persisted user pref (or no date if unset).
    await rust_api.initEngine(
      userDbPath: userDb.path,
      contentDbPath: contentDb.path,
      deviceId: deviceId,
      examDateIso: '',
    );

    runApp(const ProviderScope(child: GraterApp()));
  } catch (e) {
    runApp(_StartupErrorApp(error: '$e'));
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
      theme: ThemeData(colorSchemeSeed: Colors.indigo, useMaterial3: true),
      darkTheme: ThemeData(
        colorSchemeSeed: Colors.indigo,
        useMaterial3: true,
        brightness: Brightness.dark,
      ),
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
      theme: ThemeData(colorSchemeSeed: Colors.indigo, useMaterial3: true),
      darkTheme: ThemeData(
        colorSchemeSeed: Colors.indigo,
        useMaterial3: true,
        brightness: Brightness.dark,
      ),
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
    (Icons.insights, 'Analytics'),
  ];

  @override
  Widget build(BuildContext context) {
    final isWide = MediaQuery.sizeOf(context).width >= 900;
    final tab = ref.watch(tabIndexProvider);
    final queue = ref.watch(sprintQueueProvider);
    final pages = <Widget>[
      const TodayScreen(),
      SprintRunnerScreen(questionIds: queue),
      const AnalyticsScreen(),
    ];

    return Scaffold(
      body: isWide
          ? Row(
              children: [
                NavigationRail(
                  selectedIndex: tab,
                  onDestinationSelected: (i) =>
                      ref.read(tabIndexProvider.notifier).state = i,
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
                Expanded(child: IndexedStack(index: tab, children: pages)),
              ],
            )
          : IndexedStack(index: tab, children: pages),
      bottomNavigationBar: isWide
          ? null
          : NavigationBar(
              selectedIndex: tab,
              onDestinationSelected: (i) =>
                  ref.read(tabIndexProvider.notifier).state = i,
              destinations: [
                for (final (icon, label) in _destinations)
                  NavigationDestination(icon: Icon(icon), label: label),
              ],
            ),
    );
  }
}
