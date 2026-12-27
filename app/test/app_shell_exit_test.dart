import 'dart:ui';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:grater/app_shell.dart';
import 'package:grater/state/providers.dart';
import 'package:material_ui/material_ui.dart';

import 'fake_bridge.dart';

void main() {
  testWidgets(
    'PopScope routes secondary tabs back to Today instead of popping app',
    (tester) async {
      final bridge = FakeGraterBridge();
      final container = ProviderContainer(
        overrides: [bridgeProvider.overrideWithValue(bridge)],
      );
      addTearDown(container.dispose);

      await tester.pumpWidget(
        UncontrolledProviderScope(
          container: container,
          child: const MaterialApp(home: AppShell()),
        ),
      );
      await tester.pumpAndSettle();

      container.read(tabIndexProvider.notifier).set(2); // Search
      await tester.pumpAndSettle();
      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      expect(container.read(tabIndexProvider), 0);

      container.read(tabIndexProvider.notifier).set(3); // Progress
      await tester.pumpAndSettle();
      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      expect(container.read(tabIndexProvider), 0);
    },
  );

  testWidgets(
    'PopScope prompts on active Sprint, keeps on Cancel, finalizes on Exit',
    (tester) async {
      final bridge = FakeGraterBridge();
      final container = ProviderContainer(
        overrides: [bridgeProvider.overrideWithValue(bridge)],
      );
      addTearDown(container.dispose);

      await tester.pumpWidget(
        UncontrolledProviderScope(
          container: container,
          child: const MaterialApp(home: AppShell()),
        ),
      );
      await tester.pumpAndSettle();

      container.read(sprintOriginTabProvider.notifier).set(3);
      container.read(sprintQueueProvider.notifier).set(['Q1', 'Q2']);
      container.read(tabIndexProvider.notifier).set(1);
      container
          .read(activeSprintSessionProvider.notifier)
          .set(
            const ActiveSprintSession(
              sessionId: 'sess-active',
              savedCount: 2,
              totalCount: 10,
            ),
          );
      await tester.pumpAndSettle();

      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      expect(find.text('Pause and exit sprint?'), findsOneWidget);
      expect(
        find.textContaining('2 of 10 questions are saved'),
        findsOneWidget,
      );

      await tester.tap(find.text('Keep going'));
      await tester.pumpAndSettle();
      expect(container.read(tabIndexProvider), 1);
      expect(bridge.finishedSessions, isEmpty);

      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      await tester.tap(find.text('Exit sprint'));
      await tester.pumpAndSettle();
      expect(bridge.finishedSessions, ['sess-active']);
      expect(container.read(activeSprintSessionProvider), isNull);
      expect(container.read(sprintQueueProvider), isEmpty);
      expect(container.read(tabIndexProvider), 3);
    },
  );

  testWidgets(
    'PopScope on Sprint with no saved attempts clears queue and returns to origin tab',
    (tester) async {
      final bridge = FakeGraterBridge();
      final container = ProviderContainer(
        overrides: [bridgeProvider.overrideWithValue(bridge)],
      );
      addTearDown(container.dispose);

      await tester.pumpWidget(
        UncontrolledProviderScope(
          container: container,
          child: const MaterialApp(home: AppShell()),
        ),
      );
      await tester.pumpAndSettle();

      container.read(sprintOriginTabProvider.notifier).set(3);
      container.read(sprintQueueProvider.notifier).set(['Q1']);
      container.read(tabIndexProvider.notifier).set(1);
      await tester.pumpAndSettle();

      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();

      expect(bridge.finishedSessions, isEmpty);
      expect(container.read(sprintQueueProvider), isEmpty);
      expect(container.read(tabIndexProvider), 3);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'AppLifecycleListener.onExitRequested finalizes active sprint before exit',
    (tester) async {
      final bridge = FakeGraterBridge();
      final container = ProviderContainer(
        overrides: [bridgeProvider.overrideWithValue(bridge)],
      );
      addTearDown(container.dispose);

      await tester.pumpWidget(
        UncontrolledProviderScope(
          container: container,
          child: const MaterialApp(home: AppShell()),
        ),
      );
      await tester.pumpAndSettle();

      container
          .read(activeSprintSessionProvider.notifier)
          .set(
            const ActiveSprintSession(
              sessionId: 'sess-close',
              savedCount: 1,
              totalCount: 5,
            ),
          );
      final response = await tester.binding.handleRequestAppExit();
      expect(response, AppExitResponse.exit);
      expect(bridge.finishedSessions, ['sess-close']);
      expect(container.read(activeSprintSessionProvider), isNull);
    },
  );
}
