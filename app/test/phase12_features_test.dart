import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:grater/bridge/bridge.dart' as rust_api;
import 'package:grater/features/analytics/analytics_screen.dart';
import 'package:grater/features/mistakes_history/mistakes_history_screen.dart';
import 'package:grater/features/search/question_viewer_screen.dart';
import 'package:grater/features/search/search_screen.dart';
import 'package:grater/features/sprint/answer_review_screen.dart';
import 'package:grater/features/sprint/sprint_runner_screen.dart';
import 'package:grater/features/syllabus/syllabus_screen.dart';
import 'package:grater/features/syllabus/topic_pyq_sheet_screen.dart';
import 'package:grater/features/today/today_screen.dart';
import 'package:grater/render/ast_model.dart';
import 'package:grater/state/providers.dart';
import 'package:material_ui/material_ui.dart';

import 'fake_bridge.dart';

const _kCardAst =
    '[{"t":"callout","style":"formula","blocks":[{"t":"display_math","tex":"T=A-I-O"}]},'
    '{"t":"callout","style":"trap","blocks":[{"t":"paragraph","inlines":[{"t":"text","v":"Watch associativity"}]}]},'
    '{"t":"table","headers":[[{"t":"text","v":"Concept"}],[{"t":"text","v":"Detail"}]],'
    '"rows":[[[{"t":"text","v":"Direct"}],[{"t":"text","v":"k=1"}]]]}]';

void main() {
  testWidgets('Sprint keeps bookmark/note/quick-rev strictly post-submit', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);

    final bridge = FakeGraterBridge(
      questions: {
        'Q1': const rust_api.QuestionDetailDto(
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
          promptAst:
              '[{"t":"paragraph","inlines":[{"t":"text","v":"Cache tag question"}]}]',
          solutionAst: '[]',
        ),
      },
      topicCards: {
        'coa.cache_mem': const [
          rust_api.ConceptCardDto(
            id: 'c1',
            topicId: 'coa.cache_mem',
            cardCategory: 'TRAP',
            title: 'Tag split?',
            astJson: _kCardAst,
          ),
        ],
      },
    );

    await tester.pumpWidget(
      ProviderScope(
        overrides: [bridgeProvider.overrideWithValue(bridge)],
        child: const MaterialApp(home: SprintRunnerScreen(questionIds: ['Q1'])),
      ),
    );
    await tester.pumpAndSettle();

    // Anti-leak: none of the post-submit revision/note chrome may show before submit.
    expect(find.text('Save'), findsNothing);
    expect(find.text('Add note'), findsNothing);
    expect(find.text('Quick revision'), findsNothing);
    expect(find.text('Watch associativity'), findsNothing);

    // Submit via Skip -> post-submit actions expose bookmark/note + Quick revision.
    await tester.tap(find.text('Skip'));
    await tester.pumpAndSettle();
    expect(find.text('Save'), findsOneWidget);
    expect(find.text('Add note'), findsOneWidget);
    expect(find.text('Quick revision'), findsOneWidget);

    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(bridge.annotations['Q1']?.isBookmarked, isTrue);

    await tester.tap(find.text('Quick revision'));
    await tester.pumpAndSettle();
    // Compact row shows card title + cue; tapping opens full concept card sheet.
    expect(find.text('Tag split?'), findsOneWidget);
    await tester.tap(find.text('Tag split?'));
    await tester.pumpAndSettle();
    expect(find.text('Watch associativity'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'SyllabusScreen lists active/deprecated and filters Topic PYQ sheet',
    (tester) async {
      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.reset);

      final bridge = FakeGraterBridge(
        syllabusProgress: const [
          rust_api.TopicProgressDto(
            id: 'coa.cache_mem',
            domain: 'coa',
            title: 'Cache & Memory Hierarchy',
            csWeight: 3.0,
            deprecated2027: false,
            recallPct: 80.0,
            mastered: true,
            seenN: 5,
            totalN: 40,
            gradeableN: 20,
            dueN: 2,
            prereqIds: ['dl.num_rep'],
            unlockIds: ['os.virt_mem'],
            weakPrereqIds: ['dl.num_rep'],
            cardCount: 3,
          ),
          rust_api.TopicProgressDto(
            id: 'coa.mag_disk',
            domain: 'coa',
            title: 'Magnetic Disks (Deprecated)',
            csWeight: 0.0,
            deprecated2027: true,
            recallPct: 0.0,
            mastered: false,
            seenN: 0,
            totalN: 10,
            gradeableN: 0,
            dueN: 0,
            prereqIds: [],
            unlockIds: [],
            weakPrereqIds: [],
            cardCount: 0,
          ),
        ],
        topicQuestions: {
          'coa.cache_mem': const [
            rust_api.TopicQuestionRowDto(
              id: 'CS-2025-Q1',
              qType: 'MCQ',
              marks: 2,
              year: 2025,
              sourceLabel: 'GATE CS-2025 Q1',
              searchTitle: 'Tag bits in 4-way cache',
              gradeable: true,
              deprecated2027: false,
              repeatOf: 'CS-2012-Q64',
              attempted: true,
              lastCorrect: false,
              isDue: true,
              isBookmarked: true,
              hasNote: false,
            ),
            rust_api.TopicQuestionRowDto(
              id: 'CS-2005-Q1',
              qType: 'descriptive',
              marks: null,
              year: 2005,
              sourceLabel: 'GATE CS-2005 Q1',
              searchTitle: 'Old descriptive cache Q',
              gradeable: false,
              deprecated2027: false,
              repeatOf: null,
              attempted: false,
              lastCorrect: null,
              isDue: false,
              isBookmarked: false,
              hasNote: false,
            ),
          ],
        },
      );

      await tester.pumpWidget(
        ProviderScope(
          overrides: [bridgeProvider.overrideWithValue(bridge)],
          child: const MaterialApp(home: SyllabusScreen()),
        ),
      );
      await tester.pumpAndSettle();

      expect(find.text('1/1 active topics mastered'), findsOneWidget);
      expect(find.text('3 cards'), findsOneWidget);
      expect(find.text('2 due'), findsOneWidget);
      expect(find.text('1 weak prereq'), findsOneWidget);
      expect(find.text('Deprecated 2027 · 10 archived PYQs'), findsOneWidget);

      await tester.tap(find.text('Cache & Memory Hierarchy'));
      await tester.pumpAndSettle();
      expect(find.byType(TopicPyqSheetScreen), findsOneWidget);
      expect(find.text('Tag bits in 4-way cache'), findsOneWidget);
      expect(find.text('Old descriptive cache Q'), findsOneWidget);
      expect(find.text('Repeated from CS-2012-Q64'), findsOneWidget);

      await tester.tap(find.text('2020–2026'));
      await tester.pumpAndSettle();
      expect(find.text('Tag bits in 4-way cache'), findsOneWidget);
      expect(find.text('Old descriptive cache Q'), findsNothing);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('SearchScreen filters Cards and opens concept card sheet', (
    tester,
  ) async {
    final bridge =
        FakeGraterBridge(
            topicTitles: const [
              rust_api.TopicTitleDto(
                id: 'coa.cache_mem',
                title: 'Cache & Memory Hierarchy',
              ),
            ],
            topicCards: {
              'coa.cache_mem': const [
                rust_api.ConceptCardDto(
                  id: 'card_1',
                  topicId: 'coa.cache_mem',
                  cardCategory: 'FORMULA_CLOZE',
                  title: 'How do I split a physical address?',
                  astJson: _kCardAst,
                ),
              ],
            },
          )
          ..onSearch = (_, _) async => const [
            rust_api.SearchHitDto(
              entityType: 'QUESTION',
              entityId: 'Q1',
              topicId: 'coa.cache_mem',
              title: 'Cache question hit',
              snippet: 'tag index offset',
            ),
            rust_api.SearchHitDto(
              entityType: 'CARD',
              entityId: 'card_1',
              topicId: 'coa.cache_mem',
              title: 'How do I split a physical address?',
              snippet: 'Sets = C / (k * B)',
            ),
          ];

    await tester.pumpWidget(
      ProviderScope(
        overrides: [bridgeProvider.overrideWithValue(bridge)],
        child: const MaterialApp(home: SearchScreen()),
      ),
    );
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'cache');
    await tester.pump(const Duration(milliseconds: 250));
    await tester.pumpAndSettle();

    expect(find.text('Cache question hit'), findsOneWidget);
    expect(find.text('How do I split a physical address?'), findsOneWidget);

    await tester.tap(find.text('Cards (1)'));
    await tester.pumpAndSettle();
    expect(find.text('Cache question hit'), findsNothing);
    expect(find.text('How do I split a physical address?'), findsOneWidget);

    await tester.tap(find.text('How do I split a physical address?'));
    await tester.pumpAndSettle();
    expect(find.text('FORMULA'), findsOneWidget);
    expect(find.text('Core formula'), findsOneWidget);
    expect(find.text('Watch associativity'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('Mistakes Due now filter, Saved segment, and repeat_of badge', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);

    final nowMs = DateTime.now().millisecondsSinceEpoch;
    final bridge = FakeGraterBridge(
      dueItemIds: {'Q_DUE'},
      mistakes: [
        rust_api.MistakeRowDto(
          attemptId: 'a1',
          itemId: 'Q_DUE',
          topicId: 'coa.cache_mem',
          topicTitle: 'Cache',
          sourceLabel: 'CS-2025-Q1',
          qType: 'MCQ',
          scoreDelta: -0.67,
          confidence: 'SURE',
          errorTag: 'CONCEPT_GAP',
          elapsedMs: 1000,
          attemptedAtMs: nowMs - 3600000,
          falseMastery: true,
        ),
        rust_api.MistakeRowDto(
          attemptId: 'a2',
          itemId: 'Q_LATER',
          topicId: 'coa.cache_mem',
          topicTitle: 'Cache',
          sourceLabel: 'CS-2024-Q2',
          qType: 'MCQ',
          scoreDelta: -0.33,
          confidence: 'GUESS',
          errorTag: 'MISREAD',
          elapsedMs: 1000,
          attemptedAtMs: nowMs - 1800000,
          falseMastery: false,
        ),
      ],
      annotations: {
        'Q_DUE': const rust_api.QuestionAnnotationDto(
          itemId: 'Q_DUE',
          isBookmarked: true,
          noteText: 'Always halve index bits',
          updatedAtMs: 1766100000000,
        ),
      },
      questions: {
        'Q_DUE': const rust_api.QuestionDetailDto(
          id: 'Q_DUE',
          topicId: 'coa.cache_mem',
          qType: 'MCQ',
          marks: 2,
          negMarks: -0.67,
          expectedSecs: 120,
          sourceLabel: 'CS-2025-Q1',
          year: 2025,
          answerSource: 'OFFICIAL',
          gradeable: true,
          deprecated2027: false,
          repeatOf: 'CS-1992-Q28',
          promptAst:
              '[{"t":"paragraph","inlines":[{"t":"text","v":"Due prompt"}]}]',
          solutionAst: '[]',
        ),
      },
    );

    await tester.pumpWidget(
      ProviderScope(
        overrides: [bridgeProvider.overrideWithValue(bridge)],
        child: const MaterialApp(home: MistakesHistoryScreen()),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('CS-2025-Q1'), findsOneWidget);
    expect(find.text('CS-2024-Q2'), findsOneWidget);

    await tester.tap(find.text('Due now (1)'));
    await tester.pumpAndSettle();
    expect(find.text('CS-2025-Q1'), findsOneWidget);
    expect(find.text('CS-2024-Q2'), findsNothing);
    expect(find.text('Re-drill due'), findsOneWidget);

    await tester.tap(find.text('Saved'));
    await tester.pumpAndSettle();
    expect(find.text('Always halve index bits'), findsOneWidget);
    await tester.tap(find.text('CS-2025-Q1'));
    await tester.pumpAndSettle();
    expect(find.byType(QuestionViewerScreen), findsOneWidget);
    expect(find.text('Repeated from CS-1992-Q28'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('Today phase anchor and Analytics checkpoint comparison', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);

    final bridge = FakeGraterBridge(
      checkpoints: const [
        rust_api.DiagnosticCheckpointDto(
          checkpointId: 'cp-2',
          label: 'Day 7 checkpoint',
          isBaseline: false,
          createdAtMs: 1766700000000,
          attemptsN: 40,
          totalBleed: 1.0,
          accuracyPct: 72.0,
          falseMasteryHits: 1,
          meanRecallPct: 60.0,
          topicsMastered: 6,
          topicsTotal: 54,
          recommendedDetox: rust_api.DetoxPrescriptionDto.speedLadder,
          subjects: [],
        ),
        rust_api.DiagnosticCheckpointDto(
          checkpointId: 'cp-1',
          label: 'Baseline',
          isBaseline: true,
          createdAtMs: 1766100000000,
          attemptsN: 10,
          totalBleed: 3.0,
          accuracyPct: 50.0,
          falseMasteryHits: 4,
          meanRecallPct: 20.0,
          topicsMastered: 1,
          topicsTotal: 54,
          recommendedDetox: rust_api.DetoxPrescriptionDto.skipDiscipline,
          subjects: [],
        ),
      ],
    );

    await tester.pumpWidget(
      ProviderScope(
        overrides: [bridgeProvider.overrideWithValue(bridge)],
        child: const MaterialApp(home: TodayScreen()),
      ),
    );
    await tester.pumpAndSettle();
    expect(
      find.text('6/54 active topics mastered · Day 7 checkpoint'),
      findsOneWidget,
    );

    await tester.pumpWidget(
      ProviderScope(
        overrides: [bridgeProvider.overrideWithValue(bridge)],
        child: const MaterialApp(home: AnalyticsScreen()),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('Syllabus & Coverage'), findsNothing);
    expect(find.text('Weekly checkpoint drill'), findsNothing);
    expect(find.textContaining('Baseline'), findsWidgets);
    expect(find.text('+40.0%'), findsOneWidget);
    expect(find.text('-2.0m'), findsOneWidget);

    await tester.tap(find.text('Save checkpoint'));
    await tester.pumpAndSettle();
    expect(find.byType(AlertDialog), findsOneWidget);
    await tester.enterText(find.byType(TextField), 'Mock 1');
    await tester.tap(find.widgetWithText(FilledButton, 'Save'));
    await tester.pumpAndSettle();
    expect(bridge.checkpoints.length, 3);
    expect(bridge.checkpoints.first.label, 'Mock 1');
    expect(tester.takeException(), isNull);
  });

  testWidgets('AnswerReviewScreen displays repeat_of badge', (tester) async {
    await tester.pumpWidget(
      MaterialApp(
        home: AnswerReviewScreen(
          question: const rust_api.QuestionDetailDto(
            id: 'CS-1994-Q73',
            topicId: 'coa.cache_mem',
            qType: 'MCQ',
            marks: 2,
            negMarks: -0.67,
            expectedSecs: 120,
            sourceLabel: 'GATE CS-1994 Q73',
            year: 1994,
            answerSource: 'OFFICIAL',
            gradeable: true,
            deprecated2027: false,
            repeatOf: 'CS-1992-Q28',
            promptAst: '[]',
            solutionAst: '[]',
          ),
          verdict: const rust_api.AttemptVerdictDto(
            attemptId: 'a1',
            isCorrect: true,
            isSkipped: false,
            scoreDelta: 2.0,
            fsrsRating: 3,
            falseMastery: false,
            nextIntervalDays: 3.0,
            nextDueMs: 0,
            correctAnswerDisplay: 'Option A',
          ),
          confidence: 'SURE',
          elapsedMs: 12000,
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
    expect(find.text('Repeated from CS-1992-Q28'), findsOneWidget);
  });
}
