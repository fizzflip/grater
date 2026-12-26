import 'dart:math' as math;

import 'package:fl_chart/fl_chart.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:phosphoricons_flutter/phosphoricons_flutter.dart';

import '../../bridge/api.dart' as rust_api;
import '../../core/app_constants.dart';
import '../../state/providers.dart';
import '../../theme/grater_theme.dart';
import '../../widgets/grater_widgets.dart';
import '../settings/settings_screen.dart';
import '../mistakes_history_screen.dart';

class _QuadrantSpot extends ScatterSpot {
  final rust_api.QuadrantRowDto row;

  _QuadrantSpot(super.x, super.y, {required this.row, super.dotPainter});
}

class AnalyticsScreen extends ConsumerWidget {
  const AnalyticsScreen({super.key});

  String _detoxLabel(rust_api.DetoxPrescriptionDto detox) => switch (detox) {
    rust_api.DetoxPrescriptionDto.skipDiscipline => 'Skip discipline',
    rust_api.DetoxPrescriptionDto.msqDeconstructor => 'MSQ deconstructor',
    rust_api.DetoxPrescriptionDto.calcSprint => 'Calc sprint',
    rust_api.DetoxPrescriptionDto.speedLadder => 'Speed ladder',
  };

  Color _quadrantColor(String quadrant, BuildContext context) {
    final dark = Theme.of(context).brightness == Brightness.dark;
    return switch (quadrant) {
      'FAST_RIGHT' => GraterTokens.success(dark),
      'SLOW_RIGHT' => GraterTokens.warning(dark),
      'FAST_WRONG' => GraterTokens.fastWrong,
      _ => Theme.of(context).colorScheme.error,
    };
  }

  Future<void> _launchTopicDrill(
    BuildContext context,
    WidgetRef ref,
    String topicId,
  ) async {
    try {
      final ids = await ref
          .read(bridgeProvider)
          .getTopicQuestionIds(topicId: topicId, limit: 8);
      if (!context.mounted) return;
      if (ids.isEmpty) {
        final titles = ref.read(topicTitlesProvider).value ?? const {};
        final label = titles[topicId] ?? topicId;
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(content: Text('No active questions for $label')),
        );
        return;
      }
      ref.read(sprintSessionModeProvider.notifier).set('TOPIC_DRILL');
      ref.read(sprintOriginTabProvider.notifier).set(3);
      ref.read(sprintStartIndexProvider.notifier).set(0);
      ref.read(sprintQueueProvider.notifier).set(ids);
      ref.read(tabIndexProvider.notifier).set(1);
    } catch (e) {
      if (context.mounted) {
        ScaffoldMessenger.of(
          context,
        ).showSnackBar(SnackBar(content: Text('Error: $e')));
      }
    }
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final days = ref.watch(diagnosticsWindowProvider);
    final dashAsync = ref.watch(diagnosticsProvider);
    final mistakesCount = ref.watch(mistakesProvider).value?.length;
    final sprintsCount = ref.watch(sprintHistoryProvider).value?.length;
    final titles = ref.watch(topicTitlesProvider).value ?? const {};
    final historySubtitle = (mistakesCount != null && sprintsCount != null)
        ? '$mistakesCount mistakes · $sprintsCount sprints'
        : 'Review tagged root causes and past sprints';

    return Scaffold(
      appBar: AppBar(
        title: const Text('Progress'),
        actions: [
          IconButton(
            tooltip: 'Settings',
            icon: PhosphorIcon(PhosphorIconsFill.gearSix, size: 20),
            onPressed: () => showSettingsSheet(context),
          ),
          const SizedBox(width: GraterTokens.sm),
        ],
      ),
      body: Column(
        children: [
          Align(
            alignment: Alignment.topCenter,
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 900),
              child: Padding(
                padding: const EdgeInsets.fromLTRB(16, 12, 16, 4),
                child: SizedBox(
                  width: double.infinity,
                  child: SegmentedButton<int>(
                    segments: const [
                      ButtonSegment(value: 7, label: Text('7d')),
                      ButtonSegment(value: 14, label: Text('14d')),
                      ButtonSegment(value: 30, label: Text('30d')),
                    ],
                    selected: {days},
                    onSelectionChanged: (s) => ref
                        .read(diagnosticsWindowProvider.notifier)
                        .set(s.first),
                  ),
                ),
              ),
            ),
          ),
          Expanded(
            child: dashAsync.when(
              loading: () => const Center(child: CircularProgressIndicator()),
              error: (e, _) => Center(child: Text('Analytics error: $e')),
              data: (dash) => ResponsiveColumn(
                maxWidth: 900,
                padding: const EdgeInsets.fromLTRB(16, 12, 16, 16),
                child: ListView(
                  children: [
                    GraterCard(
                      onTap: () => Navigator.of(context).push<void>(
                        MaterialPageRoute<void>(
                          builder: (_) => const MistakesHistoryScreen(),
                        ),
                      ),
                      child: Row(
                        children: [
                          PhosphorIcon(
                            PhosphorIconsFill.trendUp,
                            size: 22,
                            color: Theme.of(context).colorScheme.primary,
                          ),
                          const SizedBox(width: GraterTokens.md),
                          Expanded(
                            child: Column(
                              crossAxisAlignment: CrossAxisAlignment.start,
                              children: [
                                Text(
                                  'Mistakes & Sprint History',
                                  style: Theme.of(context).textTheme.titleSmall,
                                ),
                                Text(
                                  historySubtitle,
                                  style: Theme.of(context).textTheme.bodySmall,
                                ),
                              ],
                            ),
                          ),
                          PhosphorIcon(PhosphorIconsFill.caretRight, size: 18),
                        ],
                      ),
                    ),
                    const SizedBox(height: GraterTokens.md),
                    GraterCard(
                      padding: const EdgeInsets.all(GraterTokens.md),
                      child: Row(
                        children: [
                          PhosphorIcon(
                            PhosphorIconsFill.lightning,
                            size: 20,
                            color: GraterTokens.warning(
                              Theme.of(context).brightness == Brightness.dark,
                            ),
                          ),
                          const SizedBox(width: GraterTokens.md),
                          Expanded(
                            child: Column(
                              crossAxisAlignment: CrossAxisAlignment.start,
                              children: [
                                Text(
                                  'Detox: ${_detoxLabel(dash.recommendedDetox)}',
                                  style: Theme.of(context).textTheme.titleSmall,
                                ),
                                const SizedBox(height: GraterTokens.xs),
                                Text(
                                  dash.detoxReason,
                                  style: Theme.of(context).textTheme.bodySmall,
                                ),
                              ],
                            ),
                          ),
                        ],
                      ),
                    ),
                    const SizedBox(height: 16),
                    Text(
                      'Speed × Accuracy Quadrants',
                      style: Theme.of(context).textTheme.titleMedium,
                    ),
                    const SizedBox(height: 8),
                    SizedBox(
                      height: 240,
                      child: Card(
                        child: Padding(
                          padding: const EdgeInsets.fromLTRB(12, 16, 16, 12),
                          child: dash.quadrants.isEmpty
                              ? const Center(
                                  child: Text(
                                    'Solve at least 3 questions in a topic to plot quadrants.',
                                  ),
                                )
                              : () {
                                  final maxObserved = dash.quadrants
                                      .map((q) => q.speedRatio)
                                      .fold<double>(0.0, math.max);
                                  final maxX = math.max(
                                    2.2,
                                    (maxObserved * 1.1 * 2).ceilToDouble() / 2,
                                  );
                                  final spots = [
                                    for (final q in dash.quadrants)
                                      _QuadrantSpot(
                                        q.speedRatio.clamp(0.05, maxX - 0.05),
                                        q.accuracyPct.clamp(0, 100),
                                        row: q,
                                        dotPainter: FlDotCirclePainter(
                                          radius: 7,
                                          color: _quadrantColor(
                                            q.quadrant,
                                            context,
                                          ),
                                        ),
                                      ),
                                  ];
                                  final colorScheme = Theme.of(
                                    context,
                                  ).colorScheme;
                                  return ScatterChart(
                                    duration: Duration.zero,
                                    ScatterChartData(
                                      minX: 0,
                                      maxX: maxX,
                                      minY: 0,
                                      maxY: 100,
                                      gridData: FlGridData(
                                        show: true,
                                        verticalInterval: 0.1,
                                        horizontalInterval: 10,
                                        checkToShowVerticalLine: (v) =>
                                            (v - 1.10).abs() < 0.01 ||
                                            (v * 2 - (v * 2).round()).abs() <
                                                0.01,
                                        getDrawingVerticalLine: (v) =>
                                            (v - 1.10).abs() < 0.01
                                            ? FlLine(
                                                color: Theme.of(context)
                                                    .colorScheme
                                                    .primary
                                                    .withValues(alpha: 0.7),
                                                strokeWidth: 1.4,
                                                dashArray: [6, 4],
                                              )
                                            : FlLine(
                                                color: Theme.of(context)
                                                    .dividerColor
                                                    .withValues(alpha: 0.35),
                                                strokeWidth: 0.6,
                                              ),
                                        checkToShowHorizontalLine: (v) =>
                                            (v - 70).abs() < 0.01 ||
                                            (v % 25).abs() < 0.01,
                                        getDrawingHorizontalLine: (v) =>
                                            (v - 70).abs() < 0.01
                                            ? FlLine(
                                                color: Theme.of(context)
                                                    .colorScheme
                                                    .primary
                                                    .withValues(alpha: 0.7),
                                                strokeWidth: 1.4,
                                                dashArray: [6, 4],
                                              )
                                            : FlLine(
                                                color: Theme.of(context)
                                                    .dividerColor
                                                    .withValues(alpha: 0.35),
                                                strokeWidth: 0.6,
                                              ),
                                      ),
                                      scatterTouchData: ScatterTouchData(
                                        touchTooltipData: ScatterTouchTooltipData(
                                          getTooltipColor: (_) =>
                                              colorScheme.inverseSurface,
                                          getTooltipItems: (spot) {
                                            if (spot is! _QuadrantSpot) {
                                              return null;
                                            }
                                            final q = spot.row;
                                            final label =
                                                titles[q.topicId] ?? q.topicId;
                                            return ScatterTooltipItem(
                                              '$label\nn=${q.attemptsN} · '
                                              '${q.accuracyPct.toStringAsFixed(0)}% · '
                                              '${q.speedRatio.toStringAsFixed(2)}x',
                                              textStyle: TextStyle(
                                                color: colorScheme
                                                    .onInverseSurface,
                                                fontSize: 12,
                                              ),
                                            );
                                          },
                                        ),
                                      ),
                                      titlesData: const FlTitlesData(
                                        topTitles: AxisTitles(
                                          sideTitles: SideTitles(
                                            showTitles: false,
                                          ),
                                        ),
                                        rightTitles: AxisTitles(
                                          sideTitles: SideTitles(
                                            showTitles: false,
                                          ),
                                        ),
                                        bottomTitles: AxisTitles(
                                          axisNameWidget: Text(
                                            'Speed ratio (actual / expected)',
                                          ),
                                          sideTitles: SideTitles(
                                            showTitles: true,
                                            reservedSize: 24,
                                          ),
                                        ),
                                        leftTitles: AxisTitles(
                                          axisNameWidget: Text('Accuracy %'),
                                          sideTitles: SideTitles(
                                            showTitles: true,
                                            reservedSize: 36,
                                          ),
                                        ),
                                      ),
                                      scatterSpots: spots,
                                    ),
                                  );
                                }(),
                        ),
                      ),
                    ),
                    const SizedBox(height: 4),
                    Text(
                      'X: actual / expected time (0–2.2×) · Y: topic accuracy (0–100%)',
                      style: Theme.of(context).textTheme.labelSmall,
                    ),
                    const SizedBox(height: 8),
                    Wrap(
                      spacing: 12,
                      runSpacing: 4,
                      children: [
                        for (final (color, label) in [
                          ('FAST_RIGHT', 'Fast Right'),
                          ('SLOW_RIGHT', 'Slow Right'),
                          ('FAST_WRONG', 'Fast Wrong'),
                          ('SLOW_WRONG', 'Slow Wrong'),
                        ])
                          Row(
                            mainAxisSize: MainAxisSize.min,
                            children: [
                              Container(
                                width: 10,
                                height: 10,
                                decoration: BoxDecoration(
                                  color: _quadrantColor(color, context),
                                  shape: BoxShape.circle,
                                ),
                              ),
                              const SizedBox(width: 4),
                              Text(
                                label,
                                style: Theme.of(context).textTheme.labelSmall,
                              ),
                            ],
                          ),
                      ],
                    ),
                    const SizedBox(height: 16),
                    Text(
                      'Confidence Calibration',
                      style: Theme.of(context).textTheme.titleMedium,
                    ),
                    const SizedBox(height: 8),
                    Card(
                      child: Padding(
                        padding: const EdgeInsets.all(12),
                        child: dash.calibration.isEmpty
                            ? const Text('No graded attempts yet.')
                            : Column(
                                children: [
                                  for (final c in dash.calibration)
                                    Padding(
                                      padding: const EdgeInsets.symmetric(
                                        vertical: 6,
                                      ),
                                      child: Column(
                                        crossAxisAlignment:
                                            CrossAxisAlignment.start,
                                        children: [
                                          SizedBox(
                                            width: double.infinity,
                                            child: Wrap(
                                              alignment:
                                                  WrapAlignment.spaceBetween,
                                              spacing: 8,
                                              runSpacing: 2,
                                              children: [
                                                Text(
                                                  '${formatConfidenceLabel(c.confidence)} (n=${c.total})',
                                                ),
                                                Text(
                                                  '${c.actualAccPct.toStringAsFixed(1)}%'
                                                  '${c.falseMasteryHits > 0 ? ' · ${c.falseMasteryHits} false mastery' : ''}',
                                                  style: TextStyle(
                                                    color:
                                                        c.falseMasteryHits > 0
                                                        ? Colors.redAccent
                                                        : null,
                                                    fontWeight: FontWeight.w600,
                                                  ),
                                                ),
                                              ],
                                            ),
                                          ),
                                          const SizedBox(height: 4),
                                          LinearProgressIndicator(
                                            value: (c.actualAccPct / 100.0)
                                                .clamp(0.0, 1.0),
                                            color: c.falseMasteryHits > 0
                                                ? Colors.redAccent
                                                : null,
                                          ),
                                        ],
                                      ),
                                    ),
                                ],
                              ),
                      ),
                    ),
                    const SizedBox(height: 16),
                    Text(
                      'Negative-Marking Bleed',
                      style: Theme.of(context).textTheme.titleMedium,
                    ),
                    const SizedBox(height: 8),
                    Card(
                      child: dash.bleed.isEmpty
                          ? const ListTile(
                              title: Text(
                                'Zero negative-marking bleed in this window!',
                              ),
                            )
                          : Column(
                              children: [
                                for (final b in dash.bleed)
                                  Material(
                                    color: Colors.transparent,
                                    child: ListTile(
                                      title: Text(
                                        titles[b.topicId] ?? b.topicId,
                                      ),
                                      subtitle: Text(
                                        '${b.negMistakes} penalties · ${b.recklessGuesses} wild guesses',
                                      ),
                                      trailing: Text(
                                        '-${b.marksBled.toStringAsFixed(2)}',
                                        style: const TextStyle(
                                          color: Colors.redAccent,
                                          fontWeight: FontWeight.bold,
                                        ),
                                      ),
                                      onTap: () => _launchTopicDrill(
                                        context,
                                        ref,
                                        b.topicId,
                                      ),
                                    ),
                                  ),
                              ],
                            ),
                    ),
                    const SizedBox(height: 16),
                    Text(
                      'Top ROI Topics (Tap to Drill)',
                      style: Theme.of(context).textTheme.titleMedium,
                    ),
                    const SizedBox(height: 8),
                    Card(
                      child: dash.topRoi.isEmpty
                          ? const ListTile(
                              title: Text('No ROI topics available yet.'),
                            )
                          : Column(
                              children: [
                                for (final r in dash.topRoi)
                                  Material(
                                    color: Colors.transparent,
                                    child: ListTile(
                                      dense: true,
                                      title: Text(
                                        '${titles[r.topicId] ?? r.topicId} (${r.domain.toUpperCase()})',
                                      ),
                                      subtitle: Text(
                                        'Weight: ${r.csWeight.toStringAsFixed(1)} marks'
                                        ' · Mastery: ${(r.mastery * 100).toStringAsFixed(0)}%',
                                      ),
                                      trailing: Chip(
                                        label: Text(
                                          '${r.roiMarksPerHr.toStringAsFixed(2)} m/hr',
                                        ),
                                      ),
                                      onTap: () => _launchTopicDrill(
                                        context,
                                        ref,
                                        r.topicId,
                                      ),
                                    ),
                                  ),
                              ],
                            ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}
