import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../bridge/bridge.dart' as rust_api;
import '../../core/app_constants.dart';
import '../../core/formatters.dart';
import '../../state/providers.dart';
import '../../theme/app_icons.dart';
import '../../theme/grater_theme.dart';
import '../../widgets/grater_widgets.dart';
import '../../widgets/shared_components.dart';
import '../../widgets/sprint_dialogs.dart';
import '../search/question_viewer_screen.dart';

/// "Progress · Mistakes, History & Saved" with non-truncating segment labels,
/// active-source counts, unique drill count, searchable Saved tab, and retry views.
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
    final windowDays = ref.watch(diagnosticsWindowProvider);
    final dueOnly = ref.watch(mistakeDueOnlyProvider);
    final unfilteredMistakesCount = ref.watch(
      (dueOnly ? dueMistakesProvider : allMistakesProvider).select(
        (a) => a.value?.length ?? 0,
      ),
    );
    final sprintsCount = ref.watch(
      sprintHistoryProvider.select((a) => a.value?.length ?? 0),
    );
    final savedCount = ref.watch(
      savedQuestionsProvider.select((a) => a.value?.length ?? 0),
    );

    final subtitle = switch (_tab) {
      0 =>
        dueOnly
            ? '$unfilteredMistakesCount due for re-attempt'
            : '$unfilteredMistakesCount logged in ${windowDays}d',
      1 => '$sprintsCount completed sprints',
      _ => '$savedCount bookmarked or noted',
    };

    return Scaffold(
      appBar: AppBar(
        leading: IconButton(
          tooltip: 'Back to Progress',
          icon: PhosphorIcon(PhosphorIconsRegular.arrowLeft, size: 20),
          onPressed: () => Navigator.pop(context),
        ),
        title: TwoLineAppBarTitle(
          title: 'Mistakes & History',
          subtitle: subtitle,
        ),
        bottom: PreferredSize(
          preferredSize: const Size.fromHeight(60),
          child: Align(
            alignment: Alignment.topCenter,
            child: ConstrainedBox(
              constraints: const BoxConstraints(
                maxWidth: GraterTokens.dashboardMaxWidth,
              ),
              child: Padding(
                padding: const EdgeInsets.fromLTRB(
                  GraterTokens.pageMargin,
                  0,
                  GraterTokens.pageMargin,
                  GraterTokens.md,
                ),
                child: GraterSegmentedControl<int>(
                  semanticLabel: 'History view',
                  segments: const [
                    (0, 'Mistakes'),
                    (1, 'History'),
                    (2, 'Saved'),
                  ],
                  selected: _tab,
                  onChanged: (v) => setState(() => _tab = v),
                ),
              ),
            ),
          ),
        ),
      ),
      body: switch (_tab) {
        0 => _MistakesTab(
          onRedrill: (rows) => _redrill(context, rows),
          onOpenViewer: (row) => _openMistakeViewer(context, row),
        ),
        1 => const _SprintHistoryTab(),
        _ => const _SavedTab(),
      },
    );
  }
}

class _MistakesTab extends ConsumerStatefulWidget {
  final ValueChanged<List<rust_api.MistakeRowDto>> onRedrill;
  final ValueChanged<rust_api.MistakeRowDto> onOpenViewer;

  const _MistakesTab({required this.onRedrill, required this.onOpenViewer});

  @override
  ConsumerState<_MistakesTab> createState() => _MistakesTabState();
}

class _MistakesTabState extends ConsumerState<_MistakesTab> {
  String? _busySimilarItemId;

  Future<void> _practiceSimilar(String itemId) async {
    if (_busySimilarItemId != null) return;
    setState(() => _busySimilarItemId = itemId);
    try {
      final launched = await launchSimilarDrillWithFeedback(
        context,
        ref,
        questionId: itemId,
        originTab: 3,
      );
      if (launched && mounted && Navigator.of(context).canPop()) {
        Navigator.of(context).pop();
      }
    } finally {
      if (mounted) setState(() => _busySimilarItemId = null);
    }
  }

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    final counts = ref.watch(mistakeCountsProvider);
    final mistakesAsync = ref.watch(mistakesProvider);
    final dueOnly = ref.watch(mistakeDueOnlyProvider);
    final dueCount = ref.watch(
      dueMistakesProvider.select((a) => a.value?.length ?? 0),
    );
    final selectedTag = ref.watch(mistakeTagFilterProvider);
    final loadedMistakes = mistakesAsync.value ?? const [];
    final hasMistakes = loadedMistakes.isNotEmpty;
    final uniqueVisibleCount = {
      for (final m in loadedMistakes) m.itemId,
    }.length;
    final filterTags = <(String?, String)>[(null, 'All'), ...kErrorTags];
    final falseMasteryCount = selectedTag == null
        ? counts.falseMastery
        : loadedMistakes.where((m) => m.falseMastery).length;
    final hasActiveFilter = selectedTag != null || dueOnly;

    String chipLabel(String? code, String label) {
      final count = code == null ? counts.total : (counts.byTag[code] ?? 0);
      return '$label ($count)';
    }

    return ResponsiveColumn(
      maxWidth: GraterTokens.dashboardMaxWidth,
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
                                dueOnly
                                    ? 'Re-drill due mistakes'
                                    : 'Re-drill missed PYQs',
                                style: tt.titleSmall?.copyWith(
                                  color: cs.onSecondaryContainer,
                                ),
                              ),
                              const SizedBox(height: GraterTokens.xs),
                              Text(
                                '$uniqueVisibleCount unique ${dueOnly ? 'FSRS-due' : 'questions'}'
                                ' · $falseMasteryCount False Mastery',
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
                              ? () => widget.onRedrill(loadedMistakes)
                              : null,
                          icon: PhosphorIcon(PhosphorIconsFill.play, size: 16),
                          label: Text(dueOnly ? 'Re-drill due' : 'Practice'),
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
                        FilterChip(
                          label: Text('Due now ($dueCount)'),
                          selected: dueOnly,
                          onSelected: (v) =>
                              ref.read(mistakeDueOnlyProvider.notifier).set(v),
                        ),
                        const SizedBox(width: GraterTokens.sm),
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
                child: Padding(
                  padding: EdgeInsets.all(GraterTokens.xl),
                  child: Center(child: CircularProgressIndicator()),
                ),
              ),
            ],
            error: (e, _) => [
              SliverToBoxAdapter(
                child: AsyncErrorRetryView(
                  message: 'Could not load mistakes: $e',
                  onRetry: () {
                    ref.invalidate(allMistakesProvider);
                    ref.invalidate(dueMistakesProvider);
                  },
                ),
              ),
            ],
            data: (rows) => rows.isEmpty
                ? [
                    SliverToBoxAdapter(
                      child: EmptyStateView(
                        icon: PhosphorIconsRegular.checkCircle,
                        title: dueOnly && selectedTag == null
                            ? 'No due mistakes right now'
                            : hasActiveFilter
                            ? 'No mistakes match this filter'
                            : 'No mistakes logged yet',
                        subtitle: dueOnly && selectedTag == null
                            ? 'All previously missed items are scheduled for later review.'
                            : hasActiveFilter
                            ? 'Try another root-cause tag or clear all active filters.'
                            : 'Complete your first daily sprint to track False Mastery traps and root causes here.',
                        action: FilledButton(
                          onPressed: hasActiveFilter
                              ? () {
                                  ref
                                      .read(mistakeTagFilterProvider.notifier)
                                      .set(null);
                                  ref
                                      .read(mistakeDueOnlyProvider.notifier)
                                      .set(false);
                                }
                              : () {
                                  ref.read(tabIndexProvider.notifier).set(0);
                                  if (Navigator.of(context).canPop()) {
                                    Navigator.of(context).pop();
                                  }
                                },
                          child: Text(
                            hasActiveFilter
                                ? 'Clear filter'
                                : 'Start first sprint',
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
                          final busy = _busySimilarItemId == row.itemId;
                          return Padding(
                            padding: const EdgeInsets.only(
                              bottom: GraterTokens.sm,
                            ),
                            child: GraterCard(
                              onTap: () => widget.onOpenViewer(row),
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
                                              const FalseMasteryBadge(),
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
                                          style: tt.bodySmall?.copyWith(
                                            fontFeatures: const [
                                              FontFeature.tabularFigures(),
                                            ],
                                          ),
                                        ),
                                      ),
                                      TextButton(
                                        onPressed: busy
                                            ? null
                                            : () =>
                                                  _practiceSimilar(row.itemId),
                                        child: const Text('Similar'),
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

  void _showSprintDetails(
    BuildContext context,
    rust_api.SprintHistoryRowDto row,
  ) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    final acc = row.totalQuestions == 0
        ? 0
        : ((row.correct / row.totalQuestions) * 100).round();
    showDialog<void>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: Text(formatSessionModeLabel(row.mode)),
        content: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(formatRelativeDate(row.startedAtMs), style: tt.bodySmall),
            const SizedBox(height: GraterTokens.md),
            Text(
              'Score: ${formatSignedMarks(row.totalScore)}\n'
              'Negative bleed: -${row.negBleed.toStringAsFixed(2)}\n'
              'Accuracy: $acc% (${row.correct}/${row.totalQuestions})\n'
              'Wrong: ${row.wrong} · Skipped: ${row.skipped}\n'
              'Elapsed: ${formatElapsedMs(row.elapsedMs)}',
              style: tt.bodyMedium?.copyWith(
                color: cs.onSurface,
                height: 1.5,
                fontFeatures: const [FontFeature.tabularFigures()],
              ),
            ),
          ],
        ),
        actions: [
          FilledButton(
            onPressed: () => Navigator.pop(ctx),
            child: const Text('Close'),
          ),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    final dark = Theme.of(context).brightness == Brightness.dark;
    final historyAsync = ref.watch(sprintHistoryProvider);
    final historyRows = historyAsync.value ?? const [];
    final net = _netMarks(historyRows);

    return ResponsiveColumn(
      maxWidth: GraterTokens.dashboardMaxWidth,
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
                child: Padding(
                  padding: EdgeInsets.all(GraterTokens.xl),
                  child: Center(child: CircularProgressIndicator()),
                ),
              ),
            ],
            error: (e, _) => [
              SliverToBoxAdapter(
                child: AsyncErrorRetryView(
                  message: 'Could not load sprint history: $e',
                  onRetry: () => ref.invalidate(sprintHistoryProvider),
                ),
              ),
            ],
            data: (rows) => rows.isEmpty
                ? const [
                    SliverToBoxAdapter(
                      child: EmptyStateView(
                        icon: PhosphorIconsRegular.clockCounterClockwise,
                        title: 'No completed sprints yet',
                        subtitle:
                            'Finish a sprint from Today or Progress to review session totals here.',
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
                              onTap: () => _showSprintDetails(context, row),
                              surfaceColor: cs.surfaceContainerLowest,
                              borderRadius: BorderRadius.circular(
                                GraterTokens.radiusLg,
                              ),
                              padding: const EdgeInsets.all(GraterTokens.md),
                              child: Row(
                                children: [
                                  Expanded(
                                    child: Column(
                                      crossAxisAlignment:
                                          CrossAxisAlignment.start,
                                      children: [
                                        Row(
                                          mainAxisAlignment:
                                              MainAxisAlignment.spaceBetween,
                                          children: [
                                            Text(
                                              formatRelativeDate(
                                                row.startedAtMs,
                                              ),
                                              style: tt.bodySmall,
                                            ),
                                            Text(
                                              formatSignedMarks(row.totalScore),
                                              style: GraterTokens.captionMono
                                                  .copyWith(
                                                    color: row.totalScore >= 0
                                                        ? GraterTokens.success(
                                                            dark,
                                                          )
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
                                  const SizedBox(width: GraterTokens.xs),
                                  PhosphorIcon(
                                    PhosphorIconsRegular.caretRight,
                                    size: 16,
                                    color: cs.onSurfaceVariant,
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

class _SavedTab extends ConsumerStatefulWidget {
  const _SavedTab();

  @override
  ConsumerState<_SavedTab> createState() => _SavedTabState();
}

class _SavedTabState extends ConsumerState<_SavedTab> {
  final TextEditingController _searchCtrl = TextEditingController();
  String _filter = 'ALL'; // ALL | BOOKMARKED | NOTED
  String _query = '';

  @override
  void dispose() {
    _searchCtrl.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    final savedAsync = ref.watch(savedQuestionsProvider);

    return ResponsiveColumn(
      maxWidth: GraterTokens.dashboardMaxWidth,
      child: savedAsync.when(
        loading: () => const Center(child: CircularProgressIndicator()),
        error: (e, _) => AsyncErrorRetryView(
          message: 'Could not load saved items: $e',
          onRetry: () => ref.invalidate(savedQuestionsProvider),
        ),
        data: (rows) {
          if (rows.isEmpty) {
            return const EmptyStateView(
              icon: PhosphorIconsRegular.bookmarkSimple,
              title: 'No saved questions yet',
              subtitle:
                  'Bookmark a question or save a short revision note from Answer Review or Question Viewer.',
            );
          }
          final q = _query.trim().toLowerCase();
          final filtered = rows.where((r) {
            if (_filter == 'BOOKMARKED' && !r.isBookmarked) return false;
            if (_filter == 'NOTED' && r.noteText.isEmpty) return false;
            if (q.isNotEmpty) {
              final hay = '${r.sourceLabel} ${r.topicTitle} ${r.noteText}'
                  .toLowerCase();
              if (!hay.contains(q)) return false;
            }
            return true;
          }).toList();

          return Column(
            children: [
              Padding(
                padding: const EdgeInsets.fromLTRB(
                  GraterTokens.pageMargin,
                  GraterTokens.md,
                  GraterTokens.pageMargin,
                  GraterTokens.xs,
                ),
                child: TextField(
                  controller: _searchCtrl,
                  onChanged: (v) => setState(() => _query = v),
                  decoration: InputDecoration(
                    hintText: 'Filter saved notes & bookmarks…',
                    prefixIcon: PhosphorIcon(
                      PhosphorIconsRegular.magnifyingGlass,
                      size: 18,
                    ),
                    suffixIcon: _query.isEmpty
                        ? null
                        : IconButton(
                            tooltip: 'Clear filter',
                            icon: PhosphorIcon(
                              PhosphorIconsRegular.x,
                              size: 16,
                            ),
                            onPressed: () {
                              _searchCtrl.clear();
                              setState(() => _query = '');
                            },
                          ),
                    isDense: true,
                  ),
                ),
              ),
              Padding(
                padding: const EdgeInsets.fromLTRB(
                  GraterTokens.pageMargin,
                  0,
                  GraterTokens.pageMargin,
                  GraterTokens.xs,
                ),
                child: Align(
                  alignment: Alignment.centerLeft,
                  child: Wrap(
                    spacing: GraterTokens.sm,
                    children: [
                      for (final (code, label) in const [
                        ('ALL', 'All'),
                        ('BOOKMARKED', 'Bookmarked'),
                        ('NOTED', 'Noted'),
                      ])
                        ChoiceChip(
                          label: Text(label),
                          selected: _filter == code,
                          onSelected: (_) => setState(() => _filter = code),
                        ),
                    ],
                  ),
                ),
              ),
              Expanded(
                child: filtered.isEmpty
                    ? EmptyStateView(
                        icon: PhosphorIconsRegular.funnel,
                        title: 'No saved items match',
                        subtitle: 'Try clearing the search or filter.',
                        action: OutlinedButton(
                          onPressed: () {
                            _searchCtrl.clear();
                            setState(() {
                              _filter = 'ALL';
                              _query = '';
                            });
                          },
                          child: const Text('Clear filter'),
                        ),
                      )
                    : ListView.builder(
                        keyboardDismissBehavior:
                            ScrollViewKeyboardDismissBehavior.onDrag,
                        padding: EdgeInsets.fromLTRB(
                          GraterTokens.pageMargin,
                          GraterTokens.xs,
                          GraterTokens.pageMargin,
                          GraterTokens.lg +
                              MediaQuery.paddingOf(context).bottom,
                        ),
                        itemCount: filtered.length,
                        itemBuilder: (ctx, i) {
                          final row = filtered[i];
                          return Padding(
                            padding: const EdgeInsets.only(
                              bottom: GraterTokens.sm,
                            ),
                            child: GraterCard(
                              onTap: () => Navigator.of(ctx).push<void>(
                                MaterialPageRoute<void>(
                                  builder: (_) => QuestionViewerScreen(
                                    questionId: row.itemId,
                                    topicId: row.topicId,
                                    topicTitle: row.topicTitle,
                                    originTab: 3,
                                    backTooltip: 'Back to Saved',
                                  ),
                                ),
                              ),
                              surfaceColor: cs.surfaceContainerLowest,
                              padding: const EdgeInsets.all(GraterTokens.md),
                              child: Column(
                                crossAxisAlignment: CrossAxisAlignment.start,
                                children: [
                                  Wrap(
                                    spacing: GraterTokens.sm,
                                    runSpacing: GraterTokens.xs,
                                    crossAxisAlignment:
                                        WrapCrossAlignment.center,
                                    children: [
                                      Text(
                                        row.sourceLabel,
                                        style: GraterTokens.captionMono
                                            .copyWith(color: cs.onSurface),
                                      ),
                                      if (row.isBookmarked)
                                        const StatusBadge(label: 'Bookmarked'),
                                      Text(row.topicTitle, style: tt.bodySmall),
                                    ],
                                  ),
                                  if (row.noteText.isNotEmpty) ...[
                                    const SizedBox(height: GraterTokens.xs),
                                    Text(row.noteText, style: tt.bodyMedium),
                                  ],
                                ],
                              ),
                            ),
                          );
                        },
                      ),
              ),
            ],
          );
        },
      ),
    );
  }
}
