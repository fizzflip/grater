import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:grater/bridge/bridge.dart' as rust_api;
import 'package:grater/features/search/question_viewer_screen.dart';
import 'package:grater/features/search/search_screen.dart';
import 'package:grater/main.dart';
import 'package:grater/state/providers.dart';
import 'package:material_ui/material_ui.dart';

import 'fake_bridge.dart';

void main() {
  testWidgets(
    'SearchScreen pushes read-only QuestionViewerScreen without clobbering active Sprint',
    (tester) async {
      final slowGate = Completer<List<rust_api.SearchHitDto>>();
      final fastGate = Completer<List<rust_api.SearchHitDto>>();
      final bridge = FakeGraterBridge(
        topicTitles: const [
          rust_api.TopicTitleDto(id: 'coa.cache_mem', title: 'Cache Memory'),
        ],
        topicQuestionIds: {
          'coa.cache_mem': ['DRILL-1', 'DRILL-2'],
        },
        answers: {'CS-1995-Q1': 'Option B', 'CS-2025-Q1': null},
        questions: {
          'SPRINT-Q1': const rust_api.QuestionDetailDto(
            id: 'SPRINT-Q1',
            topicId: 'coa.cache_mem',
            qType: 'MCQ',
            marks: 2,
            negMarks: -0.6667,
            expectedSecs: 120,
            sourceLabel: 'GATE SPRINT Q1',
            year: 2025,
            answerSource: 'OFFICIAL',
            gradeable: true,
            deprecated2027: false,
            promptAst:
                '[{"t":"paragraph","inlines":[{"t":"text","v":"Active sprint prompt"}]}]',
            solutionAst: '[]',
          ),
          'CS-1995-Q1': const rust_api.QuestionDetailDto(
            id: 'CS-1995-Q1',
            topicId: 'coa.cache_mem',
            qType: 'MCQ',
            marks: null,
            negMarks: 0,
            expectedSecs: 90,
            sourceLabel: 'GATE 1995 Q1',
            year: 1995,
            answerSource: 'DERIVED',
            gradeable: false,
            deprecated2027: false,
            promptAst:
                '[{"t":"paragraph","inlines":[{"t":"text","v":"Legacy paging hit"}]}]',
            solutionAst:
                '[{"t":"paragraph","inlines":[{"t":"text","v":"Paging solution body"}]}]',
          ),
          'DRILL-1': const rust_api.QuestionDetailDto(
            id: 'DRILL-1',
            topicId: 'coa.cache_mem',
            qType: 'MCQ',
            marks: 2,
            negMarks: -0.6667,
            expectedSecs: 120,
            sourceLabel: 'DRILL 1',
            year: 2024,
            answerSource: 'OFFICIAL',
            gradeable: true,
            deprecated2027: false,
            promptAst:
                '[{"t":"paragraph","inlines":[{"t":"text","v":"Drill prompt 1"}]}]',
            solutionAst: '[]',
          ),
        },
      );
      final queries = <String>[];
      bridge.onSearch = (q, _) {
        queries.add(q);
        return q == 'old' ? slowGate.future : fastGate.future;
      };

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

      // Mount SearchScreen directly while an active Sprint session is seeded
      // so we verify QuestionViewerScreen leaves the active Sprint untouched
      // (and tapping Practice drill prompts to replace it).
      container.read(sprintQueueProvider.notifier).set(['SPRINT-Q1']);
      container
          .read(activeSprintSessionProvider.notifier)
          .set(
            const ActiveSprintSession(
              sessionId: 'sess-live',
              savedCount: 1,
              totalCount: 1,
            ),
          );
      container.read(tabIndexProvider.notifier).set(2); // Search tab
      await tester.pumpWidget(
        UncontrolledProviderScope(
          container: container,
          child: const MaterialApp(home: SearchScreen()),
        ),
      );
      await tester.pumpAndSettle();

      expect(find.text('Search offline corpus'), findsOneWidget);
      expect(find.textContaining('3,406 questions offline'), findsOneWidget);
      expect(find.byTooltip('Clear search'), findsNothing);
      await tester.enterText(find.byType(TextField), 'old');
      await tester.pump();
      // Clear icon updates synchronously without waiting for the 200ms debounce.
      expect(find.byTooltip('Clear search'), findsOneWidget);
      await tester.pump(const Duration(milliseconds: 220));
      await tester.enterText(find.byType(TextField), 'paging');
      await tester.pump(const Duration(milliseconds: 220));
      expect(queries, ['old', 'paging']);

      fastGate.complete(const [
        rust_api.SearchHitDto(
          entityType: 'QUESTION',
          entityId: 'CS-1995-Q1',
          topicId: 'coa.cache_mem',
          title: 'Demand Paging',
          snippet: 'page fault overhead',
        ),
      ]);
      await tester.pumpAndSettle();
      slowGate.complete(const [
        rust_api.SearchHitDto(
          entityType: 'QUESTION',
          entityId: 'STALE',
          topicId: 'ga.verbal',
          title: 'Stale Result',
          snippet: 'must not overwrite',
        ),
      ]);
      await tester.pumpAndSettle();

      expect(find.text('Demand Paging'), findsOneWidget);
      expect(find.text('Stale Result'), findsNothing);

      // Tapping hit pushes QuestionViewerScreen (never touches Sprint/FSRS/sessions).
      await tester.tap(find.text('Demand Paging'));
      await tester.pumpAndSettle();
      expect(find.byType(QuestionViewerScreen), findsOneWidget);
      expect(find.text('Legacy paging hit'), findsOneWidget);
      expect(find.text('No verified official key — read-only'), findsOneWidget);
      expect(bridge.submissions, isEmpty);
      expect(bridge.startedSessions, isEmpty);
      expect(bridge.getQuestionAnswerCalls, 0);

      // Lazy answer reveal fetches once, toggles Hide -> Show cleanly.
      await tester.tap(find.text('Show answer'));
      await tester.pumpAndSettle();
      expect(find.text('Option B'), findsOneWidget);
      expect(bridge.getQuestionAnswerCalls, 1);
      await tester.tap(find.text('Hide'));
      await tester.pumpAndSettle();
      expect(find.text('Option B'), findsNothing);
      await tester.tap(find.text('Show answer'));
      await tester.pumpAndSettle();
      expect(bridge.getQuestionAnswerCalls, 1);

      // Collapsible solution reveals AST without mutating FSRS.
      await tester.tap(find.text('Show'));
      await tester.pumpAndSettle();
      expect(find.text('Paging solution body'), findsOneWidget);

      // Active Sprint state must be completely untouched.
      expect(container.read(sprintQueueProvider), ['SPRINT-Q1']);
      expect(
        container.read(activeSprintSessionProvider)?.sessionId,
        'sess-live',
      );
      expect(container.read(tabIndexProvider), 2);

      // Back returns straight to Search query and results.
      await tester.tap(find.byTooltip('Back to Search'));
      await tester.pumpAndSettle();
      expect(find.byType(QuestionViewerScreen), findsNothing);
      expect(find.text('Demand Paging'), findsOneWidget);

      // Open viewer again and test guarded "Practice <topic> drill":
      // Cancel leaves active sprint & viewer intact.
      await tester.tap(find.text('Demand Paging'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Practice Cache Memory drill'));
      await tester.pumpAndSettle();
      expect(find.text('Replace active sprint?'), findsOneWidget);
      await tester.tap(find.text('Keep current'));
      await tester.pumpAndSettle();
      expect(find.byType(QuestionViewerScreen), findsOneWidget);
      expect(bridge.finishedSessions, isEmpty);
      expect(container.read(sprintQueueProvider), ['SPRINT-Q1']);

      // Replace finalizes the old session, pops viewer, and starts the drill.
      await tester.tap(find.text('Practice Cache Memory drill'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Replace sprint'));
      await tester.pumpAndSettle();
      expect(bridge.finishedSessions, ['sess-live']);
      expect(find.byType(QuestionViewerScreen), findsNothing);
      expect(container.read(tabIndexProvider), 2);
      expect(container.read(sprintQueueProvider), ['DRILL-1', 'DRILL-2']);

      // Clear active sprint queue and verify clear button behavior.
      container.read(sprintQueueProvider.notifier).set(const []);
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Clear search'));
      await tester.pump();
      expect(find.byTooltip('Clear search'), findsNothing);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('SearchScreen reports unsupported entityType gracefully', (
    tester,
  ) async {
    final bridge = FakeGraterBridge()
      ..onSearch = (_, _) async => const [
        rust_api.SearchHitDto(
          entityType: 'CONCEPT',
          entityId: 'c1',
          topicId: 'os.mem',
          title: 'Virtual Memory',
          snippet: 'concept note',
        ),
      ];
    await tester.pumpWidget(
      ProviderScope(
        overrides: [bridgeProvider.overrideWithValue(bridge)],
        child: const GraterApp(),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Search'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'virtual');
    await tester.pump(const Duration(milliseconds: 250));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Virtual Memory'));
    await tester.pumpAndSettle();
    expect(find.text('Unsupported search result: CONCEPT'), findsOneWidget);
    expect(find.byType(QuestionViewerScreen), findsNothing);
  });

  testWidgets(
    'QuestionViewerScreen handles null answer key and load error with Retry',
    (tester) async {
      var attempts = 0;
      final bridge = FakeGraterBridge(answers: {'Q1': null})
        ..onGetDetail = (id) async {
          attempts++;
          if (attempts == 1) throw StateError('disk read failed');
          return const rust_api.QuestionDetailDto(
            id: 'Q1',
            topicId: 'ga.verbal',
            qType: 'MCQ',
            marks: 1,
            negMarks: -0.33,
            expectedSecs: 60,
            sourceLabel: 'GATE Q1',
            year: 2020,
            answerSource: 'OFFICIAL',
            gradeable: false,
            deprecated2027: false,
            promptAst:
                '[{"t":"paragraph","inlines":[{"t":"text","v":"Recovered Q1"}]}]',
            solutionAst: '[]',
          );
        };
      await tester.pumpWidget(
        ProviderScope(
          overrides: [bridgeProvider.overrideWithValue(bridge)],
          child: const MaterialApp(
            home: QuestionViewerScreen(
              questionId: 'Q1',
              topicId: 'ga.verbal',
              topicTitle: 'Verbal Aptitude',
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.textContaining('disk read failed'), findsOneWidget);
      await tester.tap(find.widgetWithText(FilledButton, 'Retry'));
      await tester.pumpAndSettle();
      expect(find.text('Recovered Q1'), findsOneWidget);
      await tester.tap(find.text('Show answer'));
      await tester.pumpAndSettle();
      expect(find.text('No verified answer key'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );
}
