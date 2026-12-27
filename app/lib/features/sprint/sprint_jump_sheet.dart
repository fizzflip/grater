import 'package:material_ui/material_ui.dart';

import '../../theme/app_icons.dart';
import '../../theme/grater_theme.dart';
import '../../widgets/question_widgets.dart';
import 'sprint_models.dart';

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
        savedCount == 0
            ? 'No answers have been saved yet. You can start fresh from Today anytime.'
            : '$savedCount of $totalCount questions are saved. '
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
    isScrollControlled: true,
    showDragHandle: true,
    backgroundColor: Theme.of(context).colorScheme.surfaceContainerLow,
    builder: (ctx) => DraggableScrollableSheet(
      expand: false,
      initialChildSize: 0.65,
      minChildSize: 0.4,
      maxChildSize: 0.92,
      builder: (sheetCtx, scrollController) => _SprintJumpSheetBody(
        questionIds: questionIds,
        currentIndex: currentIndex,
        savedAttempts: savedAttempts,
        scrollController: scrollController,
        onJump: (i) {
          Navigator.pop(sheetCtx);
          onJump(i);
        },
      ),
    ),
  );
}

class _SprintJumpSheetBody extends StatefulWidget {
  final List<String> questionIds;
  final int currentIndex;
  final Map<String, SavedAttempt> savedAttempts;
  final ScrollController scrollController;
  final ValueChanged<int> onJump;

  const _SprintJumpSheetBody({
    required this.questionIds,
    required this.currentIndex,
    required this.savedAttempts,
    required this.scrollController,
    required this.onJump,
  });

  @override
  State<_SprintJumpSheetBody> createState() => _SprintJumpSheetBodyState();
}

class _SprintJumpSheetBodyState extends State<_SprintJumpSheetBody> {
  static const _columns = 4;
  static const _cellHeight = 44.0;
  static const _rowStride = _cellHeight + GraterTokens.sm;

  late final int _answered;
  late final int _right;
  late final int _wrong;
  late final int _skipped;

  @override
  void initState() {
    super.initState();
    var right = 0;
    var wrong = 0;
    var skipped = 0;
    for (final id in widget.questionIds) {
      final saved = widget.savedAttempts[id];
      if (saved == null) continue;
      if (saved.verdict.isSkipped) {
        skipped++;
      } else if (saved.verdict.isCorrect) {
        right++;
      } else {
        wrong++;
      }
    }
    _right = right;
    _wrong = wrong;
    _skipped = skipped;
    _answered = right + wrong + skipped;

    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || !widget.scrollController.hasClients) return;
      final row = widget.currentIndex ~/ _columns;
      final target = (row * _rowStride - _rowStride).clamp(
        0.0,
        widget.scrollController.position.maxScrollExtent,
      );
      if (target > 0) {
        widget.scrollController.jumpTo(target);
      }
    });
  }

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    final dark = Theme.of(context).brightness == Brightness.dark;
    final total = widget.questionIds.length;

    return Align(
      alignment: Alignment.topCenter,
      child: ConstrainedBox(
        constraints: const BoxConstraints(
          maxWidth: GraterTokens.sprintMaxWidth,
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(
                GraterTokens.pageMargin,
                0,
                GraterTokens.pageMargin,
                GraterTokens.md,
              ),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text('Sprint questions', style: tt.titleMedium),
                  const SizedBox(height: GraterTokens.xs),
                  Text(
                    '$_answered / $total answered · '
                    '$_right right · $_wrong wrong · $_skipped skipped',
                    style: tt.bodySmall?.copyWith(
                      fontFeatures: const [FontFeature.tabularFigures()],
                    ),
                  ),
                ],
              ),
            ),
            Expanded(
              child: GridView.builder(
                controller: widget.scrollController,
                padding: const EdgeInsets.fromLTRB(
                  GraterTokens.pageMargin,
                  0,
                  GraterTokens.pageMargin,
                  GraterTokens.md,
                ),
                gridDelegate: const SliverGridDelegateWithFixedCrossAxisCount(
                  crossAxisCount: _columns,
                  mainAxisSpacing: GraterTokens.sm,
                  crossAxisSpacing: GraterTokens.sm,
                  mainAxisExtent: _cellHeight,
                ),
                itemCount: total,
                itemBuilder: (ctx, i) => _jumpCell(
                  index: i,
                  isCurrent: i == widget.currentIndex,
                  saved: widget.savedAttempts[widget.questionIds[i]],
                  cs: cs,
                  dark: dark,
                  onTap: () => widget.onJump(i),
                ),
              ),
            ),
            const Divider(height: 1),
            SafeArea(
              top: false,
              child: Padding(
                padding: const EdgeInsets.fromLTRB(
                  GraterTokens.pageMargin,
                  GraterTokens.sm,
                  GraterTokens.pageMargin,
                  GraterTokens.md,
                ),
                child: Wrap(
                  spacing: GraterTokens.md,
                  runSpacing: GraterTokens.xs,
                  alignment: WrapAlignment.spaceBetween,
                  children: [
                    _legendDot(context, GraterTokens.success(dark), 'Right'),
                    _legendDot(context, cs.error, 'Wrong'),
                    _legendDot(context, GraterTokens.warning(dark), 'Skipped'),
                    _legendDot(context, cs.primary, 'Current'),
                    _legendDot(context, cs.outlineVariant, 'Upcoming'),
                  ],
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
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

Widget _jumpCell({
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
    final style = verdictStyle(saved.verdict, cs, dark);
    bg = style.background;
    fg = style.foreground;
    icon = style.icon;
  }
  return Material(
    color: bg,
    borderRadius: BorderRadius.circular(GraterTokens.radiusMd),
    child: InkWell(
      onTap: onTap,
      borderRadius: BorderRadius.circular(GraterTokens.radiusMd),
      child: ConstrainedBox(
        constraints: const BoxConstraints(minHeight: 44),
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
