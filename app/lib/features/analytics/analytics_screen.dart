import 'dart:math' as math;

import 'package:fl_chart/fl_chart.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';
import 'package:phosphoricons_flutter/phosphoricons_flutter.dart';

import '../../bridge/api.dart' as rust_api;
import '../../core/app_constants.dart';
import '../../state/providers.dart';
import '../../state/sprint_launcher.dart';
import '../../theme/grater_theme.dart';
import '../../widgets/grater_widgets.dart';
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

  Color _confidenceBarColor(String confidence, ColorScheme cs) =>
      switch (confidence) {
        'SURE' => cs.primary,
        'FIFTY' => cs.secondary,
        _ => cs.tertiary,
      };

  Future<void> _launchTopicDrill(
    BuildContext context,
    WidgetRef ref,
    String topicId,
  ) {
    final titles = ref.read(topicTitlesProvider).value ?? const {};
    return launchTopicDrill(
      context,
      ref,
      topicId: topicId,
      topicTitle: titles[topicId] ?? topicId,
      originTab: 3,
    );
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    final dark = Theme.of(context).brightness == Brightness.dark;
    final days = ref.watch(diagnosticsWindowProvider);
    final dashAsync = ref.watch(diagnosticsProvider);
    final mistakesCount = ref.watch(allMistakesProvider).value?.length;
    final sprintsCount = ref.watch(sprintHistoryProvider).value?.length;
    final titles = ref.watch(topicTitlesProvider).value ?? const {};
    final historySubtitle = (mistakesCount != null && sprintsCount != null)
        ? '$mistakesCount missed questions · $sprintsCount completed sprints'
        : 'Review tagged root causes and past sprints';

    return Scaffold(
      body: Column(
        children: [
          // Sticky bottom-bordered title header (no Settings gear on Progress,
          // per Stitch Progress_Desktop.html).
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
                    padding: const EdgeInsets.all(GraterTokens.pageMargin),
                    child: Align(
                      alignment: Alignment.centerLeft,
                      child: Text('Progress', style: tt.headlineMedium),
                    ),
                  ),
                ),
              ),
            ),
          ),
          Expanded(
            child: ResponsiveColumn(
              maxWidth: 896,
              padding: const EdgeInsets.all(GraterTokens.pageMargin),
              child: ListView(
                children: [
                  Align(
                    alignment: Alignment.centerLeft,
                    child: ConstrainedBox(
                      constraints: const BoxConstraints(maxWidth: 384),
                      child: GraterSegmentedControl<int>(
                        semanticLabel: 'Diagnostic window',
                        segments: const [(7, '7d'), (14, '14d'), (30, '30d')],
                        selected: days,
                        onChanged: (d) =>
                            ref.read(diagnosticsWindowProvider.notifier).set(d),
                      ),
                    ),
                  ),
                  const SizedBox(height: GraterTokens.md),
                  dashAsync.when(
                    loading: () => const Padding(
                      padding: EdgeInsets.symmetric(vertical: GraterTokens.xl),
                      child: Center(child: CircularProgressIndicator()),
                    ),
                    error: (e, _) => Padding(
                      padding: const EdgeInsets.symmetric(
                        vertical: GraterTokens.xl,
                      ),
                      child: Center(child: Text('Analytics error: $e')),
                    ),
                    data: (dash) => Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: [
                        // 1. Borderless tonal Detox callout
                        Container(
                          padding: const EdgeInsets.all(GraterTokens.lg),
                          decoration: BoxDecoration(
                            color: GraterTokens.warningContainer(dark),
                            borderRadius: BorderRadius.circular(
                              GraterTokens.radiusLg,
                            ),
                          ),
                          child: Row(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            children: [
                              Container(
                                width: 40,
                                height: 40,
                                decoration: BoxDecoration(
                                  color: cs.surfaceContainerLowest.withValues(
                                    alpha: dark ? 0.25 : 0.7,
                                  ),
                                  shape: BoxShape.circle,
                                ),
                                alignment: Alignment.center,
                                child: PhosphorIcon(
                                  PhosphorIconsRegular.firstAidKit,
                                  size: 22,
                                  color: GraterTokens.onWarningContainer(dark),
                                ),
                              ),
                              const SizedBox(width: GraterTokens.md),
                              Expanded(
                                child: Column(
                                  crossAxisAlignment: CrossAxisAlignment.start,
                                  children: [
                                    Text(
                                      'Detox: ${_detoxLabel(dash.recommendedDetox)}',
                                      style: tt.titleMedium?.copyWith(
                                        color: GraterTokens.onWarningContainer(
                                          dark,
                                        ),
                                      ),
                                    ),
                                    const SizedBox(height: GraterTokens.xs),
                                    Text(
                                      dash.detoxReason,
                                      style: tt.bodyMedium?.copyWith(
                                        color: GraterTokens.onWarningContainer(
                                          dark,
                                        ),
                                      ),
                                    ),
                                  ],
                                ),
                              ),
                            ],
                          ),
                        ),
                        const SizedBox(height: GraterTokens.md),
                        // 2. Mistakes & History entry card
                        GraterCard(
                          onTap: () => Navigator.of(context).push<void>(
                            MaterialPageRoute<void>(
                              builder: (_) => const MistakesHistoryScreen(),
                            ),
                          ),
                          padding: const EdgeInsets.all(GraterTokens.md),
                          child: Row(
                            children: [
                              Container(
                                width: 40,
                                height: 40,
                                decoration: BoxDecoration(
                                  color: cs.secondaryContainer,
                                  shape: BoxShape.circle,
                                ),
                                alignment: Alignment.center,
                                child: PhosphorIcon(
                                  PhosphorIconsRegular.clockCounterClockwise,
                                  size: 20,
                                  color: cs.onSecondaryContainer,
                                ),
                              ),
                              const SizedBox(width: GraterTokens.md),
                              Expanded(
                                child: Column(
                                  crossAxisAlignment: CrossAxisAlignment.start,
                                  children: [
                                    Text('Mistakes', style: tt.titleSmall),
                                    Text(
                                      historySubtitle,
                                      style: tt.bodySmall?.copyWith(
                                        fontFeatures: const [
                                          FontFeature.tabularFigures(),
                                        ],
                                      ),
                                    ),
                                  ],
                                ),
                              ),
                              PhosphorIcon(
                                PhosphorIconsRegular.caretRight,
                                size: 18,
                                color: cs.onSurfaceVariant,
                              ),
                            ],
                          ),
                        ),
                        const SizedBox(height: GraterTokens.lg),
                        // 3. Speed × Accuracy Quadrants (open section; only plot boxed)
                        const Divider(height: 1),
                        const SizedBox(height: GraterTokens.md),
                        Text(
                          'Speed × Accuracy Quadrants',
                          style: tt.titleMedium,
                        ),
                        const SizedBox(height: GraterTokens.xs),
                        Text(
                          'X: actual / expected time (0–2.2×) · Y: topic accuracy (0–100%)',
                          style: tt.bodySmall,
                        ),
                        const SizedBox(height: GraterTokens.md),
                        Container(
                          height: 240,
                          padding: const EdgeInsets.fromLTRB(12, 16, 16, 12),
                          decoration: BoxDecoration(
                            color: dark
                                ? cs.surfaceContainer
                                : cs.surfaceContainerLowest,
                            borderRadius: BorderRadius.circular(
                              GraterTokens.radiusMd,
                            ),
                            border: Border.all(color: cs.outlineVariant),
                          ),
                          child: dash.quadrants.isEmpty
                              ? Center(
                                  child: Text(
                                    'Solve at least 3 questions in a topic to plot quadrants.',
                                    style: tt.bodySmall,
                                    textAlign: TextAlign.center,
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
                                                color: cs.primary.withValues(
                                                  alpha: 0.7,
                                                ),
                                                strokeWidth: 1.4,
                                                dashArray: [6, 4],
                                              )
                                            : FlLine(
                                                color: cs.outlineVariant
                                                    .withValues(alpha: 0.35),
                                                strokeWidth: 0.6,
                                              ),
                                        checkToShowHorizontalLine: (v) =>
                                            (v - 70).abs() < 0.01 ||
                                            (v % 25).abs() < 0.01,
                                        getDrawingHorizontalLine: (v) =>
                                            (v - 70).abs() < 0.01
                                            ? FlLine(
                                                color: cs.primary.withValues(
                                                  alpha: 0.7,
                                                ),
                                                strokeWidth: 1.4,
                                                dashArray: [6, 4],
                                              )
                                            : FlLine(
                                                color: cs.outlineVariant
                                                    .withValues(alpha: 0.35),
                                                strokeWidth: 0.6,
                                              ),
                                      ),
                                      scatterTouchData: ScatterTouchData(
                                        touchTooltipData: ScatterTouchTooltipData(
                                          getTooltipColor: (_) =>
                                              cs.inverseSurface,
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
                                                color: cs.onInverseSurface,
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
                        const SizedBox(height: GraterTokens.sm),
                        Wrap(
                          spacing: GraterTokens.lg,
                          runSpacing: GraterTokens.xs,
                          children: [
                            for (final (code, label) in const [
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
                                      color: _quadrantColor(code, context),
                                      shape: BoxShape.circle,
                                    ),
                                  ),
                                  const SizedBox(width: GraterTokens.xs),
                                  Text(label, style: tt.labelSmall),
                                ],
                              ),
                          ],
                        ),
                        const SizedBox(height: GraterTokens.xl),
                        // 4. Confidence Calibration (open section)
                        const Divider(height: 1),
                        const SizedBox(height: GraterTokens.md),
                        Text('Confidence Calibration', style: tt.titleMedium),
                        const SizedBox(height: GraterTokens.md),
                        if (dash.calibration.isEmpty)
                          Text('No graded attempts yet.', style: tt.bodySmall)
                        else
                          Column(
                            children: [
                              for (final c in dash.calibration)
                                Padding(
                                  padding: const EdgeInsets.only(
                                    bottom: GraterTokens.md,
                                  ),
                                  child: Column(
                                    crossAxisAlignment:
                                        CrossAxisAlignment.start,
                                    children: [
                                      SizedBox(
                                        width: double.infinity,
                                        child: Wrap(
                                          alignment: WrapAlignment.spaceBetween,
                                          spacing: GraterTokens.sm,
                                          runSpacing: 2,
                                          children: [
                                            Text(
                                              '${formatConfidenceLabel(c.confidence)} (n=${c.total})',
                                              style: tt.labelMedium?.copyWith(
                                                fontFeatures: const [
                                                  FontFeature.tabularFigures(),
                                                ],
                                              ),
                                            ),
                                            Text(
                                              '${c.actualAccPct.toStringAsFixed(1)}%'
                                              '${c.falseMasteryHits > 0 ? ' · ${c.falseMasteryHits} false mastery' : ''}',
                                              style: GraterTokens.captionMono
                                                  .copyWith(
                                                    color:
                                                        c.falseMasteryHits > 0
                                                        ? cs.error
                                                        : cs.onSurfaceVariant,
                                                  ),
                                            ),
                                          ],
                                        ),
                                      ),
                                      const SizedBox(height: GraterTokens.xs),
                                      ClipRRect(
                                        borderRadius: BorderRadius.circular(
                                          9999,
                                        ),
                                        child: LinearProgressIndicator(
                                          value: (c.actualAccPct / 100.0).clamp(
                                            0.0,
                                            1.0,
                                          ),
                                          minHeight: 8,
                                          backgroundColor:
                                              cs.surfaceContainerHighest,
                                          color: _confidenceBarColor(
                                            c.confidence,
                                            cs,
                                          ),
                                        ),
                                      ),
                                    ],
                                  ),
                                ),
                            ],
                          ),
                        const SizedBox(height: GraterTokens.sm),
                        // 5. Negative-Marking Bleed (open divide-y list)
                        const Divider(height: 1),
                        const SizedBox(height: GraterTokens.md),
                        Text('Negative-Marking Bleed', style: tt.titleMedium),
                        const SizedBox(height: GraterTokens.xs),
                        if (dash.bleed.isEmpty)
                          Padding(
                            padding: const EdgeInsets.symmetric(
                              vertical: GraterTokens.md,
                            ),
                            child: Text(
                              'Zero negative-marking bleed in this window!',
                              style: tt.bodySmall,
                            ),
                          )
                        else
                          for (var i = 0; i < dash.bleed.length; i++) ...[
                            if (i > 0) const Divider(height: 1),
                            Builder(
                              builder: (_) {
                                final b = dash.bleed[i];
                                return InkWell(
                                  onTap: () => _launchTopicDrill(
                                    context,
                                    ref,
                                    b.topicId,
                                  ),
                                  child: Padding(
                                    padding: const EdgeInsets.symmetric(
                                      vertical: GraterTokens.md,
                                    ),
                                    child: Row(
                                      children: [
                                        Expanded(
                                          child: Column(
                                            crossAxisAlignment:
                                                CrossAxisAlignment.start,
                                            children: [
                                              Text(
                                                titles[b.topicId] ?? b.topicId,
                                                style: tt.titleSmall,
                                              ),
                                              Text(
                                                '${b.negMistakes} penalties · ${b.recklessGuesses} wild guesses',
                                                style: tt.bodySmall?.copyWith(
                                                  fontFeatures: const [
                                                    FontFeature.tabularFigures(),
                                                  ],
                                                ),
                                              ),
                                            ],
                                          ),
                                        ),
                                        Text(
                                          '-${b.marksBled.toStringAsFixed(2)}',
                                          style: GraterTokens.mono(
                                            size: 14,
                                          ).copyWith(color: cs.error),
                                        ),
                                      ],
                                    ),
                                  ),
                                );
                              },
                            ),
                          ],
                        const SizedBox(height: GraterTokens.lg),
                        // 6. Top ROI Topics (open divide-y list)
                        const Divider(height: 1),
                        const SizedBox(height: GraterTokens.md),
                        Text(
                          'Top ROI Topics (Tap to Drill)',
                          style: tt.titleMedium,
                        ),
                        const SizedBox(height: GraterTokens.xs),
                        if (dash.topRoi.isEmpty)
                          Padding(
                            padding: const EdgeInsets.symmetric(
                              vertical: GraterTokens.md,
                            ),
                            child: Text(
                              'No ROI topics available yet.',
                              style: tt.bodySmall,
                            ),
                          )
                        else
                          for (var i = 0; i < dash.topRoi.length; i++) ...[
                            if (i > 0) const Divider(height: 1),
                            Builder(
                              builder: (_) {
                                final r = dash.topRoi[i];
                                return InkWell(
                                  onTap: () => _launchTopicDrill(
                                    context,
                                    ref,
                                    r.topicId,
                                  ),
                                  child: Padding(
                                    padding: const EdgeInsets.symmetric(
                                      vertical: GraterTokens.md,
                                    ),
                                    child: Row(
                                      children: [
                                        Expanded(
                                          child: Column(
                                            crossAxisAlignment:
                                                CrossAxisAlignment.start,
                                            children: [
                                              Text(
                                                '${titles[r.topicId] ?? r.topicId} (${r.domain.toUpperCase()})',
                                                style: tt.titleSmall,
                                              ),
                                              Text(
                                                'Weight: ${r.csWeight.toStringAsFixed(1)}m · '
                                                'Mastery: ${(r.mastery * 100).toStringAsFixed(0)}%',
                                                style: tt.bodySmall?.copyWith(
                                                  fontFeatures: const [
                                                    FontFeature.tabularFigures(),
                                                  ],
                                                ),
                                              ),
                                            ],
                                          ),
                                        ),
                                        const SizedBox(width: GraterTokens.sm),
                                        StatusBadge(
                                          label:
                                              '${r.roiMarksPerHr.toStringAsFixed(2)} m/hr',
                                        ),
                                      ],
                                    ),
                                  ),
                                );
                              },
                            ),
                          ],
                        const SizedBox(height: GraterTokens.lg),
                      ],
                    ),
                  ),
                ],
              ),
            ),
          ),
        ],
      ),
    );
  }
}
