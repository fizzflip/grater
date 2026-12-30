import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:fl_chart/fl_chart.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:grater/bridge/bridge.dart' as rust_api;
import 'package:grater/features/analytics/analytics_screen.dart';
import 'package:grater/features/analytics/analytics_sections.dart';
import 'package:grater/main.dart';
import 'package:grater/state/providers.dart';
import 'package:grater/theme/grater_theme.dart';
import 'package:grater/widgets/grater_widgets.dart';

import 'fake_bridge.dart';

String _isoOffsetDays(int delta) {
  final d = DateTime.now().add(Duration(days: delta));
  return '${d.year.toString().padLeft(4, '0')}-'
      '${d.month.toString().padLeft(2, '0')}-'
      '${d.day.toString().padLeft(2, '0')}';
}

void main() {
  testWidgets(
    'TodayScreen handles exam date states, budget switch, and launches Sprint',
    (tester) async {
      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.reset);

      final bridge = FakeGraterBridge(
        examDate: null,
        dailyPlan: const rust_api.DailyPlanDto(
          daysToExam: 45,
          targetRetention: 0.90,
          budgetMins: 60,
          totalEstMins: 6,
          items: [
            rust_api.PlannedItemDto(
              itemId: 'Q1',
              itemScope: 'QUESTION',
              topicId: 'coa.cache_mem',
              bucket: rust_api.PlanBucketDto.roiFrontier,
              estSecs: 165,
              rationale: 'High ROI',
            ),
          ],
        ),
        questions: {
          'Q1': const rust_api.QuestionDetailDto(
            id: 'Q1',
            topicId: 'coa.cache_mem',
            qType: 'MCQ',
            marks: 2,
            negMarks: -0.6667,
            expectedSecs: 165,
            sourceLabel: 'GATE Q1',
            year: 2025,
            answerSource: 'OFFICIAL',
            gradeable: true,
            deprecated2027: false,
            promptAst:
                '[{"t":"paragraph","inlines":[{"t":"text","v":"Today Q1"}]}]',
            solutionAst: '[]',
          ),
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
      expect(find.text('Set your exam date'), findsOneWidget);
      expect(find.text('ROI frontier: 1'), findsOneWidget);
      expect(find.text('coa.cache_mem · ROI frontier'), findsOneWidget);

      // Budget switch lives in Settings per the Stitch design; triggers getDailyPlan(90).
      await tester.tap(find.byTooltip('Settings'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('90m'));
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Back'));
      await tester.pumpAndSettle();
      expect(bridge.lastBudgetMins, 90);

      // Past exam date renders cleanly instead of negative countdown.
      bridge.examDate = _isoOffsetDays(-3);
      bridge.dailyPlan = const rust_api.DailyPlanDto(
        daysToExam: -3,
        targetRetention: 0.96,
        budgetMins: 60,
        totalEstMins: 6,
        items: [
          rust_api.PlannedItemDto(
            itemId: 'Q1',
            itemScope: 'QUESTION',
            topicId: 'coa.cache_mem',
            bucket: rust_api.PlanBucketDto.roiFrontier,
            estSecs: 165,
            rationale: 'High ROI',
          ),
        ],
      );
      container.invalidate(examDateProvider);
      container.invalidate(dailyPlanProvider);
      await tester.pumpAndSettle();
      expect(find.text('Exam date passed'), findsOneWidget);

      // Start Daily Sprint launches Sprint tab and loads Q1.
      await tester.tap(find.text('Start Daily Sprint (1 question)'));
      await tester.pumpAndSettle();
      expect(find.text('Today Q1'), findsOneWidget);

      // Solving an attempt while Today/Progress are hidden marks them dirty
      // instead of recomputing hidden queries and charts mid-sprint.
      final prevPlans = bridge.getDailyPlanCalls;
      final prevDiags = bridge.getDiagnosticsCalls;
      await tester.tap(find.text('Skip'));
      await tester.pumpAndSettle();
      expect(bridge.getDailyPlanCalls, prevPlans);
      expect(bridge.getDiagnosticsCalls, prevDiags);
      expect(container.read(dirtyTabsProvider), containsAll([0, 3]));

      // Exiting the Sprint overlay refreshes Today immediately, and visiting Progress refreshes it on demand.
      container.read(sprintQueueProvider.notifier).set(const []);
      await tester.pumpAndSettle();
      expect(bridge.getDailyPlanCalls, greaterThan(prevPlans));
      container.read(tabIndexProvider.notifier).set(3);
      await tester.pumpAndSettle();
      expect(bridge.getDiagnosticsCalls, greaterThan(prevDiags));
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'AnalyticsScreen renders cleanly at 390x844, switches windows, and drills into Sprint',
    (tester) async {
      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.reset);

      final bridge = FakeGraterBridge(
        examDate: _isoOffsetDays(45),
        dashboard: const rust_api.DiagnosticDashboardDto(
          bleed: [
            rust_api.BleedRowDto(
              topicId: 'coa.cache_mem',
              negMistakes: 3,
              marksBled: 2.0,
              recklessGuesses: 2,
            ),
          ],
          quadrants: [
            rust_api.QuadrantRowDto(
              topicId: 'coa.cache_mem',
              attemptsN: 4,
              accuracyPct: 50.0,
              speedRatio: 0.9,
              quadrant: 'FAST_WRONG',
            ),
          ],
          calibration: [
            rust_api.CalibrationRowDto(
              confidence: 'SURE',
              total: 4,
              actualAccPct: 50.0,
              falseMasteryHits: 2,
            ),
          ],
          topRoi: [
            rust_api.RoiRowDto(
              topicId: 'ga.quant',
              domain: 'ga',
              csWeight: 5.5,
              mastery: 0.0,
              roiMarksPerHr: 7.33,
            ),
          ],
          recommendedDetox: rust_api.DetoxPrescriptionDto.skipDiscipline,
          detoxReason: 'Lost 2.00 marks recently.',
          mistakesCount: 3,
          sprintsCount: 2,
        ),
        topicQuestionIds: {
          'coa.cache_mem': ['DRILL1'],
        },
        questions: {
          'DRILL1': const rust_api.QuestionDetailDto(
            id: 'DRILL1',
            topicId: 'coa.cache_mem',
            qType: 'MCQ',
            marks: 2,
            negMarks: -0.6667,
            expectedSecs: 165,
            sourceLabel: 'DRILL 1',
            year: 2025,
            answerSource: 'OFFICIAL',
            gradeable: true,
            deprecated2027: false,
            promptAst:
                '[{"t":"paragraph","inlines":[{"t":"text","v":"Drill Q1"}]}]',
            solutionAst: '[]',
          ),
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

      await tester.tap(
        find.descendant(
          of: find.byType(NavigationBar),
          matching: find.text('Progress'),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('Progress'), findsWidgets);
      expect(find.text('Detox: Skip discipline'), findsOneWidget);
      expect(find.text('Syllabus & Coverage'), findsNothing);
      expect(find.text('Weekly checkpoint drill'), findsNothing);

      // Switch to Diagnostics section for window selector and the 4 charts.
      await tester.tap(find.text('Diagnostics'));
      await tester.pumpAndSettle();
      expect(find.text('Fast Right'), findsOneWidget);
      await tester.scrollUntilVisible(find.text('Sure (n=4)'), 200);
      expect(find.text('Sure (n=4)'), findsOneWidget);
      await tester.scrollUntilVisible(
        find.text('Speed × Accuracy Quadrants'),
        -200,
      );

      // Day selector lives in Diagnostics body right above Quadrants and stays mounted on reload.
      final windowSeg = find.byWidgetPredicate(
        (w) =>
            w is GraterSegmentedControl<int> &&
            w.semanticLabel == 'Diagnostic window',
      );
      await tester.ensureVisible(windowSeg);
      await tester.pumpAndSettle();
      expect(
        find.descendant(of: find.byType(ListView), matching: windowSeg),
        findsOneWidget,
      );
      final reloadGate = Completer<rust_api.DiagnosticDashboardDto>();
      bridge.onGetDiagnostics = (_) => reloadGate.future;
      await tester.tap(find.text('30d'));
      await tester.pump();
      expect(bridge.lastWindowDays, 30);
      expect(windowSeg, findsOneWidget);
      expect(find.byTooltip('Settings'), findsNothing);
      expect(find.byType(LinearProgressIndicator), findsWidgets);
      reloadGate.complete(bridge.dashboard);
      await tester.pumpAndSettle();

      // Scroll down to verify ROI marks unit and bleed row drill launch.
      final roiSubtitle = find.text('Weight: 5.5m · Mastery: 0%');
      await tester.ensureVisible(roiSubtitle);
      await tester.pumpAndSettle();
      expect(roiSubtitle, findsOneWidget);
      final bleedTile = find.text('coa.cache_mem');
      await tester.ensureVisible(bleedTile);
      await tester.pumpAndSettle();
      await tester.tap(bleedTile);
      await tester.pumpAndSettle();
      expect(find.text('Drill Q1'), findsOneWidget);
      expect(find.byType(Card), findsNothing);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('human-readable syllabus titles replace raw IDs in UI', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);

    final bridge = FakeGraterBridge(
      examDate: _isoOffsetDays(45),
      topicTitles: const [
        rust_api.TopicTitleDto(
          id: 'coa.cache_mem',
          title: 'Cache & Memory Hierarchy',
        ),
      ],
      dailyPlan: const rust_api.DailyPlanDto(
        daysToExam: 45,
        targetRetention: 0.90,
        budgetMins: 60,
        totalEstMins: 3,
        items: [
          rust_api.PlannedItemDto(
            itemId: 'Q1',
            itemScope: 'QUESTION',
            topicId: 'coa.cache_mem',
            bucket: rust_api.PlanBucketDto.roiFrontier,
            estSecs: 165,
            rationale: 'High ROI',
          ),
        ],
      ),
      questions: {
        'Q1': const rust_api.QuestionDetailDto(
          id: 'Q1',
          topicId: 'coa.cache_mem',
          qType: 'MCQ',
          marks: 2,
          negMarks: -0.6667,
          expectedSecs: 165,
          sourceLabel: 'GATE Q1',
          year: 2025,
          answerSource: 'OFFICIAL',
          gradeable: true,
          deprecated2027: false,
          promptAst:
              '[{"t":"paragraph","inlines":[{"t":"text","v":"Cache Q1"}]}]',
          solutionAst: '[]',
        ),
      },
      dashboard: const rust_api.DiagnosticDashboardDto(
        bleed: [
          rust_api.BleedRowDto(
            topicId: 'coa.cache_mem',
            negMistakes: 1,
            marksBled: 0.67,
            recklessGuesses: 1,
          ),
        ],
        quadrants: [],
        calibration: [],
        topRoi: [],
        recommendedDetox: rust_api.DetoxPrescriptionDto.speedLadder,
        detoxReason: 'No acute bleed.',
        mistakesCount: 0,
        sprintsCount: 0,
      ),
    );

    final container = ProviderContainer(
      overrides: [bridgeProvider.overrideWithValue(bridge)],
    );
    addTearDown(container.dispose);
    await tester.pumpWidget(
      UncontrolledProviderScope(container: container, child: const GraterApp()),
    );
    await tester.pumpAndSettle();

    expect(
      find.text('Cache & Memory Hierarchy · ROI frontier'),
      findsOneWidget,
    );

    await tester.tap(find.text('Start Daily Sprint (1 question)'));
    await tester.pumpAndSettle();
    expect(find.text('Cache & Memory Hierarchy · MCQ · 2m'), findsOneWidget);
    expect(find.byType(NavigationBar), findsNothing);

    container.read(sprintQueueProvider.notifier).set(const []);
    container.read(tabIndexProvider.notifier).set(3);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Diagnostics'));
    await tester.pumpAndSettle();
    await tester.scrollUntilVisible(find.text('Cache & Memory Hierarchy'), 200);
    expect(find.text('Cache & Memory Hierarchy'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'longest syllabus title and empty-drill snackbar fit cleanly at 390x844',
    (tester) async {
      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.reset);

      const longTitle = 'Turing Machines & Undecidability';
      final bridge = FakeGraterBridge(
        examDate: _isoOffsetDays(45),
        topicTitles: const [
          rust_api.TopicTitleDto(id: 'toc.tm_undecid', title: longTitle),
        ],
        dailyPlan: const rust_api.DailyPlanDto(
          daysToExam: 45,
          targetRetention: 0.90,
          budgetMins: 60,
          totalEstMins: 3,
          items: [
            rust_api.PlannedItemDto(
              itemId: 'L1',
              itemScope: 'QUESTION',
              topicId: 'toc.tm_undecid',
              bucket: rust_api.PlanBucketDto.prereqRemediation,
              estSecs: 165,
              rationale: 'Foundation drill before retrying another topic',
            ),
          ],
        ),
        questions: {
          'L1': const rust_api.QuestionDetailDto(
            id: 'L1',
            topicId: 'toc.tm_undecid',
            qType: 'MCQ',
            marks: 2,
            negMarks: -0.6667,
            expectedSecs: 165,
            sourceLabel: 'GATE L1',
            year: 2025,
            answerSource: 'DISCREPANCY',
            gradeable: false,
            deprecated2027: false,
            promptAst:
                '[{"t":"paragraph","inlines":[{"t":"text","v":"Long title Q1"}]}]',
            solutionAst: '[]',
          ),
        },
        dashboard: const rust_api.DiagnosticDashboardDto(
          bleed: [
            rust_api.BleedRowDto(
              topicId: 'toc.tm_undecid',
              negMistakes: 2,
              marksBled: 1.33,
              recklessGuesses: 1,
            ),
          ],
          quadrants: [],
          calibration: [],
          topRoi: [
            rust_api.RoiRowDto(
              topicId: 'toc.tm_undecid',
              domain: 'toc',
              csWeight: 3.0,
              mastery: 0.1,
              roiMarksPerHr: 2.70,
            ),
          ],
          recommendedDetox: rust_api.DetoxPrescriptionDto.msqDeconstructor,
          detoxReason: 'MSQ partial errors.',
          mistakesCount: 2,
          sprintsCount: 1,
        ),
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
      expect(find.text('$longTitle · Prereq remediation'), findsOneWidget);

      await tester.tap(find.text('Start Daily Sprint (1 question)'));
      await tester.pumpAndSettle();
      expect(find.text('$longTitle · MCQ · 2m'), findsOneWidget);
      expect(find.byType(NavigationBar), findsNothing);

      container.read(sprintQueueProvider.notifier).set(const []);
      container.read(tabIndexProvider.notifier).set(3);
      await tester.pumpAndSettle();
      expect(find.text('Detox: MSQ deconstructor'), findsOneWidget);
      await tester.tap(find.text('Diagnostics'));
      await tester.pumpAndSettle();
      final bleedTile = find.text(longTitle);
      await tester.scrollUntilVisible(bleedTile, 200);
      await tester.drag(find.byType(ListView), const Offset(0, -200));
      await tester.pumpAndSettle();
      await tester.tap(bleedTile);
      await tester.pumpAndSettle();
      expect(find.text('No active questions for $longTitle'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('tapping queue preview item opens Sprint at that exact index', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);

    final bridge = FakeGraterBridge(
      examDate: _isoOffsetDays(45),
      topicQuestionIds: {
        'ga.verbal': ['Q3', 'Q2'],
      },
      dailyPlan: const rust_api.DailyPlanDto(
        daysToExam: 45,
        targetRetention: 0.90,
        budgetMins: 60,
        totalEstMins: 6,
        items: [
          rust_api.PlannedItemDto(
            itemId: 'Q1',
            itemScope: 'QUESTION',
            topicId: 'coa.cache_mem',
            bucket: rust_api.PlanBucketDto.roiFrontier,
            estSecs: 165,
            rationale: 'First item',
          ),
          rust_api.PlannedItemDto(
            itemId: 'Q2',
            itemScope: 'QUESTION',
            topicId: 'ga.verbal',
            bucket: rust_api.PlanBucketDto.detox,
            estSecs: 90,
            rationale: 'Second item',
          ),
        ],
      ),
      questions: {
        'Q1': const rust_api.QuestionDetailDto(
          id: 'Q1',
          topicId: 'coa.cache_mem',
          qType: 'MCQ',
          marks: 2,
          negMarks: -0.6667,
          expectedSecs: 165,
          sourceLabel: 'GATE Q1',
          year: 2025,
          answerSource: 'OFFICIAL',
          gradeable: true,
          deprecated2027: false,
          promptAst:
              '[{"t":"paragraph","inlines":[{"t":"text","v":"Queue Q1"}]}]',
          solutionAst: '[]',
        ),
        'Q2': const rust_api.QuestionDetailDto(
          id: 'Q2',
          topicId: 'ga.verbal',
          qType: 'MCQ',
          marks: 1,
          negMarks: -0.3333,
          expectedSecs: 90,
          sourceLabel: 'GATE Q2',
          year: 2025,
          answerSource: 'OFFICIAL',
          gradeable: true,
          deprecated2027: false,
          promptAst:
              '[{"t":"paragraph","inlines":[{"t":"text","v":"Queue Q2"}]}]',
          solutionAst: '[]',
        ),
        'Q3': const rust_api.QuestionDetailDto(
          id: 'Q3',
          topicId: 'ga.verbal',
          qType: 'MCQ',
          marks: 1,
          negMarks: -0.3333,
          expectedSecs: 90,
          sourceLabel: 'GATE Q3',
          year: 2025,
          answerSource: 'OFFICIAL',
          gradeable: true,
          deprecated2027: false,
          promptAst:
              '[{"t":"paragraph","inlines":[{"t":"text","v":"Queue Q3"}]}]',
          solutionAst: '[]',
        ),
      },
    );
    final container = ProviderContainer(
      overrides: [bridgeProvider.overrideWithValue(bridge)],
    );
    addTearDown(container.dispose);
    await tester.pumpWidget(
      UncontrolledProviderScope(container: container, child: const GraterApp()),
    );
    await tester.pumpAndSettle();
    expect(find.text('Start Daily Sprint (2 questions)'), findsOneWidget);
    await tester.tap(find.text('Second item'));
    await tester.pumpAndSettle();
    // Focused topic drill starts at 1 / N with the tapped item first (never 2 / 2 midway).
    expect(find.text('1 / 2'), findsOneWidget);
    expect(container.read(sprintQueueProvider), ['Q2', 'Q3']);
    expect(container.read(sprintSessionModeProvider), 'TOPIC_DRILL');
    expect(find.text('Queue Q2'), findsOneWidget);
    expect(find.text('OFFICIAL'), findsOneWidget);
    expect(find.textContaining('GATE Q2'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('AnalyticsScreen Mistakes count comes from dashboard counts', (
    tester,
  ) async {
    final bridge = FakeGraterBridge(
      examDate: _isoOffsetDays(45),
      dashboard: const rust_api.DiagnosticDashboardDto(
        bleed: [],
        quadrants: [],
        calibration: [],
        topRoi: [],
        recommendedDetox: rust_api.DetoxPrescriptionDto.speedLadder,
        detoxReason: 'No acute bleed.',
        mistakesCount: 2,
        sprintsCount: 0,
      ),
      mistakes: const [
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
          attemptedAtMs: 1766100000000,
          falseMastery: true,
        ),
        rust_api.MistakeRowDto(
          attemptId: 'a2',
          itemId: 'Q2',
          topicId: 'os.mem',
          topicTitle: 'OS',
          sourceLabel: 'Q2',
          qType: 'MCQ',
          scoreDelta: -0.33,
          confidence: 'GUESS',
          errorTag: 'MISREAD',
          elapsedMs: 1000,
          attemptedAtMs: 1766100000000,
          falseMastery: false,
        ),
      ],
    );
    final container = ProviderContainer(
      overrides: [bridgeProvider.overrideWithValue(bridge)],
    );
    addTearDown(container.dispose);
    container.read(mistakeTagFilterProvider.notifier).set('MSQ_PARTIAL');
    container.read(tabIndexProvider.notifier).set(3);
    await tester.pumpWidget(
      UncontrolledProviderScope(container: container, child: const GraterApp()),
    );
    await tester.pumpAndSettle();
    expect(find.textContaining('2 missed · 0 sprints'), findsOneWidget);
  });

  testWidgets(
    'ScatterChart tooltips stay distinct when two topics tie on coordinates',
    (tester) async {
      final bridge = FakeGraterBridge(
        examDate: _isoOffsetDays(45),
        topicTitles: const [
          rust_api.TopicTitleDto(id: 'os.sched', title: 'CPU Scheduling'),
          rust_api.TopicTitleDto(id: 'db.norm', title: 'Normalization'),
        ],
        dashboard: const rust_api.DiagnosticDashboardDto(
          bleed: [],
          quadrants: [
            rust_api.QuadrantRowDto(
              topicId: 'os.sched',
              attemptsN: 4,
              accuracyPct: 75.0,
              speedRatio: 1.25,
              quadrant: 'SLOW_RIGHT',
            ),
            rust_api.QuadrantRowDto(
              topicId: 'db.norm',
              attemptsN: 3,
              accuracyPct: 75.0,
              speedRatio: 1.25,
              quadrant: 'SLOW_RIGHT',
            ),
          ],
          calibration: [],
          topRoi: [],
          recommendedDetox: rust_api.DetoxPrescriptionDto.speedLadder,
          detoxReason: 'No acute bleed.',
          mistakesCount: 0,
          sprintsCount: 0,
        ),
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
      await tester.tap(
        find.descendant(
          of: find.byType(NavigationBar),
          matching: find.text('Progress'),
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('Diagnostics'));
      await tester.pumpAndSettle();

      final chart = tester.widget<ScatterChart>(find.byType(ScatterChart));
      final spots = chart.data.scatterSpots;
      expect(spots.length, 2);
      final tooltipData = chart.data.scatterTouchData.touchTooltipData;
      final t0 = tooltipData.getTooltipItems(spots[0]);
      final t1 = tooltipData.getTooltipItems(spots[1]);
      expect(t0?.text, contains('CPU Scheduling'));
      expect(t1?.text, contains('Normalization'));

      final ctx = tester.element(find.byType(ScatterChart));
      final scheme = Theme.of(ctx).colorScheme;
      expect(tooltipData.getTooltipColor(spots[0]), scheme.inverseSurface);
      expect(t0?.textStyle?.color, scheme.onInverseSurface);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'AnalyticsScreen does not inject status-bar padding below sticky header',
    (tester) async {
      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.reset);

      final bridge = FakeGraterBridge(examDate: _isoOffsetDays(45));
      await tester.pumpWidget(
        ProviderScope(
          overrides: [bridgeProvider.overrideWithValue(bridge)],
          child: const MaterialApp(
            home: MediaQuery(
              data: MediaQueryData(
                size: Size(390, 844),
                padding: EdgeInsets.only(top: 48),
              ),
              child: AnalyticsScreen(),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      final headerRect = tester.getRect(find.byType(AppBar));
      final sectionSeg = find.byWidgetPredicate(
        (w) =>
            w is GraterSegmentedControl<int> &&
            w.semanticLabel == 'Progress section',
      );
      final sectionRect = tester.getRect(sectionSeg);
      final detoxRect = tester.getRect(find.byType(DetoxCalloutSection));
      expect(sectionRect.top - headerRect.bottom, GraterTokens.pageMargin);
      expect(sectionRect.bottom, lessThanOrEqualTo(detoxRect.top));

      await tester.tap(find.text('Diagnostics'));
      await tester.pumpAndSettle();
      final windowSeg = find.byWidgetPredicate(
        (w) =>
            w is GraterSegmentedControl<int> &&
            w.semanticLabel == 'Diagnostic window',
      );
      final windowRect = tester.getRect(windowSeg);
      final quadRect = tester.getRect(find.byType(QuadrantsSection));
      expect(windowRect.bottom, lessThanOrEqualTo(quadRect.top));
      expect(tester.takeException(), isNull);
    },
  );
}
