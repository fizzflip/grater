import 'package:material_ui/material_ui.dart';
import 'package:phosphoricons_flutter/phosphoricons_flutter.dart';

import '../render/ast_renderer.dart';
import '../theme/grater_theme.dart';
import 'grater_widgets.dart';

String answerSourceLabel(String raw) => switch (raw) {
  'OFFICIAL' => 'OFFICIAL',
  'DERIVED' => 'DERIVED',
  'DISCREPANCY' => 'DISPUTED',
  'EXCLUDED' => 'EXCLUDED',
  _ => raw,
};

String qTypeLabel(String qType) => switch (qType) {
  'MSQ' => 'Select all that apply',
  'NAT' => 'Numeric Answer',
  _ => '',
};

/// Tonal warning banner displayed for deprecated or non-gradeable questions.
class ReadOnlyNoticeBanner extends StatelessWidget {
  final bool deprecated2027;
  const ReadOnlyNoticeBanner({super.key, required this.deprecated2027});

  @override
  Widget build(BuildContext context) {
    final dark = Theme.of(context).brightness == Brightness.dark;
    final tt = Theme.of(context).textTheme;
    return GraterCard(
      surfaceColor: GraterTokens.warningContainer(dark),
      border: Border.all(
        color: GraterTokens.warning(dark).withValues(alpha: 0.4),
      ),
      padding: const EdgeInsets.all(GraterTokens.md),
      child: Row(
        children: [
          PhosphorIcon(
            PhosphorIconsFill.info,
            size: 20,
            color: GraterTokens.onWarningContainer(dark),
          ),
          const SizedBox(width: GraterTokens.sm),
          Expanded(
            child: Text(
              deprecated2027
                  ? 'Deprecated for GATE 2027 — read-only'
                  : 'No verified official key — read-only',
              style: tt.bodyMedium?.copyWith(
                color: GraterTokens.onWarningContainer(dark),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

/// Renders a question prompt AST, framing `asset_image` crops in white paper
/// with a collapsible OCR transcript beneath when text blocks also exist.
class QuestionPromptSection extends StatelessWidget {
  final String promptAst;
  final List<Map<String, dynamic>>? promptImages;
  final List<Map<String, dynamic>>? promptText;
  final AstAssetLoader assetLoader;
  final AstAssetCache assetCache;

  const QuestionPromptSection({
    super.key,
    required this.promptAst,
    required this.promptImages,
    required this.promptText,
    required this.assetLoader,
    required this.assetCache,
  });

  @override
  Widget build(BuildContext context) {
    if (promptImages == null) {
      return AstView(
        astJson: promptAst,
        predecodedBlocks: promptText,
        assetLoader: assetLoader,
        assetCache: assetCache,
      );
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        CropPaperFrame(
          child: AstView(
            astJson: '',
            predecodedBlocks: promptImages,
            assetLoader: assetLoader,
            assetCache: assetCache,
          ),
        ),
        if (promptText != null)
          ExpansionTile(
            tilePadding: EdgeInsets.zero,
            title: const Text('Show question text'),
            children: [
              AstView(
                astJson: '',
                predecodedBlocks: promptText,
                assetLoader: assetLoader,
                assetCache: assetCache,
              ),
            ],
          ),
      ],
    );
  }
}

/// Collapsible solution card reused by SprintRunnerScreen and QuestionViewerScreen.
class SolutionCard extends StatelessWidget {
  final String solutionAst;
  final List<Map<String, dynamic>>? predecodedBlocks;
  final bool expanded;
  final VoidCallback onToggle;
  final AstAssetLoader assetLoader;
  final AstAssetCache assetCache;

  const SolutionCard({
    super.key,
    required this.solutionAst,
    this.predecodedBlocks,
    required this.expanded,
    required this.onToggle,
    required this.assetLoader,
    required this.assetCache,
  });

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    return GraterCard(
      surfaceColor: cs.surfaceContainerLow,
      borderRadius: BorderRadius.circular(GraterTokens.radius),
      padding: const EdgeInsets.all(GraterTokens.lg),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            children: [
              Expanded(child: Text('Solution', style: tt.titleMedium)),
              TextButton(
                onPressed: onToggle,
                child: Text(expanded ? 'Hide' : 'Show'),
              ),
            ],
          ),
          if (expanded) ...[
            const SizedBox(height: GraterTokens.sm),
            AstView(
              astJson: solutionAst,
              predecodedBlocks: predecodedBlocks,
              assetLoader: assetLoader,
              assetCache: assetCache,
            ),
          ],
        ],
      ),
    );
  }
}
