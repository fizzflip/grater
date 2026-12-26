import 'dart:convert';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:grater/bridge/api.dart' as rust_api;
import 'package:grater/features/mistakes_history_screen.dart';
import 'package:grater/features/sprint/answer_review_screen.dart';
import 'package:grater/features/sprint/sprint_runner_screen.dart';
import 'package:grater/render/ast_renderer.dart';
import 'package:grater/features/onboarding/onboarding_flow.dart';
import 'package:grater/features/settings/settings_screen.dart';
import 'package:grater/main.dart';
import 'package:grater/state/providers.dart';
import 'package:grater/theme/grater_theme.dart';
import 'package:grater/widgets/grater_widgets.dart';
import 'package:material_ui/material_ui.dart';

import 'fake_bridge.dart';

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

    await tester.pumpWidget(
      UncontrolledProviderScope(
        container: container,
        child: MaterialApp(home: _OnboardingHost(bridge: bridge)),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('Onboarding step 1 of 3'), findsOneWidget);
    expect(find.text('Revise GATE CS by marks per hour'), findsOneWidget);

    await tester.scrollUntilVisible(find.text('Set exam date'), 300);
    await tester.tap(find.text('Set exam date'));
    await tester.pumpAndSettle();
    expect(find.text('Onboarding step 2 of 3'), findsOneWidget);
    await tester.tap(find.text('60m'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Pick focus areas'));
    await tester.pumpAndSettle();
    expect(find.text('Which subjects feel shaky?'), findsOneWidget);

    await tester.scrollUntilVisible(find.text('Start revising'), 400);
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
    await tester.pumpWidget(
      UncontrolledProviderScope(
        container: container,
        child: MaterialApp(home: _OnboardingHost(bridge: bridge)),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Skip'));
    await tester.pumpAndSettle();
    expect(bridge.examDate, isNull);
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
      final container = ProviderContainer(
        overrides: [bridgeProvider.overrideWithValue(bridge)],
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

      await tester.tap(find.text('Sound effects'));
      await tester.pumpAndSettle();
      expect(bridge.userPrefs['sound_enabled'], 'true');

      await tester.scrollUntilVisible(find.text('Export JSON'), 300);
      await tester.tap(find.text('Export JSON'));
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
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
    expect(bridge.userPrefs.isEmpty, isTrue);
  });

  testWidgets('Mistakes & History shows tabs, filters and re-drill', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);

    final bridge = FakeGraterBridge(
      mistakes: [
        const rust_api.MistakeRowDto(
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
          attemptedAtMs: 1766100000000,
          falseMastery: true,
        ),
      ],
      sprintHistory: [
        const rust_api.SprintHistoryRowDto(
          sessionId: 's1',
          startedAtMs: 1766100000000,
          finishedAtMs: 1766101200000,
          totalScore: 6.67,
          negBleed: 0.67,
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

    await tester.pumpWidget(
      UncontrolledProviderScope(
        container: container,
        child: const MaterialApp(home: MistakesHistoryScreen()),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('Re-drill missed PYQs'), findsOneWidget);
    expect(find.text('CS-2026-S1-Q1 · FALSE MASTERY'), findsOneWidget);

    await tester.tap(find.text('Practice'));
    await tester.pumpAndSettle();
    expect(container.read(sprintQueueProvider), ['Q1']);

    await tester.tap(find.text('Sprint History'));
    await tester.pumpAndSettle();
    expect(
      find.textContaining('8 right · 2 skipped · 2 wrong'),
      findsOneWidget,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('Design tokens use Manrope and Indigo in both themes', (
    tester,
  ) async {
    final light = graterTheme(Brightness.light);
    final dark = graterTheme(Brightness.dark);
    expect(light.colorScheme.primary, const Color(0xFF24389C));
    expect(dark.colorScheme.primary, const Color(0xFFBAC3FF));
    expect(light.textTheme.bodyMedium?.fontFamily, GraterTokens.fontDisplay);
    expect(GraterTokens.mono().fontFamily, GraterTokens.fontMono);
    expect(GraterTokens.cropPaper, Colors.white);
  });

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
    await tester.pumpWidget(
      UncontrolledProviderScope(
        container: container,
        child: const MaterialApp(home: SprintRunnerScreen(questionIds: ['Q1'])),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('64 KB data, 18 KB tag'), findsOneWidget);
    await tester.tap(find.text('64 KB data, 18 KB tag'));
    await tester.tap(find.text('Sure'));
    await tester.pumpAndSettle();
    expect(bridge.submissions.length, 1);
    expect(bridge.submissions.first.$3, 'SURE');
  });

  testWidgets('Desktop Sprint uses two-column option grid', (tester) async {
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
    expect(find.byType(GraterCard), findsWidgets);
    expect(find.text('Option A'), findsOneWidget);
    expect(find.text('Option B'), findsOneWidget);
  });

  testWidgets('Answer Review shows trap breakdown and FSRS scheduling', (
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
    );
    await tester.pumpWidget(
      MaterialApp(
        home: AnswerReviewScreen(
          question: q,
          verdict: verdict,
          confidence: 'SURE',
          elapsedMs: 44000,
          index: 2,
          total: 12,
          topicTitle: 'Cache & Memory Hierarchy',
          assetLoader: (id) async => ('image/png', kTestPngBytes),
          assetCache: AstAssetCache(),
          onTag: (_) async {},
          onNext: () {},
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('Answer Review'), findsOneWidget);
    expect(find.text('Trap breakdown'), findsOneWidget);
    await tester.scrollUntilVisible(find.text('Next due: 1d (Reset)'), 400);
    expect(find.text('Next due: 1d (Reset)'), findsOneWidget);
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
    Haptics.overrideTap = () async => taps.add('haptic');
    Sounds.overridePlay = (name) async => taps.add('sound:$name');
    addTearDown(() {
      Haptics.overrideTap = null;
      Sounds.overridePlay = null;
    });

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
    await tester.tap(find.text('Option A'));
    await tester.pumpAndSettle();
    expect(taps, contains('haptic'));
    expect(taps, contains('sound:tap'));
    await tester.tap(find.text('Submit'));
    await tester.pumpAndSettle();
    expect(taps, contains('sound:success'));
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
          return {'focus_subjects': '["coa","algo"]'};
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
    final saveBtn = find.widgetWithText(FilledButton, 'Save subjects');
    expect(tester.widget<FilledButton>(saveBtn).onPressed, isNull);
    await tester.pump(const Duration(milliseconds: 250));
    await tester.pumpAndSettle();
    expect(tester.widget<FilledButton>(saveBtn).onPressed, isNotNull);
    await tester.tap(saveBtn);
    await tester.pumpAndSettle();
    expect(
      jsonDecode(bridge.userPrefs['focus_subjects']!) as List<dynamic>,
      containsAll(['coa', 'algo']),
    );
  });
}

class _OnboardingHost extends StatefulWidget {
  final GraterBridge bridge;
  const _OnboardingHost({required this.bridge});

  @override
  State<_OnboardingHost> createState() => _OnboardingHostState();
}

class _OnboardingHostState extends State<_OnboardingHost> {
  bool _done = false;

  @override
  Widget build(BuildContext context) {
    return ProviderScope(
      overrides: [bridgeProvider.overrideWithValue(widget.bridge)],
      child: _done
          ? const AppShell()
          : OnboardingFlow(onFinished: () => setState(() => _done = true)),
    );
  }
}
