import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:phosphoricons_flutter/phosphoricons_flutter.dart';

import '../bridge/api.dart' as rust_api;
import '../state/providers.dart';
import '../theme/grater_theme.dart';
import '../widgets/grater_widgets.dart';

/// "Progress · Mistakes & History" from the Stitch design.
class MistakesHistoryScreen extends ConsumerStatefulWidget {
  const MistakesHistoryScreen({super.key});

  @override
  ConsumerState<MistakesHistoryScreen> createState() =>
      _MistakesHistoryScreenState();
}

class _MistakesHistoryScreenState extends ConsumerState<MistakesHistoryScreen>
    with SingleTickerProviderStateMixin {
  late final TabController _tabs = TabController(length: 2, vsync: this);

  @override
  void dispose() {
    _tabs.dispose();
    super.dispose();
  }

  Future<void> _redrill(BuildContext context, WidgetRef ref) async {
    final mistakes = await ref
        .read(bridgeProvider)
        .getMistakes(
          windowDays: ref.read(diagnosticsWindowProvider),
          errorTag: ref.read(mistakeTagFilterProvider),
          limit: 40,
        );
    final ids = mistakes.map((m) => m.itemId).toList();
    if (ids.isEmpty || !context.mounted) return;
    ref.read(sprintOriginTabProvider.notifier).set(3);
    ref.read(sprintStartIndexProvider.notifier).set(0);
    ref.read(sprintQueueProvider.notifier).set(ids);
    ref.read(tabIndexProvider.notifier).set(1);
  }

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    final mistakesAsync = ref.watch(mistakesProvider);
    final historyAsync = ref.watch(sprintHistoryProvider);
    final selectedTag = ref.watch(mistakeTagFilterProvider);
    const tags = [
      (null, 'All'),
      ('CONCEPT_GAP', 'Concept'),
      ('FORGOT_FORMULA', 'Formula'),
      ('SILLY_CALC', 'Calc'),
      ('MISREAD', 'Misread'),
      ('MSQ_PARTIAL', 'MSQ-1'),
      ('TIME_PRESSURE', 'Time'),
    ];

    return Scaffold(
      appBar: AppBar(
        leading: IconButton(
          tooltip: 'Back to Progress',
          icon: PhosphorIcon(PhosphorIconsFill.arrowLeft, size: 20),
          onPressed: () => Navigator.pop(context),
        ),
        title: const Text('Mistakes & History'),
      ),
      body: Column(
        children: [
          Padding(
            padding: const EdgeInsets.symmetric(
              horizontal: GraterTokens.pageMargin,
              vertical: GraterTokens.sm,
            ),
            child: TabBar(
              controller: _tabs,
              tabs: const [
                Tab(text: 'Mistakes'),
                Tab(text: 'Sprint History'),
              ],
            ),
          ),
          Expanded(
            child: TabBarView(
              controller: _tabs,
              children: [
                ResponsiveColumn(
                  maxWidth: 900,
                  child: ListView(
                    children: [
                      const SizedBox(height: GraterTokens.lg),
                      Text('Mistakes', style: tt.headlineMedium),
                      const SizedBox(height: GraterTokens.xs),
                      Text(
                        'Last ${ref.watch(diagnosticsWindowProvider)} days · '
                        '${mistakesAsync.value?.length ?? 0} missed · '
                        '${historyAsync.value?.length ?? 0} sprints',
                        style: tt.bodySmall,
                      ),
                      const SizedBox(height: GraterTokens.lg),
                      Wrap(
                        spacing: GraterTokens.sm,
                        children: [
                          StatusBadge(
                            label:
                                'Mistakes (${mistakesAsync.value?.length ?? 0})',
                          ),
                          StatusBadge(
                            label:
                                'Sprint History (${historyAsync.value?.length ?? 0})',
                          ),
                        ],
                      ),
                      const SizedBox(height: GraterTokens.md),
                      GraterCard(
                        child: Row(
                          children: [
                            Expanded(
                              child: Column(
                                crossAxisAlignment: CrossAxisAlignment.start,
                                children: [
                                  Text(
                                    'Re-drill missed PYQs',
                                    style: tt.titleSmall,
                                  ),
                                  const SizedBox(height: GraterTokens.xs),
                                  Text(
                                    '${mistakesAsync.value?.length ?? 0} due for review · '
                                    '${mistakesAsync.value?.where((m) => m.falseMastery).length ?? 0} False Mastery traps',
                                    style: tt.bodySmall,
                                  ),
                                ],
                              ),
                            ),
                            FilledButton(
                              onPressed: () => _redrill(context, ref),
                              child: const Text('Practice'),
                            ),
                          ],
                        ),
                      ),
                      const SizedBox(height: GraterTokens.sm),
                      Text('Filter by root cause', style: tt.titleSmall),
                      const SizedBox(height: GraterTokens.sm),
                      SingleChildScrollView(
                        scrollDirection: Axis.horizontal,
                        child: Row(
                          children: [
                            for (final (code, label) in tags) ...[
                              ChoiceChip(
                                label: Text(label),
                                selected: selectedTag == code,
                                onSelected: (_) => ref
                                    .read(mistakeTagFilterProvider.notifier)
                                    .set(code),
                              ),
                              const SizedBox(width: GraterTokens.sm),
                            ],
                          ],
                        ),
                      ),
                      const SizedBox(height: GraterTokens.md),
                      mistakesAsync.when(
                        loading: () =>
                            const Center(child: CircularProgressIndicator()),
                        error: (e, _) => Text('Error: $e'),
                        data: (rows) => rows.isEmpty
                            ? GraterCard(
                                child: Column(
                                  crossAxisAlignment: CrossAxisAlignment.start,
                                  children: [
                                    Text(
                                      'No mistakes logged yet',
                                      style: tt.titleSmall,
                                    ),
                                    const SizedBox(height: GraterTokens.xs),
                                    Text(
                                      'Complete your first daily sprint to track '
                                      'False Mastery traps, root causes, and '
                                      'sprint history here.',
                                      style: tt.bodySmall,
                                    ),
                                    const SizedBox(height: GraterTokens.md),
                                    FilledButton(
                                      onPressed: () => ref
                                          .read(tabIndexProvider.notifier)
                                          .set(0),
                                      child: const Text('Start first sprint'),
                                    ),
                                  ],
                                ),
                              )
                            : GraterCard(
                                padding: EdgeInsets.zero,
                                child: Column(
                                  children: [
                                    for (final row in rows)
                                      Material(
                                        color: Colors.transparent,
                                        child: ListTile(
                                          dense: true,
                                          title: Text(
                                            '${row.sourceLabel}'
                                            '${row.falseMastery ? ' · FALSE MASTERY' : ''}',
                                            style: tt.titleSmall,
                                          ),
                                          subtitle: Text(
                                            '${row.topicTitle} · '
                                            '${row.errorTag ?? 'Untagged'} · '
                                            '${formatElapsedMs(row.elapsedMs)}',
                                            style: tt.bodySmall,
                                          ),
                                          trailing: Text(
                                            '${row.scoreDelta >= 0 ? '+' : ''}${row.scoreDelta.toStringAsFixed(2)}',
                                            style: GraterTokens.captionMono
                                                .copyWith(color: cs.error),
                                          ),
                                          onTap: () {
                                            ref
                                                .read(
                                                  sprintOriginTabProvider
                                                      .notifier,
                                                )
                                                .set(3);
                                            ref
                                                .read(
                                                  sprintStartIndexProvider
                                                      .notifier,
                                                )
                                                .set(0);
                                            ref
                                                .read(
                                                  sprintQueueProvider.notifier,
                                                )
                                                .set([row.itemId]);
                                            ref
                                                .read(tabIndexProvider.notifier)
                                                .set(1);
                                          },
                                        ),
                                      ),
                                  ],
                                ),
                              ),
                      ),
                      const SizedBox(height: GraterTokens.section),
                    ],
                  ),
                ),
                ResponsiveColumn(
                  maxWidth: 900,
                  child: ListView(
                    children: [
                      const SizedBox(height: GraterTokens.lg),
                      GraterCard(
                        child: Row(
                          mainAxisAlignment: MainAxisAlignment.spaceAround,
                          children: [
                            Expanded(
                              child: _stat(
                                'Sprints',
                                '${historyAsync.value?.length ?? 0}',
                                tt,
                                cs,
                              ),
                            ),
                            Expanded(
                              child: _stat(
                                'Avg accuracy',
                                '${_avgAccuracy(historyAsync.value ?? const [])}%',
                                tt,
                                cs,
                              ),
                            ),
                            Expanded(
                              child: _stat(
                                'Net marks',
                                '+${_netMarks(historyAsync.value ?? const []).toStringAsFixed(1)}',
                                tt,
                                cs,
                              ),
                            ),
                          ],
                        ),
                      ),
                      const SizedBox(height: GraterTokens.md),
                      historyAsync.when(
                        loading: () =>
                            const Center(child: CircularProgressIndicator()),
                        error: (e, _) => Text('Error: $e'),
                        data: (rows) => rows.isEmpty
                            ? GraterCard(
                                child: Text(
                                  'No completed sprints yet.',
                                  style: tt.bodyMedium,
                                ),
                              )
                            : GraterCard(
                                padding: EdgeInsets.zero,
                                child: Column(
                                  children: [
                                    for (final row in rows)
                                      Material(
                                        color: Colors.transparent,
                                        child: ListTile(
                                          dense: true,
                                          title: Text(
                                            'Daily Sprint (${row.totalQuestions}/${row.totalQuestions})',
                                            style: tt.titleSmall,
                                          ),
                                          subtitle: Text(
                                            '${formatRelativeDate(row.startedAtMs)} · '
                                            '${row.correct} right · ${row.skipped} skipped · ${row.wrong} wrong · '
                                            '${formatElapsedMs(row.elapsedMs)}',
                                            style: tt.bodySmall,
                                          ),
                                          trailing: Text(
                                            '+${row.totalScore.toStringAsFixed(2)}',
                                            style: GraterTokens.captionMono
                                                .copyWith(
                                                  color: GraterTokens.success(
                                                    Theme.of(
                                                          context,
                                                        ).brightness ==
                                                        Brightness.dark,
                                                  ),
                                                ),
                                          ),
                                        ),
                                      ),
                                  ],
                                ),
                              ),
                      ),
                      const SizedBox(height: GraterTokens.section),
                    ],
                  ),
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }

  static Widget _stat(
    String label,
    String value,
    TextTheme tt,
    ColorScheme cs,
  ) => Column(
    mainAxisSize: MainAxisSize.min,
    children: [
      Text(
        value,
        style: GraterTokens.mono(size: 16).copyWith(color: cs.primary),
      ),
      const SizedBox(height: GraterTokens.xs),
      Text(label, style: tt.bodySmall),
    ],
  );

  static int _avgAccuracy(List<rust_api.SprintHistoryRowDto> rows) {
    if (rows.isEmpty) return 0;
    final total = rows.fold<int>(0, (s, r) => s + r.totalQuestions);
    if (total == 0) return 0;
    return ((rows.fold<int>(0, (s, r) => s + r.correct) / total) * 100).round();
  }

  static double _netMarks(List<rust_api.SprintHistoryRowDto> rows) =>
      rows.fold<double>(0, (s, r) => s + r.totalScore);
}
