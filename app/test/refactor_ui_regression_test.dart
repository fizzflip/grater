import 'dart:convert';
import 'dart:io';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:grater/app_shell.dart';
import 'package:grater/bridge/bridge.dart' as rust_api;
import 'package:grater/features/mistakes_history/mistakes_history_screen.dart';
import 'package:grater/features/settings/settings_screen.dart';
import 'package:grater/features/sprint/saved_attempts_review_route.dart';
import 'package:grater/features/sprint/sprint_models.dart';
import 'package:grater/features/syllabus/topic_pyq_sheet_screen.dart';
import 'package:grater/render/ast_model.dart';
import 'package:grater/render/ast_view.dart';
import 'package:grater/state/providers.dart';
import 'package:grater/theme/app_icons.dart';
import 'package:grater/theme/grater_theme.dart';
import 'package:grater/widgets/grater_widgets.dart';
import 'package:grater/widgets/question_bookmark_note_bar.dart';
import 'package:grater/widgets/question_widgets.dart';
import 'package:grater/widgets/topic_quick_revision_sheet.dart';
import 'package:material_ui/material_ui.dart';

import 'fake_bridge.dart';

void main() {
  testWidgets(
    'All 23 real compiled concept_cards render via flutter_math_fork with zero fallbacks',
    (tester) async {
      final dbFile = File('assets/content.db');
      expect(dbFile.existsSync(), isTrue);
      final proc = Process.runSync('python3', [
        '-c',
        'import json, sqlite3; '
            'c = sqlite3.connect("assets/content.db"); '
            'print(json.dumps([{"id": r[0], "ast": r[1]} for r in c.execute("SELECT id, ast_json FROM concept_cards ORDER BY id")]))',
      ]);
      expect(proc.exitCode, 0, reason: proc.stderr.toString());
      final cards = (jsonDecode(proc.stdout.toString()) as List)
          .cast<Map<String, dynamic>>();
      expect(cards.length, 23);

      final fallbacks = <String>[];
      for (final theme in [graterLightTheme, graterDarkTheme]) {
        for (final card in cards) {
          await tester.pumpWidget(
            MaterialApp(
              theme: theme,
              home: Scaffold(
                body: SingleChildScrollView(
                  child: AstView(
                    astJson: card['ast'] as String,
                    assetLoader: (_) async => kTestPngBytes,
                    onMathFallback: (tex, err) =>
                        fallbacks.add('${card['id']}: $tex -> $err'),
                  ),
                ),
              ),
            ),
          );
          await tester.pump();
          expect(tester.takeException(), isNull, reason: 'card ${card['id']}');
        }
      }
      expect(fallbacks, isEmpty);
    },
  );

  testWidgets(
    'Settings reset clears mistakeDueOnlyProvider and new providers',
    (tester) async {
      final bridge = FakeGraterBridge(
        examDate: '2027-02-07',
        userPrefs: {'onboarding_done': 'true', 'theme_mode': '"dark"'},
        questions: {
          'Q1': const rust_api.QuestionDetailDto(
            id: 'Q1',
            topicId: 'coa.cache_mem',
            qType: 'MCQ',
            marks: 2,
            negMarks: -0.67,
            expectedSecs: 120,
            sourceLabel: 'Q1',
            year: 2025,
            answerSource: 'OFFICIAL',
            gradeable: true,
            deprecated2027: false,
            promptAst: '[]',
            solutionAst: '[]',
          ),
        },
        annotations: {
          'Q1': const rust_api.QuestionAnnotationDto(
            itemId: 'Q1',
            isBookmarked: true,
            noteText: 'note',
            updatedAtMs: 1,
          ),
        },
        checkpoints: const [
          rust_api.DiagnosticCheckpointDto(
            checkpointId: 'cp1',
            label: 'Baseline',
            isBaseline: true,
            createdAtMs: 1,
            attemptsN: 10,
            totalBleed: 1.0,
            accuracyPct: 50.0,
            falseMasteryHits: 1,
            meanRecallPct: 30.0,
            topicsMastered: 1,
            topicsTotal: 54,
            recommendedDetox: rust_api.DetoxPrescriptionDto.speedLadder,
            subjects: [],
          ),
        ],
      );
      final container = ProviderContainer(
        overrides: [bridgeProvider.overrideWithValue(bridge)],
      );
      addTearDown(container.dispose);
      container.read(mistakeDueOnlyProvider.notifier).set(true);
      await container.read(checkpointsProvider.future);
      await container.read(savedQuestionsProvider.future);
      expect(container.read(checkpointsProvider).value, hasLength(1));

      await tester.pumpWidget(
        UncontrolledProviderScope(
          container: container,
          child: const MaterialApp(home: SettingsScreen()),
        ),
      );
      await tester.pumpAndSettle();
      await tester.scrollUntilVisible(find.text('Reset'), 200);
      await tester.tap(find.text('Reset'));
      await tester.pumpAndSettle();
      expect(find.textContaining('streaks'), findsNothing);
      expect(find.textContaining('bookmarks'), findsOneWidget);
      await tester.tap(find.text('Clear progress'));
      await tester.pumpAndSettle();

      expect(container.read(mistakeDueOnlyProvider), isFalse);
      expect(await container.read(checkpointsProvider.future), isEmpty);
      expect(await container.read(savedQuestionsProvider.future), isEmpty);
      expect(bridge.examDate, '2027-02-07');
    },
  );

  testWidgets('SavedAttemptsReviewRoute preserves explicit originTab', (
    tester,
  ) async {
    final bridge = FakeGraterBridge(
      questions: {
        'Q1': const rust_api.QuestionDetailDto(
          id: 'Q1',
          topicId: 'coa.cache_mem',
          qType: 'MCQ',
          marks: 2,
          negMarks: -0.67,
          expectedSecs: 120,
          sourceLabel: 'Q1',
          year: 2025,
          answerSource: 'OFFICIAL',
          gradeable: true,
          deprecated2027: false,
          promptAst: '[]',
          solutionAst: '[]',
        ),
      },
      similarQuestions: {
        'Q1': const [
          rust_api.SearchHitDto(
            entityType: 'QUESTION',
            entityId: 'Q2',
            topicId: 'coa.cache_mem',
            title: 'Similar',
            snippet: 's',
          ),
        ],
      },
    );
    final container = ProviderContainer(
      overrides: [bridgeProvider.overrideWithValue(bridge)],
    );
    addTearDown(container.dispose);

    await tester.pumpWidget(
      UncontrolledProviderScope(
        container: container,
        child: MaterialApp(
          home: SavedAttemptsReviewRoute(
            originTab: 3,
            questionIds: const ['Q1'],
            initialIndex: 0,
            attempts: const [
              SavedAttempt(
                mcqSelected: 0,
                msqMask: 0,
                natText: '',
                itemId: 'Q1',
                confidence: 'SURE',
                qType: 'MCQ',
                marks: 2,
                topicTitle: 'Cache',
                elapsed: Duration(seconds: 10),
                verdict: rust_api.AttemptVerdictDto(
                  attemptId: 'a1',
                  isCorrect: true,
                  isSkipped: false,
                  scoreDelta: 2.0,
                  fsrsRating: 3,
                  falseMastery: false,
                  nextIntervalDays: 2.0,
                  nextDueMs: 0,
                  correctAnswerDisplay: 'Option A',
                ),
                taggedError: null,
                showSolution: false,
              ),
            ],
            onTag: (_, _, _) async {},
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.scrollUntilVisible(find.text('Similar questions'), 200);
    await tester.tap(find.text('Similar questions'));
    await tester.pumpAndSettle();
    expect(container.read(sprintOriginTabProvider), 3);
    expect(container.read(sprintQueueProvider), ['Q2']);
  });

  testWidgets('MistakesHistoryScreen dueOnly empty state clears both filters', (
    tester,
  ) async {
    final bridge = FakeGraterBridge(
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
    await tester.tap(find.text('Due now (0)'));
    await tester.pumpAndSettle();
    expect(find.text('No due mistakes right now'), findsOneWidget);
    await tester.tap(find.text('Clear filter'));
    await tester.pumpAndSettle();
    expect(container.read(mistakeDueOnlyProvider), isFalse);
    expect(container.read(mistakeTagFilterProvider), isNull);
    expect(find.text('Q1'), findsOneWidget);
  });

  testWidgets(
    'TopicQuickRevisionSheet supports prereq back-stack and card Prev/Next',
    (tester) async {
      final bridge = FakeGraterBridge(
        topicTitles: const [
          rust_api.TopicTitleDto(id: 't1', title: 'Topic One'),
          rust_api.TopicTitleDto(id: 't2', title: 'Topic Two'),
        ],
        syllabusProgress: const [
          rust_api.TopicProgressDto(
            id: 't1',
            domain: 'coa',
            title: 'Topic One',
            csWeight: 3.0,
            deprecated2027: false,
            recallPct: 50,
            mastered: false,
            seenN: 1,
            totalN: 5,
            gradeableN: 5,
            dueN: 1,
            prereqIds: ['t2'],
            unlockIds: [],
            weakPrereqIds: ['t2'],
            cardCount: 2,
          ),
          rust_api.TopicProgressDto(
            id: 't2',
            domain: 'coa',
            title: 'Topic Two',
            csWeight: 2.0,
            deprecated2027: false,
            recallPct: 20,
            mastered: false,
            seenN: 0,
            totalN: 3,
            gradeableN: 3,
            dueN: 0,
            prereqIds: [],
            unlockIds: ['t1'],
            weakPrereqIds: [],
            cardCount: 0,
          ),
        ],
        topicCards: {
          't1': const [
            rust_api.ConceptCardDto(
              id: 'c1',
              topicId: 't1',
              cardCategory: 'CONCEPT',
              title: 'Card A',
              astJson:
                  '[{"t":"paragraph","inlines":[{"t":"text","v":"Cue A"}]}]',
            ),
            rust_api.ConceptCardDto(
              id: 'c2',
              topicId: 't1',
              cardCategory: 'TRAP',
              title: 'Card B',
              astJson:
                  '[{"t":"paragraph","inlines":[{"t":"text","v":"Cue B"}]}]',
            ),
          ],
        },
      );
      await tester.pumpWidget(
        ProviderScope(
          overrides: [bridgeProvider.overrideWithValue(bridge)],
          child: MaterialApp(
            home: Scaffold(
              body: Builder(
                builder: (ctx) => ElevatedButton(
                  onPressed: () => showTopicQuickRevisionSheet(
                    ctx,
                    topicId: 't1',
                    topicTitle: 'Topic One',
                  ),
                  child: const Text('Open'),
                ),
              ),
            ),
          ),
        ),
      );
      await tester.tap(find.text('Open'));
      await tester.pumpAndSettle();

      await tester.tap(find.text('Topic Two'));
      await tester.pumpAndSettle();
      expect(find.byTooltip('Back to previous topic'), findsOneWidget);
      await tester.tap(find.byTooltip('Back to previous topic'));
      await tester.pumpAndSettle();

      await tester.tap(find.text('Card A'));
      await tester.pumpAndSettle();
      expect(find.text('1 / 2'), findsOneWidget);
      await tester.tap(find.text('Next card'));
      await tester.pumpAndSettle();
      expect(find.text('2 / 2'), findsOneWidget);
      expect(find.text('Card B'), findsWidgets);
    },
  );

  testWidgets('QuestionBookmarkNoteBar enforces 500 Unicode rune limit', (
    tester,
  ) async {
    final bridge = FakeGraterBridge(
      questions: {
        'Q1': const rust_api.QuestionDetailDto(
          id: 'Q1',
          topicId: 'coa.cache_mem',
          qType: 'MCQ',
          marks: 2,
          negMarks: -0.67,
          expectedSecs: 120,
          sourceLabel: 'Q1',
          year: 2025,
          answerSource: 'OFFICIAL',
          gradeable: true,
          deprecated2027: false,
          promptAst: '[]',
          solutionAst: '[]',
        ),
      },
    );
    await tester.pumpWidget(
      ProviderScope(
        overrides: [bridgeProvider.overrideWithValue(bridge)],
        child: const MaterialApp(
          home: Scaffold(body: QuestionBookmarkNoteBar(itemId: 'Q1')),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Add note'));
    await tester.pumpAndSettle();

    // 505 astral-plane emoji (UTF-16 length = 1010, rune length = 505 -> clipped to 500).
    await tester.enterText(find.byType(TextField), '🔥' * 505);
    await tester.pump();
    expect(find.text('500/500'), findsOneWidget);
    await tester.tap(find.text('Save note'));
    await tester.pumpAndSettle();
    expect(bridge.annotations['Q1']?.noteText.runes.length, 500);
  });

  testWidgets(
    'TopicPyqSheetScreen shows deprecated banner and filters status',
    (tester) async {
      final bridge = FakeGraterBridge(
        topicQuestions: {
          't_dep': const [
            rust_api.TopicQuestionRowDto(
              id: 'Q1',
              qType: 'MCQ',
              marks: 1,
              year: 2015,
              sourceLabel: 'CS-2015-Q1',
              searchTitle: 'Legacy Q',
              gradeable: false,
              deprecated2027: true,
              attempted: false,
              isDue: false,
              isBookmarked: false,
              hasNote: false,
            ),
            rust_api.TopicQuestionRowDto(
              id: 'Q2',
              qType: 'MCQ',
              marks: 1,
              year: 2021,
              sourceLabel: 'CS-2021-Q2',
              searchTitle: 'Due Q',
              gradeable: true,
              deprecated2027: false,
              attempted: true,
              lastCorrect: false,
              isDue: true,
              isBookmarked: false,
              hasNote: false,
            ),
          ],
        },
      );
      const depTopic = rust_api.TopicProgressDto(
        id: 't_dep',
        domain: 'cn',
        title: 'Legacy Protocols',
        csWeight: 0,
        deprecated2027: true,
        recallPct: 0,
        mastered: false,
        seenN: 0,
        totalN: 2,
        gradeableN: 0,
        dueN: 0,
        prereqIds: [],
        unlockIds: [],
        weakPrereqIds: [],
        cardCount: 0,
      );
      await tester.pumpWidget(
        ProviderScope(
          overrides: [bridgeProvider.overrideWithValue(bridge)],
          child: const MaterialApp(home: TopicPyqSheetScreen(topic: depTopic)),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.textContaining('Deprecated for GATE 2027'), findsOneWidget);
      expect(find.text('Legacy Q'), findsOneWidget);
      await tester.tap(find.widgetWithText(ChoiceChip, 'Due'));
      await tester.pumpAndSettle();
      expect(find.text('Legacy Q'), findsNothing);
      expect(find.text('Due Q'), findsOneWidget);
      expect(find.text('1 shown'), findsOneWidget);
    },
  );

  testWidgets('AppShell refreshes tab 3 dirty providers cleanly', (
    tester,
  ) async {
    final bridge = FakeGraterBridge();
    final container = ProviderContainer(
      overrides: [bridgeProvider.overrideWithValue(bridge)],
    );
    addTearDown(container.dispose);
    container.read(dirtyTabsProvider.notifier).mark(3);

    await tester.pumpWidget(
      UncontrolledProviderScope(
        container: container,
        child: const MaterialApp(home: AppShell()),
      ),
    );
    await tester.pumpAndSettle();
    container.read(tabIndexProvider.notifier).set(3);
    await tester.pumpAndSettle();
    expect(container.read(dirtyTabsProvider).contains(3), isFalse);
  });

  testWidgets(
    'QuestionPromptSection renders single CropPaperFrame and zoom badge per crop',
    (tester) async {
      final cache = AstAssetCache();
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: SingleChildScrollView(
              child: QuestionPromptSection(
                promptAst: '',
                promptImages: const [
                  {'t': 'asset_image', 'asset_id': 'img1', 'alt': 'Diagram 1'},
                ],
                promptText: const [
                  {
                    't': 'paragraph',
                    'inlines': [
                      {'t': 'text', 'v': 'Transcript text'},
                    ],
                  },
                ],
                assetLoader: (_) async => kTestPngBytes,
                assetCache: cache,
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      expect(find.byType(CropPaperFrame), findsOneWidget);
      expect(
        find.byIcon(PhosphorIconsRegular.magnifyingGlassPlus),
        findsOneWidget,
      );

      await tester.tap(find.byType(CropPaperFrame));
      await tester.pumpAndSettle();
      expect(find.byType(InteractiveViewer), findsOneWidget);
      expect(
        find.descendant(
          of: find.byType(InteractiveViewer),
          matching: find.byIcon(PhosphorIconsRegular.magnifyingGlassPlus),
        ),
        findsNothing,
      );
      expect(tester.takeException(), isNull);
    },
  );
}
