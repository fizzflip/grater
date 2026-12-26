import 'package:material_ui/material_ui.dart';
import 'package:phosphoricons_flutter/phosphoricons_flutter.dart';

import '../../bridge/api.dart' as rust_api;
import '../../core/app_constants.dart';
import '../../theme/grater_theme.dart';
import '../../widgets/grater_widgets.dart';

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

/// Sprint Summary from the Stitch design: outcome, FSRS schedule updates,
/// confidence calibration, and next actions.
class SprintSummarySheet extends StatelessWidget {
  final List<rust_api.AttemptVerdictDto> verdicts;
  final List<SprintReview> reviews;
  final int elapsedMs;
  final double targetRetention;
  final ScrollController? scrollController;
  final VoidCallback onClose;
  final VoidCallback onViewProgress;
  final VoidCallback? onReviewAnswers;
  final ColorScheme cs;
  final TextTheme tt;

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
    required this.cs,
    required this.tt,
  });

  @override
  Widget build(BuildContext context) {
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

    return Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        Expanded(
          child: ListView(
            controller: scrollController,
            padding: const EdgeInsets.fromLTRB(
              GraterTokens.pageMargin,
              GraterTokens.sm,
              GraterTokens.pageMargin,
              GraterTokens.lg,
            ),
            children: [
              Row(
                children: [
                  Expanded(
                    child: Text('Sprint complete', style: tt.headlineMedium),
                  ),
                  IconButton(
                    tooltip: 'Close summary',
                    icon: PhosphorIcon(PhosphorIconsFill.x, size: 20),
                    onPressed: onClose,
                  ),
                ],
              ),
              Text(
                '${verdicts.length} / ${verdicts.length}',
                style: GraterTokens.captionMono.copyWith(color: cs.primary),
              ),
              const SizedBox(height: GraterTokens.md),
              GraterCard(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      '${total.toStringAsFixed(2)} / $maxMarks marks',
                      style: tt.displayMedium,
                    ),
                    const SizedBox(height: GraterTokens.xs),
                    Text(
                      '${formatElapsedMs(elapsedMs)} elapsed · '
                      '${(targetRetention * 100).round()}% FSRS target retention',
                      style: tt.bodySmall,
                    ),
                    const SizedBox(height: GraterTokens.md),
                    Wrap(
                      spacing: GraterTokens.sm,
                      runSpacing: GraterTokens.sm,
                      children: [
                        StatusBadge(label: 'Correct $correct'),
                        StatusBadge(label: 'Skipped $skipped'),
                        StatusBadge(label: 'Wrong $wrongCount'),
                        if (falseMastery > 0)
                          StatusBadge(
                            label: 'False mastery $falseMastery',
                            background: cs.errorContainer,
                            foreground: cs.onErrorContainer,
                          ),
                      ],
                    ),
                  ],
                ),
              ),
              const SizedBox(height: GraterTokens.lg),
              Text('FSRS schedule updates', style: tt.titleMedium),
              const SizedBox(height: GraterTokens.sm),
              if (verdicts.isEmpty)
                GraterCard(
                  child: Text(
                    'No attempts recorded in this sprint.',
                    style: tt.bodySmall,
                  ),
                )
              else
                GraterCard(
                  padding: EdgeInsets.zero,
                  child: Column(
                    children: [
                      for (var i = 0; i < verdicts.length; i++)
                        Material(
                          color: Colors.transparent,
                          child: ListTile(
                            dense: true,
                            title: Text(
                              reviews.isNotEmpty && i < reviews.length
                                  ? reviews[i].topicTitle
                                  : 'Question ${i + 1}',
                              style: tt.titleSmall,
                            ),
                            subtitle: Text(
                              '${reviews.isNotEmpty && i < reviews.length ? '${reviews[i].qType} · ' : ''}'
                              '${verdicts[i].isSkipped
                                  ? 'Skipped'
                                  : verdicts[i].isCorrect
                                  ? 'Correct'
                                  : 'Incorrect'}'
                              '${verdicts[i].falseMastery ? ' (False mastery)' : ''}'
                              ' · ${formatSignedMarks(verdicts[i].scoreDelta)} marks',
                              style: tt.bodySmall,
                            ),
                            trailing: Text(
                              verdicts[i].falseMastery
                                  ? 'Reset: ${verdicts[i].nextIntervalDays.toStringAsFixed(1)}d'
                                  : 'Next: ${verdicts[i].nextIntervalDays.toStringAsFixed(1)}d',
                              style: GraterTokens.captionMono,
                            ),
                          ),
                        ),
                    ],
                  ),
                ),
              const SizedBox(height: GraterTokens.lg),
              Text('Confidence calibration', style: tt.titleMedium),
              const SizedBox(height: GraterTokens.sm),
              GraterCard(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(() {
                      final total = calibration.values.fold<int>(
                        0,
                        (a, b) => a + b,
                      );
                      if (total == 0) return 'No confidence data recorded.';
                      final correct = calibrationCorrect.values.fold<int>(
                        0,
                        (a, b) => a + b,
                      );
                      return '${((correct / total) * 100).round()}% aligned';
                    }(), style: tt.titleSmall),
                    const SizedBox(height: GraterTokens.sm),
                    for (final code in const ['SURE', 'FIFTY', 'GUESS'])
                      if ((calibration[code] ?? 0) > 0)
                        Padding(
                          padding: const EdgeInsets.symmetric(
                            vertical: GraterTokens.xs,
                          ),
                          child: Text(
                            '${formatConfidenceLabel(code)}: ${calibrationCorrect[code]}/${calibration[code]}',
                            style: GraterTokens.captionMono,
                          ),
                        ),
                  ],
                ),
              ),
            ],
          ),
        ),
        SafeArea(
          child: Padding(
            padding: const EdgeInsets.all(GraterTokens.pageMargin),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                if (onReviewAnswers != null)
                  Wrap(
                    spacing: GraterTokens.sm,
                    runSpacing: GraterTokens.sm,
                    children: [
                      OutlinedButton(
                        onPressed: onReviewAnswers,
                        child: const Text('Review answers'),
                      ),
                      OutlinedButton(
                        onPressed: onClose,
                        child: const Text('Close summary'),
                      ),
                    ],
                  )
                else
                  OutlinedButton(
                    onPressed: onClose,
                    child: const Text('Close summary'),
                  ),
                const SizedBox(height: GraterTokens.sm),
                SizedBox(
                  width: double.infinity,
                  child: FilledButton(
                    onPressed: onViewProgress,
                    child: const Text('View Progress'),
                  ),
                ),
              ],
            ),
          ),
        ),
      ],
    );
  }
}
