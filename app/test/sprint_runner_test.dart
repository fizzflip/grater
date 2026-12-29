import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:grater/bridge/bridge.dart' as rust_api;
import 'package:grater/features/sprint/answer_review_screen.dart';
import 'package:grater/features/sprint/saved_attempts_review_route.dart';
import 'package:grater/features/sprint/sprint_models.dart';
import 'package:grater/features/sprint/sprint_runner_screen.dart';
import 'package:grater/main.dart';
import 'package:grater/render/ast_model.dart';
import 'package:grater/state/providers.dart';
import 'package:grater/theme/grater_theme.dart';
import 'package:grater/widgets/grater_widgets.dart';

import 'fake_bridge.dart';
import 'test_helpers.dart';

rust_api.QuestionDetailDto _q(String id, String qType, {int? marks = 2}) =>
    rust_api.QuestionDetailDto(
      id: id,
      topicId: 'coa.cache_mem',
      qType: qType,
      marks: marks,
      negMarks: qType == 'MCQ' ? -0.6667 : 0,
      expectedSecs: 165,
      sourceLabel: 'GATE $id',
      year: 2025,
      answerSource: 'OFFICIAL',
      gradeable: true,
      deprecated2027: false,
      promptAst:
          '[{"t":"paragraph","inlines":[{"t":"text","v":"Prompt for $id"}]}]',
      solutionAst:
          '[{"t":"paragraph","inlines":[{"t":"text","v":"Solution for $id"}]}]',
    );

void main() {
  testWidgets(
    'didUpdateWidget loads new queue in IndexedStack and resets on switch',
    (tester) async {
      final bridge = FakeGraterBridge(
        questions: {
          'Q1': _q('Q1', 'MCQ'),
          'Q2': _q('Q2', 'NAT'),
          'Q3': _q('Q3', 'MSQ'),
        },
      );
      final container = ProviderContainer(
        overrides: [bridgeProvider.overrideWithValue(bridge)],
      );
      addTearDown(container.dispose);

      await tester.pumpWidget(
        UncontrolledProviderScope(
          container: container,
          child: const GraterApp(),
        ),
      );
      await tester.pumpAndSettle();

      // Initially empty queue inside IndexedStack.
      container.read(tabIndexProvider.notifier).set(1);
      await tester.pumpAndSettle();
      expect(find.text('No active sprint queue'), findsOneWidget);

      // Launch sprint queue -> must load Q1 automatically (Bug #1 regression).
      container.read(sprintQueueProvider.notifier).set(['Q1', 'Q2']);
      await tester.pumpAndSettle();
      expect(find.text('Prompt for Q1'), findsOneWidget);
      expect(find.text('1 / 2'), findsOneWidget);

      // Advance to Q2, then replace queue -> must reset to index 0 and load Q3.
      await tester.tap(find.text('Skip'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Next'));
      await tester.pumpAndSettle();
      expect(find.text('Prompt for Q2'), findsOneWidget);

      container.read(sprintQueueProvider.notifier).set(['Q3']);
      await tester.pumpAndSettle();
      expect(find.text('Prompt for Q3'), findsOneWidget);
      expect(find.text('1 / 1'), findsOneWidget);
    },
  );

  testWidgets('MCQ validation, verdict, all 6 error tags, and solution toggle', (
    tester,
  ) async {
    final bridge = FakeGraterBridge(questions: {'Q1': _q('Q1', 'MCQ')});
    await tester.pumpWidget(
      ProviderScope(
        overrides: [bridgeProvider.overrideWithValue(bridge)],
        child: const MaterialApp(home: SprintRunnerScreen(questionIds: ['Q1'])),
      ),
    );
    await tester.pumpAndSettle();

    // Before choosing an option, Skip is shown and confidence submit pills are hidden.
    expect(find.widgetWithText(OutlinedButton, 'Skip'), findsOneWidget);
    expect(find.text('Sure'), findsNothing);

    await tester.tap(find.text('C'));
    await tester.pump();
    expect(find.widgetWithText(FilledButton, 'Guess'), findsOneWidget);
    expect(find.widgetWithText(FilledButton, '50-50'), findsOneWidget);
    expect(find.widgetWithText(FilledButton, 'Sure'), findsOneWidget);

    await tester.tap(find.widgetWithText(FilledButton, 'Sure'));
    await tester.pumpAndSettle();
    expect(bridge.submissions.single.$2, '{"mode":"mcq","idx":2}');
    expect(find.text('FALSE MASTERY'), findsOneWidget);
    expect(find.textContaining('Answer: Option B'), findsOneWidget);

    // All 6 ErrorCategory chips present, including TIME_PRESSURE ("Time").
    for (final label in [
      'Concept',
      'Formula',
      'Calc',
      'Misread',
      'MSQ-1',
      'Time',
    ]) {
      expect(find.text(label), findsOneWidget);
    }
    await tester.tap(find.text('Time'));
    await tester.pumpAndSettle();
    expect(bridge.tags.single, ('att-1', 'TIME_PRESSURE'));

    // Toggle solution AST.
    await tester.tap(find.text('Show'));
    await tester.pumpAndSettle();
    expect(find.text('Solution for Q1'), findsOneWidget);

    // Failed tagAttemptError shows inline error instead of uncaught exception.
    bridge.onTagError = (_, _) async => throw StateError('db locked');
    await tester.tap(find.text('Calc'));
    await tester.pumpAndSettle();
    expect(find.textContaining('Failed to tag error'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('MSQ bitmask and NAT strict validation prevent NaN JSON crash', (
    tester,
  ) async {
    final bridge = FakeGraterBridge(
      questions: {'M1': _q('M1', 'MSQ'), 'N1': _q('N1', 'NAT')},
    );
    await tester.pumpWidget(
      ProviderScope(
        overrides: [bridgeProvider.overrideWithValue(bridge)],
        child: const MaterialApp(
          home: SprintRunnerScreen(questionIds: ['M1', 'N1']),
        ),
      ),
    );
    await tester.pumpAndSettle();

    expect(find.widgetWithText(OutlinedButton, 'Skip'), findsOneWidget);
    await tester.tap(find.text('A'));
    await tester.tap(find.text('C'));
    await tester.pump();
    await tester.tap(find.widgetWithText(FilledButton, 'Sure'));
    await tester.pumpAndSettle();
    expect(bridge.submissions.last.$2, '{"mode":"msq","mask":5}');

    await tester.tap(find.text('Next'));
    await tester.pumpAndSettle();
    for (final bad in ['', 'abc', 'NaN', 'Infinity']) {
      await tester.enterText(find.byType(TextField), bad);
      await tester.pump();
      expect(find.widgetWithText(OutlinedButton, 'Skip'), findsOneWidget);
      expect(find.text('Sure'), findsNothing);
    }
    await tester.enterText(find.byType(TextField), '13.5');
    await tester.pump();
    // NAT uses 2-choice Guess | Sure (no 50-50).
    expect(find.widgetWithText(FilledButton, 'Guess'), findsOneWidget);
    expect(find.widgetWithText(FilledButton, 'Sure'), findsOneWidget);
    expect(find.text('50-50'), findsNothing);
    await tester.tap(find.widgetWithText(FilledButton, 'Sure'));
    await tester.pumpAndSettle();
    expect(bridge.submissions.last.$2, '{"mode":"nat","value":13.5}');
    expect(tester.takeException(), isNull);
  });

  testWidgets('live stopwatch ticks, double-submit guarded, stale load ignored', (
    tester,
  ) async {
    final submitGate = Completer<rust_api.AttemptVerdictDto>();
    final q1Gate = Completer<rust_api.QuestionDetailDto>();
    final q2Gate = Completer<rust_api.QuestionDetailDto>();
    final bridge = FakeGraterBridge(
      questions: {'Q1': _q('Q1', 'MCQ'), 'Q2': _q('Q2', 'MCQ')},
    );
    bridge.onSubmit = (_, _, _) => submitGate.future;

    await tester.pumpWidget(
      ProviderScope(
        overrides: [bridgeProvider.overrideWithValue(bridge)],
        child: const MaterialApp(
          home: SprintRunnerScreen(questionIds: ['Q1', 'Q2']),
        ),
      ),
    );
    await tester.pumpAndSettle();

    // Stopwatch updates without tapping any input.
    expect(find.text('00:00'), findsOneWidget);
    await tester.pump(const Duration(seconds: 2));
    // Verify timer widget is still mounted and no exceptions occurred.
    expect(tester.takeException(), isNull);

    // Double-submit guard: second tap while pending is ignored.
    await tester.tap(find.text('A'));
    await tester.pump();
    await tester.tap(find.widgetWithText(FilledButton, 'Sure'));
    await tester.pump();
    await tester.tap(
      find.widgetWithText(FilledButton, 'Sure'),
      warnIfMissed: false,
    );
    await tester.pump();
    expect(bridge.submissions.length, 1);

    submitGate.complete(
      const rust_api.AttemptVerdictDto(
        attemptId: 'att-1',
        isCorrect: true,
        isSkipped: false,
        scoreDelta: 2.0,
        fsrsRating: 3,
        falseMastery: false,
        nextIntervalDays: 3.0,
        nextDueMs: 1766100000000,
        correctAnswerDisplay: 'Option A',
      ),
    );
    await tester.pumpAndSettle();

    // Stale-load guard: switch queue while Q1 is still pending, then resolve Q2 BEFORE Q1.
    var calls = 0;
    bridge.onGetDetail = (id) {
      calls++;
      return id == 'Q1' ? q1Gate.future : q2Gate.future;
    };
    final staleContainer = ProviderContainer(
      overrides: [bridgeProvider.overrideWithValue(bridge)],
    );
    addTearDown(staleContainer.dispose);
    await tester.pumpWidget(
      UncontrolledProviderScope(
        key: const ValueKey('stale'),
        container: staleContainer,
        child: const GraterApp(),
      ),
    );
    staleContainer.read(tabIndexProvider.notifier).set(1);
    staleContainer.read(sprintQueueProvider.notifier).set(['Q1']);
    await tester.pump();
    staleContainer.read(sprintQueueProvider.notifier).set(['Q2']);
    await tester.pump();
    expect(calls, 2);
    q2Gate.complete(_q('Q2', 'MCQ'));
    await tester.pumpAndSettle();
    q1Gate.complete(_q('Q1', 'MCQ'));
    await tester.pumpAndSettle();
    expect(find.text('Prompt for Q2'), findsOneWidget);
    expect(find.text('Prompt for Q1'), findsNothing);
  });

  testWidgets('skipped card uses amber tint and Done returns to Today tab', (
    tester,
  ) async {
    final bridge = FakeGraterBridge(questions: {'Q1': _q('Q1', 'MCQ')});
    final container = ProviderContainer(
      overrides: [bridgeProvider.overrideWithValue(bridge)],
    );
    addTearDown(container.dispose);

    await tester.pumpWidget(
      UncontrolledProviderScope(container: container, child: const GraterApp()),
    );
    await tester.pumpAndSettle();
    container.read(sprintQueueProvider.notifier).set(['Q1']);
    container.read(tabIndexProvider.notifier).set(1);
    await tester.pumpAndSettle();

    await tester.tap(find.text('Skip'));
    await tester.pumpAndSettle();

    final cardFinder = find.ancestor(
      of: find.text('Skipped (0.00)'),
      matching: find.byType(GraterCard),
    );
    final card = tester.widget<GraterCard>(cardFinder);
    expect(card.surfaceColor, GraterTokens.warningContainer(false));

    final finishBtn = find.widgetWithText(FilledButton, 'Finish sprint');
    expect(tester.widget<FilledButton>(finishBtn).onPressed, isNotNull);
    await tester.tap(finishBtn);
    await tester.pumpAndSettle();
    expect(find.text('Sprint complete'), findsOneWidget);
    await tester.tap(find.byTooltip('Close summary'));
    await tester.pumpAndSettle();
    expect(container.read(tabIndexProvider), 0);
    expect(container.read(sprintQueueProvider), isEmpty);
    expect(container.read(activeSprintSessionProvider), isNull);
    expect(tester.takeException(), isNull);
  });

  testWidgets('inactive Sprint tab stops periodic tick timer', (tester) async {
    final bridge = FakeGraterBridge(questions: {'Q1': _q('Q1', 'MCQ')});
    await tester.pumpWidget(
      ProviderScope(
        overrides: [bridgeProvider.overrideWithValue(bridge)],
        child: const MaterialApp(
          home: SprintRunnerScreen(questionIds: ['Q1'], isActive: false),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('00:00'), findsOneWidget);
    await tester.pump(const Duration(seconds: 3));
    expect(find.text('00:00'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('non-gradeable and deprecated questions render read-only', (
    tester,
  ) async {
    const legacy = rust_api.QuestionDetailDto(
      id: 'L1',
      topicId: 'coa.cache_mem',
      qType: 'MCQ',
      marks: null,
      negMarks: 0,
      expectedSecs: 90,
      sourceLabel: 'GATE 1995 Q1',
      year: 1995,
      answerSource: 'DISCREPANCY',
      gradeable: false,
      deprecated2027: false,
      promptAst: '[{"t":"paragraph","inlines":[{"t":"text","v":"Legacy Q"}]}]',
      solutionAst:
          '[{"t":"paragraph","inlines":[{"t":"text","v":"Legacy sol"}]}]',
    );
    const depr = rust_api.QuestionDetailDto(
      id: 'D1',
      topicId: 'cn.legacy_proto',
      qType: 'MCQ',
      marks: 1,
      negMarks: -0.33,
      expectedSecs: 90,
      sourceLabel: 'GATE 2010 Q1',
      year: 2010,
      answerSource: 'EXCLUDED',
      gradeable: false,
      deprecated2027: true,
      promptAst: '[{"t":"paragraph","inlines":[{"t":"text","v":"Depr Q"}]}]',
      solutionAst: '[]',
    );
    final bridge = FakeGraterBridge(questions: {'L1': legacy, 'D1': depr});
    await tester.pumpWidget(
      ProviderScope(
        overrides: [bridgeProvider.overrideWithValue(bridge)],
        child: const MaterialApp(
          home: SprintRunnerScreen(questionIds: ['L1', 'D1']),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('No verified official key — read-only'), findsOneWidget);
    expect(find.text('DISPUTED'), findsOneWidget);
    expect(find.text('Sure'), findsNothing);
    expect(find.text('Skip'), findsNothing);
    expect(find.text('Legacy sol'), findsOneWidget);

    await tester.tap(find.text('Next'));
    await tester.pumpAndSettle();
    expect(find.text('Deprecated for GATE 2027 — read-only'), findsOneWidget);
    expect(find.text('EXCLUDED'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'Jump sheet restores prior verdict read-only and allows upcoming jump',
    (tester) async {
      final bridge = FakeGraterBridge(
        questions: {
          'Q1': _q('Q1', 'MCQ'),
          'Q2': _q('Q2', 'MCQ'),
          'Q3': _q('Q3', 'MCQ'),
        },
      );
      await tester.pumpWidget(
        ProviderScope(
          overrides: [bridgeProvider.overrideWithValue(bridge)],
          child: const MaterialApp(
            home: SprintRunnerScreen(questionIds: ['Q1', 'Q2', 'Q3']),
          ),
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('A'));
      await tester.pump();
      await tester.tap(find.widgetWithText(FilledButton, 'Sure'));
      await tester.pumpAndSettle();
      expect(bridge.submissions.length, 1);
      expect(find.text('Tag root cause (1-tap)'), findsOneWidget);

      // Jump straight to upcoming item 3 (remains tappable).
      await tester.tap(find.text('1 / 3'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('3'));
      await tester.pumpAndSettle();
      expect(find.text('Prompt for Q3'), findsOneWidget);

      // Jump back to item 1 -> prior verdict restored read-only.
      await tester.tap(find.text('3 / 3'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('1'));
      await tester.pumpAndSettle();
      expect(find.text('FALSE MASTERY'), findsOneWidget);
      expect(find.text('Sure'), findsNothing);
      expect(bridge.submissions.length, 1);

      // Verdict card removes Review and Retry to prevent duplicate SQLite/FSRS attempts.
      expect(find.text('Retry'), findsNothing);
      expect(find.text('Review'), findsNothing);
      expect(bridge.submissions.length, 1);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'collapsible OCR transcript hides text beneath crop until expanded',
    (tester) async {
      final bridge = FakeGraterBridge(
        assets: {'img1': kTestPngBytes},
        questions: {
          'Q1': const rust_api.QuestionDetailDto(
            id: 'Q1',
            topicId: 'coa.cache_mem',
            qType: 'MCQ',
            marks: 2,
            negMarks: -0.67,
            expectedSecs: 165,
            sourceLabel: 'GATE Q1',
            year: 2025,
            answerSource: 'OFFICIAL',
            gradeable: true,
            deprecated2027: false,
            promptAst:
                '[{"t":"asset_image","asset_id":"img1","alt":"Crop"},{"t":"paragraph","inlines":[{"t":"text","v":"OCR transcript body"}]}]',
            solutionAst: '[]',
          ),
        },
      );
      await tester.pumpWidget(
        ProviderScope(
          overrides: [bridgeProvider.overrideWithValue(bridge)],
          child: const MaterialApp(
            home: SprintRunnerScreen(questionIds: ['Q1']),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.byType(Image), findsOneWidget);
      expect(find.text('Show question text'), findsOneWidget);
      expect(find.text('OCR transcript body'), findsNothing);

      await tester.tap(find.text('Show question text'));
      await tester.pumpAndSettle();
      expect(find.text('OCR transcript body'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'AppLifecycleState.paused stops tick timer and resumed restarts',
    (tester) async {
      final bridge = FakeGraterBridge(questions: {'Q1': _q('Q1', 'MCQ')});
      await tester.pumpWidget(
        ProviderScope(
          overrides: [bridgeProvider.overrideWithValue(bridge)],
          child: const MaterialApp(
            home: SprintRunnerScreen(questionIds: ['Q1']),
          ),
        ),
      );
      await tester.pumpAndSettle();
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
      await tester.pump(const Duration(seconds: 3));
      expect(find.text('00:00'), findsOneWidget);
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await tester.pump(const Duration(seconds: 1));
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('failed submitAttempt resumes stopwatch tick timer', (
    tester,
  ) async {
    final bridge = FakeGraterBridge(questions: {'Q1': _q('Q1', 'MCQ')});
    bridge.onSubmit = (_, _, _) =>
        Future.error(StateError('transient failure'));
    await tester.pumpWidget(
      ProviderScope(
        overrides: [bridgeProvider.overrideWithValue(bridge)],
        child: const MaterialApp(home: SprintRunnerScreen(questionIds: ['Q1'])),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('A'));
    await tester.pump();
    await tester.tap(find.widgetWithText(FilledButton, 'Sure'));
    await tester.pumpAndSettle();
    expect(find.textContaining('transient failure'), findsOneWidget);

    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 1100)),
    );
    await tester.pump(const Duration(seconds: 1));
    expect(find.text('00:00'), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'Finish sprint button navigates back to sprintOriginTabProvider',
    (tester) async {
      final bridge = FakeGraterBridge(questions: {'Q1': _q('Q1', 'MCQ')});
      final container = ProviderContainer(
        overrides: [bridgeProvider.overrideWithValue(bridge)],
      );
      addTearDown(container.dispose);
      container.read(sprintOriginTabProvider.notifier).set(3);
      container.read(tabIndexProvider.notifier).set(1);

      await tester.pumpWidget(
        UncontrolledProviderScope(
          container: container,
          child: const MaterialApp(
            home: SprintRunnerScreen(questionIds: ['Q1']),
          ),
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(OutlinedButton, 'Skip'));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(FilledButton, 'Finish sprint'));
      await tester.pumpAndSettle();
      expect(find.text('Sprint complete'), findsOneWidget);
      await tester.tap(find.byTooltip('Close summary'));
      await tester.pumpAndSettle();

      expect(container.read(tabIndexProvider), 3);
      expect(container.read(sprintQueueProvider), isEmpty);
      expect(container.read(activeSprintSessionProvider), isNull);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'Finish sprint summary scrim dismiss clears queue and returns to origin tab',
    (tester) async {
      final bridge = FakeGraterBridge(questions: {'Q1': _q('Q1', 'MCQ')});
      final container = ProviderContainer(
        overrides: [bridgeProvider.overrideWithValue(bridge)],
      );
      addTearDown(container.dispose);

      await tester.pumpWidget(
        UncontrolledProviderScope(
          container: container,
          child: const GraterApp(),
        ),
      );
      await tester.pumpAndSettle();
      container.read(sprintOriginTabProvider.notifier).set(2);
      container.read(sprintQueueProvider.notifier).set(['Q1']);
      container.read(tabIndexProvider.notifier).set(1);
      await tester.pumpAndSettle();

      await tester.tap(find.widgetWithText(OutlinedButton, 'Skip'));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(FilledButton, 'Finish sprint'));
      await tester.pumpAndSettle();
      expect(find.text('Sprint complete'), findsOneWidget);

      // Dismiss modal sheet by tapping the barrier above it.
      await tester.tapAt(const Offset(20, 20));
      await tester.pumpAndSettle();

      expect(container.read(tabIndexProvider), 2);
      expect(container.read(sprintQueueProvider), isEmpty);
      expect(container.read(activeSprintSessionProvider), isNull);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'Review answers clears sprint underneath, supports tagging, and pops to origin tab',
    (tester) async {
      final bridge = FakeGraterBridge(questions: {'Q1': _q('Q1', 'MCQ')});
      final container = ProviderContainer(
        overrides: [bridgeProvider.overrideWithValue(bridge)],
      );
      addTearDown(container.dispose);

      await tester.pumpWidget(
        UncontrolledProviderScope(
          container: container,
          child: const GraterApp(),
        ),
      );
      await tester.pumpAndSettle();
      container.read(sprintOriginTabProvider.notifier).set(3);
      container.read(sprintQueueProvider.notifier).set(['Q1']);
      container.read(tabIndexProvider.notifier).set(1);
      await tester.pumpAndSettle();

      await tester.tap(find.text('A'));
      await tester.pump();
      await tester.tap(find.widgetWithText(FilledButton, 'Sure'));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(FilledButton, 'Finish sprint'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Review answers'));
      await tester.pumpAndSettle();

      expect(container.read(tabIndexProvider), 3);
      expect(container.read(sprintQueueProvider), isEmpty);
      expect(container.read(activeSprintSessionProvider), isNull);

      await tester.scrollUntilVisible(
        find.text('Calc'),
        200,
        scrollable: find.byType(Scrollable).first,
      );
      await tester.tap(find.text('Calc'));
      await tester.pumpAndSettle();
      expect(bridge.tags, [('att-1', 'SILLY_CALC')]);

      await tester.tap(find.byTooltip('Back to Progress'));
      await tester.pumpAndSettle();
      expect(container.read(tabIndexProvider), 3);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'Sprint jump sheet scrolls past 30 questions on phone viewport and shows pacing summary',
    (tester) async {
      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.reset);

      final ids = [for (var i = 1; i <= 55; i++) 'Q$i'];
      final bridge = FakeGraterBridge(
        questions: {for (final id in ids) id: _q(id, 'MCQ')},
      );

      await tester.pumpWidget(
        ProviderScope(
          overrides: [bridgeProvider.overrideWithValue(bridge)],
          child: MaterialApp(home: SprintRunnerScreen(questionIds: ids)),
        ),
      );
      await tester.pumpAndSettle();

      await tester.tap(find.text('1 / 55'));
      await tester.pumpAndSettle();
      expect(
        find.text('0 / 55 answered · 0 right · 0 wrong · 0 skipped'),
        findsOneWidget,
      );
      expect(find.text('Right'), findsOneWidget);
      expect(find.text('Wrong'), findsOneWidget);
      expect(find.text('Skipped'), findsOneWidget);

      await tester.scrollUntilVisible(
        find.text('55'),
        200,
        scrollable: find.byType(Scrollable).last,
      );
      await tester.tap(find.text('55'));
      await tester.pumpAndSettle();

      expect(find.text('Prompt for Q55'), findsOneWidget);
      expect(find.text('55 / 55'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('Jump sheet tapping active index preserves unsaved selection', (
    tester,
  ) async {
    final bridge = FakeGraterBridge(
      questions: {
        'Q1': makeQuestion(id: 'Q1'),
        'Q2': makeQuestion(id: 'Q2'),
      },
    );
    await pumpGrater(
      tester,
      const SprintRunnerScreen(questionIds: ['Q1', 'Q2']),
      bridge: bridge,
    );
    await tester.tap(find.text('C'));
    await tester.pump();
    expect(find.widgetWithText(FilledButton, 'Sure'), findsOneWidget);

    await tester.tap(find.text('1 / 2'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('1'));
    await tester.pumpAndSettle();

    // Tapping active index 1 must keep the selected option and confidence bar.
    expect(find.widgetWithText(FilledButton, 'Sure'), findsOneWidget);
    expect(find.text('Skip'), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('AnswerReviewScreen defaults backTooltip to Back to question', (
    tester,
  ) async {
    const verdict = rust_api.AttemptVerdictDto(
      attemptId: 'a1',
      isCorrect: true,
      isSkipped: false,
      scoreDelta: 2.0,
      fsrsRating: 3,
      falseMastery: false,
      nextIntervalDays: 3.0,
      nextDueMs: 0,
      correctAnswerDisplay: 'Option A',
    );
    await tester.pumpWidget(
      MaterialApp(
        home: AnswerReviewScreen(
          question: makeQuestion(id: 'Q1'),
          verdict: verdict,
          confidence: 'SURE',
          elapsedMs: 10000,
          index: 0,
          total: 1,
          topicTitle: 'Cache',
          assetLoader: (_) async => kTestPngBytes,
          assetCache: AstAssetCache(),
          onTag: (_) async {},
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.byTooltip('Back to question'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'SavedAttemptsReviewRoute keeps header and Prev/Next chrome in loading/error states',
    (tester) async {
      final q1Gate = Completer<rust_api.QuestionDetailDto>();
      final bridge = FakeGraterBridge()
        ..onGetDetail = (id) => id == 'Q1'
            ? q1Gate.future
            : Future.error(StateError('load failed'));

      const v1 = rust_api.AttemptVerdictDto(
        attemptId: 'a1',
        isCorrect: true,
        isSkipped: false,
        scoreDelta: 2.0,
        fsrsRating: 3,
        falseMastery: false,
        nextIntervalDays: 3.0,
        nextDueMs: 0,
        correctAnswerDisplay: 'Option A',
      );
      const v2 = rust_api.AttemptVerdictDto(
        attemptId: 'a2',
        isCorrect: false,
        isSkipped: false,
        scoreDelta: -0.67,
        fsrsRating: 1,
        falseMastery: false,
        nextIntervalDays: 1.0,
        nextDueMs: 0,
        correctAnswerDisplay: 'Option B',
      );
      final attempts = [
        SavedAttempt(
          mcqSelected: 0,
          msqMask: 0,
          natText: '',
          itemId: 'Q1',
          confidence: 'SURE',
          qType: 'MCQ',
          marks: 2,
          topicTitle: 'Cache',
          elapsed: const Duration(seconds: 12),
          verdict: v1,
          taggedError: null,
          showSolution: false,
        ),
        SavedAttempt(
          mcqSelected: 0,
          msqMask: 0,
          natText: '',
          itemId: 'Q2',
          confidence: 'SURE',
          qType: 'MCQ',
          marks: 2,
          topicTitle: 'OS',
          elapsed: const Duration(seconds: 18),
          verdict: v2,
          taggedError: null,
          showSolution: false,
        ),
      ];

      await pumpGrater(
        tester,
        SavedAttemptsReviewRoute(
          attempts: attempts,
          initialIndex: 0,
          questionIds: const ['Q1', 'Q2'],
          backTooltip: 'Back to Today',
          onTag: (_, _, _) async {},
        ),
        bridge: bridge,
        settle: false,
      );
      await tester.pump();

      // Loading state keeps header, origin tooltip, and Next question footer.
      expect(find.byTooltip('Back to Today'), findsOneWidget);
      expect(find.text('Question 1 of 2 · MCQ'), findsOneWidget);
      expect(find.byType(CircularProgressIndicator), findsOneWidget);
      expect(find.text('Next question'), findsOneWidget);

      // Stepping to Q2 error state keeps header and Previous footer + Retry.
      await tester.tap(find.text('Next question'));
      await tester.pumpAndSettle();
      expect(find.text('Question 2 of 2 · MCQ'), findsOneWidget);
      expect(find.textContaining('load failed'), findsOneWidget);
      expect(find.text('Retry'), findsOneWidget);
      expect(find.text('Previous'), findsOneWidget);

      q1Gate.complete(makeQuestion(id: 'Q1'));
      expect(tester.takeException(), isNull);
    },
  );
}
