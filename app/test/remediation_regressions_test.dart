import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:grater/bridge/bridge.dart' as rust_api;
import 'package:grater/features/sprint/sprint_summary_sheet.dart';
import 'package:grater/state/providers.dart';
import 'package:grater/widgets/question_bookmark_note_bar.dart';
import 'package:material_ui/material_ui.dart';

import 'fake_bridge.dart';

class _DelayedBookmarkBridge extends FakeGraterBridge {
  _DelayedBookmarkBridge()
    : super(
        questions: {
          for (final id in ['q1', 'q2'])
            id: rust_api.QuestionDetailDto(
              id: id,
              topicId: 'coa.cache_mem',
              qType: 'MCQ',
              marks: 2,
              negMarks: -0.6667,
              expectedSecs: 165,
              answerSource: 'OFFICIAL',
              gradeable: true,
              sourceLabel: 'GATE 2025',
              year: 2025,
              deprecated2027: false,
              promptAst: '[]',
              solutionAst: '[]',
            ),
        },
      );

  final Map<String, Completer<void>> bookmarkGates = {};

  @override
  Future<void> setQuestionBookmark({
    required String itemId,
    required bool bookmarked,
  }) async {
    final gate = bookmarkGates[itemId];
    if (gate != null) await gate.future;
    await super.setQuestionBookmark(itemId: itemId, bookmarked: bookmarked);
  }
}

void main() {
  testWidgets(
    'SprintSummarySheet excludes skipped items from confidence calibration',
    (tester) async {
      final correctSure = rust_api.AttemptVerdictDto(
        attemptId: 'a1',
        isCorrect: true,
        isSkipped: false,
        scoreDelta: 2.0,
        correctAnswerDisplay: 'A',
        fsrsRating: 3,
        nextIntervalDays: 4.0,
        nextDueMs: 0,
        falseMastery: false,
      );
      final skippedSure = rust_api.AttemptVerdictDto(
        attemptId: 'a2',
        isCorrect: false,
        isSkipped: true,
        scoreDelta: 0.0,
        correctAnswerDisplay: 'B',
        fsrsRating: 3,
        nextIntervalDays: 2.0,
        nextDueMs: 0,
        falseMastery: false,
      );

      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: SprintSummarySheet(
              verdicts: [correctSure, skippedSure],
              reviews: [
                SprintReview(
                  topicTitle: 'Cache',
                  qType: 'MCQ',
                  confidence: 'SURE',
                  marks: 2,
                  verdict: correctSure,
                ),
                SprintReview(
                  topicTitle: 'Paging',
                  qType: 'MCQ',
                  confidence: 'SURE',
                  marks: 2,
                  verdict: skippedSure,
                ),
              ],
              elapsedMs: 90000,
              totalQuestions: 2,
              onClose: () {},
              onViewProgress: () {},
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      // Scroll to confidence calibration section inside the summary sheet.
      await tester.scrollUntilVisible(find.text('Confidence calibration'), 300);
      await tester.pumpAndSettle();
      expect(find.text('100% accuracy'), findsOneWidget);
      expect(find.text('1/1'), findsOneWidget);
      expect(find.textContaining('aligned'), findsNothing);
    },
  );

  testWidgets(
    'QuestionBookmarkNoteBar resets saving state and drops stale write when item changes',
    (tester) async {
      final bridge = _DelayedBookmarkBridge();
      final q1Gate = Completer<void>();
      bridge.bookmarkGates['q1'] = q1Gate;
      await bridge.setQuestionBookmark(itemId: 'q2', bookmarked: false);

      final itemId = ValueNotifier<String>('q1');
      addTearDown(itemId.dispose);

      await tester.pumpWidget(
        ProviderScope(
          overrides: [bridgeProvider.overrideWithValue(bridge)],
          child: MaterialApp(
            home: Scaffold(
              body: ValueListenableBuilder<String>(
                valueListenable: itemId,
                builder: (_, id, _) => QuestionBookmarkNoteBar(itemId: id),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      // Start a bookmark toggle on q1 that stays in flight.
      await tester.tap(find.text('Save'));
      await tester.pump();

      // Switch to q2 before q1 finishes; _saving must reset so q2 is interactive.
      itemId.value = 'q2';
      await tester.pumpAndSettle();
      final chipQ2 = tester.widget<FilterChip>(find.byType(FilterChip));
      expect(chipQ2.onSelected, isNotNull);
      expect(chipQ2.selected, isFalse);

      // Complete q1's delayed write; it must NOT flip q2's UI state.
      q1Gate.complete();
      await tester.pumpAndSettle();
      final chipAfter = tester.widget<FilterChip>(find.byType(FilterChip));
      expect(chipAfter.selected, isFalse);
    },
  );
}
