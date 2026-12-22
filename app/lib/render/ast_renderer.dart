import 'package:flutter/material.dart';

/// Renders pre-compiled AST JSON blocks emitted by gate_pack.
///
/// TODO(T7): heading, paragraph, display_math (plain/fallback), code_block,
/// bullet_list, callout, asset_image (getAssetBytes + Image.memory for WebP),
/// table, inline spans (text, strong, emphasis, inline_code, inline_math,
/// line_break). Note: upstream gate-pyq has zero LaTeX.
class AstView extends StatelessWidget {
  final String astJson;
  final TextStyle? baseStyle;

  const AstView({super.key, required this.astJson, this.baseStyle});

  @override
  Widget build(BuildContext context) {
    return const SizedBox.shrink();
  }
}
