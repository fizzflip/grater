import 'package:material_ui/material_ui.dart';
import 'package:phosphoricons_flutter/phosphoricons_flutter.dart';

import '../../bridge/api.dart' as rust_api;
import '../../core/app_constants.dart';
import '../../theme/grater_theme.dart';
import '../../widgets/grater_widgets.dart';
import 'sprint_models.dart';

/// Empty-queue placeholder when Sprint tab is opened before starting a queue.
class SprintEmptyQueueView extends StatelessWidget {
  final VoidCallback onGoToToday;

  const SprintEmptyQueueView({super.key, required this.onGoToToday});

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    return Scaffold(
      appBar: AppBar(
        title: const Text('Sprint'),
        actions: [
          Padding(
            padding: const EdgeInsets.only(right: GraterTokens.pageMargin),
            child: Center(
              child: Text(
                '0 / 0',
                style: GraterTokens.captionMono.copyWith(
                  color: cs.onSurfaceVariant,
                ),
              ),
            ),
          ),
        ],
      ),
      body: Center(
        child: SingleChildScrollView(
          padding: const EdgeInsets.all(GraterTokens.pageMargin),
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 420),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                Container(
                  width: 56,
                  height: 56,
                  decoration: BoxDecoration(
                    color: cs.surfaceContainerHigh,
                    borderRadius: BorderRadius.circular(GraterTokens.radiusLg),
                  ),
                  alignment: Alignment.center,
                  child: PhosphorIcon(
                    PhosphorIconsRegular.lightning,
                    size: 26,
                    color: cs.onSurfaceVariant,
                  ),
                ),
                const SizedBox(height: GraterTokens.lg),
                Text(
                  'No active sprint queue',
                  style: tt.headlineLarge,
                  textAlign: TextAlign.center,
                ),
                const SizedBox(height: GraterTokens.sm),
                Text(
                  'Start a Daily Sprint from Today or drill a topic from Progress.',
                  style: tt.bodyMedium?.copyWith(color: cs.onSurfaceVariant),
                  textAlign: TextAlign.center,
                ),
                const SizedBox(height: GraterTokens.lg),
                SizedBox(
                  width: double.infinity,
                  child: FilledButton.icon(
                    onPressed: onGoToToday,
                    icon: PhosphorIcon(
                      PhosphorIconsRegular.calendarCheck,
                      size: 18,
                    ),
                    label: const Text('Go to Today'),
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

class SprintNatInput extends StatelessWidget {
  final TextEditingController controller;
  final bool enabled;
  final VoidCallback onChanged;
  final VoidCallback onClear;

  const SprintNatInput({
    super.key,
    required this.controller,
    required this.enabled,
    required this.onChanged,
    required this.onClear,
  });

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text('Enter numeric value', style: tt.labelMedium),
        const SizedBox(height: GraterTokens.sm),
        ValueListenableBuilder<TextEditingValue>(
          valueListenable: controller,
          builder: (_, value, _) => SizedBox(
            height: 44,
            child: TextField(
              controller: controller,
              enabled: enabled,
              onChanged: (_) => onChanged(),
              keyboardType: const TextInputType.numberWithOptions(
                decimal: true,
                signed: true,
              ),
              style: GraterTokens.mono(size: 15).copyWith(color: cs.onSurface),
              decoration: InputDecoration(
                filled: true,
                fillColor: cs.surfaceContainerLowest,
                hintText: 'e.g. 10 or 10.5',
                hintStyle: GraterTokens.mono(
                  size: 15,
                ).copyWith(color: cs.outline),
                contentPadding: const EdgeInsets.symmetric(
                  horizontal: GraterTokens.md,
                  vertical: GraterTokens.sm,
                ),
                border: OutlineInputBorder(
                  borderRadius: BorderRadius.circular(GraterTokens.radiusMd),
                  borderSide: BorderSide(color: cs.outline),
                ),
                enabledBorder: OutlineInputBorder(
                  borderRadius: BorderRadius.circular(GraterTokens.radiusMd),
                  borderSide: BorderSide(color: cs.outline),
                ),
                focusedBorder: OutlineInputBorder(
                  borderRadius: BorderRadius.circular(GraterTokens.radiusMd),
                  borderSide: BorderSide(color: cs.primary, width: 2),
                ),
                suffixIcon: value.text.isEmpty
                    ? null
                    : IconButton(
                        tooltip: 'Clear numeric input',
                        icon: PhosphorIcon(PhosphorIconsRegular.x, size: 16),
                        onPressed: enabled ? onClear : null,
                      ),
              ),
            ),
          ),
        ),
        const SizedBox(height: GraterTokens.xs),
        Text(
          'Integer or decimal up to 2 places. No units needed.',
          style: tt.bodySmall,
        ),
      ],
    );
  }
}

class SprintFullTextOptions extends StatelessWidget {
  final String qType;
  final List<String> labels;
  final int? mcqSelected;
  final int msqMask;
  final bool enabled;
  final ValueChanged<int> onSelect;

  const SprintFullTextOptions({
    super.key,
    required this.qType,
    required this.labels,
    required this.mcqSelected,
    required this.msqMask,
    required this.enabled,
    required this.onSelect,
  });

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        for (var i = 0; i < 4; i++) ...[
          if (i > 0) const SizedBox(height: GraterTokens.sm),
          Builder(
            builder: (_) {
              final selected =
                  (qType == 'MCQ' && mcqSelected == i) ||
                  (qType == 'MSQ' && ((msqMask >> i) & 1) == 1);
              final label = i < labels.length
                  ? labels[i]
                  : 'Option ${String.fromCharCode(65 + i)}';
              return GraterCard(
                onTap: enabled ? () => onSelect(i) : null,
                padding: const EdgeInsets.all(GraterTokens.md),
                borderRadius: BorderRadius.circular(GraterTokens.radiusMd),
                surfaceColor: selected
                    ? cs.secondaryContainer
                    : cs.surfaceContainerLow,
                border: Border.all(
                  color: selected ? cs.primary : cs.outlineVariant,
                  width: selected ? 2 : 1,
                ),
                child: Row(
                  children: [
                    Text(
                      String.fromCharCode(65 + i),
                      style: GraterTokens.mono(size: 14).copyWith(
                        color: selected
                            ? cs.onSecondaryContainer
                            : cs.onSurfaceVariant,
                      ),
                    ),
                    const SizedBox(width: GraterTokens.md),
                    Expanded(
                      child: Text(
                        label,
                        style: tt.bodyMedium?.copyWith(
                          color: selected
                              ? cs.onSecondaryContainer
                              : cs.onSurface,
                        ),
                      ),
                    ),
                  ],
                ),
              );
            },
          ),
        ],
      ],
    );
  }
}

class SprintDockedOptions extends StatelessWidget {
  final String qType;
  final int? mcqSelected;
  final int msqMask;
  final bool enabled;
  final ValueChanged<int> onSelect;

  const SprintDockedOptions({
    super.key,
    required this.qType,
    required this.mcqSelected,
    required this.msqMask,
    required this.enabled,
    required this.onSelect,
  });

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    return Row(
      children: [
        for (var i = 0; i < 4; i++) ...[
          if (i > 0) const SizedBox(width: GraterTokens.sm),
          Expanded(
            child: Builder(
              builder: (_) {
                final letter = String.fromCharCode(65 + i);
                final selected =
                    (qType == 'MCQ' && mcqSelected == i) ||
                    (qType == 'MSQ' && ((msqMask >> i) & 1) == 1);
                return Semantics(
                  button: true,
                  selected: selected,
                  label: 'Option $letter',
                  child: SizedBox(
                    height: 44,
                    child: GraterCard(
                      onTap: enabled ? () => onSelect(i) : null,
                      padding: EdgeInsets.zero,
                      borderRadius: BorderRadius.circular(
                        GraterTokens.radiusMd,
                      ),
                      surfaceColor: selected
                          ? cs.secondaryContainer
                          : cs.surface,
                      border: Border.all(
                        color: selected ? cs.primary : cs.outlineVariant,
                      ),
                      child: Center(
                        child: Text(
                          letter,
                          style: tt.titleMedium?.copyWith(
                            color: selected
                                ? cs.onSecondaryContainer
                                : cs.onSurface,
                          ),
                        ),
                      ),
                    ),
                  ),
                );
              },
            ),
          ),
        ],
      ],
    );
  }
}

class SprintConfidenceSubmitRow extends StatelessWidget {
  final String qType;
  final bool enabled;
  final ValueChanged<String> onSubmit;

  const SprintConfidenceSubmitRow({
    super.key,
    required this.qType,
    required this.enabled,
    required this.onSubmit,
  });

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final options = qType == 'NAT'
        ? const [('GUESS', 'Guess'), ('SURE', 'Sure')]
        : const [('GUESS', 'Guess'), ('FIFTY', '50-50'), ('SURE', 'Sure')];

    return Row(
      children: [
        for (var i = 0; i < options.length; i++) ...[
          if (i > 0) const SizedBox(width: GraterTokens.sm),
          Expanded(
            child: Builder(
              builder: (_) {
                final (code, label) = options[i];
                final (bg, fg, border) = switch (code) {
                  'GUESS' => (
                    cs.surfaceContainerHigh,
                    cs.onSurface,
                    BorderSide(color: cs.outlineVariant),
                  ),
                  'FIFTY' => (
                    cs.secondaryContainer,
                    cs.onSecondaryContainer,
                    BorderSide.none,
                  ),
                  _ => (cs.primary, cs.onPrimary, BorderSide.none),
                };
                return FilledButton(
                  onPressed: enabled ? () => onSubmit(code) : null,
                  style: FilledButton.styleFrom(
                    backgroundColor: bg,
                    foregroundColor: fg,
                    side: border,
                    shape: const StadiumBorder(),
                    padding: const EdgeInsets.symmetric(
                      horizontal: GraterTokens.md,
                      vertical: GraterTokens.sm,
                    ),
                    minimumSize: const Size.fromHeight(44),
                  ),
                  child: Text(label),
                );
              },
            ),
          ),
        ],
      ],
    );
  }
}

class SprintVerdictCard extends StatelessWidget {
  final rust_api.AttemptVerdictDto verdict;
  final Duration elapsed;
  final String? taggedError;
  final VoidCallback onReview;
  final VoidCallback onRetry;
  final ValueChanged<String> onTagError;

  const SprintVerdictCard({
    super.key,
    required this.verdict,
    required this.elapsed,
    required this.taggedError,
    required this.onReview,
    required this.onRetry,
    required this.onTagError,
  });

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    final dark = Theme.of(context).brightness == Brightness.dark;

    final (bg, fg, borderCol, icon) = verdict.isSkipped
        ? (
            GraterTokens.warningContainer(dark),
            GraterTokens.onWarningContainer(dark),
            GraterTokens.warning(dark),
            PhosphorIconsFill.skipForward,
          )
        : verdict.isCorrect
        ? (
            GraterTokens.successContainer(dark),
            GraterTokens.onSuccessContainer(dark),
            GraterTokens.success(dark),
            PhosphorIconsFill.checkCircle,
          )
        : (
            cs.errorContainer,
            cs.onErrorContainer,
            cs.error,
            PhosphorIconsFill.xCircle,
          );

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
      surfaceColor: bg,
      borderRadius: BorderRadius.circular(GraterTokens.radius),
      border: Border.all(color: borderCol),
      padding: const EdgeInsets.all(GraterTokens.lg),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            children: [
              PhosphorIcon(icon, size: 22, color: fg),
              const SizedBox(width: GraterTokens.sm),
              Expanded(
                child: Text(
                  headline,
                  style: tt.titleMedium?.copyWith(
                    color: fg,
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
              color: fg.withValues(alpha: 0.9),
              fontFeatures: const [FontFeature.tabularFigures()],
            ),
          ),
          const SizedBox(height: GraterTokens.sm),
          Wrap(
            spacing: GraterTokens.sm,
            runSpacing: GraterTokens.xs,
            children: [
              TextButton.icon(
                style: TextButton.styleFrom(foregroundColor: fg),
                onPressed: onReview,
                icon: PhosphorIcon(PhosphorIconsRegular.notePencil, size: 16),
                label: const Text('Review'),
              ),
              TextButton.icon(
                style: TextButton.styleFrom(foregroundColor: fg),
                onPressed: onRetry,
                icon: PhosphorIcon(
                  PhosphorIconsRegular.arrowClockwise,
                  size: 16,
                ),
                label: const Text('Retry'),
              ),
            ],
          ),
          if (!verdict.isCorrect) ...[
            const SizedBox(height: GraterTokens.sm),
            Text(
              verdict.isSkipped
                  ? 'Why did you skip?'
                  : 'Tag root cause (1-tap)',
              style: tt.labelSmall?.copyWith(color: fg),
            ),
            const SizedBox(height: GraterTokens.xs),
            Wrap(
              spacing: GraterTokens.xs,
              runSpacing: GraterTokens.xs,
              children: [
                for (final (code, label) in kErrorTags)
                  ChoiceChip(
                    label: Text(label),
                    selected: taggedError == code,
                    backgroundColor: cs.surfaceContainerLowest,
                    selectedColor: cs.primary,
                    labelStyle: tt.labelMedium?.copyWith(
                      color: taggedError == code ? cs.onPrimary : cs.onSurface,
                    ),
                    side: BorderSide(
                      color: taggedError == code
                          ? cs.primary
                          : cs.outlineVariant,
                    ),
                    onSelected: (_) => onTagError(code),
                  ),
              ],
            ),
          ],
        ],
      ),
    );
  }
}

/// Shared early-exit confirmation dialog reused by SprintRunnerScreen `X` and
/// AppShell Android Back `PopScope`.
Future<bool> showSprintExitDialog(
  BuildContext context, {
  required int savedCount,
  required int totalCount,
}) async {
  final confirmed = await showDialog<bool>(
    context: context,
    builder: (ctx) => AlertDialog(
      title: const Text('Pause and exit sprint?'),
      content: Text(
        '$savedCount of $totalCount questions are saved. '
        'Your FSRS updates are recorded, and you can resume the remaining '
        '${totalCount - savedCount} from Today.',
      ),
      actions: [
        Row(
          children: [
            Expanded(
              child: FilledButton(
                onPressed: () => Navigator.pop(ctx, false),
                child: const Text('Keep going'),
              ),
            ),
            const SizedBox(width: GraterTokens.sm),
            Expanded(
              child: OutlinedButton(
                onPressed: () => Navigator.pop(ctx, true),
                child: const Text('Exit sprint'),
              ),
            ),
          ],
        ),
      ],
    ),
  );
  return confirmed == true;
}

Future<void> showSprintJumpSheet(
  BuildContext context, {
  required List<String> questionIds,
  required int currentIndex,
  required Map<String, SavedAttempt> savedAttempts,
  required ValueChanged<int> onJump,
}) async {
  await showModalBottomSheet<void>(
    context: context,
    showDragHandle: true,
    backgroundColor: Theme.of(context).colorScheme.surfaceContainerLow,
    builder: (ctx) {
      final cs = Theme.of(ctx).colorScheme;
      final tt = Theme.of(ctx).textTheme;
      final dark = Theme.of(ctx).brightness == Brightness.dark;
      return SafeArea(
        child: Padding(
          padding: const EdgeInsets.fromLTRB(
            GraterTokens.pageMargin,
            0,
            GraterTokens.pageMargin,
            GraterTokens.xl,
          ),
          child: ConstrainedBox(
            constraints: const BoxConstraints(
              maxWidth: GraterTokens.sprintMaxWidth,
            ),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text('Sprint questions', style: tt.titleMedium),
                const SizedBox(height: GraterTokens.xs),
                Text(
                  'Jump to any question in this sprint',
                  style: tt.bodySmall,
                ),
                const SizedBox(height: GraterTokens.md),
                LayoutBuilder(
                  builder: (_, box) {
                    const gap = GraterTokens.sm;
                    final cellWidth = (box.maxWidth - gap * 3) / 4;
                    return Wrap(
                      spacing: gap,
                      runSpacing: gap,
                      children: [
                        for (var i = 0; i < questionIds.length; i++)
                          SizedBox(
                            width: cellWidth,
                            child: _jumpCell(
                              ctx,
                              index: i,
                              isCurrent: i == currentIndex,
                              saved: savedAttempts[questionIds[i]],
                              cs: cs,
                              dark: dark,
                              onTap: () {
                                Navigator.pop(ctx);
                                onJump(i);
                              },
                            ),
                          ),
                      ],
                    );
                  },
                ),
                const SizedBox(height: GraterTokens.md),
                const Divider(height: 1),
                const SizedBox(height: GraterTokens.sm),
                Row(
                  mainAxisAlignment: MainAxisAlignment.spaceBetween,
                  children: [
                    _legendDot(ctx, GraterTokens.success(dark), 'Done'),
                    _legendDot(ctx, GraterTokens.warning(dark), 'Skipped'),
                    _legendDot(ctx, cs.primary, 'Current'),
                    _legendDot(ctx, cs.outlineVariant, 'Upcoming'),
                  ],
                ),
              ],
            ),
          ),
        ),
      );
    },
  );
}

Widget _legendDot(BuildContext ctx, Color color, String label) => Row(
  mainAxisSize: MainAxisSize.min,
  children: [
    Container(
      width: 10,
      height: 10,
      decoration: BoxDecoration(color: color, shape: BoxShape.circle),
    ),
    const SizedBox(width: GraterTokens.xs),
    Text(
      label,
      style: Theme.of(ctx).textTheme.labelSmall?.copyWith(
        color: Theme.of(ctx).colorScheme.onSurfaceVariant,
      ),
    ),
  ],
);

Widget _jumpCell(
  BuildContext ctx, {
  required int index,
  required bool isCurrent,
  required SavedAttempt? saved,
  required ColorScheme cs,
  required bool dark,
  required VoidCallback onTap,
}) {
  Color bg = cs.surfaceContainer;
  Color fg = cs.onSurfaceVariant;
  IconData? icon;
  if (isCurrent) {
    bg = cs.primary;
    fg = cs.onPrimary;
  } else if (saved != null) {
    if (saved.verdict.isSkipped) {
      bg = GraterTokens.warningContainer(dark);
      fg = GraterTokens.onWarningContainer(dark);
      icon = PhosphorIconsFill.skipForward;
    } else if (saved.verdict.isCorrect) {
      bg = GraterTokens.successContainer(dark);
      fg = GraterTokens.onSuccessContainer(dark);
      icon = PhosphorIconsFill.checkCircle;
    } else {
      bg = cs.errorContainer;
      fg = cs.onErrorContainer;
      icon = PhosphorIconsFill.xCircle;
    }
  }
  return Material(
    color: bg,
    borderRadius: BorderRadius.circular(GraterTokens.radiusMd),
    child: InkWell(
      onTap: onTap,
      borderRadius: BorderRadius.circular(GraterTokens.radiusMd),
      child: SizedBox(
        height: 44,
        child: Row(
          mainAxisAlignment: MainAxisAlignment.center,
          children: [
            Text(
              '${index + 1}',
              style: GraterTokens.mono(size: 14).copyWith(color: fg),
            ),
            if (icon != null) ...[
              const SizedBox(width: GraterTokens.xs),
              PhosphorIcon(icon, size: 14, color: fg),
            ],
          ],
        ),
      ),
    ),
  );
}
