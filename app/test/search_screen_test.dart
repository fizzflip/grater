import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:grater/bridge/api.dart' as rust_api;
import 'package:grater/main.dart';
import 'package:grater/state/providers.dart';
import 'package:material_ui/material_ui.dart';

import 'fake_bridge.dart';

void main() {
  testWidgets(
    'SearchScreen debounces, guards stale results, and opens read-only hit in Sprint',
    (tester) async {
      final slowGate = Completer<List<rust_api.SearchHitDto>>();
      final fastGate = Completer<List<rust_api.SearchHitDto>>();
      final bridge = FakeGraterBridge(
        questions: {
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
      await tester.tap(find.text('Search'));
      await tester.pumpAndSettle();
      expect(
        find.text('Type keywords to search all 3,406 questions offline.'),
        findsOneWidget,
      );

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

      await tester.tap(find.text('Demand Paging'));
      await tester.pumpAndSettle();
      expect(find.text('Legacy paging hit'), findsOneWidget);
      expect(find.text('No verified official key — read-only'), findsOneWidget);

      // Done returns to the originating Search tab instead of Today.
      await tester.tap(find.widgetWithText(FilledButton, 'Done'));
      await tester.pumpAndSettle();
      expect(find.text('Sprint complete'), findsOneWidget);
      await tester.tap(find.text('Close summary'));
      await tester.pumpAndSettle();
      expect(container.read(tabIndexProvider), 2);
      expect(find.text('Demand Paging'), findsOneWidget);

      await tester.tap(find.byTooltip('Clear search'));
      await tester.pump();
      expect(find.byTooltip('Clear search'), findsNothing);
      expect(tester.takeException(), isNull);
    },
  );
}
