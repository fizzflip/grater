import 'package:flutter/material.dart';

/// Renders pre-compiled AST JSON blocks emitted by gate_pack.
///
/// TODO(T7): heading, paragraph, display_math (flutter_math_fork), code_block,
/// bullet_list, callout, asset_image (getAssetBytes + flutter_svg/Image.memory),
/// table, inline spans (text, strong, emphasis, inline_code, inline_math, line_break).
class AstView extends StatelessWidget {
  final String astJson;
  final TextStyle? baseStyle;

  const AstView({super.key, required this.astJson, this.baseStyle});

  @override
  Widget build(BuildContext context) {
    return const SizedBox.shrink();
  }
}
