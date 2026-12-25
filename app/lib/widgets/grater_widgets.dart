import 'package:material_ui/material_ui.dart';

import '../theme/grater_theme.dart';

/// Tonal, bordered card matching `card-elevated` / `card-action` in the design system.
class GraterCard extends StatelessWidget {
  final Widget child;
  final EdgeInsetsGeometry? padding;
  final VoidCallback? onTap;
  final Color? surfaceColor;
  final BorderRadius? borderRadius;

  const GraterCard({
    super.key,
    required this.child,
    this.padding,
    this.onTap,
    this.surfaceColor,
    this.borderRadius,
  });

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final card = Container(
      width: double.infinity,
      padding: padding ?? const EdgeInsets.all(GraterTokens.lg),
      decoration: BoxDecoration(
        color: surfaceColor ?? cs.surfaceContainerLow,
        borderRadius:
            borderRadius ?? BorderRadius.circular(GraterTokens.radiusLg),
        border: Border.all(color: cs.outlineVariant),
      ),
      child: child,
    );
    if (onTap == null) return card;
    return Material(
      color: Colors.transparent,
      borderRadius:
          borderRadius ?? BorderRadius.circular(GraterTokens.radiusLg),
      clipBehavior: Clip.antiAlias,
      child: InkWell(onTap: onTap, child: card),
    );
  }
}

/// Black-on-white WebP crop frame; never inverts colors in dark mode.
class CropPaperFrame extends StatelessWidget {
  final Widget child;
  const CropPaperFrame({super.key, required this.child});

  @override
  Widget build(BuildContext context) {
    return Container(
      width: double.infinity,
      padding: const EdgeInsets.all(GraterTokens.sm),
      decoration: BoxDecoration(
        color: GraterTokens.cropPaper,
        borderRadius: BorderRadius.circular(GraterTokens.radiusLg),
        border: Border.all(color: GraterTokens.cropInk.withValues(alpha: 0.14)),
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
  const StatusBadge({
    super.key,
    required this.label,
    this.background,
    this.foreground,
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

String formatRelativeDate(int ms) {
  final then = DateTime.fromMillisecondsSinceEpoch(ms);
  final now = DateTime.now();
  final days = now.difference(DateTime(then.year, then.month, then.day)).inDays;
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

/// Local-only feedback helper for haptics and bundled WAV sounds.
class FeedbackCue {
  static Future<void> tap({required bool haptics, required bool sound}) async {
    if (haptics) {
      // ignore: avoid_dynamic_calls
      await Haptics.tap();
    }
    if (sound) {
      // ignore: avoid_dynamic_calls
      await Sounds.play('tap');
    }
  }

  static Future<void> success({
    required bool haptics,
    required bool sound,
  }) async {
    if (haptics) {
      // ignore: avoid_dynamic_calls
      await Haptics.success();
    }
    if (sound) {
      // ignore: avoid_dynamic_calls
      await Sounds.play('success');
    }
  }
}

/// Thin wrappers so widget tests can run without platform channels.
abstract final class Haptics {
  static Future<void> Function()? overrideTap;
  static Future<void> Function()? overrideSuccess;
  static Future<void> tap() async =>
      overrideTap != null ? overrideTap!() : null;
  static Future<void> success() async =>
      overrideSuccess != null ? overrideSuccess!() : null;
}

abstract final class Sounds {
  static Future<void> Function(String)? overridePlay;
  static Future<void> play(String name) async =>
      overridePlay != null ? overridePlay!(name) : null;
}
