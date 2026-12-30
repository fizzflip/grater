import 'package:material_ui/material_ui.dart';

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
                        constraints: const BoxConstraints(minHeight: 44),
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
/// Supports tap-to-zoom fullscreen inspection via `InteractiveViewer`.
class CropPaperFrame extends StatelessWidget {
  final Widget child;
  final Widget? zoomChild;
  final bool enableZoom;
  const CropPaperFrame({
    super.key,
    required this.child,
    this.zoomChild,
    this.enableZoom = true,
  });

  void _openZoom(BuildContext context) {
    showDialog<void>(
      context: context,
      barrierColor: Colors.black87,
      builder: (ctx) => Dialog.fullscreen(
        backgroundColor: Colors.black87,
        child: Stack(
          children: [
            Positioned.fill(
              child: InteractiveViewer(
                minScale: 1,
                maxScale: 4,
                child: Center(
                  child: Container(
                    margin: const EdgeInsets.all(GraterTokens.md),
                    padding: const EdgeInsets.all(GraterTokens.sm),
                    color: GraterTokens.cropPaper,
                    child: zoomChild ?? child,
                  ),
                ),
              ),
            ),
            Positioned(
              top: MediaQuery.paddingOf(ctx).top + GraterTokens.sm,
              right: GraterTokens.sm,
              child: IconButton.filled(
                tooltip: 'Close zoom',
                onPressed: () => Navigator.pop(ctx),
                icon: PhosphorIcon(PhosphorIconsRegular.x, size: 20),
              ),
            ),
          ],
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final br = BorderRadius.circular(GraterTokens.radius);
    final frame = Container(
      padding: const EdgeInsets.all(GraterTokens.sm),
      decoration: BoxDecoration(
        color: enableZoom ? null : GraterTokens.cropPaper,
        borderRadius: br,
        border: Border.all(color: cs.outlineVariant),
      ),
      child: child,
    );
    if (!enableZoom) return frame;
    return Semantics(
      button: true,
      label: 'Tap to zoom diagram',
      child: Stack(
        children: [
          Material(
            color: GraterTokens.cropPaper,
            borderRadius: br,
            child: InkWell(
              onTap: () => _openZoom(context),
              mouseCursor: SystemMouseCursors.zoomIn,
              borderRadius: br,
              child: frame,
            ),
          ),
          Positioned(
            right: GraterTokens.xs,
            bottom: GraterTokens.xs,
            child: IgnorePointer(
              child: DecoratedBox(
                decoration: BoxDecoration(
                  color: Colors.black54,
                  borderRadius: BorderRadius.circular(GraterTokens.radiusFull),
                ),
                child: const Padding(
                  padding: EdgeInsets.all(4),
                  child: PhosphorIcon(
                    PhosphorIconsRegular.magnifyingGlassPlus,
                    size: 14,
                    color: Colors.white,
                  ),
                ),
              ),
            ),
          ),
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

/// Centers desktop content to a bounded column while letting scrollables own
/// their own internal padding and bottom safe-area inset (zero edge clipping).
class ResponsiveColumn extends StatelessWidget {
  final Widget child;
  final double maxWidth;
  const ResponsiveColumn({
    super.key,
    required this.child,
    this.maxWidth = GraterTokens.sprintMaxWidth,
  });

  @override
  Widget build(BuildContext context) {
    return Align(
      alignment: Alignment.topCenter,
      child: ConstrainedBox(
        constraints: BoxConstraints(maxWidth: maxWidth),
        child: child,
      ),
    );
  }
}
