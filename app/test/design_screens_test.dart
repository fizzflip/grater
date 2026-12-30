import 'dart:convert';
import 'dart:io';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:grater/bridge/bridge.dart' as rust_api;
import 'package:grater/core/app_constants.dart';
import 'package:grater/features/mistakes_history/mistakes_history_screen.dart';
import 'package:grater/features/onboarding/onboarding_flow.dart';
import 'package:grater/features/search/question_viewer_screen.dart';
import 'package:grater/features/settings/focus_subjects_screen.dart';
import 'package:grater/features/settings/settings_screen.dart';
import 'package:grater/features/sprint/answer_review_screen.dart';
import 'package:grater/features/sprint/sprint_runner_screen.dart';
import 'package:grater/features/sprint/sprint_summary_sheet.dart';
import 'package:grater/main.dart';
import 'package:grater/platform/platform_services.dart';
import 'package:grater/render/ast_model.dart';
import 'package:grater/state/providers.dart';
import 'package:grater/theme/grater_theme.dart';
import 'package:grater/widgets/grater_widgets.dart';
import 'package:material_ui/material_ui.dart';

import 'fake_bridge.dart';
import 'test_helpers.dart';

void main() {
  testWidgets('Onboarding walks 3 steps, saves exam date and focus subjects', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);

    final bridge = FakeGraterBridge();
    final container = ProviderContainer(
      overrides: [bridgeProvider.overrideWithValue(bridge)],
    );
    addTearDown(container.dispose);
    container.read(dirtyTabsProvider.notifier).mark(0);
    container.read(dirtyTabsProvider.notifier).mark(3);

    await tester.pumpWidget(
      UncontrolledProviderScope(
        container: container,
        child: const MaterialApp(home: _OnboardingHost()),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('Revise GATE CS by marks per hour'), findsOneWidget);

    await tester.tap(find.text('Set exam date'));
    await tester.pumpAndSettle();
    expect(find.text('When is your exam?'), findsOneWidget);
    await tester.tap(find.text('60m'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Pick focus areas'));
    await tester.pumpAndSettle();
    expect(find.text('Which subjects feel shaky?'), findsOneWidget);

    await tester.tap(find.text('Start revising'));
    await tester.pumpAndSettle();
    expect(bridge.userPrefs.containsKey('focus_subjects'), isTrue);
    expect(tester.takeException(), isNull);
  });

  testWidgets('Onboarding Skip completes without saving exam date', (
    tester,
  ) async {
    final bridge = FakeGraterBridge();
    final container = ProviderContainer(
      overrides: [bridgeProvider.overrideWithValue(bridge)],
    );
    addTearDown(container.dispose);
    container.read(dirtyTabsProvider.notifier).mark(0);
    container.read(dirtyTabsProvider.notifier).mark(3);
    await tester.pumpWidget(
      UncontrolledProviderScope(
        container: container,
        child: const MaterialApp(home: _OnboardingHost()),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Skip'));
    await tester.pumpAndSettle();
    expect(bridge.examDate, isNull);
    expect(bridge.userPrefs.containsKey('focus_subjects'), isFalse);
    expect(bridge.userPrefs['onboarding_done'], 'true');
    expect(find.byType(AppShell), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'Settings toggles theme, stopwatch, sound and exports local backup',
    (tester) async {
      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.reset);

      final bridge = FakeGraterBridge();
      final basePlatform = createDefaultPlatformServices();
      final fakeBackup = _FakeBackupStorage(() => null);
      final container = ProviderContainer(
        overrides: [
          bridgeProvider.overrideWithValue(bridge),
          platformServicesProvider.overrideWithValue(
            PlatformServices(
              extractor: basePlatform.extractor,
              feedback: const NoopFeedbackService(),
              backupStorage: fakeBackup,
              resolveDbPaths: basePlatform.resolveDbPaths,
            ),
          ),
        ],
      );
      addTearDown(container.dispose);

      await tester.pumpWidget(
        UncontrolledProviderScope(
          container: container,
          child: const MaterialApp(home: SettingsScreen()),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('Study & FSRS'), findsOneWidget);
      expect(find.text('Sprint behavior'), findsOneWidget);
      await tester.scrollUntilVisible(find.text('Local data & corpus'), 400);
      expect(find.text('Local data & corpus'), findsOneWidget);

      await tester.tap(find.text('Dark'));
      await tester.pumpAndSettle();
      expect(container.read(themeModeProvider), ThemeMode.dark);
      expect(bridge.userPrefs['theme_mode'], '"dark"');

      await tester.ensureVisible(find.text('Sound effects'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Sound effects'));
      await tester.pumpAndSettle();
      expect(bridge.userPrefs['sound_enabled'], 'true');

      await tester.scrollUntilVisible(find.text('Export JSON'), 300);
      await tester.ensureVisible(find.text('Export JSON'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Export JSON'));
      await tester.pumpAndSettle();
      expect(fakeBackup.lastSavedJson, contains('"version":4'));
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'Settings import JSON merges prefs, handles cancel, and rejects old versions',
    (tester) async {
      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.reset);

      String? nextPicked;
      final fakeBackup = _FakeBackupStorage(() => nextPicked);
      final basePlatform = createDefaultPlatformServices();
      final bridge = FakeGraterBridge();
      final container = ProviderContainer(
        overrides: [
          bridgeProvider.overrideWithValue(bridge),
          platformServicesProvider.overrideWithValue(
            PlatformServices(
              extractor: basePlatform.extractor,
              feedback: const NoopFeedbackService(),
              backupStorage: fakeBackup,
              resolveDbPaths: basePlatform.resolveDbPaths,
            ),
          ),
        ],
      );
      addTearDown(container.dispose);

      await tester.pumpWidget(
        UncontrolledProviderScope(
          container: container,
          child: const MaterialApp(home: SettingsScreen()),
        ),
      );
      await tester.pumpAndSettle();
      await tester.scrollUntilVisible(find.text('Import JSON'), 300);
      await tester.ensureVisible(find.text('Import JSON'));
      await tester.pumpAndSettle();

      // Cancel in picker shows no snackbar and leaves prefs untouched.
      nextPicked = null;
      await tester.tap(find.text('Import JSON'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Merge'));
      await tester.pumpAndSettle();
      expect(find.byType(SnackBar), findsNothing);

      // Unsupported v3 backup surfaces explicit error.
      nextPicked = '{"version":3,"sync_events":[]}';
      await tester.tap(find.text('Import JSON'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Merge'));
      await tester.pumpAndSettle();
      expect(find.textContaining('Import failed:'), findsOneWidget);
      ScaffoldMessenger.of(
        tester.element(find.byType(SettingsScreen)),
      ).clearSnackBars();
      await tester.pumpAndSettle();

      // Valid v4 backup merges events and updates live theme pref immediately.
      nextPicked = jsonEncode({
        'version': 4,
        'sync_events': [
          {'event_id': 'e1'},
        ],
        'prefs': {'theme_mode': '"dark"'},
      });
      await tester.tap(find.text('Import JSON'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Merge'));
      await tester.pumpAndSettle();
      expect(find.textContaining('Merged 1 events'), findsOneWidget);
      expect(container.read(themeModeProvider), ThemeMode.dark);
    },
  );

  testWidgets('Settings reset requires confirmation and clears progress', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);
    final bridge = FakeGraterBridge()..userPrefs['focus_subjects'] = '["coa"]';
    final container = ProviderContainer(
      overrides: [bridgeProvider.overrideWithValue(bridge)],
    );
    addTearDown(container.dispose);
    container.read(dirtyTabsProvider.notifier).mark(0);
    container.read(dirtyTabsProvider.notifier).mark(3);

    await tester.pumpWidget(
      UncontrolledProviderScope(
        container: container,
        child: const MaterialApp(home: SettingsScreen()),
      ),
    );
    await tester.pumpAndSettle();
    await tester.drag(find.byType(Scrollable).first, const Offset(0, -1200));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Reset'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Reset'));
    await tester.pumpAndSettle();
    expect(find.text('Clear FSRS progress?'), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(bridge.userPrefs.containsKey('focus_subjects'), isTrue);

    await tester.drag(find.byType(Scrollable).first, const Offset(0, -1200));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Reset'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Reset'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Clear progress'));
    await tester.pumpAndSettle();
    expect(bridge.userPrefs.containsKey('focus_subjects'), isFalse);
    expect(find.text('Progress cleared'), findsOneWidget);
    expect(container.read(budgetMinsProvider), 60);
    expect(container.read(themeModeProvider), ThemeMode.system);
    expect(container.read(showStopwatchProvider), isTrue);
    expect(container.read(soundEnabledProvider), isFalse);
    expect(container.read(dirtyTabsProvider), isEmpty);
  });

  testWidgets('Mistakes & History shows tabs, filters and re-drill', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);

    final recentMs = DateTime.now().millisecondsSinceEpoch - 3600000;
    final bridge = FakeGraterBridge(
      mistakes: [
        rust_api.MistakeRowDto(
          attemptId: 'a1',
          itemId: 'Q1',
          topicId: 'coa.cache_mem',
          topicTitle: 'Cache & Memory Hierarchy',
          sourceLabel: 'CS-2026-S1-Q1',
          qType: 'MCQ',
          scoreDelta: -0.67,
          confidence: 'SURE',
          errorTag: 'CONCEPT_GAP',
          elapsedMs: 44000,
          attemptedAtMs: recentMs,
          falseMastery: true,
        ),
      ],
      sprintHistory: [
        const rust_api.SprintHistoryRowDto(
          sessionId: 's1',
          mode: 'DAILY_SPRINT',
          startedAtMs: 1766100000000,
          finishedAtMs: 1766101200000,
          totalScore: -1.33,
          negBleed: 1.33,
          totalQuestions: 12,
          correct: 8,
          skipped: 2,
          wrong: 2,
          elapsedMs: 860000,
        ),
      ],
    );
    final container = ProviderContainer(
      overrides: [bridgeProvider.overrideWithValue(bridge)],
    );
    addTearDown(container.dispose);
    container.read(dirtyTabsProvider.notifier).mark(0);
    container.read(dirtyTabsProvider.notifier).mark(3);

    await tester.pumpWidget(
      UncontrolledProviderScope(
        container: container,
        child: const MaterialApp(home: MistakesHistoryScreen()),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('Re-drill missed PYQs'), findsOneWidget);
    expect(find.text('CS-2026-S1-Q1'), findsOneWidget);
    expect(find.text('FALSE MASTERY'), findsOneWidget);

    await tester.tap(find.text('Practice'));
    await tester.pumpAndSettle();
    expect(container.read(sprintQueueProvider), ['Q1']);

    await tester.tap(find.text('History'));
    await tester.pumpAndSettle();
    expect(find.text('-1.33'), findsOneWidget);
    expect(find.text('+-1.33'), findsNothing);
    expect(
      find.textContaining('8 right · 2 skipped · 2 wrong'),
      findsOneWidget,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'Design tokens use Manrope, Indigo, semantic pairs, and pill buttons',
    (tester) async {
      final light = graterTheme(Brightness.light);
      final dark = graterTheme(Brightness.dark);
      expect(light.colorScheme.primary, const Color(0xFF24389C));
      expect(dark.colorScheme.primary, const Color(0xFFBAC3FF));
      expect(GraterTokens.onSuccess(false), const Color(0xFFFFFFFF));
      expect(GraterTokens.onSuccess(true), const Color(0xFF003915));
      expect(GraterTokens.onSuccessContainer(false), const Color(0xFF0B3D1A));
      expect(GraterTokens.onSuccessContainer(true), const Color(0xFFD3F2D9));
      expect(GraterTokens.onWarning(false), const Color(0xFFFFFFFF));
      expect(GraterTokens.onWarning(true), const Color(0xFF3D2600));
      expect(GraterTokens.onWarningContainer(false), const Color(0xFF3D2600));
      expect(GraterTokens.onWarningContainer(true), const Color(0xFFFFE8B8));
      expect(
        light.filledButtonTheme.style?.shape?.resolve(const {}),
        isA<StadiumBorder>(),
      );
      expect(
        light.outlinedButtonTheme.style?.shape?.resolve(const {}),
        isA<StadiumBorder>(),
      );
      expect(light.textTheme.bodyMedium?.fontFamily, GraterTokens.fontDisplay);
      expect(GraterTokens.mono().fontFamily, GraterTokens.fontMono);
      expect(GraterTokens.cropPaper, Colors.white);
    },
  );

  testWidgets('Sprint renders optionsJson text and confidence-as-submit', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);
    final q = rust_api.QuestionDetailDto(
      id: 'Q1',
      topicId: 'coa.cache_mem',
      qType: 'MCQ',
      marks: 2,
      negMarks: -0.6667,
      expectedSecs: 165,
      sourceLabel: 'GATE CS-2026-S2 Q1',
      year: 2026,
      answerSource: 'OFFICIAL',
      gradeable: true,
      deprecated2027: false,
      promptAst: '[{"t":"paragraph","inlines":[{"t":"text","v":"Cache Q1"}]}]',
      optionsJson:
          '["64 KB data, 18 KB tag","64 KB data, 2.25 KB tag","32 KB, 2.25 KB","128 KB, 4.5 KB"]',
      solutionAst: '[]',
    );
    final bridge = FakeGraterBridge(questions: {'Q1': q});
    final container = ProviderContainer(
      overrides: [bridgeProvider.overrideWithValue(bridge)],
    );
    addTearDown(container.dispose);
    container.read(dirtyTabsProvider.notifier).mark(0);
    container.read(dirtyTabsProvider.notifier).mark(3);
    await tester.pumpWidget(
      UncontrolledProviderScope(
        container: container,
        child: const MaterialApp(home: SprintRunnerScreen(questionIds: ['Q1'])),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('64 KB data, 18 KB tag'), findsOneWidget);
    await tester.tap(find.text('64 KB data, 18 KB tag'));
    await tester.pump();
    await tester.tap(find.text('Sure'));
    await tester.pumpAndSettle();
    expect(bridge.submissions.length, 1);
    expect(bridge.submissions.first.$3, 'SURE');
  });

  testWidgets('Desktop Sprint uses docked 1x4 A-D letter bar', (tester) async {
    tester.view.physicalSize = const Size(1280, 800);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);
    final q = rust_api.QuestionDetailDto(
      id: 'Q1',
      topicId: 'coa.cache_mem',
      qType: 'MCQ',
      marks: 2,
      negMarks: -0.6667,
      expectedSecs: 165,
      sourceLabel: 'GATE CS-2026-S2 Q1',
      year: 2026,
      answerSource: 'OFFICIAL',
      gradeable: true,
      deprecated2027: false,
      promptAst: '[{"t":"paragraph","inlines":[{"t":"text","v":"Cache Q1"}]}]',
      solutionAst: '[]',
    );
    final bridge = FakeGraterBridge(questions: {'Q1': q});
    await tester.pumpWidget(
      ProviderScope(
        overrides: [bridgeProvider.overrideWithValue(bridge)],
        child: const MaterialApp(home: SprintRunnerScreen(questionIds: ['Q1'])),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.byType(GraterBottomActionBar), findsOneWidget);
    for (final letter in ['A', 'B', 'C', 'D']) {
      expect(
        find.descendant(
          of: find.byType(GraterBottomActionBar),
          matching: find.text(letter),
        ),
        findsOneWidget,
      );
    }
    expect(find.text('Option A'), findsNothing);
    expect(find.text('Skip'), findsOneWidget);
  });

  testWidgets('Answer Review shows 2-col pick vs correct answer and FSRS', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);
    final q = rust_api.QuestionDetailDto(
      id: 'Q1',
      topicId: 'coa.cache_mem',
      qType: 'MCQ',
      marks: 2,
      negMarks: -0.6667,
      expectedSecs: 165,
      sourceLabel: 'GATE CS-2026-S2 Q1',
      year: 2026,
      answerSource: 'OFFICIAL',
      gradeable: true,
      deprecated2027: false,
      promptAst: '[{"t":"paragraph","inlines":[{"t":"text","v":"Cache Q1"}]}]',
      solutionAst:
          '[{"t":"paragraph","inlines":[{"t":"text","v":"Divide bits by 8"}]}]',
    );
    const verdict = rust_api.AttemptVerdictDto(
      attemptId: 'a1',
      isCorrect: false,
      isSkipped: false,
      scoreDelta: -0.67,
      fsrsRating: 1,
      falseMastery: true,
      nextIntervalDays: 1,
      nextDueMs: 0,
      correctAnswerDisplay: 'Option B',
    );
    await tester.pumpWidget(
      MaterialApp(
        home: AnswerReviewScreen(
          question: q,
          verdict: verdict,
          confidence: 'SURE',
          userSelectionLabel: 'Option A',
          elapsedMs: 44000,
          index: 2,
          total: 12,
          topicTitle: 'Cache & Memory Hierarchy',
          assetLoader: (id) async => kTestPngBytes,
          assetCache: AstAssetCache(),
          onTag: (_) async {},
          onNext: () {},
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('Answer Review'), findsOneWidget);
    expect(find.text('Your pick · Sure'), findsOneWidget);
    expect(find.text('Option A'), findsOneWidget);
    expect(find.text('Correct answer'), findsOneWidget);
    expect(find.text('Option B'), findsOneWidget);
    expect(find.text('Trap breakdown'), findsOneWidget);
    await tester.scrollUntilVisible(find.text('Next due: 1.0d (Reset)'), 400);
    expect(find.text('Next due: 1.0d (Reset)'), findsOneWidget);
    await tester.tap(find.text('View prompt'));
    await tester.pumpAndSettle();
    expect(find.text('Cache Q1'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('Restored user prefs apply budget, theme and stopwatch toggle', (
    tester,
  ) async {
    final container = ProviderContainer(
      overrides: [
        budgetMinsProvider.overrideWith(() => IntSettingNotifier(90)),
        themeModeProvider.overrideWith(() => ThemeModeNotifier(ThemeMode.dark)),
        showStopwatchProvider.overrideWith(() => BoolSettingNotifier(false)),
      ],
    );
    addTearDown(container.dispose);
    await tester.pumpWidget(
      UncontrolledProviderScope(container: container, child: const GraterApp()),
    );
    await tester.pumpAndSettle();
    final app = tester.widget<MaterialApp>(find.byType(MaterialApp));
    expect(app.themeMode, ThemeMode.dark);
    expect(container.read(budgetMinsProvider), 90);
    expect(find.text('00:00'), findsNothing);
  });

  testWidgets('Sprint stopwatch obeys toggle and emits haptic/sound cues', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);
    final taps = <String>[];
    final fakePlatform = PlatformServices(
      extractor: createDefaultPlatformServices().extractor,
      feedback: _RecordingFeedback(taps),
      backupStorage: createDefaultPlatformServices().backupStorage,
      resolveDbPaths: createDefaultPlatformServices().resolveDbPaths,
    );

    final q = rust_api.QuestionDetailDto(
      id: 'Q1',
      topicId: 'coa.cache_mem',
      qType: 'MCQ',
      marks: 2,
      negMarks: -0.6667,
      expectedSecs: 165,
      sourceLabel: 'GATE Q1',
      year: 2026,
      answerSource: 'OFFICIAL',
      gradeable: true,
      deprecated2027: false,
      promptAst: '[{"t":"paragraph","inlines":[{"t":"text","v":"Cache Q1"}]}]',
      solutionAst: '[]',
    );
    final bridge = FakeGraterBridge(questions: {'Q1': q});
    final container = ProviderContainer(
      overrides: [
        bridgeProvider.overrideWithValue(bridge),
        platformServicesProvider.overrideWithValue(fakePlatform),
        soundEnabledProvider.overrideWith(() => BoolSettingNotifier(true)),
        showStopwatchProvider.overrideWith(() => BoolSettingNotifier(false)),
      ],
    );
    addTearDown(container.dispose);
    await tester.pumpWidget(
      UncontrolledProviderScope(
        container: container,
        child: const MaterialApp(home: SprintRunnerScreen(questionIds: ['Q1'])),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('00:00'), findsNothing);
    // Before selecting an option, Skip is shown and confidence submit pills are hidden.
    expect(find.widgetWithText(OutlinedButton, 'Skip'), findsOneWidget);
    expect(find.text('Sure'), findsNothing);
    await tester.tap(find.text('A'));
    await tester.pumpAndSettle();
    expect(taps, contains('haptic:tap'));
    expect(taps, contains('sound:tap'));
    await tester.tap(find.widgetWithText(FilledButton, 'Sure'));
    await tester.pumpAndSettle();
    expect(taps, contains('sound:success'));
    expect(bridge.startedSessions.length, 1);
  });

  testWidgets('FocusSubjects waits for async prefs before enabling Save', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);
    final bridge = FakeGraterBridge();
    final container = ProviderContainer(
      overrides: [
        bridgeProvider.overrideWithValue(bridge),
        userPrefsProvider.overrideWith((ref) async {
          await Future<void>.delayed(const Duration(milliseconds: 150));
          return {'focus_subjects': '["coa","alg","algo"]'};
        }),
      ],
    );
    addTearDown(container.dispose);
    await tester.pumpWidget(
      UncontrolledProviderScope(
        container: container,
        child: const MaterialApp(home: FocusSubjectsScreen()),
      ),
    );
    await tester.pump();
    final saveBtn = find.widgetWithText(FilledButton, 'Save focus subjects');
    expect(tester.widget<FilledButton>(saveBtn).onPressed, isNull);
    await tester.pump(const Duration(milliseconds: 250));
    await tester.pumpAndSettle();
    expect(tester.widget<FilledButton>(saveBtn).onPressed, isNotNull);
    await tester.tap(saveBtn);
    await tester.pumpAndSettle();
    expect(
      jsonDecode(bridge.userPrefs['focus_subjects']!) as List<dynamic>,
      equals(['alg', 'coa']),
    );
  });

  test('decodeJsonStringPref handles quoted and legacy values', () {
    expect(decodeJsonStringPref('"dark"'), 'dark');
    expect(decodeJsonStringPref('dark'), 'dark');
    expect(decodeJsonStringPref(null), isNull);
    expect(decodeJsonStringPref(''), isNull);
  });

  test('kSubjectOptions covers all 11 syllabus domains', () {
    expect(kSubjectOptions.map((s) => s.$1).toSet(), const {
      'alg',
      'cd',
      'cn',
      'coa',
      'db',
      'dl',
      'em',
      'ga',
      'os',
      'pds',
      'toc',
    });
  });

  testWidgets('SprintSummarySheet uses actual marks and retention', (
    tester,
  ) async {
    const v1 = rust_api.AttemptVerdictDto(
      attemptId: 'a1',
      isCorrect: true,
      isSkipped: false,
      scoreDelta: 1.0,
      fsrsRating: 3,
      falseMastery: false,
      nextIntervalDays: 2.5,
      nextDueMs: 0,
      correctAnswerDisplay: 'Option B',
    );
    const v2 = rust_api.AttemptVerdictDto(
      attemptId: 'a2',
      isCorrect: false,
      isSkipped: false,
      scoreDelta: -0.67,
      fsrsRating: 1,
      falseMastery: true,
      nextIntervalDays: 0.5,
      nextDueMs: 0,
      correctAnswerDisplay: 'Option C',
    );
    int? tappedIndex;
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SprintSummarySheet(
            verdicts: const [v1, v2],
            reviews: const [
              SprintReview(
                topicTitle: 'Quant',
                qType: 'MCQ',
                confidence: 'SURE',
                marks: 1,
                verdict: v1,
              ),
              SprintReview(
                topicTitle: 'Cache',
                qType: 'MCQ',
                confidence: 'SURE',
                marks: 2,
                verdict: v2,
              ),
            ],
            elapsedMs: 120000,
            targetRetention: 0.96,
            onClose: () {},
            onViewProgress: () {},
            onReviewIndex: (i) => tappedIndex = i,
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('0.33 / 3 marks'), findsOneWidget);
    expect(find.textContaining('96% FSRS target retention'), findsOneWidget);
    expect(find.text('Wrong'), findsOneWidget);
    expect(find.text('False mastery'), findsOneWidget);
    expect(find.text('1 reset'), findsOneWidget);
    expect(find.text('Reset: 0.5d'), findsOneWidget);
    await tester.tap(find.text('Cache'));
    await tester.pumpAndSettle();
    expect(tappedIndex, 1);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'MistakesHistoryScreen dedupes Re-drill, preserves chip counts, and previews single row',
    (tester) async {
      final bridge = FakeGraterBridge(
        questions: {
          'Q1': const rust_api.QuestionDetailDto(
            id: 'Q1',
            topicId: 'coa.cache_mem',
            qType: 'MCQ',
            marks: 2,
            negMarks: -0.67,
            expectedSecs: 120,
            sourceLabel: 'GATE Q1',
            year: 2026,
            answerSource: 'OFFICIAL',
            gradeable: true,
            deprecated2027: false,
            promptAst:
                '[{"t":"paragraph","inlines":[{"t":"text","v":"Mistake Q1"}]}]',
            solutionAst: '[]',
          ),
        },
        mistakes: [
          rust_api.MistakeRowDto(
            attemptId: 'a1',
            itemId: 'Q1',
            topicId: 'coa.cache_mem',
            topicTitle: 'Cache',
            sourceLabel: 'Q1',
            qType: 'MCQ',
            scoreDelta: -0.67,
            confidence: 'SURE',
            errorTag: 'CONCEPT_GAP',
            elapsedMs: 1000,
            attemptedAtMs: DateTime.now().millisecondsSinceEpoch - 3600000,
            falseMastery: true,
          ),
          rust_api.MistakeRowDto(
            attemptId: 'a2',
            itemId: 'Q1',
            topicId: 'coa.cache_mem',
            topicTitle: 'Cache',
            sourceLabel: 'Q1',
            qType: 'MCQ',
            scoreDelta: -0.67,
            confidence: 'GUESS',
            errorTag: 'MISREAD',
            elapsedMs: 1000,
            attemptedAtMs: DateTime.now().millisecondsSinceEpoch - 1800000,
            falseMastery: false,
          ),
        ],
      );
      final container = ProviderContainer(
        overrides: [bridgeProvider.overrideWithValue(bridge)],
      );
      addTearDown(container.dispose);
      await tester.pumpWidget(
        UncontrolledProviderScope(
          container: container,
          child: MaterialApp(
            home: Builder(
              builder: (ctx) => Scaffold(
                body: ElevatedButton(
                  onPressed: () => Navigator.of(ctx).push<void>(
                    MaterialPageRoute<void>(
                      builder: (_) => const MistakesHistoryScreen(),
                    ),
                  ),
                  child: const Text('Open Mistakes'),
                ),
              ),
            ),
          ),
        ),
      );
      await tester.tap(find.text('Open Mistakes'));
      await tester.pumpAndSettle();
      expect(find.byType(MistakesHistoryScreen), findsOneWidget);

      // Filter chips retain truthful window counts even when filtered.
      await tester.tap(find.text('Concept (1)'));
      await tester.pumpAndSettle();
      expect(find.text('All (2)'), findsOneWidget);
      expect(find.text('Misread (1)'), findsOneWidget);

      // Single row tap opens read-only QuestionViewerScreen (not Sprint).
      await tester.tap(find.text('Q1'));
      await tester.pumpAndSettle();
      expect(find.byType(QuestionViewerScreen), findsOneWidget);
      expect(find.text('Mistake Q1'), findsOneWidget);
      await tester.tap(find.byTooltip('Back to Mistakes'));
      await tester.pumpAndSettle();

      // Clear filter and tap Practice -> dedupes repeated Q1 into ['Q1'].
      await tester.tap(find.text('All (2)'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Practice'));
      await tester.pumpAndSettle();
      expect(find.byType(MistakesHistoryScreen), findsNothing);
      expect(container.read(sprintOriginTabProvider), 3);
      expect(container.read(sprintQueueProvider), ['Q1']);
    },
  );

  testWidgets('FocusSubjectsScreen shows error and Retry on load failure', (
    tester,
  ) async {
    final container = ProviderContainer(
      overrides: [
        userPrefsProvider.overrideWith((_) => Future.error(StateError('boom'))),
      ],
    );
    addTearDown(container.dispose);
    await tester.pumpWidget(
      UncontrolledProviderScope(
        container: container,
        child: const MaterialApp(home: FocusSubjectsScreen()),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.textContaining('boom'), findsOneWidget);
    expect(find.widgetWithText(FilledButton, 'Retry'), findsOneWidget);
  });

  testWidgets(
    'BootstrapLoadingScreen uses horizontal LinearProgressIndicator',
    (tester) async {
      await tester.pumpWidget(
        MaterialApp(
          theme: graterTheme(Brightness.light),
          home: const BootstrapLoadingScreen(),
        ),
      );
      expect(find.text('grater'), findsOneWidget);
      expect(find.byType(LinearProgressIndicator), findsOneWidget);
      expect(find.byType(CircularProgressIndicator), findsNothing);
      expect(find.text('Preparing offline question bank…'), findsNothing);
    },
  );

  testWidgets('GraterCard disables animation duration when reducedMotion on', (
    tester,
  ) async {
    await tester.pumpWidget(
      MaterialApp(
        theme: graterTheme(Brightness.light),
        home: MediaQuery(
          data: const MediaQueryData(disableAnimations: true),
          child: Scaffold(
            body: Column(
              children: [
                GraterCard(
                  onTap: () {},
                  animate: true,
                  pressScale: true,
                  child: const Text('Animated card'),
                ),
                const GraterCard(child: Text('Static card')),
              ],
            ),
          ),
        ),
      ),
    );
    final anim = tester.widget<AnimatedContainer>(
      find.byType(AnimatedContainer),
    );
    expect(anim.duration, Duration.zero);
    final scale = tester.widget<AnimatedScale>(find.byType(AnimatedScale));
    expect(scale.duration, Duration.zero);
    expect(find.byType(AnimatedContainer), findsOneWidget);
    expect(find.byType(AnimatedScale), findsOneWidget);
  });

  testWidgets(
    'TodayScreen uses responsive display scale without card wrapper',
    (tester) async {
      final bridge = FakeGraterBridge(
        examDate: '2027-02-07',
        dailyPlan: const rust_api.DailyPlanDto(
          daysToExam: 43,
          targetRetention: 0.90,
          budgetMins: 60,
          totalEstMins: 10,
          items: [],
        ),
      );
      tester.view.physicalSize = const Size(1280, 800);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.reset);

      await tester.pumpWidget(
        ProviderScope(
          overrides: [bridgeProvider.overrideWithValue(bridge)],
          child: const GraterApp(),
        ),
      );
      await tester.pumpAndSettle();
      expect(
        tester.widget<NavigationRail>(find.byType(NavigationRail)).minWidth,
        80,
      );
      final desktopHero = tester.widget<Text>(find.text('43 days to GATE CS'));
      expect(desktopHero.style?.fontSize, 36);
      expect(
        find.ancestor(
          of: find.text('43 days to GATE CS'),
          matching: find.byType(GraterCard),
        ),
        findsNothing,
      );

      tester.view.physicalSize = const Size(390, 844);
      await tester.pumpAndSettle();
      expect(find.text('43 days to GATE CS'), findsOneWidget);
      final mobileHero = tester.widget<Text>(find.text('43 days to GATE CS'));
      expect(mobileHero.style?.fontSize, 30);
    },
  );

  testWidgets(
    'MistakesHistoryScreen Clear filter CTA clears tag and preserves unfiltered counts',
    (tester) async {
      setViewport(tester, const Size(390, 844));
      final bridge = FakeGraterBridge(
        mistakes: [
          rust_api.MistakeRowDto(
            attemptId: 'a1',
            itemId: 'Q1',
            topicId: 'coa.cache_mem',
            topicTitle: 'Cache',
            sourceLabel: 'GATE Q1',
            qType: 'MCQ',
            scoreDelta: -0.67,
            confidence: 'SURE',
            errorTag: 'CONCEPT_GAP',
            elapsedMs: 1000,
            attemptedAtMs: DateTime.now().millisecondsSinceEpoch - 3600000,
            falseMastery: true,
          ),
        ],
        sprintHistory: const [
          rust_api.SprintHistoryRowDto(
            sessionId: 's1',
            mode: 'DAILY_SPRINT',
            startedAtMs: 1766100000000,
            finishedAtMs: 1766101000000,
            totalScore: 1.0,
            negBleed: 0.0,
            totalQuestions: 2,
            correct: 1,
            skipped: 1,
            wrong: 0,
            elapsedMs: 60000,
          ),
        ],
      );
      final container = await pumpGrater(
        tester,
        const MistakesHistoryScreen(),
        bridge: bridge,
      );
      expect(find.text('1 logged in 14d'), findsOneWidget);
      expect(find.text('Mistakes'), findsOneWidget);

      await tester.scrollUntilVisible(
        find.text('Misread (0)'),
        100,
        scrollable: find.byWidgetPredicate(
          (w) => w is Scrollable && w.axisDirection == AxisDirection.right,
        ),
      );
      await tester.tap(find.text('Misread (0)'));
      await tester.pumpAndSettle();

      // Header and segment labels remain unfiltered when a chip filter yields 0 rows.
      expect(find.text('1 logged in 14d'), findsOneWidget);
      expect(find.text('Mistakes'), findsOneWidget);
      expect(find.text('No mistakes match this filter'), findsOneWidget);
      expect(find.widgetWithText(FilledButton, 'Clear filter'), findsOneWidget);
      expect(find.text('Start first sprint'), findsNothing);

      await tester.tap(find.widgetWithText(FilledButton, 'Clear filter'));
      await tester.pumpAndSettle();
      expect(container.read(mistakeTagFilterProvider), isNull);
      expect(find.text('GATE Q1'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('StartupErrorScreen renders inside caller MaterialApp', (
    tester,
  ) async {
    await tester.pumpWidget(
      MaterialApp(
        theme: graterTheme(Brightness.light),
        home: const StartupErrorScreen(error: 'db init failed'),
      ),
    );
    expect(find.text('Could not open local study store'), findsOneWidget);
    expect(find.textContaining('db init failed'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });
}

class _RecordingFeedback implements FeedbackService {
  final List<String> events;
  _RecordingFeedback(this.events);

  @override
  Future<void> tap() async => events.add('haptic:tap');

  @override
  Future<void> success() async => events.add('haptic:success');

  @override
  Future<void> playSound(String name) async => events.add('sound:$name');
}

class _OnboardingHost extends StatefulWidget {
  const _OnboardingHost();

  @override
  State<_OnboardingHost> createState() => _OnboardingHostState();
}

class _OnboardingHostState extends State<_OnboardingHost> {
  bool _done = false;

  @override
  Widget build(BuildContext context) {
    return _done
        ? const AppShell()
        : OnboardingFlow(onFinished: () => setState(() => _done = true));
  }
}

class _FakeBackupStorage implements BackupStorage {
  final String? Function() _nextPicked;
  String? lastSavedJson;
  final List<String> deletedTempPaths = [];
  final Set<String> _ownedTempDirs = {};

  _FakeBackupStorage(this._nextPicked);

  @override
  Future<String> createTempExportPath({required String fileName}) async {
    final dir = Directory.systemTemp.createTempSync('grater-test-export-');
    _ownedTempDirs.add(dir.path);
    return '${dir.path}${Platform.pathSeparator}$fileName';
  }

  @override
  Future<String?> saveBackupFile({
    required String fileName,
    required String sourcePath,
  }) async {
    lastSavedJson = File(sourcePath).readAsStringSync();
    return '/tmp/$fileName';
  }

  @override
  Future<PickedBackupFile?> pickBackupFile() async {
    final raw = _nextPicked();
    if (raw == null) return null;
    final dir = Directory.systemTemp.createTempSync('grater-test-import-');
    _ownedTempDirs.add(dir.path);
    final file = File('${dir.path}${Platform.pathSeparator}picked.json')
      ..writeAsStringSync(raw);
    return (path: file.path, isTemp: true);
  }

  @override
  Future<void> deleteTempFile(String path) async {
    deletedTempPaths.add(path);
    final file = File(path);
    if (file.existsSync()) file.deleteSync();
    final parent = file.parent;
    if (_ownedTempDirs.remove(parent.path) && parent.existsSync()) {
      parent.deleteSync(recursive: true);
    }
  }
}
