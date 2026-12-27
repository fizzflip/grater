import 'package:material_ui/material_ui.dart';

import '../../bridge/api.dart' as rust_api;
import '../../core/formatters.dart';
import '../../theme/app_icons.dart';
import '../../theme/grater_theme.dart';
import '../../widgets/grater_widgets.dart';
import '../../widgets/question_widgets.dart';

class SprintVerdictCard extends StatelessWidget {
  final rust_api.AttemptVerdictDto verdict;
  final Duration elapsed;
  final String? taggedError;
  final ValueChanged<String> onTagError;

  const SprintVerdictCard({
    super.key,
    required this.verdict,
    required this.elapsed,
    required this.taggedError,
    required this.onTagError,
  });

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    final dark = Theme.of(context).brightness == Brightness.dark;
    final style = verdictStyle(verdict, cs, dark);

    final headline = verdict.isSkipped
        ? 'Skipped (0.00)'
        : verdict.isCorrect
        ? 'Correct (${formatSignedMarks(verdict.scoreDelta)}) · next in ${verdict.nextIntervalDays.toStringAsFixed(1)}d'
        : 'Incorrect (${formatSignedMarks(verdict.scoreDelta)})';

    final intervalPart = verdict.falseMastery
        ? 'FSRS reset to ${verdict.nextIntervalDays.toStringAsFixed(1)}d'
        : 'next in ${verdict.nextIntervalDays.toStringAsFixed(1)}d';

    final subtitleParts = [
      'Answered in ${elapsed.inSeconds}s',
      if (!verdict.isCorrect) 'Answer: ${verdict.correctAnswerDisplay}',
      if (!verdict.isCorrect) intervalPart,
    ];

    return GraterCard(
      surfaceColor: style.background,
      borderRadius: BorderRadius.circular(GraterTokens.radius),
      border: Border.all(color: style.border),
      padding: const EdgeInsets.all(GraterTokens.lg),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            children: [
              PhosphorIcon(style.icon, size: 22, color: style.foreground),
              const SizedBox(width: GraterTokens.sm),
              Expanded(
                child: Text(
                  headline,
                  style: tt.titleMedium?.copyWith(
                    color: style.foreground,
                    fontFeatures: const [FontFeature.tabularFigures()],
                  ),
                ),
              ),
              if (verdict.falseMastery) ...[
                const SizedBox(width: GraterTokens.sm),
                StatusBadge(
                  label: 'FALSE MASTERY',
                  background: GraterTokens.warningContainer(dark),
                  foreground: GraterTokens.onWarningContainer(dark),
                  border: Border.all(
                    color: GraterTokens.warning(dark).withValues(alpha: 0.4),
                  ),
                ),
              ],
            ],
          ),
          const SizedBox(height: GraterTokens.xs),
          Text(
            subtitleParts.join(' · '),
            style: tt.bodySmall?.copyWith(
              color: style.foreground.withValues(alpha: 0.9),
              fontFeatures: const [FontFeature.tabularFigures()],
            ),
          ),
          if (!verdict.isCorrect) ...[
            const SizedBox(height: GraterTokens.sm),
            Text(
              verdict.isSkipped
                  ? 'Why did you skip?'
                  : 'Tag root cause (1-tap)',
              style: tt.labelSmall?.copyWith(color: style.foreground),
            ),
            const SizedBox(height: GraterTokens.xs),
            ErrorTagChipRow(
              selectedTag: taggedError,
              onSelected: onTagError,
              unselectedBackground: cs.surfaceContainerLowest,
            ),
          ],
        ],
      ),
    );
  }
}
