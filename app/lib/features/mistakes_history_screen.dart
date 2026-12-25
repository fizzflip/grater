import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:phosphoricons_flutter/phosphoricons_flutter.dart';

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
                      Row(
                        children: [
                          Expanded(
                            child: Text(
                              'Re-drill missed PYQs',
                              style: tt.titleMedium,
                            ),
                          ),
                          FilledButton(
                            onPressed: () => _redrill(context, ref),
                            child: const Text('Practice'),
                          ),
                        ],
                      ),
                      const SizedBox(height: GraterTokens.md),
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
}
