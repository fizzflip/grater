import 'package:material_ui/material_ui.dart';

import '../features/search/question_viewer_screen.dart';
import '../render/ast_model.dart';
import '../theme/app_icons.dart';
import '../theme/grater_theme.dart';
import 'grater_widgets.dart';
import 'topic_quick_revision_sheet.dart';

/// Shared human label for `concept_cards.card_category`.
String formatCardCategory(String raw) => switch (raw) {
  'FORMULA_CLOZE' => 'FORMULA',
  'TRAP' => 'TRAP',
  _ => 'CONCEPT',
};

/// Decodes prompt/solution AST blocks into a single reusable tuple so Sprint,
/// Answer Review, and Question Viewer never duplicate split/decode logic.
({
  List<Map<String, dynamic>>? promptImages,
  List<Map<String, dynamic>>? promptText,
  List<Map<String, dynamic>>? solutionBlocks,
  List<String>? optionLabels,
})
decodeQuestionAst({
  required String promptAst,
  required String solutionAst,
  required String? optionsJson,
  required String questionId,
}) {
  final split = splitPromptAst(promptAst);
  return (
    promptImages: split.images,
    promptText: split.rest,
    solutionBlocks: decodeAstBlocks(solutionAst),
    optionLabels: decodeOptionLabels(optionsJson, questionId: questionId),
  );
}

/// Shared modal bottom sheet wrapper unifying drag handle, safe area, sizing,
/// and background surface across all sheets (`Quick Revision`, `Card`, `Jump`, `Summary`).
Future<T?> showGraterBottomSheet<T>(
  BuildContext context, {
  required Widget Function(
    BuildContext sheetContext,
    ScrollController scrollController,
  )
  builder,
  double initialChildSize = 0.78,
  double maxChildSize = 0.94,
  double minChildSize = 0.4,
}) {
  final cs = Theme.of(context).colorScheme;
  return showModalBottomSheet<T>(
    context: context,
    isScrollControlled: true,
    showDragHandle: true,
    backgroundColor: cs.surface,
    builder: (ctx) => DraggableScrollableSheet(
      expand: false,
      minChildSize: minChildSize,
      initialChildSize: initialChildSize,
      maxChildSize: maxChildSize,
      builder: (_, controller) => builder(ctx, controller),
    ),
  );
}

/// Consistent two-line AppBar title with ellipsis overflow safety.
class TwoLineAppBarTitle extends StatelessWidget {
  final String title;
  final String subtitle;

  const TwoLineAppBarTitle({
    super.key,
    required this.title,
    required this.subtitle,
  });

  @override
  Widget build(BuildContext context) {
    final tt = Theme.of(context).textTheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: [
        Text(
          title,
          style: tt.titleSmall,
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
        ),
        Text(
          subtitle,
          style: tt.bodySmall,
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
        ),
      ],
    );
  }
}

/// Clickable repeat-link badge that navigates straight to the referenced PYQ
/// in read-only `QuestionViewerScreen` (handles cross-topic repeats via [topicId]).
class RepeatOfBadge extends StatelessWidget {
  final String repeatQuestionId;
  final String topicId;
  final String topicTitle;
  final int originTab;

  const RepeatOfBadge({
    super.key,
    required this.repeatQuestionId,
    required this.topicId,
    required this.topicTitle,
    required this.originTab,
  });

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    return ActionChip(
      avatar: PhosphorIcon(
        PhosphorIconsRegular.linkSimple,
        size: 16,
        color: cs.onSecondaryContainer,
      ),
      label: Text('Repeated from $repeatQuestionId'),
      backgroundColor: cs.secondaryContainer,
      labelStyle: GraterTokens.captionMono.copyWith(
        color: cs.onSecondaryContainer,
      ),
      side: BorderSide.none,
      onPressed: () => Navigator.of(context).push<void>(
        MaterialPageRoute<void>(
          builder: (_) => QuestionViewerScreen(
            questionId: repeatQuestionId,
            topicId: topicId,
            topicTitle: topicTitle,
            originTab: originTab,
            backTooltip: 'Back',
          ),
        ),
      ),
    );
  }
}

/// Replaces duplicate `MistakesEntryCard` and `SyllabusEntryCard` widgets.
class SectionEntryCard extends StatelessWidget {
  final IconData icon;
  final String title;
  final String subtitle;
  final VoidCallback onTap;

  const SectionEntryCard({
    super.key,
    required this.icon,
    required this.title,
    required this.subtitle,
    required this.onTap,
  });

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    return GraterCard(
      onTap: onTap,
      padding: const EdgeInsets.all(GraterTokens.md),
      child: Row(
        children: [
          Container(
            width: 36,
            height: 36,
            decoration: BoxDecoration(
              color: cs.secondaryContainer,
              borderRadius: BorderRadius.circular(GraterTokens.radiusMd),
            ),
            alignment: Alignment.center,
            child: PhosphorIcon(icon, size: 18, color: cs.onSecondaryContainer),
          ),
          const SizedBox(width: GraterTokens.md),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  title,
                  style: tt.titleSmall,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                ),
                const SizedBox(height: 2),
                Text(
                  subtitle,
                  style: tt.bodySmall?.copyWith(
                    color: cs.onSurfaceVariant,
                    fontFeatures: const [FontFeature.tabularFigures()],
                  ),
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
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
    );
  }
}

/// Unified `Quick revision` action trigger used across Sprint, Review, Viewer,
/// Syllabus, and Topic PYQ sheets.
class TopicRevisionAction extends StatelessWidget {
  final String topicId;
  final String? topicTitle;
  final bool compact;
  final VoidCallback? onPressed;

  const TopicRevisionAction({
    super.key,
    required this.topicId,
    this.topicTitle,
    this.compact = false,
    this.onPressed,
  });

  @override
  Widget build(BuildContext context) {
    final handler =
        onPressed ??
        () => showTopicQuickRevisionSheet(
          context,
          topicId: topicId,
          topicTitle: topicTitle,
        );
    if (compact) {
      return IconButton(
        tooltip: 'Quick revision',
        icon: PhosphorIcon(PhosphorIconsRegular.bookOpen, size: 20),
        onPressed: handler,
      );
    }
    return OutlinedButton.icon(
      onPressed: handler,
      icon: PhosphorIcon(PhosphorIconsRegular.bookOpen, size: 16),
      label: const Text('Quick revision'),
    );
  }
}

/// Neutral post-submit / review action row (`Quick revision` + `Similar questions`).
class QuestionActionBar extends StatelessWidget {
  final String topicId;
  final String? topicTitle;
  final VoidCallback? onOpenTopicRevision;
  final VoidCallback? onPracticeSimilar;
  final bool busySimilar;

  const QuestionActionBar({
    super.key,
    required this.topicId,
    this.topicTitle,
    this.onOpenTopicRevision,
    this.onPracticeSimilar,
    this.busySimilar = false,
  });

  @override
  Widget build(BuildContext context) {
    return Wrap(
      spacing: GraterTokens.sm,
      runSpacing: GraterTokens.sm,
      children: [
        TopicRevisionAction(
          topicId: topicId,
          topicTitle: topicTitle,
          onPressed: onOpenTopicRevision,
        ),
        if (onPracticeSimilar != null)
          OutlinedButton.icon(
            onPressed: busySimilar ? null : onPracticeSimilar,
            icon: PhosphorIcon(PhosphorIconsRegular.cards, size: 16),
            label: const Text('Similar questions'),
          ),
      ],
    );
  }
}

/// Standard async error view with an explicit Retry CTA.
class AsyncErrorRetryView extends StatelessWidget {
  final String message;
  final VoidCallback onRetry;

  const AsyncErrorRetryView({
    super.key,
    required this.message,
    required this.onRetry,
  });

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    return Center(
      child: Padding(
        padding: const EdgeInsets.all(GraterTokens.xl),
        child: ConstrainedBox(
          constraints: const BoxConstraints(
            maxWidth: GraterTokens.compactMaxWidth,
          ),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              PhosphorIcon(
                PhosphorIconsFill.warningCircle,
                size: 28,
                color: cs.error,
              ),
              const SizedBox(height: GraterTokens.sm),
              Text(
                message,
                style: tt.bodyMedium?.copyWith(color: cs.error),
                textAlign: TextAlign.center,
              ),
              const SizedBox(height: GraterTokens.md),
              FilledButton.icon(
                onPressed: onRetry,
                icon: PhosphorIcon(
                  PhosphorIconsRegular.arrowsClockwise,
                  size: 16,
                ),
                label: const Text('Retry'),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// Calm, consistent empty state with optional action button.
class EmptyStateView extends StatelessWidget {
  final IconData icon;
  final String title;
  final String subtitle;
  final Widget? action;

  const EmptyStateView({
    super.key,
    required this.icon,
    required this.title,
    required this.subtitle,
    this.action,
  });

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    return Center(
      child: Padding(
        padding: const EdgeInsets.all(GraterTokens.xl),
        child: ConstrainedBox(
          constraints: const BoxConstraints(
            maxWidth: GraterTokens.compactMaxWidth,
          ),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              PhosphorIcon(icon, size: 30, color: cs.onSurfaceVariant),
              const SizedBox(height: GraterTokens.md),
              Text(title, style: tt.titleMedium, textAlign: TextAlign.center),
              const SizedBox(height: GraterTokens.xs),
              Text(
                subtitle,
                style: tt.bodySmall?.copyWith(color: cs.onSurfaceVariant),
                textAlign: TextAlign.center,
              ),
              if (action != null) ...[
                const SizedBox(height: GraterTokens.md),
                action!,
              ],
            ],
          ),
        ),
      ),
    );
  }
}

/// Reusable warning badge for high-confidence misses.
class FalseMasteryBadge extends StatelessWidget {
  final String label;
  const FalseMasteryBadge({super.key, this.label = 'FALSE MASTERY'});

  @override
  Widget build(BuildContext context) {
    final dark = Theme.of(context).brightness == Brightness.dark;
    return StatusBadge(
      label: label,
      background: GraterTokens.warningContainer(dark),
      foreground: GraterTokens.onWarningContainer(dark),
      border: Border.all(
        color: GraterTokens.warning(dark).withValues(alpha: 0.4),
      ),
    );
  }
}

/// Sign-aware delta badge used in Checkpoint comparisons (`epsilon`-neutral so
/// `0.0` never flashes green or red).
class MetricDeltaBadge extends StatelessWidget {
  final double delta;
  final String unit;
  final bool higherIsBetter;
  final int decimals;

  const MetricDeltaBadge({
    super.key,
    required this.delta,
    this.unit = '',
    this.higherIsBetter = true,
    this.decimals = 1,
  });

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final dark = Theme.of(context).brightness == Brightness.dark;
    final neutral = delta.abs() < 0.05;
    final improved = higherIsBetter ? delta > 0 : delta < 0;
    final Color bg;
    final Color fg;
    if (neutral) {
      bg = cs.surfaceContainerHigh;
      fg = cs.onSurfaceVariant;
    } else if (improved) {
      bg = GraterTokens.successContainer(dark);
      fg = GraterTokens.onSuccessContainer(dark);
    } else {
      bg = cs.errorContainer;
      fg = cs.onErrorContainer;
    }
    final sign = neutral
        ? '±'
        : delta > 0
        ? '+'
        : '';
    return StatusBadge(
      label: '$sign${delta.toStringAsFixed(decimals)}$unit',
      background: bg,
      foreground: fg,
    );
  }
}
