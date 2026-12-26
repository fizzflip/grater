import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';
import 'package:phosphoricons_flutter/phosphoricons_flutter.dart';

import '../bridge/api.dart' as rust_api;
import '../core/app_constants.dart';
import '../state/providers.dart';
import '../state/sprint_launcher.dart';
import '../theme/grater_theme.dart';
import '../widgets/grater_widgets.dart';

/// "Progress · Mistakes & History" matching the Stitch HTML spec:
/// contextual 2-line header, pill 2-way segmented switcher, tonal Re-drill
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
    final launched = await launchSprintQueue(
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

  Future<void> _redrill(BuildContext context) async {
    try {
      final mistakes = await ref
          .read(bridgeProvider)
          .getMistakes(
            windowDays: ref.read(diagnosticsWindowProvider),
            errorTag: ref.read(mistakeTagFilterProvider),
            limit: 40,
          );
      if (!context.mounted) return;
      final ids = mistakes.map((m) => m.itemId).toList();
      if (ids.isEmpty) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(content: Text('No mistakes match the current filter')),
        );
        return;
      }
      _openInSprint(context, ids);
    } catch (e) {
      if (!context.mounted) return;
      ScaffoldMessenger.of(
        context,
      ).showSnackBar(SnackBar(content: Text('Failed to start re-drill: $e')));
    }
  }

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    final dark = Theme.of(context).brightness == Brightness.dark;
    final windowDays = ref.watch(diagnosticsWindowProvider);
    final mistakesAsync = ref.watch(mistakesProvider);
    final historyAsync = ref.watch(sprintHistoryProvider);
    final selectedTag = ref.watch(mistakeTagFilterProvider);
    final loadedMistakes = mistakesAsync.value ?? const [];
    final historyRows = historyAsync.value ?? const [];
    final hasMistakes = loadedMistakes.isNotEmpty;
    final filterTags = <(String?, String)>[(null, 'All'), ...kErrorTags];

    // Counts are truthful: only show per-tag counts when unfiltered (All)
    // or on the currently selected tag filter.
    String chipLabel(String? code, String label) {
      if (selectedTag == null) {
        final count = code == null
            ? loadedMistakes.length
            : loadedMistakes.where((m) => m.errorTag == code).length;
        return '$label ($count)';
      }
      if (selectedTag == code) return '$label (${loadedMistakes.length})';
      return label;
    }

    return Scaffold(
      body: Column(
        children: [
          // Contextual bottom-bordered header with 2-way pill segmented control
          Container(
            width: double.infinity,
            decoration: BoxDecoration(
              color: cs.surface,
              border: Border(bottom: BorderSide(color: cs.outlineVariant)),
            ),
            child: SafeArea(
              bottom: false,
              child: Align(
                alignment: Alignment.topCenter,
                child: ConstrainedBox(
                  constraints: const BoxConstraints(maxWidth: 896),
                  child: Padding(
                    padding: const EdgeInsets.fromLTRB(
                      GraterTokens.sm,
                      GraterTokens.sm,
                      GraterTokens.pageMargin,
                      GraterTokens.md,
                    ),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Row(
                          children: [
                            IconButton(
                              tooltip: 'Back to Progress',
                              icon: PhosphorIcon(
                                PhosphorIconsRegular.arrowLeft,
                                size: 20,
                              ),
                              onPressed: () => Navigator.pop(context),
                            ),
                            const SizedBox(width: GraterTokens.xs),
                            Expanded(
                              child: Column(
                                crossAxisAlignment: CrossAxisAlignment.start,
                                children: [
                                  Text('Mistakes', style: tt.headlineMedium),
                                  Text(
                                    'Last $windowDays days · '
                                    '${loadedMistakes.length} ${selectedTag == null ? 'missed' : 'matching'} · '
                                    '${historyRows.length} sprints',
                                    style: tt.bodySmall?.copyWith(
                                      fontFeatures: const [
                                        FontFeature.tabularFigures(),
                                      ],
                                    ),
                                  ),
                                ],
                              ),
                            ),
                          ],
                        ),
                        const SizedBox(height: GraterTokens.sm),
                        Padding(
                          padding: const EdgeInsets.only(left: GraterTokens.sm),
                          child: GraterSegmentedControl<int>(
                            semanticLabel: 'History view',
                            segments: [
                              (0, 'Mistakes (${loadedMistakes.length})'),
                              (1, 'Sprint History (${historyRows.length})'),
                            ],
                            selected: _tab,
                            onChanged: (v) => setState(() => _tab = v),
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
              ),
            ),
          ),
          Expanded(
            child: _tab == 0
                ? ResponsiveColumn(
                    maxWidth: 896,
                    child: ListView(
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
                                      '${loadedMistakes.where((m) => m.falseMastery).length} False Mastery traps',
                                      style: tt.bodySmall?.copyWith(
                                        color: cs.onSecondaryContainer
                                            .withValues(alpha: 0.85),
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
                                    ? () => _redrill(context)
                                    : null,
                                icon: PhosphorIcon(
                                  PhosphorIconsFill.play,
                                  size: 16,
                                ),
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
                        mistakesAsync.when(
                          loading: () =>
                              const Center(child: CircularProgressIndicator()),
                          error: (e, _) => Text('Error: $e'),
                          data: (rows) => rows.isEmpty
                              ? Padding(
                                  padding: const EdgeInsets.symmetric(
                                    vertical: GraterTokens.section,
                                  ),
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
                                        onPressed: () {
                                          ref
                                              .read(tabIndexProvider.notifier)
                                              .set(0);
                                          if (Navigator.of(context).canPop()) {
                                            Navigator.of(context).pop();
                                          }
                                        },
                                        child: const Text('Start first sprint'),
                                      ),
                                    ],
                                  ),
                                )
                              : Column(
                                  children: [
                                    for (final row in rows) ...[
                                      GraterCard(
                                        onTap: () => _openInSprint(context, [
                                          row.itemId,
                                        ]),
                                        surfaceColor: cs.surfaceContainerLowest,
                                        borderRadius: BorderRadius.circular(
                                          GraterTokens.radiusLg,
                                        ),
                                        padding: const EdgeInsets.all(
                                          GraterTokens.md,
                                        ),
                                        child: Column(
                                          crossAxisAlignment:
                                              CrossAxisAlignment.start,
                                          children: [
                                            Row(
                                              children: [
                                                Expanded(
                                                  child: Wrap(
                                                    spacing: GraterTokens.sm,
                                                    runSpacing: GraterTokens.xs,
                                                    crossAxisAlignment:
                                                        WrapCrossAlignment
                                                            .center,
                                                    children: [
                                                      Text(
                                                        row.sourceLabel,
                                                        style: GraterTokens
                                                            .captionMono
                                                            .copyWith(
                                                              color:
                                                                  cs.onSurface,
                                                            ),
                                                      ),
                                                      if (row.falseMastery)
                                                        StatusBadge(
                                                          label:
                                                              'FALSE MASTERY',
                                                          background:
                                                              GraterTokens.warningContainer(
                                                                dark,
                                                              ),
                                                          foreground:
                                                              GraterTokens.onWarningContainer(
                                                                dark,
                                                              ),
                                                          border: Border.all(
                                                            color:
                                                                GraterTokens.warning(
                                                                  dark,
                                                                ).withValues(
                                                                  alpha: 0.4,
                                                                ),
                                                          ),
                                                        ),
                                                    ],
                                                  ),
                                                ),
                                                const SizedBox(
                                                  width: GraterTokens.sm,
                                                ),
                                                Text(
                                                  formatSignedMarks(
                                                    row.scoreDelta,
                                                  ),
                                                  style: GraterTokens
                                                      .captionMono
                                                      .copyWith(
                                                        color: cs.error,
                                                      ),
                                                ),
                                              ],
                                            ),
                                            const SizedBox(
                                              height: GraterTokens.xs,
                                            ),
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
                                                  PhosphorIconsRegular
                                                      .caretRight,
                                                  size: 16,
                                                  color: cs.onSurfaceVariant,
                                                ),
                                              ],
                                            ),
                                          ],
                                        ),
                                      ),
                                      const SizedBox(height: GraterTokens.sm),
                                    ],
                                  ],
                                ),
                        ),
                        const SizedBox(height: GraterTokens.lg),
                      ],
                    ),
                  )
                : ResponsiveColumn(
                    maxWidth: 896,
                    child: ListView(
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
                              child: () {
                                final net = _netMarks(historyRows);
                                return _kpiCard(
                                  'Net marks',
                                  formatSignedMarks(net, decimals: 1),
                                  net >= 0
                                      ? GraterTokens.success(dark)
                                      : cs.error,
                                  tt,
                                );
                              }(),
                            ),
                          ],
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
                              : Column(
                                  children: [
                                    for (final row in rows) ...[
                                      GraterCard(
                                        surfaceColor: cs.surfaceContainerLowest,
                                        borderRadius: BorderRadius.circular(
                                          GraterTokens.radiusLg,
                                        ),
                                        padding: const EdgeInsets.all(
                                          GraterTokens.md,
                                        ),
                                        child: Column(
                                          crossAxisAlignment:
                                              CrossAxisAlignment.start,
                                          children: [
                                            Row(
                                              mainAxisAlignment:
                                                  MainAxisAlignment
                                                      .spaceBetween,
                                              children: [
                                                Text(
                                                  formatRelativeDate(
                                                    row.startedAtMs,
                                                  ),
                                                  style: tt.bodySmall,
                                                ),
                                                Text(
                                                  formatSignedMarks(
                                                    row.totalScore,
                                                  ),
                                                  style: GraterTokens
                                                      .captionMono
                                                      .copyWith(
                                                        color:
                                                            row.totalScore >= 0
                                                            ? GraterTokens.success(
                                                                dark,
                                                              )
                                                            : cs.error,
                                                      ),
                                                ),
                                              ],
                                            ),
                                            const SizedBox(
                                              height: GraterTokens.xs,
                                            ),
                                            Text(
                                              '${formatSessionModeLabel(row.mode)} (${row.totalQuestions})',
                                              style: tt.titleSmall,
                                            ),
                                            const SizedBox(
                                              height: GraterTokens.xs,
                                            ),
                                            Row(
                                              children: [
                                                Expanded(
                                                  child: Text(
                                                    '${row.correct} right · ${row.skipped} skipped · '
                                                    '${row.wrong} wrong · ${formatElapsedMs(row.elapsedMs)}',
                                                    style: tt.bodySmall?.copyWith(
                                                      fontFeatures: const [
                                                        FontFeature.tabularFigures(),
                                                      ],
                                                    ),
                                                  ),
                                                ),
                                                PhosphorIcon(
                                                  PhosphorIconsRegular
                                                      .caretRight,
                                                  size: 16,
                                                  color: cs.onSurfaceVariant,
                                                ),
                                              ],
                                            ),
                                          ],
                                        ),
                                      ),
                                      const SizedBox(height: GraterTokens.sm),
                                    ],
                                  ],
                                ),
                        ),
                        const SizedBox(height: GraterTokens.lg),
                      ],
                    ),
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
