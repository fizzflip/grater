import 'package:material_ui/material_ui.dart';

import '../platform/platform_services.dart';
import '../theme/app_icons.dart';
import '../theme/grater_theme.dart';

/// Tonal, bordered card matching `card-elevated` / `card-action` in the design system.
///
/// Controller-free and clip-free by default so dense lists (e.g. Mistakes & History)
/// allocate zero `AnimationController`s and zero `Clip.antiAlias` paths. Interactive
/// option cards opt in to `animate` / `pressScale` explicitly.
class GraterCard extends StatefulWidget {
  final Widget child;
  final EdgeInsetsGeometry? padding;
  final VoidCallback? onTap;
  final Color? surfaceColor;
  final BorderRadius? borderRadius;
  final BoxBorder? border;
  final bool animate;
  final bool pressScale;
  final Clip clipBehavior;

  const GraterCard({
    super.key,
    required this.child,
    this.padding,
    this.onTap,
    this.surfaceColor,
    this.borderRadius,
    this.border,
    this.animate = false,
    this.pressScale = false,
    this.clipBehavior = Clip.none,
  });

  @override
  State<GraterCard> createState() => _GraterCardState();
}

class _GraterCardState extends State<GraterCard> {
  bool _pressed = false;

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final br =
        widget.borderRadius ?? BorderRadius.circular(GraterTokens.radiusLg);
    final effectiveBorder =
        widget.border ?? Border.all(color: cs.outlineVariant);
    final bgColor = widget.surfaceColor ?? cs.surfaceContainerLow;
    final useAnim = widget.animate || widget.pressScale;
    final reducedMotion = useAnim && MediaQuery.disableAnimationsOf(context);
    final duration = (!useAnim || reducedMotion)
        ? Duration.zero
        : GraterTokens.stateChange;

    final body = Padding(
      padding: widget.padding ?? const EdgeInsets.all(GraterTokens.lg),
      child: widget.child,
    );

    final inner = Material(
      color: bgColor,
      borderRadius: br,
      animationDuration: duration,
      clipBehavior: widget.clipBehavior,
      child: widget.onTap == null
          ? body
          : InkWell(
              onTap: widget.onTap,
              borderRadius: br,
              onHighlightChanged: widget.pressScale
                  ? (v) {
                      if (_pressed != v) setState(() => _pressed = v);
                    }
                  : null,
              child: body,
            ),
    );

    final surface = widget.animate
        ? AnimatedContainer(
            duration: duration,
            curve: GraterTokens.motionCurve,
            width: double.infinity,
            foregroundDecoration: BoxDecoration(
              borderRadius: br,
              border: effectiveBorder,
            ),
            child: inner,
          )
        : Container(
            width: double.infinity,
            foregroundDecoration: BoxDecoration(
              borderRadius: br,
              border: effectiveBorder,
            ),
            child: inner,
          );

    if (!widget.pressScale || widget.onTap == null) return surface;
    return AnimatedScale(
      scale: (!reducedMotion && _pressed) ? 0.98 : 1.0,
      duration: duration,
      curve: GraterTokens.motionCurve,
      child: surface,
    );
  }
}

/// Pill-shaped segmented control matching Stitch `radiogroup` controls
/// (`rounded-full`, `surface-container-low` track, `secondary-container` active pill).
class GraterSegmentedControl<T> extends StatelessWidget {
  final List<(T value, String label)> segments;
  final T selected;
  final ValueChanged<T> onChanged;
  final String? semanticLabel;

  const GraterSegmentedControl({
    super.key,
    required this.segments,
    required this.selected,
    required this.onChanged,
    this.semanticLabel,
  });

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    final reducedMotion = MediaQuery.disableAnimationsOf(context);
    final duration = reducedMotion ? Duration.zero : GraterTokens.stateChange;

    return Semantics(
      label: semanticLabel,
      container: true,
      child: Container(
        padding: const EdgeInsets.all(GraterTokens.xs),
        decoration: BoxDecoration(
          color: cs.surfaceContainerLow,
          borderRadius: BorderRadius.circular(9999),
          border: Border.all(color: cs.outlineVariant),
        ),
        child: Row(
          children: [
            for (final (value, label) in segments)
              Expanded(
                child: Semantics(
                  inMutuallyExclusiveGroup: true,
                  selected: value == selected,
                  button: true,
                  child: Material(
                    color: Colors.transparent,
                    borderRadius: BorderRadius.circular(9999),
                    child: InkWell(
                      onTap: () => onChanged(value),
                      borderRadius: BorderRadius.circular(9999),
                      child: AnimatedContainer(
                        duration: duration,
                        curve: GraterTokens.motionCurve,
                        padding: const EdgeInsets.symmetric(
                          vertical: GraterTokens.sm,
                          horizontal: GraterTokens.xs,
                        ),
                        decoration: BoxDecoration(
                          color: value == selected
                              ? cs.secondaryContainer
                              : Colors.transparent,
                          borderRadius: BorderRadius.circular(9999),
                        ),
                        alignment: Alignment.center,
                        child: Text(
                          label,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: (tt.labelMedium ?? const TextStyle()).copyWith(
                            color: value == selected
                                ? cs.onSecondaryContainer
                                : cs.onSurfaceVariant,
                            fontFeatures: const [FontFeature.tabularFigures()],
                          ),
                        ),
                      ),
                    ),
                  ),
                ),
              ),
          ],
        ),
      ),
    );
  }
}

/// Pinned bottom action bar matching Stitch sticky `surface-container-low` footers
/// with a `1px` top `outline-variant` hairline and centered maxWidth column.
class GraterBottomActionBar extends StatelessWidget {
  final Widget child;
  final double maxWidth;
  final EdgeInsetsGeometry padding;

  const GraterBottomActionBar({
    super.key,
    required this.child,
    this.maxWidth = GraterTokens.sprintMaxWidth,
    this.padding = const EdgeInsets.symmetric(
      horizontal: GraterTokens.pageMargin,
      vertical: GraterTokens.sm,
    ),
  });

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    return DecoratedBox(
      decoration: BoxDecoration(
        color: cs.surfaceContainerLow,
        border: Border(top: BorderSide(color: cs.outlineVariant)),
      ),
      child: SafeArea(
        top: false,
        child: Align(
          alignment: Alignment.center,
          heightFactor: 1.0,
          child: ConstrainedBox(
            constraints: BoxConstraints(maxWidth: maxWidth),
            child: Padding(padding: padding, child: child),
          ),
        ),
      ),
    );
  }
}

/// Shared subject selector card used by Onboarding Focus Topics and Settings Focus Subjects.
class SubjectOptionCard extends StatelessWidget {
  final bool selected;
  final String title;
  final String subtitle;
  final VoidCallback onTap;

  const SubjectOptionCard({
    super.key,
    required this.selected,
    required this.title,
    required this.subtitle,
    required this.onTap,
  });

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    return Semantics(
      button: true,
      selected: selected,
      child: GraterCard(
        onTap: onTap,
        animate: true,
        pressScale: true,
        padding: const EdgeInsets.all(GraterTokens.md),
        borderRadius: BorderRadius.circular(GraterTokens.radiusMd),
        surfaceColor: selected ? cs.secondaryContainer : cs.surfaceContainerLow,
        border: Border.all(
          color: selected ? cs.primary : cs.outlineVariant,
          width: selected ? 2 : 1,
        ),
        child: Row(
          children: [
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                mainAxisSize: MainAxisSize.min,
                children: [
                  Text(
                    title,
                    style: tt.titleSmall?.copyWith(
                      color: selected ? cs.onSecondaryContainer : cs.onSurface,
                    ),
                  ),
                  const SizedBox(height: GraterTokens.xs),
                  Text(
                    subtitle,
                    style: tt.bodySmall?.copyWith(
                      color: selected
                          ? cs.onSecondaryContainer.withValues(alpha: 0.85)
                          : cs.onSurfaceVariant,
                    ),
                  ),
                ],
              ),
            ),
            const SizedBox(width: GraterTokens.sm),
            PhosphorIcon(
              selected
                  ? PhosphorIconsFill.checkCircle
                  : PhosphorIconsRegular.circle,
              size: 20,
              color: selected ? cs.primary : cs.outlineVariant,
            ),
          ],
        ),
      ),
    );
  }
}

/// Black-on-white WebP crop frame; never inverts colors in dark mode.
class CropPaperFrame extends StatelessWidget {
  final Widget child;
  const CropPaperFrame({super.key, required this.child});

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    return Container(
      padding: const EdgeInsets.all(GraterTokens.sm),
      decoration: BoxDecoration(
        color: GraterTokens.cropPaper,
        borderRadius: BorderRadius.circular(GraterTokens.radius),
        border: Border.all(color: cs.outlineVariant),
      ),
      child: child,
    );
  }
}

class SectionHeader extends StatelessWidget {
  final String title;
  final String? subtitle;
  final Widget? trailing;
  const SectionHeader({
    super.key,
    required this.title,
    this.subtitle,
    this.trailing,
  });

  @override
  Widget build(BuildContext context) {
    final tt = Theme.of(context).textTheme;
    return Padding(
      padding: const EdgeInsets.only(bottom: GraterTokens.md),
      child: Row(
        children: [
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(title, style: tt.titleMedium),
                if (subtitle != null)
                  Padding(
                    padding: const EdgeInsets.only(top: GraterTokens.xs),
                    child: Text(subtitle!, style: tt.bodySmall),
                  ),
              ],
            ),
          ),
          ?trailing,
        ],
      ),
    );
  }
}

class StatusBadge extends StatelessWidget {
  final String label;
  final Color? background;
  final Color? foreground;
  final BoxBorder? border;
  const StatusBadge({
    super.key,
    required this.label,
    this.background,
    this.foreground,
    this.border,
  });

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    return Container(
      padding: const EdgeInsets.symmetric(
        horizontal: GraterTokens.md,
        vertical: GraterTokens.xs,
      ),
      decoration: BoxDecoration(
        color: background ?? cs.secondaryContainer,
        borderRadius: BorderRadius.circular(9999),
        border: border,
      ),
      child: Text(
        label,
        style: GraterTokens.captionMono.copyWith(
          color: foreground ?? cs.onSecondaryContainer,
        ),
      ),
    );
  }
}

/// Centers desktop content to the design's 760px Sprint column.
class ResponsiveColumn extends StatelessWidget {
  final Widget child;
  final double maxWidth;
  final EdgeInsetsGeometry padding;
  const ResponsiveColumn({
    super.key,
    required this.child,
    this.maxWidth = GraterTokens.sprintMaxWidth,
    this.padding = const EdgeInsets.all(GraterTokens.pageMargin),
  });

  @override
  Widget build(BuildContext context) {
    return Align(
      alignment: Alignment.topCenter,
      child: ConstrainedBox(
        constraints: BoxConstraints(maxWidth: maxWidth),
        child: Padding(padding: padding, child: child),
      ),
    );
  }
}

String formatClock(Duration d) {
  final m = d.inMinutes.toString().padLeft(2, '0');
  final s = (d.inSeconds % 60).toString().padLeft(2, '0');
  return '$m:$s';
}

String formatElapsedMs(int ms) => formatClock(Duration(milliseconds: ms));

String formatSignedMarks(double value, {int decimals = 2}) =>
    '${value >= 0 ? '+' : ''}${value.toStringAsFixed(decimals)}';

String formatRelativeDate(int ms) {
  final then = DateTime.fromMillisecondsSinceEpoch(ms);
  final now = DateTime.now();
  final days = DateTime.utc(
    now.year,
    now.month,
    now.day,
  ).difference(DateTime.utc(then.year, then.month, then.day)).inDays;
  final time =
      '${then.hour.toString().padLeft(2, '0')}:${then.minute.toString().padLeft(2, '0')}';
  if (days == 0) return 'Today · $time';
  if (days == 1) return 'Yesterday · $time';
  return '${then.day} ${_monthShort(then.month)} · $time';
}

String _monthShort(int m) => const [
  '',
  'Jan',
  'Feb',
  'Mar',
  'Apr',
  'May',
  'Jun',
  'Jul',
  'Aug',
  'Sep',
  'Oct',
  'Nov',
  'Dec',
][m];

/// Local-only feedback helper routed through injectable [FeedbackService].
class FeedbackCue {
  static Future<void> tap({
    required FeedbackService service,
    required bool haptics,
    required bool sound,
  }) async {
    if (haptics) await service.tap();
    if (sound) await service.playSound('tap');
  }

  static Future<void> success({
    required FeedbackService service,
    required bool haptics,
    required bool sound,
  }) async {
    if (haptics) await service.success();
    if (sound) await service.playSound('success');
  }
}
