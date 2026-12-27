import 'package:material_ui/material_ui.dart';

import '../../bridge/api.dart' as rust_api;
import '../../core/formatters.dart';
import '../../theme/app_icons.dart';
import '../../theme/grater_theme.dart';
import '../../widgets/grater_widgets.dart';
import '../../widgets/question_widgets.dart';

class SprintReview {
  final String topicTitle;
  final String qType;
  final String confidence;
  final int? marks;
  final rust_api.AttemptVerdictDto verdict;

  const SprintReview({
    required this.topicTitle,
    required this.qType,
    required this.confidence,
    this.marks,
    required this.verdict,
  });
}

/// Sprint Summary matching the Stitch HTML spec: open hero outcome, 3-column
/// semantic KPI grid (always showing Wrong, plus a dedicated False Mastery
/// strip when > 0), colored FSRS interval pills, compact confidence row, and
/// stacked pill actions.
class SprintSummarySheet extends StatelessWidget {
  final List<rust_api.AttemptVerdictDto> verdicts;
  final List<SprintReview> reviews;
  final int elapsedMs;
  final double targetRetention;
  final ScrollController? scrollController;
  final VoidCallback onClose;
  final VoidCallback onViewProgress;
  final VoidCallback? onReviewAnswers;
  final ValueChanged<int>? onReviewIndex;

  const SprintSummarySheet({
    super.key,
    required this.verdicts,
    this.reviews = const [],
    required this.elapsedMs,
    this.targetRetention = 0.90,
    this.scrollController,
    required this.onClose,
    required this.onViewProgress,
    this.onReviewAnswers,
    this.onReviewIndex,
  });

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    final dark = Theme.of(context).brightness == Brightness.dark;
    final correct = verdicts.where((v) => v.isCorrect).length;
    final skipped = verdicts.where((v) => v.isSkipped).length;
    final wrongCount = verdicts.length - correct - skipped;
    final falseMastery = verdicts.where((v) => v.falseMastery).length;
    final total = verdicts.fold<double>(0, (sum, v) => sum + v.scoreDelta);
    final maxMarks = reviews.length == verdicts.length && reviews.isNotEmpty
        ? reviews.fold<int>(0, (sum, r) => sum + (r.marks ?? 2))
        : verdicts.length * 2;
    final calibration = <String, int>{'SURE': 0, 'FIFTY': 0, 'GUESS': 0};
    final calibrationCorrect = <String, int>{'SURE': 0, 'FIFTY': 0, 'GUESS': 0};
    for (final r in reviews) {
      calibration[r.confidence] = (calibration[r.confidence] ?? 0) + 1;
      if (r.verdict.isCorrect) {
        calibrationCorrect[r.confidence] =
            (calibrationCorrect[r.confidence] ?? 0) + 1;
      }
    }
    final calTotal = calibration.values.fold<int>(0, (a, b) => a + b);
    final calCorrect = calibrationCorrect.values.fold<int>(0, (a, b) => a + b);
    final alignedText = calTotal == 0
        ? 'No data'
        : '${((calCorrect / calTotal) * 100).round()}% aligned';

    return Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        // Header: X close left + N / N mono right
        Container(
          decoration: BoxDecoration(
            border: Border(bottom: BorderSide(color: cs.outlineVariant)),
          ),
          padding: const EdgeInsets.symmetric(
            horizontal: GraterTokens.sm,
            vertical: GraterTokens.xs,
          ),
          child: Row(
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: [
              IconButton(
                tooltip: 'Close summary',
                icon: PhosphorIcon(PhosphorIconsRegular.x, size: 20),
                onPressed: onClose,
              ),
              Padding(
                padding: const EdgeInsets.only(right: GraterTokens.sm),
                child: Text(
                  '${verdicts.length} / ${verdicts.length}',
                  style: GraterTokens.captionMono.copyWith(color: cs.primary),
                ),
              ),
            ],
          ),
        ),
        Expanded(
          child: CustomScrollView(
            controller: scrollController,
            slivers: [
              SliverPadding(
                padding: const EdgeInsets.fromLTRB(
                  GraterTokens.pageMargin,
                  GraterTokens.lg,
                  GraterTokens.pageMargin,
                  0,
                ),
                sliver: SliverToBoxAdapter(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      // Open hero outcome on surface
                      Row(
                        children: [
                          PhosphorIcon(
                            PhosphorIconsFill.checkCircle,
                            size: 18,
                            color: GraterTokens.success(dark),
                          ),
                          const SizedBox(width: GraterTokens.xs),
                          Text(
                            'Sprint complete',
                            style: tt.labelLarge?.copyWith(
                              color: GraterTokens.success(dark),
                            ),
                          ),
                        ],
                      ),
                      const SizedBox(height: GraterTokens.xs),
                      Text(
                        '${total.toStringAsFixed(2)} / $maxMarks marks',
                        style: tt.displayMedium?.copyWith(color: cs.onSurface),
                      ),
                      const SizedBox(height: GraterTokens.xs),
                      Text(
                        '${formatElapsedMs(elapsedMs)} elapsed · '
                        '${(targetRetention * 100).round()}% FSRS target retention',
                        style: tt.bodySmall,
                      ),
                      const SizedBox(height: GraterTokens.lg),
                      // 3-column semantic KPI grid (Wrong is never hidden)
                      Row(
                        children: [
                          Expanded(
                            child: _kpiTile(
                              tt: tt,
                              label: 'Correct',
                              value: '$correct',
                              bg: GraterTokens.successContainer(dark),
                              fg: GraterTokens.onSuccessContainer(dark),
                            ),
                          ),
                          const SizedBox(width: GraterTokens.sm),
                          Expanded(
                            child: _kpiTile(
                              tt: tt,
                              label: 'Skipped',
                              value: '$skipped',
                              bg: GraterTokens.warningContainer(dark),
                              fg: GraterTokens.onWarningContainer(dark),
                            ),
                          ),
                          const SizedBox(width: GraterTokens.sm),
                          Expanded(
                            child: _kpiTile(
                              tt: tt,
                              label: 'Wrong',
                              value: '$wrongCount',
                              bg: cs.errorContainer,
                              fg: cs.onErrorContainer,
                            ),
                          ),
                        ],
                      ),
                      if (falseMastery > 0) ...[
                        const SizedBox(height: GraterTokens.sm),
                        Container(
                          padding: const EdgeInsets.symmetric(
                            horizontal: GraterTokens.md,
                            vertical: GraterTokens.sm,
                          ),
                          decoration: BoxDecoration(
                            color: GraterTokens.warningContainer(dark),
                            borderRadius: BorderRadius.circular(
                              GraterTokens.radiusMd,
                            ),
                            border: Border.all(
                              color: GraterTokens.warning(
                                dark,
                              ).withValues(alpha: 0.4),
                            ),
                          ),
                          child: Row(
                            children: [
                              PhosphorIcon(
                                PhosphorIconsFill.warningCircle,
                                size: 18,
                                color: GraterTokens.onWarningContainer(dark),
                              ),
                              const SizedBox(width: GraterTokens.sm),
                              Expanded(
                                child: Text(
                                  'False mastery',
                                  style: tt.labelLarge?.copyWith(
                                    color: GraterTokens.onWarningContainer(
                                      dark,
                                    ),
                                  ),
                                ),
                              ),
                              Text(
                                '$falseMastery reset',
                                style: GraterTokens.captionMono.copyWith(
                                  color: GraterTokens.onWarningContainer(dark),
                                ),
                              ),
                            ],
                          ),
                        ),
                      ],
                      const SizedBox(height: GraterTokens.xl),
                      Text('FSRS schedule updates', style: tt.titleMedium),
                      const SizedBox(height: GraterTokens.sm),
                      if (verdicts.isEmpty)
                        GraterCard(
                          child: Text(
                            'No attempts recorded in this sprint.',
                            style: tt.bodySmall,
                          ),
                        ),
                    ],
                  ),
                ),
              ),
              if (verdicts.isNotEmpty)
                SliverPadding(
                  padding: const EdgeInsets.symmetric(
                    horizontal: GraterTokens.pageMargin,
                  ),
                  sliver: SliverList.builder(
                    itemCount: verdicts.length,
                    itemBuilder: (_, i) {
                      final isFirst = i == 0;
                      final isLast = i == verdicts.length - 1;
                      final radius = BorderRadius.vertical(
                        top: isFirst
                            ? const Radius.circular(GraterTokens.radius)
                            : Radius.zero,
                        bottom: isLast
                            ? const Radius.circular(GraterTokens.radius)
                            : Radius.zero,
                      );
                      final verdict = verdicts[i];
                      final style = verdictStyle(verdict, cs, dark);
                      final review = reviews.isNotEmpty && i < reviews.length
                          ? reviews[i]
                          : null;
                      return DecoratedBox(
                        decoration: BoxDecoration(
                          color: cs.surfaceContainerLow,
                          borderRadius: radius,
                          border: Border(
                            top: isFirst
                                ? BorderSide(color: cs.outlineVariant)
                                : BorderSide.none,
                            left: BorderSide(color: cs.outlineVariant),
                            right: BorderSide(color: cs.outlineVariant),
                            bottom: BorderSide(color: cs.outlineVariant),
                          ),
                        ),
                        child: Material(
                          color: Colors.transparent,
                          child: InkWell(
                            borderRadius: radius,
                            onTap: onReviewIndex == null
                                ? null
                                : () => onReviewIndex!(i),
                            child: Padding(
                              padding: const EdgeInsets.symmetric(
                                horizontal: GraterTokens.md,
                                vertical: GraterTokens.sm,
                              ),
                              child: Row(
                                children: [
                                  Expanded(
                                    child: Column(
                                      crossAxisAlignment:
                                          CrossAxisAlignment.start,
                                      children: [
                                        Text(
                                          review != null
                                              ? review.topicTitle
                                              : 'Question ${i + 1}',
                                          style: tt.titleSmall,
                                        ),
                                        const SizedBox(height: 2),
                                        Text(
                                          '${review != null ? '${review.qType} · ' : ''}'
                                          '${verdict.isSkipped
                                              ? 'Skipped'
                                              : verdict.isCorrect
                                              ? 'Correct'
                                              : 'Incorrect'}'
                                          '${verdict.falseMastery ? ' (False mastery)' : ''}'
                                          ' · ${formatSignedMarks(verdict.scoreDelta)} marks',
                                          style: tt.bodySmall,
                                        ),
                                      ],
                                    ),
                                  ),
                                  const SizedBox(width: GraterTokens.sm),
                                  StatusBadge(
                                    label: verdict.falseMastery
                                        ? 'Reset: ${verdict.nextIntervalDays.toStringAsFixed(1)}d'
                                        : 'Next: ${verdict.nextIntervalDays.toStringAsFixed(1)}d',
                                    background: style.background,
                                    foreground: style.foreground,
                                  ),
                                  if (onReviewIndex != null) ...[
                                    const SizedBox(width: GraterTokens.xs),
                                    PhosphorIcon(
                                      PhosphorIconsRegular.caretRight,
                                      size: 16,
                                      color: cs.onSurfaceVariant,
                                    ),
                                  ],
                                ],
                              ),
                            ),
                          ),
                        ),
                      );
                    },
                  ),
                ),
              SliverPadding(
                padding: const EdgeInsets.fromLTRB(
                  GraterTokens.pageMargin,
                  GraterTokens.xl,
                  GraterTokens.pageMargin,
                  GraterTokens.lg,
                ),
                sliver: SliverToBoxAdapter(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      SizedBox(
                        width: double.infinity,
                        child: Wrap(
                          alignment: WrapAlignment.spaceBetween,
                          crossAxisAlignment: WrapCrossAlignment.center,
                          spacing: GraterTokens.sm,
                          runSpacing: GraterTokens.xs,
                          children: [
                            Text(
                              'Confidence calibration',
                              style: tt.titleMedium,
                            ),
                            Text(
                              alignedText,
                              style: GraterTokens.captionMono.copyWith(
                                color: cs.primary,
                              ),
                            ),
                          ],
                        ),
                      ),
                      const SizedBox(height: GraterTokens.sm),
                      Row(
                        children: [
                          for (var i = 0; i < 3; i++) ...[
                            if (i > 0) const SizedBox(width: GraterTokens.sm),
                            Expanded(
                              child: Builder(
                                builder: (_) {
                                  final code = const [
                                    'SURE',
                                    'FIFTY',
                                    'GUESS',
                                  ][i];
                                  return Container(
                                    padding: const EdgeInsets.all(
                                      GraterTokens.sm,
                                    ),
                                    decoration: BoxDecoration(
                                      color: cs.surfaceContainerLow,
                                      borderRadius: BorderRadius.circular(
                                        GraterTokens.radiusMd,
                                      ),
                                      border: Border.all(
                                        color: cs.outlineVariant,
                                      ),
                                    ),
                                    child: Column(
                                      children: [
                                        Text(
                                          formatConfidenceLabel(code),
                                          style: tt.labelSmall?.copyWith(
                                            color: cs.onSurfaceVariant,
                                          ),
                                        ),
                                        const SizedBox(height: GraterTokens.xs),
                                        Text(
                                          '${calibrationCorrect[code] ?? 0}/${calibration[code] ?? 0}',
                                          style: GraterTokens.mono(
                                            size: 14,
                                          ).copyWith(color: cs.onSurface),
                                        ),
                                      ],
                                    ),
                                  );
                                },
                              ),
                            ),
                          ],
                        ],
                      ),
                    ],
                  ),
                ),
              ),
            ],
          ),
        ),
        GraterBottomActionBar(
          maxWidth: GraterTokens.sprintMaxWidth,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              SizedBox(
                width: double.infinity,
                child: FilledButton(
                  onPressed: onViewProgress,
                  child: const Text('View Progress'),
                ),
              ),
              const SizedBox(height: GraterTokens.sm),
              if (onReviewAnswers != null)
                Row(
                  children: [
                    Expanded(
                      child: OutlinedButton(
                        onPressed: onReviewAnswers,
                        child: const Text('Review answers'),
                      ),
                    ),
                    const SizedBox(width: GraterTokens.sm),
                    Expanded(
                      child: OutlinedButton(
                        onPressed: onClose,
                        child: const Text('Close summary'),
                      ),
                    ),
                  ],
                )
              else
                SizedBox(
                  width: double.infinity,
                  child: OutlinedButton(
                    onPressed: onClose,
                    child: const Text('Close summary'),
                  ),
                ),
            ],
          ),
        ),
      ],
    );
  }

  Widget _kpiTile({
    required TextTheme tt,
    required String label,
    required String value,
    required Color bg,
    required Color fg,
  }) => Container(
    padding: const EdgeInsets.symmetric(
      horizontal: GraterTokens.sm,
      vertical: GraterTokens.md,
    ),
    decoration: BoxDecoration(
      color: bg,
      borderRadius: BorderRadius.circular(GraterTokens.radiusMd),
    ),
    child: Column(
      children: [
        Text(
          value,
          style: tt.headlineMedium?.copyWith(
            color: fg,
            fontFeatures: const [FontFeature.tabularFigures()],
          ),
        ),
        const SizedBox(height: GraterTokens.xs),
        Text(
          label,
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
          style: tt.labelSmall?.copyWith(color: fg),
        ),
      ],
    ),
  );
}
