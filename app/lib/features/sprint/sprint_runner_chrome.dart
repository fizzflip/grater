import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../bridge/bridge.dart' as rust_api;
import '../../core/formatters.dart';
import '../../state/providers.dart';
import '../../theme/app_icons.dart';
import '../../theme/grater_theme.dart';
import '../../widgets/grater_widgets.dart';
import 'sprint_inputs.dart';

/// Topic, marks, source label, and jump-sheet pill above the question prompt.
class SprintRunnerHeader extends StatelessWidget {
  final rust_api.QuestionDetailDto question;
  final String topicTitle;
  final int index;
  final int total;
  final VoidCallback onOpenJumpSheet;

  const SprintRunnerHeader({
    super.key,
    required this.question,
    required this.topicTitle,
    required this.index,
    required this.total,
    required this.onOpenJumpSheet,
  });

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            Expanded(
              child: Text(
                '$topicTitle · ${question.qType}'
                '${question.marks != null ? ' · ${question.marks}m' : ''}',
                style: tt.titleSmall,
              ),
            ),
            const SizedBox(width: GraterTokens.sm),
            StatusBadge(label: answerSourceLabel(question.answerSource)),
          ],
        ),
        const SizedBox(height: GraterTokens.xs),
        Row(
          children: [
            Expanded(
              child: Text(
                [
                  question.sourceLabel,
                  if (qTypeLabel(question.qType).isNotEmpty)
                    qTypeLabel(question.qType),
                  if (question.negMarks < 0)
                    '${question.negMarks.toStringAsFixed(2)} neg',
                ].join(' · '),
                style: tt.bodySmall,
              ),
            ),
            const SizedBox(width: GraterTokens.sm),
            Material(
              color: cs.surfaceContainer,
              borderRadius: BorderRadius.circular(9999),
              child: InkWell(
                onTap: onOpenJumpSheet,
                borderRadius: BorderRadius.circular(9999),
                child: Container(
                  constraints: const BoxConstraints(minHeight: 44),
                  padding: const EdgeInsets.symmetric(
                    horizontal: GraterTokens.md,
                    vertical: GraterTokens.sm,
                  ),
                  decoration: BoxDecoration(
                    borderRadius: BorderRadius.circular(
                      GraterTokens.radiusFull,
                    ),
                    border: Border.all(color: cs.outlineVariant),
                  ),
                  child: Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      Text(
                        '${index + 1} / $total',
                        style: GraterTokens.captionMono.copyWith(
                          color: cs.onSurface,
                        ),
                      ),
                      const SizedBox(width: GraterTokens.xs),
                      PhosphorIcon(
                        PhosphorIconsRegular.caretDown,
                        size: 13,
                        color: cs.onSurfaceVariant,
                      ),
                    ],
                  ),
                ),
              ),
            ),
          ],
        ),
      ],
    );
  }
}

/// Docked bottom action bar for Sprint with optional A-D bar, deduped
/// confidence-submit vs Skip control, and Next / Finish sprint action.
class SprintBottomBar extends StatelessWidget {
  final rust_api.QuestionDetailDto question;
  final bool readOnly;
  final bool hasVerdict;
  final bool hasOptionText;
  final bool isLast;
  final bool submitting;
  final int? mcqSelected;
  final int msqMask;
  final TextEditingController natController;
  final bool Function() canSubmit;
  final ValueChanged<int> onSelectOption;
  final ValueChanged<String> onSubmitConfidence;
  final VoidCallback onSkip;
  final VoidCallback onNextOrFinish;

  const SprintBottomBar({
    super.key,
    required this.question,
    required this.readOnly,
    required this.hasVerdict,
    required this.hasOptionText,
    required this.isLast,
    required this.submitting,
    required this.mcqSelected,
    required this.msqMask,
    required this.natController,
    required this.canSubmit,
    required this.onSelectOption,
    required this.onSubmitConfidence,
    required this.onSkip,
    required this.onNextOrFinish,
  });

  Widget _buildSubmitOrSkip() => canSubmit()
      ? SprintConfidenceSubmitRow(
          qType: question.qType,
          enabled: !submitting,
          onSubmit: onSubmitConfidence,
        )
      : SizedBox(
          width: double.infinity,
          child: OutlinedButton(
            onPressed: submitting ? null : onSkip,
            style: OutlinedButton.styleFrom(
              minimumSize: const Size.fromHeight(44),
            ),
            child: const Text('Skip'),
          ),
        );

  @override
  Widget build(BuildContext context) {
    return GraterBottomActionBar(
      maxWidth: GraterTokens.sprintMaxWidth,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          if (!hasVerdict &&
              !readOnly &&
              question.qType != 'NAT' &&
              !hasOptionText) ...[
            SprintDockedOptions(
              qType: question.qType,
              mcqSelected: mcqSelected,
              msqMask: msqMask,
              enabled: !submitting,
              onSelect: onSelectOption,
            ),
            const SizedBox(height: GraterTokens.sm),
          ],
          if (!hasVerdict && !readOnly)
            question.qType == 'NAT'
                ? ValueListenableBuilder<TextEditingValue>(
                    valueListenable: natController,
                    builder: (_, _, _) => _buildSubmitOrSkip(),
                  )
                : _buildSubmitOrSkip()
          else
            SizedBox(
              width: double.infinity,
              child: FilledButton(
                onPressed: onNextOrFinish,
                style: FilledButton.styleFrom(
                  minimumSize: const Size.fromHeight(44),
                ),
                child: Text(isLast ? 'Finish sprint' : 'Next'),
              ),
            ),
        ],
      ),
    );
  }
}

/// Isolated 1 Hz stopwatch display so ticking never rebuilds `SprintRunnerScreen`,
/// and no periodic timer runs at all when `showStopwatchProvider` is false.
class SprintStopwatchChip extends ConsumerStatefulWidget {
  final Stopwatch watch;
  final Duration frozenElapsed;
  final bool isFrozen;
  final bool isRunning;
  final int? expectedSecs;
  final bool readOnly;

  const SprintStopwatchChip({
    super.key,
    required this.watch,
    required this.frozenElapsed,
    required this.isFrozen,
    required this.isRunning,
    required this.expectedSecs,
    required this.readOnly,
  });

  @override
  ConsumerState<SprintStopwatchChip> createState() =>
      _SprintStopwatchChipState();
}

class _SprintStopwatchChipState extends ConsumerState<SprintStopwatchChip> {
  Timer? _timer;
  late bool _visible;
  ProviderSubscription<bool>? _visibilitySub;

  @override
  void initState() {
    super.initState();
    _visible = ref.read(showStopwatchProvider);
    _visibilitySub = ref.listenManual<bool>(showStopwatchProvider, (_, next) {
      if (_visible != next) {
        _visible = next;
        _syncTimer();
      }
    });
    _syncTimer();
  }

  void _syncTimer() {
    final shouldTick = _visible && widget.isRunning;
    if (shouldTick && _timer == null) {
      _timer = Timer.periodic(const Duration(seconds: 1), (_) {
        if (mounted) setState(() {});
      });
    } else if (!shouldTick && _timer != null) {
      _timer?.cancel();
      _timer = null;
    }
  }

  @override
  void didUpdateWidget(covariant SprintStopwatchChip oldWidget) {
    super.didUpdateWidget(oldWidget);
    _syncTimer();
  }

  @override
  void dispose() {
    _visibilitySub?.close();
    _timer?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final visible = ref.watch(showStopwatchProvider);
    if (!visible) return const SizedBox.shrink();

    final cs = Theme.of(context).colorScheme;
    final elapsed = widget.isFrozen
        ? widget.frozenElapsed
        : widget.watch.elapsed;
    final overTime =
        widget.expectedSecs != null &&
        !widget.readOnly &&
        !widget.isFrozen &&
        elapsed.inSeconds > widget.expectedSecs!;

    return Padding(
      padding: const EdgeInsets.only(right: GraterTokens.pageMargin),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          PhosphorIcon(
            PhosphorIconsRegular.clock,
            size: 16,
            color: overTime ? cs.error : cs.primary,
          ),
          const SizedBox(width: GraterTokens.xs),
          Text(
            formatClock(elapsed),
            style: GraterTokens.captionMono.copyWith(
              color: overTime ? cs.error : cs.onSurfaceVariant,
            ),
          ),
        ],
      ),
    );
  }
}
