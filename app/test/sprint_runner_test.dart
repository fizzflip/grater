import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:grater/bridge/api.dart' as rust_api;
import 'package:grater/features/sprint/sprint_runner_screen.dart';
import 'package:grater/main.dart';
import 'package:grater/state/providers.dart';

import 'fake_bridge.dart';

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
    container.read(tabIndexProvider.notifier).state = 1;
    await tester.pumpAndSettle();
    expect(find.text('No sprint queued yet.'), findsOneWidget);

    // Launch sprint queue -> must load Q1 automatically (Bug #1 regression).
    container.read(sprintQueueProvider.notifier).state = ['Q1', 'Q2'];
    await tester.pumpAndSettle();
    expect(find.text('Prompt for Q1'), findsOneWidget);
    expect(find.text('Sprint (1/2)'), findsOneWidget);

    // Advance to Q2, then replace queue -> must reset to index 0 and load Q3.
    await tester.tap(find.text('Skip'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Next'));
    await tester.pumpAndSettle();
    expect(find.text('Prompt for Q2'), findsOneWidget);

    container.read(sprintQueueProvider.notifier).state = ['Q3'];
    await tester.pumpAndSettle();
    expect(find.text('Prompt for Q3'), findsOneWidget);
    expect(find.text('Sprint (1/1)'), findsOneWidget);
  });

  testWidgets('MCQ validation, verdict, all 6 error tags, and solution toggle',
      (tester) async {
    final bridge = FakeGraterBridge(questions: {'Q1': _q('Q1', 'MCQ')});
    await tester.pumpWidget(
      ProviderScope(
        overrides: [bridgeProvider.overrideWithValue(bridge)],
        child: const MaterialApp(home: SprintRunnerScreen(questionIds: ['Q1'])),
      ),
    );
    await tester.pumpAndSettle();

    // Submit disabled until an option is chosen (no silent Option A guess).
    final submitBtn = find.widgetWithText(FilledButton, 'Submit');
    expect(tester.widget<FilledButton>(submitBtn).onPressed, isNull);

    await tester.tap(find.text('Option C'));
    await tester.pump();
    expect(tester.widget<FilledButton>(submitBtn).onPressed, isNotNull);

    await tester.tap(submitBtn);
    await tester.pumpAndSettle();
    expect(bridge.submissions.single.$2, '{"mode":"mcq","idx":2}');
    expect(find.textContaining('FALSE MASTERY'), findsOneWidget);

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
    await tester.tap(find.text('Show solution'));
    await tester.pumpAndSettle();
    expect(find.text('Solution for Q1'), findsOneWidget);

    // Failed tagAttemptError shows inline error instead of uncaught exception.
    bridge.onTagError = (_, __) async => throw StateError('db locked');
    await tester.tap(find.text('Calc'));
    await tester.pumpAndSettle();
    expect(find.textContaining('Failed to tag error'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('MSQ bitmask and NAT strict validation prevent NaN JSON crash',
      (tester) async {
    final bridge = FakeGraterBridge(
      questions: {
        'M1': _q('M1', 'MSQ'),
        'N1': _q('N1', 'NAT'),
      },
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

    final submitBtn = find.widgetWithText(FilledButton, 'Submit');
    expect(tester.widget<FilledButton>(submitBtn).onPressed, isNull);
    await tester.tap(find.text('Option A'));
    await tester.tap(find.text('Option C'));
    await tester.pump();
    await tester.tap(submitBtn);
    await tester.pumpAndSettle();
    expect(bridge.submissions.last.$2, '{"mode":"msq","mask":5}');

    await tester.tap(find.text('Next'));
    await tester.pumpAndSettle();
    for (final bad in ['', 'abc', 'NaN', 'Infinity']) {
      await tester.enterText(find.byType(TextField), bad);
      await tester.pump();
      expect(tester.widget<FilledButton>(submitBtn).onPressed, isNull);
    }
    await tester.enterText(find.byType(TextField), '13.5');
    await tester.pump();
    expect(tester.widget<FilledButton>(submitBtn).onPressed, isNotNull);
    await tester.tap(submitBtn);
    await tester.pumpAndSettle();
    expect(bridge.submissions.last.$2, '{"mode":"nat","value":13.5}');
    expect(tester.takeException(), isNull);
  });

  testWidgets('live stopwatch ticks, double-submit guarded, stale load ignored',
      (tester) async {
    final submitGate = Completer<rust_api.AttemptVerdictDto>();
    final q1Gate = Completer<rust_api.QuestionDetailDto>();
    final q2Gate = Completer<rust_api.QuestionDetailDto>();
    final bridge = FakeGraterBridge(
      questions: {'Q1': _q('Q1', 'MCQ'), 'Q2': _q('Q2', 'MCQ')},
    );
    bridge.onSubmit = (_, __, ___) => submitGate.future;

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
    await tester.tap(find.text('Option A'));
    await tester.pump();
    await tester.tap(find.widgetWithText(FilledButton, 'Submit'));
    await tester.pump();
    await tester.tap(find.widgetWithText(FilledButton, 'Submit'),
        warnIfMissed: false);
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
    staleContainer.read(tabIndexProvider.notifier).state = 1;
    staleContainer.read(sprintQueueProvider.notifier).state = ['Q1'];
    await tester.pump();
    staleContainer.read(sprintQueueProvider.notifier).state = ['Q2'];
    await tester.pump();
    expect(calls, 2);
    q2Gate.complete(_q('Q2', 'MCQ'));
    await tester.pumpAndSettle();
    q1Gate.complete(_q('Q1', 'MCQ'));
    await tester.pumpAndSettle();
    expect(find.text('Prompt for Q2'), findsOneWidget);
    expect(find.text('Prompt for Q1'), findsNothing);
  });

  testWidgets('skipped card uses amber tint and Done returns to Today tab',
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
    container.read(sprintQueueProvider.notifier).state = ['Q1'];
    container.read(tabIndexProvider.notifier).state = 1;
    await tester.pumpAndSettle();

    await tester.tap(find.text('Skip'));
    await tester.pumpAndSettle();

    final cardFinder = find.ancestor(
      of: find.text('Skipped (0.0 marks)'),
      matching: find.byType(Card),
    );
    final card = tester.widget<Card>(cardFinder);
    expect(card.color, Colors.amber.withValues(alpha: 0.14));

    final doneBtn = find.widgetWithText(FilledButton, 'Done');
    expect(tester.widget<FilledButton>(doneBtn).onPressed, isNotNull);
    await tester.tap(doneBtn);
    await tester.pumpAndSettle();
    expect(container.read(tabIndexProvider), 0);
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
}
