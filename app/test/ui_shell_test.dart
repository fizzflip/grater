import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:grater/bridge/bridge.dart' as rust_api;
import 'package:grater/main.dart';
import 'package:grater/state/providers.dart';

import 'fake_bridge.dart';

void main() {
  testWidgets('AppShell uses NavigationBar on narrow phone (390x844)', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);

    final bridge = FakeGraterBridge();
    await tester.pumpWidget(
      ProviderScope(
        overrides: [bridgeProvider.overrideWithValue(bridge)],
        child: const GraterApp(),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.byType(NavigationBar), findsOneWidget);
    expect(find.byType(NavigationRail), findsNothing);

    await tester.tap(
      find.descendant(
        of: find.byType(NavigationBar),
        matching: find.text('Syllabus'),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('Syllabus & Coverage'), findsOneWidget);
    expect(find.byTooltip('Back to Progress'), findsNothing);

    await tester.tap(
      find.descendant(
        of: find.byType(NavigationBar),
        matching: find.text('Search'),
      ),
    );
    await tester.pumpAndSettle();
    expect(
      find.descendant(
        of: find.byType(NavigationBar),
        matching: find.text('Search'),
      ),
      findsOneWidget,
    );

    await tester.tap(
      find.descendant(
        of: find.byType(NavigationBar),
        matching: find.text('Progress'),
      ),
    );
    await tester.pumpAndSettle();
    expect(
      find.descendant(
        of: find.byType(NavigationBar),
        matching: find.text('Progress'),
      ),
      findsOneWidget,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('AppShell uses NavigationRail on desktop (1280x800)', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(1280, 800);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);

    final bridge = FakeGraterBridge();
    await tester.pumpWidget(
      ProviderScope(
        overrides: [bridgeProvider.overrideWithValue(bridge)],
        child: const GraterApp(),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.byType(NavigationRail), findsOneWidget);
    expect(find.byType(NavigationBar), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('resizing across 900px preserves active Sprint state', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(1280, 720);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);

    final bridge = FakeGraterBridge(
      questions: {
        'Q1': const rust_api.QuestionDetailDto(
          id: 'Q1',
          topicId: 'ga.verbal',
          qType: 'MCQ',
          marks: 1,
          negMarks: -0.3333,
          expectedSecs: 100,
          sourceLabel: 'GATE Q1',
          year: 2026,
          answerSource: 'OFFICIAL',
          gradeable: true,
          deprecated2027: false,
          promptAst:
              '[{"t":"paragraph","inlines":[{"t":"text","v":"Resize Q1"}]}]',
          solutionAst: '[]',
        ),
        'Q2': const rust_api.QuestionDetailDto(
          id: 'Q2',
          topicId: 'ga.quant',
          qType: 'MCQ',
          marks: 2,
          negMarks: -0.6667,
          expectedSecs: 120,
          sourceLabel: 'GATE Q2',
          year: 2026,
          answerSource: 'OFFICIAL',
          gradeable: true,
          deprecated2027: false,
          promptAst:
              '[{"t":"paragraph","inlines":[{"t":"text","v":"Resize Q2"}]}]',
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

    // Start on Q2 and select Option B on desktop (NavigationRail).
    container.read(sprintQueueProvider.notifier).set(['Q1', 'Q2']);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Skip'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Next'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('B'));
    await tester.pump();
    expect(find.text('2 / 2'), findsOneWidget);
    expect(
      tester
          .widget<FilledButton>(find.widgetWithText(FilledButton, 'Sure'))
          .onPressed,
      isNotNull,
    );

    // Active Sprint hides NavigationRail on desktop and NavigationBar on phone.
    expect(find.byType(NavigationRail), findsNothing);
    expect(find.byType(NavigationBar), findsNothing);

    // Resize below 900px: nav chrome stays hidden and Sprint state survives.
    tester.view.physicalSize = const Size(390, 844);
    await tester.pumpAndSettle();
    expect(find.byType(NavigationBar), findsNothing);
    expect(find.byType(NavigationRail), findsNothing);
    expect(find.text('2 / 2'), findsOneWidget);
    expect(find.text('Resize Q2'), findsOneWidget);
    expect(
      tester
          .widget<FilledButton>(find.widgetWithText(FilledButton, 'Sure'))
          .onPressed,
      isNotNull,
    );

    // Resize back above 900px: state still intact and nav chrome stays hidden.
    tester.view.physicalSize = const Size(1280, 720);
    await tester.pumpAndSettle();
    expect(find.byType(NavigationRail), findsNothing);
    expect(find.byType(NavigationBar), findsNothing);
    expect(find.text('2 / 2'), findsOneWidget);
    expect(find.text('Resize Q2'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });
}
