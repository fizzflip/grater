import 'dart:ui';

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';
import 'package:phosphoricons_flutter/phosphoricons_flutter.dart';

import 'features/analytics/analytics_screen.dart';
import 'features/search/search_screen.dart';
import 'features/sprint/sprint_runner_screen.dart';
import 'features/sprint/sprint_widgets.dart';
import 'features/today/today_screen.dart';
import 'state/providers.dart';
import 'state/sprint_launcher.dart';
import 'theme/grater_theme.dart';

/// Top-level 4-tab navigation shell with cross-platform exit & Back handling:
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
  late final AppLifecycleListener _lifecycle;

  @override
  void initState() {
    super.initState();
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

  Future<void> _handleBackPop(int tab, ActiveSprintSession? active) async {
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
    final isWide =
        MediaQuery.sizeOf(context).width >= GraterTokens.wideBreakpoint;
    final tab = ref.watch(tabIndexProvider);
    final queue = ref.watch(sprintQueueProvider);
    final startIdx = ref.watch(sprintStartIndexProvider);
    final active = ref.watch(activeSprintSessionProvider);
    final hideNavChrome = tab == 1 && queue.isNotEmpty;
    final pages = <Widget>[
      const TodayScreen(),
      SprintRunnerScreen(
        questionIds: queue,
        initialIndex: startIdx,
        isActive: tab == 1,
      ),
      const SearchScreen(),
      const AnalyticsScreen(),
    ];
    final stack = IndexedStack(key: _stackKey, index: tab, children: pages);

    return PopScope(
      canPop: tab == 0 && active == null,
      onPopInvokedWithResult: (didPop, _) {
        if (didPop) return;
        _handleBackPop(tab, active);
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
