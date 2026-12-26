import 'dart:ui';

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import 'features/analytics/analytics_screen.dart';
import 'features/search/search_screen.dart';
import 'features/sprint/sprint_runner_screen.dart';
import 'features/sprint/sprint_widgets.dart';
import 'features/today/today_screen.dart';
import 'state/providers.dart';
import 'state/sprint_launcher.dart';
import 'theme/app_icons.dart';
import 'theme/grater_theme.dart';

/// Top-level 4-tab navigation shell with lazy tab mounting, dirty-tab refresh,
/// and cross-platform exit & Back handling:
/// - Desktop window close (`AppLifecycleListener.onExitRequested`): finalizes
///   any active sprint session cleanly before allowing exit.
/// - Android system Back (`PopScope`): navigates back to `Today` from secondary
///   tabs, prompts before leaving an active Sprint, and finalizes any active
///   session before closing on `Today`.
class AppShell extends ConsumerStatefulWidget {
  const AppShell({super.key});

  @override
  ConsumerState<AppShell> createState() => _AppShellState();
}

class _AppShellState extends ConsumerState<AppShell> {
  static const _destinations = [
    (
      PhosphorIconsRegular.calendarCheck,
      PhosphorIconsFill.calendarCheck,
      'Today',
    ),
    (PhosphorIconsRegular.lightning, PhosphorIconsFill.lightning, 'Sprint'),
    (
      PhosphorIconsRegular.magnifyingGlass,
      PhosphorIconsFill.magnifyingGlass,
      'Search',
    ),
    (PhosphorIconsRegular.chartBar, PhosphorIconsFill.chartBar, 'Progress'),
  ];

  // Preserves tab state (stopwatch, selected answers, sprint index, scroll)
  // when resizing/rotating across the 900px NavigationRail/NavigationBar split.
  final GlobalKey _stackKey = GlobalKey();
  final Set<int> _visitedTabs = {0};
  late final AppLifecycleListener _lifecycle;

  @override
  void initState() {
    super.initState();
    _visitedTabs.add(ref.read(tabIndexProvider));
    _lifecycle = AppLifecycleListener(onExitRequested: _handleExitRequested);
  }

  @override
  void dispose() {
    _lifecycle.dispose();
    super.dispose();
  }

  Future<AppExitResponse> _handleExitRequested() async {
    await finishActiveSprintSession(ref);
    return AppExitResponse.exit;
  }

  void _refreshIfDirty(int tab) {
    final notifier = ref.read(dirtyTabsProvider.notifier);
    if (tab == 0 && notifier.consume(0)) {
      ref.invalidate(dailyPlanProvider);
    } else if (tab == 3 && notifier.consume(3)) {
      ref.invalidate(diagnosticsProvider);
      ref.invalidate(allMistakesProvider);
      ref.invalidate(sprintHistoryProvider);
    }
  }

  Future<void> _handleBackPop(int tab) async {
    final active = ref.read(activeSprintSessionProvider);
    if (tab == 1 && active != null) {
      final confirmed = await showSprintExitDialog(
        context,
        savedCount: active.savedCount,
        totalCount: active.totalCount,
      );
      if (!confirmed || !mounted) return;
      await finishActiveSprintSession(ref);
      if (!mounted) return;
      ref
          .read(tabIndexProvider.notifier)
          .set(ref.read(sprintOriginTabProvider));
      return;
    }
    if (tab != 0) {
      ref.read(tabIndexProvider.notifier).set(0);
      return;
    }
    if (active != null) {
      await finishActiveSprintSession(ref);
      if (!mounted) return;
      await SystemNavigator.pop();
    }
  }

  @override
  Widget build(BuildContext context) {
    ref.listen<int>(tabIndexProvider, (prev, next) {
      if (prev != next) {
        _visitedTabs.add(next);
        _refreshIfDirty(next);
      }
    });
    final isWide =
        MediaQuery.sizeOf(context).width >= GraterTokens.wideBreakpoint;
    final tab = ref.watch(tabIndexProvider);
    _visitedTabs.add(tab);
    final queue = ref.watch(sprintQueueProvider);
    final startIdx = ref.watch(sprintStartIndexProvider);
    final hasActiveSession = ref.watch(
      activeSprintSessionProvider.select((s) => s != null),
    );
    final hideNavChrome = tab == 1 && queue.isNotEmpty;
    final pages = <Widget>[
      const TodayScreen(),
      _visitedTabs.contains(1)
          ? SprintRunnerScreen(
              questionIds: queue,
              initialIndex: startIdx,
              isActive: tab == 1,
            )
          : const SizedBox.shrink(),
      _visitedTabs.contains(2) ? const SearchScreen() : const SizedBox.shrink(),
      _visitedTabs.contains(3)
          ? const AnalyticsScreen()
          : const SizedBox.shrink(),
    ];
    final stack = IndexedStack(key: _stackKey, index: tab, children: pages);

    return PopScope(
      canPop: tab == 0 && !hasActiveSession,
      onPopInvokedWithResult: (didPop, _) {
        if (didPop) return;
        _handleBackPop(tab);
      },
      child: Scaffold(
        body: isWide && !hideNavChrome
            ? Row(
                children: [
                  NavigationRail(
                    selectedIndex: tab,
                    onDestinationSelected: (i) =>
                        ref.read(tabIndexProvider.notifier).set(i),
                    labelType: NavigationRailLabelType.all,
                    minWidth: 80,
                    destinations: [
                      for (final (icon, selectedIcon, label) in _destinations)
                        NavigationRailDestination(
                          icon: PhosphorIcon(icon, size: 20),
                          selectedIcon: PhosphorIcon(selectedIcon, size: 20),
                          label: Text(label),
                        ),
                    ],
                  ),
                  const VerticalDivider(width: 1),
                  Expanded(child: stack),
                ],
              )
            : stack,
        bottomNavigationBar: (isWide || hideNavChrome)
            ? null
            : NavigationBar(
                selectedIndex: tab,
                onDestinationSelected: (i) =>
                    ref.read(tabIndexProvider.notifier).set(i),
                destinations: [
                  for (final (icon, selectedIcon, label) in _destinations)
                    NavigationDestination(
                      icon: PhosphorIcon(icon, size: 20),
                      selectedIcon: PhosphorIcon(selectedIcon, size: 20),
                      label: label,
                    ),
                ],
              ),
      ),
    );
  }
}
