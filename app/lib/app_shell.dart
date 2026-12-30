import 'dart:ui';

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import 'features/analytics/analytics_screen.dart';
import 'features/search/search_screen.dart';
import 'features/sprint/sprint_jump_sheet.dart';
import 'features/sprint/sprint_runner_screen.dart';
import 'features/syllabus/syllabus_screen.dart';
import 'features/today/today_screen.dart';
import 'state/providers.dart';
import 'state/sprint_launcher.dart';
import 'theme/app_icons.dart';
import 'theme/grater_theme.dart';

/// Top-level 4-tab navigation shell (`Today`, `Syllabus`, `Search`, `Progress`)
/// with a full-screen Sprint overlay driven solely by `sprintQueueProvider`.
///
/// - Lazy tab mounting + dirty-tab refresh across `Today`, `Syllabus`, `Progress`.
/// - Desktop window close (`AppLifecycleListener.onExitRequested`): finalizes
///   any active sprint session cleanly before allowing exit.
/// - Android system Back (`PopScope`): prompts before leaving an active Sprint,
///   navigates back to `Today` from secondary tabs, and finalizes any active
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
    (
      PhosphorIconsRegular.treeStructure,
      PhosphorIconsFill.treeStructure,
      'Syllabus',
    ),
    (
      PhosphorIconsRegular.magnifyingGlass,
      PhosphorIconsFill.magnifyingGlass,
      'Search',
    ),
    (PhosphorIconsRegular.chartBar, PhosphorIconsFill.chartBar, 'Progress'),
  ];

  // Preserves both tab state and active Sprint state (stopwatch, selected
  // answers, jump index, scroll) when resizing across the 900px breakpoint.
  final GlobalKey _stackKey = GlobalKey();
  final GlobalKey _sprintKey = GlobalKey();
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
    if ((tab == 0 || tab == 1 || tab == 3) && notifier.consume(tab)) {
      invalidateTabData(ref, tab);
    }
  }

  Future<void> _handleBackPop(int tab, bool sprintActive) async {
    final active = ref.read(activeSprintSessionProvider);
    if (sprintActive && active != null) {
      final confirmed = await showSprintExitDialog(
        context,
        savedCount: active.savedCount,
        totalCount: active.totalCount,
      );
      if (!confirmed || !mounted) return;
      await finishActiveSprintSession(ref);
      if (!mounted) return;
      exitSprintToTab(ref);
      return;
    }
    if (sprintActive) {
      exitSprintToTab(ref);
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
    ref.listen<List<String>>(sprintQueueProvider, (prev, next) {
      final wasActive = prev != null && prev.isNotEmpty;
      final isActive = next.isNotEmpty;
      if (wasActive && !isActive) {
        _refreshIfDirty(ref.read(tabIndexProvider));
      }
    });
    final isWide =
        MediaQuery.sizeOf(context).width >= GraterTokens.wideBreakpoint;
    final rawTab = ref.watch(tabIndexProvider);
    final tab = rawTab.clamp(0, _destinations.length - 1);
    final queue = ref.watch(sprintQueueProvider);
    final startIdx = ref.watch(sprintStartIndexProvider);
    final hasActiveSession = ref.watch(
      activeSprintSessionProvider.select((s) => s != null),
    );
    final sprintActive = queue.isNotEmpty;
    final pages = <Widget>[
      const TodayScreen(),
      _visitedTabs.contains(1)
          ? const SyllabusScreen(embedded: true)
          : const SizedBox.shrink(),
      _visitedTabs.contains(2) ? const SearchScreen() : const SizedBox.shrink(),
      _visitedTabs.contains(3)
          ? const AnalyticsScreen()
          : const SizedBox.shrink(),
    ];
    final stack = IndexedStack(key: _stackKey, index: tab, children: pages);
    final content = Stack(
      fit: StackFit.expand,
      children: [
        Offstage(
          offstage: sprintActive,
          child: ExcludeFocus(
            excluding: sprintActive,
            child: TickerMode(enabled: !sprintActive, child: stack),
          ),
        ),
        if (sprintActive)
          SprintRunnerScreen(
            key: _sprintKey,
            questionIds: queue,
            initialIndex: startIdx,
            isActive: true,
          ),
      ],
    );

    return PopScope(
      canPop: tab == 0 && !sprintActive && !hasActiveSession,
      onPopInvokedWithResult: (didPop, _) {
        if (didPop) return;
        _handleBackPop(tab, sprintActive);
      },
      child: Scaffold(
        body: isWide && !sprintActive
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
                  Expanded(child: content),
                ],
              )
            : content,
        bottomNavigationBar: (isWide || sprintActive)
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
