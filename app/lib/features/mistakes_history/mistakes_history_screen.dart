import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../bridge/api.dart' as rust_api;
import '../../core/app_constants.dart';
import '../../core/formatters.dart';
import '../../state/providers.dart';
import '../../theme/app_icons.dart';
import '../../theme/grater_theme.dart';
import '../../widgets/grater_widgets.dart';
import '../../widgets/sprint_dialogs.dart';
import '../search/question_viewer_screen.dart';

/// "Progress · Mistakes & History" matching the Stitch HTML spec:
/// AppBar with 2-line title + pill 2-way segmented switcher, tonal Re-drill
/// banner, individual mistake & sprint cards, and 3 individual KPI cards.
class MistakesHistoryScreen extends ConsumerStatefulWidget {
  const MistakesHistoryScreen({super.key});

  @override
  ConsumerState<MistakesHistoryScreen> createState() =>
      _MistakesHistoryScreenState();
}

class _MistakesHistoryScreenState extends ConsumerState<MistakesHistoryScreen> {
  int _tab = 0;

  Future<void> _openInSprint(BuildContext context, List<String> ids) async {
    if (ids.isEmpty) return;
    final launched = await launchSprintQueueWithDialog(
      context,
      ref,
      questionIds: ids,
      mode: 'DETOX',
      originTab: 3,
    );
    if (launched && context.mounted && Navigator.of(context).canPop()) {
      Navigator.of(context).pop();
    }
  }

  Future<void> _redrill(
    BuildContext context,
    List<rust_api.MistakeRowDto> visibleMistakes,
  ) async {
    final seen = <String>{};
    final ids = <String>[
      for (final m in visibleMistakes)
        if (seen.add(m.itemId)) m.itemId,
    ];
    if (ids.isEmpty) {
      ScaffoldMessenger.of(context).showSnackBar(
        const SnackBar(content: Text('No mistakes match the current filter')),
      );
      return;
    }
    await _openInSprint(context, ids);
  }

  void _openMistakeViewer(BuildContext context, rust_api.MistakeRowDto row) {
    Navigator.of(context).push<void>(
      MaterialPageRoute<void>(
        builder: (_) => QuestionViewerScreen(
          questionId: row.itemId,
          topicId: row.topicId,
          topicTitle: row.topicTitle,
          originTab: 3,
          backTooltip: 'Back to Mistakes',
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final tt = Theme.of(context).textTheme;
    final windowDays = ref.watch(diagnosticsWindowProvider);
    final unfilteredMistakesCount = ref.watch(
      allMistakesProvider.select((a) => a.value?.length ?? 0),
    );
    final sprintsCount = ref.watch(
      sprintHistoryProvider.select((a) => a.value?.length ?? 0),
    );

    return Scaffold(
      appBar: AppBar(
        leading: IconButton(
          tooltip: 'Back to Progress',
          icon: PhosphorIcon(PhosphorIconsRegular.arrowLeft, size: 20),
          onPressed: () => Navigator.pop(context),
        ),
        title: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text('Mistakes', style: tt.headlineMedium),
            Text(
              '$unfilteredMistakesCount in ${windowDays}d · $sprintsCount sprints total',
              style: tt.bodySmall?.copyWith(
                fontFeatures: const [FontFeature.tabularFigures()],
              ),
            ),
          ],
        ),
        bottom: PreferredSize(
          preferredSize: const Size.fromHeight(60),
          child: Align(
            alignment: Alignment.topCenter,
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 896),
              child: Padding(
                padding: const EdgeInsets.fromLTRB(
                  GraterTokens.pageMargin,
                  0,
                  GraterTokens.pageMargin,
                  GraterTokens.md,
                ),
                child: GraterSegmentedControl<int>(
                  semanticLabel: 'History view',
                  segments: [
                    (0, 'Mistakes ($unfilteredMistakesCount)'),
                    (1, 'Sprint History ($sprintsCount)'),
                  ],
                  selected: _tab,
                  onChanged: (v) => setState(() => _tab = v),
                ),
              ),
            ),
          ),
        ),
      ),
      body: _tab == 0
          ? _MistakesTab(
              onRedrill: (rows) => _redrill(context, rows),
              onOpenViewer: (row) => _openMistakeViewer(context, row),
            )
          : const _SprintHistoryTab(),
    );
  }
}

class _MistakesTab extends ConsumerWidget {
  final ValueChanged<List<rust_api.MistakeRowDto>> onRedrill;
  final ValueChanged<rust_api.MistakeRowDto> onOpenViewer;

  const _MistakesTab({required this.onRedrill, required this.onOpenViewer});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    final dark = Theme.of(context).brightness == Brightness.dark;
    final counts = ref.watch(mistakeCountsProvider);
    final mistakesAsync = ref.watch(mistakesProvider);
    final selectedTag = ref.watch(mistakeTagFilterProvider);
    final loadedMistakes = mistakesAsync.value ?? const [];
    final hasMistakes = loadedMistakes.isNotEmpty;
    final filterTags = <(String?, String)>[(null, 'All'), ...kErrorTags];
    final falseMasteryCount = selectedTag == null
        ? counts.falseMastery
        : loadedMistakes.where((m) => m.falseMastery).length;

    String chipLabel(String? code, String label) {
      final count = code == null ? counts.total : (counts.byTag[code] ?? 0);
      return '$label ($count)';
    }

    return ResponsiveColumn(
      maxWidth: 896,
      child: CustomScrollView(
        slivers: [
          SliverPadding(
            padding: const EdgeInsets.fromLTRB(
              GraterTokens.pageMargin,
              GraterTokens.pageMargin,
              GraterTokens.pageMargin,
              0,
            ),
            sliver: SliverToBoxAdapter(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  // Secondary-container tonal Re-drill banner
                  Container(
                    padding: const EdgeInsets.all(GraterTokens.lg),
                    decoration: BoxDecoration(
                      color: cs.secondaryContainer,
                      borderRadius: BorderRadius.circular(
                        GraterTokens.radiusLg,
                      ),
                    ),
                    child: Row(
                      children: [
                        Expanded(
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            children: [
                              Text(
                                'Re-drill missed PYQs',
                                style: tt.titleSmall?.copyWith(
                                  color: cs.onSecondaryContainer,
                                ),
                              ),
                              const SizedBox(height: GraterTokens.xs),
                              Text(
                                '${loadedMistakes.length} due for review · '
                                '$falseMasteryCount False Mastery traps',
                                style: tt.bodySmall?.copyWith(
                                  color: cs.onSecondaryContainer.withValues(
                                    alpha: 0.85,
                                  ),
                                  fontFeatures: const [
                                    FontFeature.tabularFigures(),
                                  ],
                                ),
                              ),
                            ],
                          ),
                        ),
                        const SizedBox(width: GraterTokens.md),
                        FilledButton.icon(
                          onPressed: hasMistakes
                              ? () => onRedrill(loadedMistakes)
                              : null,
                          icon: PhosphorIcon(PhosphorIconsFill.play, size: 16),
                          label: const Text('Practice'),
                        ),
                      ],
                    ),
                  ),
                  const SizedBox(height: GraterTokens.md),
                  Text('Filter by root cause', style: tt.titleSmall),
                  const SizedBox(height: GraterTokens.sm),
                  SingleChildScrollView(
                    scrollDirection: Axis.horizontal,
                    child: Row(
                      children: [
                        for (final (code, label) in filterTags) ...[
                          ChoiceChip(
                            label: Text(chipLabel(code, label)),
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
                ],
              ),
            ),
          ),
          ...mistakesAsync.when(
            loading: () => const [
              SliverToBoxAdapter(
                child: Center(child: CircularProgressIndicator()),
              ),
            ],
            error: (e, _) => [
              SliverPadding(
                padding: const EdgeInsets.symmetric(
                  horizontal: GraterTokens.pageMargin,
                ),
                sliver: SliverToBoxAdapter(child: Text('Error: $e')),
              ),
            ],
            data: (rows) => rows.isEmpty
                ? [
                    SliverPadding(
                      padding: const EdgeInsets.symmetric(
                        horizontal: GraterTokens.pageMargin,
                        vertical: GraterTokens.section,
                      ),
                      sliver: SliverToBoxAdapter(
                        child: Column(
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            Container(
                              width: 56,
                              height: 56,
                              decoration: BoxDecoration(
                                color: cs.secondaryContainer,
                                shape: BoxShape.circle,
                              ),
                              alignment: Alignment.center,
                              child: PhosphorIcon(
                                PhosphorIconsRegular.checkCircle,
                                size: 28,
                                color: cs.onSecondaryContainer,
                              ),
                            ),
                            const SizedBox(height: GraterTokens.md),
                            Text(
                              selectedTag == null
                                  ? 'No mistakes logged yet'
                                  : 'No mistakes match this filter',
                              style: tt.headlineMedium,
                              textAlign: TextAlign.center,
                            ),
                            const SizedBox(height: GraterTokens.xs),
                            Text(
                              selectedTag == null
                                  ? 'Complete your first daily sprint to track '
                                        'False Mastery traps, root causes, and '
                                        'sprint history here.'
                                  : 'Try another root-cause tag or clear the filter.',
                              style: tt.bodyMedium?.copyWith(
                                color: cs.onSurfaceVariant,
                              ),
                              textAlign: TextAlign.center,
                            ),
                            const SizedBox(height: GraterTokens.lg),
                            FilledButton(
                              onPressed: selectedTag != null
                                  ? () => ref
                                        .read(mistakeTagFilterProvider.notifier)
                                        .set(null)
                                  : () {
                                      ref
                                          .read(tabIndexProvider.notifier)
                                          .set(0);
                                      if (Navigator.of(context).canPop()) {
                                        Navigator.of(context).pop();
                                      }
                                    },
                              child: Text(
                                selectedTag != null
                                    ? 'Clear filter'
                                    : 'Start first sprint',
                              ),
                            ),
                          ],
                        ),
                      ),
                    ),
                  ]
                : [
                    SliverPadding(
                      padding: const EdgeInsets.symmetric(
                        horizontal: GraterTokens.pageMargin,
                      ),
                      sliver: SliverList.builder(
                        itemCount: rows.length,
                        itemBuilder: (_, i) {
                          final row = rows[i];
                          return Padding(
                            padding: const EdgeInsets.only(
                              bottom: GraterTokens.sm,
                            ),
                            child: GraterCard(
                              onTap: () => onOpenViewer(row),
                              surfaceColor: cs.surfaceContainerLowest,
                              borderRadius: BorderRadius.circular(
                                GraterTokens.radiusLg,
                              ),
                              padding: const EdgeInsets.all(GraterTokens.md),
                              child: Column(
                                crossAxisAlignment: CrossAxisAlignment.start,
                                children: [
                                  Row(
                                    children: [
                                      Expanded(
                                        child: Wrap(
                                          spacing: GraterTokens.sm,
                                          runSpacing: GraterTokens.xs,
                                          crossAxisAlignment:
                                              WrapCrossAlignment.center,
                                          children: [
                                            Text(
                                              row.sourceLabel,
                                              style: GraterTokens.captionMono
                                                  .copyWith(
                                                    color: cs.onSurface,
                                                  ),
                                            ),
                                            if (row.falseMastery)
                                              StatusBadge(
                                                label: 'FALSE MASTERY',
                                                background:
                                                    GraterTokens.warningContainer(
                                                      dark,
                                                    ),
                                                foreground:
                                                    GraterTokens.onWarningContainer(
                                                      dark,
                                                    ),
                                                border: Border.all(
                                                  color: GraterTokens.warning(
                                                    dark,
                                                  ).withValues(alpha: 0.4),
                                                ),
                                              ),
                                          ],
                                        ),
                                      ),
                                      const SizedBox(width: GraterTokens.sm),
                                      Text(
                                        formatSignedMarks(row.scoreDelta),
                                        style: GraterTokens.captionMono
                                            .copyWith(color: cs.error),
                                      ),
                                    ],
                                  ),
                                  const SizedBox(height: GraterTokens.xs),
                                  Row(
                                    children: [
                                      Expanded(
                                        child: Text(
                                          '${row.topicTitle} · '
                                          '${row.errorTag ?? 'Untagged'} · '
                                          '${formatElapsedMs(row.elapsedMs)}',
                                          style: tt.bodySmall,
                                        ),
                                      ),
                                      PhosphorIcon(
                                        PhosphorIconsRegular.caretRight,
                                        size: 16,
                                        color: cs.onSurfaceVariant,
                                      ),
                                    ],
                                  ),
                                ],
                              ),
                            ),
                          );
                        },
                      ),
                    ),
                  ],
          ),
          SliverToBoxAdapter(
            child: SizedBox(
              height: GraterTokens.lg + MediaQuery.paddingOf(context).bottom,
            ),
          ),
        ],
      ),
    );
  }
}

class _SprintHistoryTab extends ConsumerWidget {
  const _SprintHistoryTab();

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    final dark = Theme.of(context).brightness == Brightness.dark;
    final historyAsync = ref.watch(sprintHistoryProvider);
    final historyRows = historyAsync.value ?? const [];
    final net = _netMarks(historyRows);

    return ResponsiveColumn(
      maxWidth: 896,
      child: CustomScrollView(
        slivers: [
          SliverPadding(
            padding: const EdgeInsets.fromLTRB(
              GraterTokens.pageMargin,
              GraterTokens.pageMargin,
              GraterTokens.pageMargin,
              0,
            ),
            sliver: SliverToBoxAdapter(
              child: Column(
                children: [
                  // 3 individual KPI cards
                  Row(
                    children: [
                      Expanded(
                        child: _kpiCard(
                          'Sprints',
                          '${historyRows.length}',
                          cs.onSurface,
                          tt,
                        ),
                      ),
                      const SizedBox(width: GraterTokens.sm),
                      Expanded(
                        child: _kpiCard(
                          'Avg accuracy',
                          '${_avgAccuracy(historyRows)}%',
                          cs.onSurface,
                          tt,
                        ),
                      ),
                      const SizedBox(width: GraterTokens.sm),
                      Expanded(
                        child: _kpiCard(
                          'Net marks',
                          formatSignedMarks(net, decimals: 1),
                          net >= 0 ? GraterTokens.success(dark) : cs.error,
                          tt,
                        ),
                      ),
                    ],
                  ),
                  const SizedBox(height: GraterTokens.md),
                ],
              ),
            ),
          ),
          ...historyAsync.when(
            loading: () => const [
              SliverToBoxAdapter(
                child: Center(child: CircularProgressIndicator()),
              ),
            ],
            error: (e, _) => [
              SliverPadding(
                padding: const EdgeInsets.symmetric(
                  horizontal: GraterTokens.pageMargin,
                ),
                sliver: SliverToBoxAdapter(child: Text('Error: $e')),
              ),
            ],
            data: (rows) => rows.isEmpty
                ? [
                    SliverPadding(
                      padding: const EdgeInsets.symmetric(
                        horizontal: GraterTokens.pageMargin,
                      ),
                      sliver: SliverToBoxAdapter(
                        child: GraterCard(
                          child: Text(
                            'No completed sprints yet.',
                            style: tt.bodyMedium,
                          ),
                        ),
                      ),
                    ),
                  ]
                : [
                    SliverPadding(
                      padding: const EdgeInsets.symmetric(
                        horizontal: GraterTokens.pageMargin,
                      ),
                      sliver: SliverList.builder(
                        itemCount: rows.length,
                        itemBuilder: (_, i) {
                          final row = rows[i];
                          return Padding(
                            padding: const EdgeInsets.only(
                              bottom: GraterTokens.sm,
                            ),
                            child: GraterCard(
                              surfaceColor: cs.surfaceContainerLowest,
                              borderRadius: BorderRadius.circular(
                                GraterTokens.radiusLg,
                              ),
                              padding: const EdgeInsets.all(GraterTokens.md),
                              child: Column(
                                crossAxisAlignment: CrossAxisAlignment.start,
                                children: [
                                  Row(
                                    mainAxisAlignment:
                                        MainAxisAlignment.spaceBetween,
                                    children: [
                                      Text(
                                        formatRelativeDate(row.startedAtMs),
                                        style: tt.bodySmall,
                                      ),
                                      Text(
                                        formatSignedMarks(row.totalScore),
                                        style: GraterTokens.captionMono
                                            .copyWith(
                                              color: row.totalScore >= 0
                                                  ? GraterTokens.success(dark)
                                                  : cs.error,
                                            ),
                                      ),
                                    ],
                                  ),
                                  const SizedBox(height: GraterTokens.xs),
                                  Text(
                                    '${formatSessionModeLabel(row.mode)} (${row.totalQuestions})',
                                    style: tt.titleSmall,
                                  ),
                                  const SizedBox(height: GraterTokens.xs),
                                  Text(
                                    '${row.correct} right · ${row.skipped} skipped · '
                                    '${row.wrong} wrong · ${formatElapsedMs(row.elapsedMs)}',
                                    style: tt.bodySmall?.copyWith(
                                      fontFeatures: const [
                                        FontFeature.tabularFigures(),
                                      ],
                                    ),
                                  ),
                                ],
                              ),
                            ),
                          );
                        },
                      ),
                    ),
                  ],
          ),
          SliverToBoxAdapter(
            child: SizedBox(
              height: GraterTokens.lg + MediaQuery.paddingOf(context).bottom,
            ),
          ),
        ],
      ),
    );
  }

  static Widget _kpiCard(
    String label,
    String value,
    Color valueColor,
    TextTheme tt,
  ) => GraterCard(
    padding: const EdgeInsets.all(GraterTokens.md),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: [
        Text(
          value,
          style: tt.headlineMedium?.copyWith(
            color: valueColor,
            fontFeatures: const [FontFeature.tabularFigures()],
          ),
        ),
        const SizedBox(height: GraterTokens.xs),
        Text(label, style: tt.bodySmall),
      ],
    ),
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
