import 'dart:math' as math;

import 'package:fl_chart/fl_chart.dart';
import 'package:material_ui/material_ui.dart';

import '../../bridge/bridge.dart' as rust_api;
import '../../core/formatters.dart';
import '../../theme/app_icons.dart';
import '../../theme/grater_theme.dart';
import '../../widgets/grater_widgets.dart';
import '../../widgets/shared_components.dart';

Color quadrantColor(String quadrant, ColorScheme cs, bool dark) =>
    switch (quadrant) {
      'FAST_RIGHT' => GraterTokens.success(dark),
      'SLOW_RIGHT' => GraterTokens.warning(dark),
      'FAST_WRONG' => GraterTokens.fastWrongColor(dark),
      _ => cs.error,
    };

String _detoxLabel(rust_api.DetoxPrescriptionDto detox) => switch (detox) {
  rust_api.DetoxPrescriptionDto.skipDiscipline => 'Skip discipline',
  rust_api.DetoxPrescriptionDto.msqDeconstructor => 'MSQ deconstructor',
  rust_api.DetoxPrescriptionDto.calcSprint => 'Calc sprint',
  rust_api.DetoxPrescriptionDto.speedLadder => 'Speed ladder',
};

Color _confidenceBarColor(String confidence, ColorScheme cs) =>
    switch (confidence) {
      'SURE' => cs.primary,
      'FIFTY' => cs.secondary,
      _ => cs.tertiary,
    };

class DetoxCalloutSection extends StatelessWidget {
  final rust_api.DetoxPrescriptionDto prescription;
  final String reason;
  final VoidCallback? onStartDetoxDrill;
  final bool busy;

  const DetoxCalloutSection({
    super.key,
    required this.prescription,
    required this.reason,
    this.onStartDetoxDrill,
    this.busy = false,
  });

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    final dark = Theme.of(context).brightness == Brightness.dark;
    return Container(
      padding: const EdgeInsets.all(GraterTokens.lg),
      decoration: BoxDecoration(
        color: GraterTokens.warningContainer(dark),
        borderRadius: BorderRadius.circular(GraterTokens.radiusLg),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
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
                      'Detox: ${_detoxLabel(prescription)}',
                      style: tt.titleMedium?.copyWith(
                        color: GraterTokens.onWarningContainer(dark),
                      ),
                    ),
                    const SizedBox(height: GraterTokens.xs),
                    Text(
                      reason,
                      style: tt.bodyMedium?.copyWith(
                        color: GraterTokens.onWarningContainer(dark),
                      ),
                    ),
                  ],
                ),
              ),
            ],
          ),
          if (onStartDetoxDrill != null) ...[
            const SizedBox(height: GraterTokens.md),
            FilledButton.icon(
              onPressed: busy ? null : onStartDetoxDrill,
              style: FilledButton.styleFrom(
                backgroundColor: GraterTokens.warning(dark),
                foregroundColor: GraterTokens.onWarning(dark),
              ),
              icon: PhosphorIcon(PhosphorIconsFill.play, size: 16),
              label: const Text('Start Detox drill'),
            ),
          ],
        ],
      ),
    );
  }
}

class _QuadrantSpot extends ScatterSpot {
  final rust_api.QuadrantRowDto row;

  _QuadrantSpot(super.x, super.y, {required this.row, super.dotPainter});
}

class QuadrantsSection extends StatelessWidget {
  final List<rust_api.QuadrantRowDto> quadrants;
  final Map<String, String> titles;

  const QuadrantsSection({
    super.key,
    required this.quadrants,
    required this.titles,
  });

  String _a11ySummary() {
    var fr = 0, sr = 0, fw = 0, sw = 0;
    for (final q in quadrants) {
      switch (q.quadrant) {
        case 'FAST_RIGHT':
          fr++;
        case 'SLOW_RIGHT':
          sr++;
        case 'FAST_WRONG':
          fw++;
        default:
          sw++;
      }
    }
    return 'Speed versus accuracy scatter plot across ${quadrants.length} topics: '
        '$fr fast right, $sr slow right, $fw fast wrong, $sw slow wrong.';
  }

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    final dark = Theme.of(context).brightness == Brightness.dark;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        const Divider(height: 1),
        const SizedBox(height: GraterTokens.md),
        Text('Speed × Accuracy Quadrants', style: tt.titleMedium),
        const SizedBox(height: GraterTokens.xs),
        Text(
          'X: actual / expected time (0–${_quadrantsMaxX(quadrants).toStringAsFixed(1)}×) · Y: topic accuracy (0–100%)',
          style: tt.bodySmall,
        ),
        const SizedBox(height: GraterTokens.md),
        Container(
          height: 240,
          padding: const EdgeInsets.fromLTRB(12, 16, 16, 12),
          decoration: BoxDecoration(
            color: dark ? cs.surfaceContainer : cs.surfaceContainerLowest,
            borderRadius: BorderRadius.circular(GraterTokens.radiusMd),
            border: Border.all(color: cs.outlineVariant),
          ),
          child: quadrants.isEmpty
              ? Center(
                  child: Text(
                    'Solve at least 3 questions in a topic to plot quadrants.',
                    style: tt.bodySmall,
                    textAlign: TextAlign.center,
                  ),
                )
              : Semantics(
                  label: _a11ySummary(),
                  image: true,
                  child: _QuadrantsChart(quadrants: quadrants, titles: titles),
                ),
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
                      color: quadrantColor(code, cs, dark),
                      shape: BoxShape.circle,
                    ),
                  ),
                  const SizedBox(width: GraterTokens.xs),
                  Text(label, style: tt.labelSmall),
                ],
              ),
          ],
        ),
      ],
    );
  }
}

double _quadrantsMaxX(List<rust_api.QuadrantRowDto> quadrants) {
  final maxObserved = quadrants
      .map((q) => q.speedRatio)
      .fold<double>(0.0, math.max);
  return math.max(2.2, (maxObserved * 1.1 * 2).ceilToDouble() / 2);
}

class _QuadrantsChart extends StatelessWidget {
  final List<rust_api.QuadrantRowDto> quadrants;
  final Map<String, String> titles;

  const _QuadrantsChart({required this.quadrants, required this.titles});

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final dark = Theme.of(context).brightness == Brightness.dark;
    final maxX = _quadrantsMaxX(quadrants);
    final thresholdLine = FlLine(
      color: cs.primary.withValues(alpha: 0.7),
      strokeWidth: 1.4,
      dashArray: const [6, 4],
    );
    final gridLine = FlLine(
      color: cs.outlineVariant.withValues(alpha: 0.35),
      strokeWidth: 0.6,
    );
    final spots = [
      for (final q in quadrants)
        _QuadrantSpot(
          q.speedRatio.clamp(0.05, maxX - 0.05),
          q.accuracyPct.clamp(0, 100),
          row: q,
          dotPainter: FlDotCirclePainter(
            radius: 7,
            color: quadrantColor(q.quadrant, cs, dark),
          ),
        ),
    ];
    return RepaintBoundary(
      child: ScatterChart(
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
                (v * 2 - (v * 2).round()).abs() < 0.01,
            getDrawingVerticalLine: (v) =>
                (v - 1.10).abs() < 0.01 ? thresholdLine : gridLine,
            checkToShowHorizontalLine: (v) =>
                (v - 70).abs() < 0.01 || (v % 25).abs() < 0.01,
            getDrawingHorizontalLine: (v) =>
                (v - 70).abs() < 0.01 ? thresholdLine : gridLine,
          ),
          scatterTouchData: ScatterTouchData(
            touchTooltipData: ScatterTouchTooltipData(
              getTooltipColor: (_) => cs.inverseSurface,
              getTooltipItems: (spot) {
                if (spot is! _QuadrantSpot) return null;
                final q = spot.row;
                final label = titles[q.topicId] ?? q.topicId;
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
            topTitles: AxisTitles(sideTitles: SideTitles(showTitles: false)),
            rightTitles: AxisTitles(sideTitles: SideTitles(showTitles: false)),
            bottomTitles: AxisTitles(
              axisNameWidget: Text('Speed ratio (actual / expected)'),
              sideTitles: SideTitles(showTitles: true, reservedSize: 24),
            ),
            leftTitles: AxisTitles(
              axisNameWidget: Text('Accuracy %'),
              sideTitles: SideTitles(showTitles: true, reservedSize: 36),
            ),
          ),
          scatterSpots: spots,
        ),
      ),
    );
  }
}

class CalibrationSection extends StatelessWidget {
  final List<rust_api.CalibrationRowDto> calibration;

  const CalibrationSection({super.key, required this.calibration});

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        const Divider(height: 1),
        const SizedBox(height: GraterTokens.md),
        Text('Confidence Calibration', style: tt.titleMedium),
        const SizedBox(height: GraterTokens.md),
        if (calibration.isEmpty)
          Text('No graded attempts yet.', style: tt.bodySmall)
        else
          for (final c in calibration)
            Padding(
              padding: const EdgeInsets.only(bottom: GraterTokens.md),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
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
                            fontFeatures: const [FontFeature.tabularFigures()],
                          ),
                        ),
                        Text(
                          '${c.actualAccPct.toStringAsFixed(1)}%'
                          '${c.falseMasteryHits > 0 ? ' · ${c.falseMasteryHits} false mastery' : ''}',
                          style: GraterTokens.captionMono.copyWith(
                            color: c.falseMasteryHits > 0
                                ? cs.error
                                : cs.onSurfaceVariant,
                          ),
                        ),
                      ],
                    ),
                  ),
                  const SizedBox(height: GraterTokens.xs),
                  LinearProgressIndicator(
                    value: (c.actualAccPct / 100.0).clamp(0.0, 1.0),
                    minHeight: 8,
                    borderRadius: BorderRadius.circular(
                      GraterTokens.radiusFull,
                    ),
                    backgroundColor: cs.surfaceContainerHighest,
                    color: _confidenceBarColor(c.confidence, cs),
                  ),
                ],
              ),
            ),
      ],
    );
  }
}

class BleedSection extends StatelessWidget {
  final List<rust_api.BleedRowDto> bleed;
  final Map<String, String> titles;
  final ValueChanged<String> onDrillTopic;

  const BleedSection({
    super.key,
    required this.bleed,
    required this.titles,
    required this.onDrillTopic,
  });

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        const Divider(height: 1),
        const SizedBox(height: GraterTokens.md),
        Text('Negative-Marking Bleed', style: tt.titleMedium),
        const SizedBox(height: GraterTokens.xs),
        if (bleed.isEmpty)
          Padding(
            padding: const EdgeInsets.symmetric(vertical: GraterTokens.md),
            child: Text(
              'Zero negative-marking bleed in this window!',
              style: tt.bodySmall,
            ),
          )
        else
          for (var i = 0; i < bleed.length; i++) ...[
            if (i > 0) const Divider(height: 1),
            Semantics(
              button: true,
              hint: 'Starts a topic drill',
              child: InkWell(
                onTap: () => onDrillTopic(bleed[i].topicId),
                child: Padding(
                  padding: const EdgeInsets.symmetric(
                    vertical: GraterTokens.md,
                  ),
                  child: Row(
                    children: [
                      Expanded(
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            Text(
                              titles[bleed[i].topicId] ?? bleed[i].topicId,
                              style: tt.titleSmall,
                            ),
                            Text(
                              '${bleed[i].negMistakes} penalties · '
                              '${bleed[i].recklessGuesses} wild guesses',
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
                        '-${bleed[i].marksBled.toStringAsFixed(2)}',
                        style: GraterTokens.mono(
                          size: 14,
                        ).copyWith(color: cs.error),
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
              ),
            ),
          ],
      ],
    );
  }
}

class TopRoiSection extends StatelessWidget {
  final List<rust_api.RoiRowDto> topRoi;
  final Map<String, String> titles;
  final ValueChanged<String> onDrillTopic;

  const TopRoiSection({
    super.key,
    required this.topRoi,
    required this.titles,
    required this.onDrillTopic,
  });

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        const Divider(height: 1),
        const SizedBox(height: GraterTokens.md),
        Text('Top ROI Topics (Tap to Drill)', style: tt.titleMedium),
        const SizedBox(height: GraterTokens.xs),
        if (topRoi.isEmpty)
          Padding(
            padding: const EdgeInsets.symmetric(vertical: GraterTokens.md),
            child: Text('No ROI topics available yet.', style: tt.bodySmall),
          )
        else
          for (var i = 0; i < topRoi.length; i++) ...[
            if (i > 0) const Divider(height: 1),
            Semantics(
              button: true,
              hint: 'Starts a topic drill',
              child: InkWell(
                onTap: () => onDrillTopic(topRoi[i].topicId),
                child: Padding(
                  padding: const EdgeInsets.symmetric(
                    vertical: GraterTokens.md,
                  ),
                  child: Row(
                    children: [
                      Expanded(
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            Text(
                              '${titles[topRoi[i].topicId] ?? topRoi[i].topicId} '
                              '(${topRoi[i].domain.toUpperCase()})',
                              style: tt.titleSmall,
                            ),
                            Text(
                              'Weight: ${topRoi[i].csWeight.toStringAsFixed(1)}m · '
                              'Mastery: ${(topRoi[i].mastery * 100).toStringAsFixed(0)}%',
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
                            '${topRoi[i].roiMarksPerHr.toStringAsFixed(2)} m/hr',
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
              ),
            ),
          ],
      ],
    );
  }
}

class CheckpointComparisonCard extends StatelessWidget {
  final List<rust_api.DiagnosticCheckpointDto> checkpoints;
  final bool saving;
  final bool startingDrill;
  final String? error;
  final VoidCallback? onRetry;
  final VoidCallback onSaveCheckpoint;
  final VoidCallback? onStartWeeklyDrill;

  const CheckpointComparisonCard({
    super.key,
    required this.checkpoints,
    required this.saving,
    this.startingDrill = false,
    this.error,
    this.onRetry,
    required this.onSaveCheckpoint,
    this.onStartWeeklyDrill,
  });

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    rust_api.DiagnosticCheckpointDto? baseline;
    for (final c in checkpoints) {
      if (c.isBaseline) baseline = c;
    }
    baseline ??= checkpoints.isNotEmpty ? checkpoints.last : null;
    final latest = checkpoints.isNotEmpty ? checkpoints.first : null;
    final baselineDto = baseline;
    final hasPair =
        baselineDto != null &&
        latest != null &&
        baselineDto.checkpointId != latest.checkpointId;

    final subjectDeltas =
        <({String domain, int mastered, int deltaMastered, double deltaRec})>[];
    if (hasPair) {
      final baseByDom = {for (final s in baselineDto.subjects) s.domain: s};
      for (final s in latest.subjects) {
        final b = baseByDom[s.domain];
        if (b == null) continue;
        subjectDeltas.add((
          domain: s.domain,
          mastered: s.mastered,
          deltaMastered: s.mastered - b.mastered,
          deltaRec: s.avgRecallPct - b.avgRecallPct,
        ));
      }
    }

    return GraterCard(
      surfaceColor: cs.surfaceContainerLow,
      padding: const EdgeInsets.all(GraterTokens.lg),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            children: [
              Expanded(
                child: Text('Checkpoints & Readiness', style: tt.titleMedium),
              ),
              if (latest != null)
                StatusBadge(
                  label: latest.label,
                  background: cs.surfaceContainerHigh,
                  foreground: cs.onSurface,
                ),
            ],
          ),
          const SizedBox(height: GraterTokens.xs),
          if (error != null)
            Row(
              children: [
                Expanded(
                  child: Text(
                    'Could not load checkpoints: $error',
                    style: tt.bodySmall?.copyWith(color: cs.error),
                  ),
                ),
                if (onRetry != null)
                  TextButton(onPressed: onRetry, child: const Text('Retry')),
              ],
            )
          else if (latest == null)
            Text(
              'A baseline snapshot is saved automatically after 10 graded attempts, '
              'then every 7 days. Metrics blend 30-day accuracy/bleed with live FSRS-7 mastery.',
              style: tt.bodySmall?.copyWith(color: cs.onSurfaceVariant),
            )
          else if (!hasPair)
            Text(
              '${formatRelativeDate(latest.createdAtMs)} · ${latest.attemptsN} attempts: '
              '${latest.meanRecallPct.toStringAsFixed(0)}% avg recall · '
              '${latest.topicsMastered}/${latest.topicsTotal} mastered · '
              '-${latest.totalBleed.toStringAsFixed(1)}m bleed (30d) · '
              '${latest.falseMasteryHits} false mastery.',
              style: tt.bodySmall?.copyWith(
                fontFeatures: const [FontFeature.tabularFigures()],
              ),
            )
          else ...[
            Text(
              '${baselineDto.label} (${formatRelativeDate(baselineDto.createdAtMs)}) → '
              '${latest.label} (${formatRelativeDate(latest.createdAtMs)})',
              style: tt.bodySmall?.copyWith(color: cs.onSurfaceVariant),
            ),
            const SizedBox(height: GraterTokens.sm),
            Wrap(
              spacing: GraterTokens.sm,
              runSpacing: GraterTokens.xs,
              crossAxisAlignment: WrapCrossAlignment.center,
              children: [
                Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Text('Recall ', style: tt.labelSmall),
                    MetricDeltaBadge(
                      delta: latest.meanRecallPct - baselineDto.meanRecallPct,
                      unit: '%',
                    ),
                  ],
                ),
                Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Text('Bleed ', style: tt.labelSmall),
                    MetricDeltaBadge(
                      delta: latest.totalBleed - baselineDto.totalBleed,
                      unit: 'm',
                      higherIsBetter: false,
                    ),
                  ],
                ),
                Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Text('Accuracy ', style: tt.labelSmall),
                    MetricDeltaBadge(
                      delta: latest.accuracyPct - baselineDto.accuracyPct,
                      unit: '%',
                    ),
                  ],
                ),
                Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Text(
                      'Mastered ${latest.topicsMastered}/${latest.topicsTotal} ',
                      style: tt.labelSmall?.copyWith(
                        fontFeatures: const [FontFeature.tabularFigures()],
                      ),
                    ),
                    MetricDeltaBadge(
                      delta:
                          (latest.topicsMastered - baselineDto.topicsMastered)
                              .toDouble(),
                      decimals: 0,
                    ),
                  ],
                ),
              ],
            ),
            if (subjectDeltas.isNotEmpty) ...[
              const SizedBox(height: GraterTokens.md),
              ExpansionTile(
                tilePadding: EdgeInsets.zero,
                title: Text('Subject mastery deltas', style: tt.titleSmall),
                children: [
                  for (final s in subjectDeltas)
                    Padding(
                      padding: const EdgeInsets.only(bottom: GraterTokens.xs),
                      child: Row(
                        children: [
                          Expanded(
                            child: Text(
                              formatDomainLabel(s.domain),
                              style: tt.bodySmall,
                            ),
                          ),
                          Text(
                            '${s.mastered} mastered',
                            style: GraterTokens.captionMono.copyWith(
                              color: cs.onSurfaceVariant,
                            ),
                          ),
                          const SizedBox(width: GraterTokens.sm),
                          MetricDeltaBadge(
                            delta: s.deltaRec,
                            unit: '%',
                            decimals: 1,
                          ),
                        ],
                      ),
                    ),
                ],
              ),
            ],
          ],
          const SizedBox(height: GraterTokens.md),
          Wrap(
            spacing: GraterTokens.sm,
            runSpacing: GraterTokens.sm,
            children: [
              OutlinedButton(
                onPressed: saving ? null : onSaveCheckpoint,
                child: Text(saving ? 'Saving…' : 'Save checkpoint'),
              ),
              if (onStartWeeklyDrill != null)
                FilledButton.tonalIcon(
                  onPressed: startingDrill ? null : onStartWeeklyDrill,
                  icon: PhosphorIcon(PhosphorIconsFill.play, size: 16),
                  label: Text(
                    startingDrill ? 'Loading…' : 'Weekly checkpoint drill',
                  ),
                ),
            ],
          ),
        ],
      ),
    );
  }
}
