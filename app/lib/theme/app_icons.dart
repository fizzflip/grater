import 'package:material_ui/material_ui.dart';

/// Minimal local Phosphor Regular + Fill icon set so release builds ship only
/// the 2 used font weights (tree-shaken to ~10–12 KB via `--tree-shake-icons`)
/// instead of 4 unused TTFs (`Duotone`, `Light`, `Thin`, `Bold`).
class PhosphorIcon extends Icon {
  const PhosphorIcon(
    super.icon, {
    super.key,
    super.size,
    super.color,
    super.semanticLabel,
    super.textDirection,
  });
}

abstract final class PhosphorIconsRegular {
  static const IconData arrowClockwise = IconData(
    0xe036,
    fontFamily: 'PhosphorRegular',
    matchTextDirection: true,
  );
  static const IconData arrowLeft = IconData(
    0xe058,
    fontFamily: 'PhosphorRegular',
    matchTextDirection: true,
  );
  static const IconData arrowRight = IconData(
    0xe06c,
    fontFamily: 'PhosphorRegular',
    matchTextDirection: true,
  );
  static const IconData arrowsClockwise = IconData(
    0xe094,
    fontFamily: 'PhosphorRegular',
    matchTextDirection: true,
  );
  static const IconData bookOpen = IconData(
    0xe0e6,
    fontFamily: 'PhosphorRegular',
    matchTextDirection: true,
  );
  static const IconData bookmarkSimple = IconData(
    0xe0ea,
    fontFamily: 'PhosphorRegular',
    matchTextDirection: true,
  );
  static const IconData calendarBlank = IconData(
    0xe10a,
    fontFamily: 'PhosphorRegular',
    matchTextDirection: true,
  );
  static const IconData calendarCheck = IconData(
    0xe712,
    fontFamily: 'PhosphorRegular',
    matchTextDirection: true,
  );
  static const IconData cards = IconData(
    0xee50,
    fontFamily: 'PhosphorRegular',
    matchTextDirection: true,
  );
  static const IconData caretDown = IconData(
    0xe136,
    fontFamily: 'PhosphorRegular',
    matchTextDirection: true,
  );
  static const IconData caretRight = IconData(
    0xe13a,
    fontFamily: 'PhosphorRegular',
    matchTextDirection: true,
  );
  static const IconData chartBar = IconData(
    0xe150,
    fontFamily: 'PhosphorRegular',
    matchTextDirection: true,
  );
  static const IconData check = IconData(
    0xe182,
    fontFamily: 'PhosphorRegular',
    matchTextDirection: true,
  );
  static const IconData checkCircle = IconData(
    0xe184,
    fontFamily: 'PhosphorRegular',
    matchTextDirection: true,
  );
  static const IconData circle = IconData(
    0xe18a,
    fontFamily: 'PhosphorRegular',
    matchTextDirection: true,
  );
  static const IconData clock = IconData(
    0xe19a,
    fontFamily: 'PhosphorRegular',
    matchTextDirection: true,
  );
  static const IconData clockClockwise = IconData(
    0xe19e,
    fontFamily: 'PhosphorRegular',
    matchTextDirection: true,
  );
  static const IconData clockCounterClockwise = IconData(
    0xe1a0,
    fontFamily: 'PhosphorRegular',
    matchTextDirection: true,
  );
  static const IconData downloadSimple = IconData(
    0xe20c,
    fontFamily: 'PhosphorRegular',
    matchTextDirection: true,
  );
  static const IconData firstAidKit = IconData(
    0xe570,
    fontFamily: 'PhosphorRegular',
    matchTextDirection: true,
  );
  static const IconData funnel = IconData(
    0xe268,
    fontFamily: 'PhosphorRegular',
    matchTextDirection: true,
  );
  static const IconData gear = IconData(
    0xe270,
    fontFamily: 'PhosphorRegular',
    matchTextDirection: true,
  );
  static const IconData gitBranch = IconData(
    0xe278,
    fontFamily: 'PhosphorRegular',
    matchTextDirection: true,
  );
  static const IconData hardDrives = IconData(
    0xe2a0,
    fontFamily: 'PhosphorRegular',
    matchTextDirection: true,
  );
  static const IconData lightning = IconData(
    0xe2de,
    fontFamily: 'PhosphorRegular',
    matchTextDirection: true,
  );
  static const IconData linkSimple = IconData(
    0xe2ea,
    fontFamily: 'PhosphorRegular',
    matchTextDirection: true,
  );
  static const IconData magnifyingGlass = IconData(
    0xe30c,
    fontFamily: 'PhosphorRegular',
    matchTextDirection: true,
  );
  static const IconData magnifyingGlassPlus = IconData(
    0xe310,
    fontFamily: 'PhosphorRegular',
    matchTextDirection: true,
  );
  static const IconData notePencil = IconData(
    0xe34c,
    fontFamily: 'PhosphorRegular',
    matchTextDirection: true,
  );
  static const IconData shieldCheck = IconData(
    0xe40c,
    fontFamily: 'PhosphorRegular',
    matchTextDirection: true,
  );
  static const IconData timer = IconData(
    0xe492,
    fontFamily: 'PhosphorRegular',
    matchTextDirection: true,
  );
  static const IconData trash = IconData(
    0xe4a6,
    fontFamily: 'PhosphorRegular',
    matchTextDirection: true,
  );
  static const IconData treeStructure = IconData(
    0xe67c,
    fontFamily: 'PhosphorRegular',
    matchTextDirection: true,
  );
  static const IconData trendUp = IconData(
    0xe4ae,
    fontFamily: 'PhosphorRegular',
    matchTextDirection: true,
  );
  static const IconData warning = IconData(
    0xe4e0,
    fontFamily: 'PhosphorRegular',
    matchTextDirection: true,
  );
  static const IconData x = IconData(
    0xe4f6,
    fontFamily: 'PhosphorRegular',
    matchTextDirection: true,
  );
}

abstract final class PhosphorIconsFill {
  static const IconData bookmarkSimple = IconData(
    0xe0ea,
    fontFamily: 'PhosphorFill',
    matchTextDirection: true,
  );
  static const IconData calendarCheck = IconData(
    0xe712,
    fontFamily: 'PhosphorFill',
    matchTextDirection: true,
  );
  static const IconData chartBar = IconData(
    0xe150,
    fontFamily: 'PhosphorFill',
    matchTextDirection: true,
  );
  static const IconData checkCircle = IconData(
    0xe184,
    fontFamily: 'PhosphorFill',
    matchTextDirection: true,
  );
  static const IconData info = IconData(
    0xe2ce,
    fontFamily: 'PhosphorFill',
    matchTextDirection: true,
  );
  static const IconData lightning = IconData(
    0xe2de,
    fontFamily: 'PhosphorFill',
    matchTextDirection: true,
  );
  static const IconData magnifyingGlass = IconData(
    0xe30c,
    fontFamily: 'PhosphorFill',
    matchTextDirection: true,
  );
  static const IconData play = IconData(
    0xe3d0,
    fontFamily: 'PhosphorFill',
    matchTextDirection: true,
  );
  static const IconData skipForward = IconData(
    0xe5a6,
    fontFamily: 'PhosphorFill',
    matchTextDirection: true,
  );
  static const IconData stack = IconData(
    0xe466,
    fontFamily: 'PhosphorFill',
    matchTextDirection: true,
  );
  static const IconData treeStructure = IconData(
    0xe67c,
    fontFamily: 'PhosphorFill',
    matchTextDirection: true,
  );
  static const IconData warningCircle = IconData(
    0xe4e2,
    fontFamily: 'PhosphorFill',
    matchTextDirection: true,
  );
  static const IconData xCircle = IconData(
    0xe4f8,
    fontFamily: 'PhosphorFill',
    matchTextDirection: true,
  );
}
