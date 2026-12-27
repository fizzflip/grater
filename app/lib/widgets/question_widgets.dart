import 'package:material_ui/material_ui.dart';

import '../bridge/api.dart' as rust_api;
import '../core/app_constants.dart';
import '../render/ast_model.dart';
import '../render/ast_view.dart';
import '../theme/app_icons.dart';
import '../theme/grater_theme.dart';
import 'grater_widgets.dart';

/// Shared semantic styling for graded attempt verdicts across Sprint, Review,
/// Jump Sheet, and Summary.
({Color background, Color foreground, Color border, IconData icon})
verdictStyle(rust_api.AttemptVerdictDto verdict, ColorScheme cs, bool dark) =>
    verdict.isSkipped
    ? (
        background: GraterTokens.warningContainer(dark),
        foreground: GraterTokens.onWarningContainer(dark),
        border: GraterTokens.warning(dark),
        icon: PhosphorIconsFill.skipForward,
      )
    : verdict.isCorrect
    ? (
        background: GraterTokens.successContainer(dark),
        foreground: GraterTokens.onSuccessContainer(dark),
        border: GraterTokens.success(dark),
        icon: PhosphorIconsFill.checkCircle,
      )
    : (
        background: cs.errorContainer,
        foreground: cs.onErrorContainer,
        border: cs.error,
        icon: PhosphorIconsFill.xCircle,
      );

/// Shared 1-tap root-cause chip row used by Sprint verdict and Answer Review.
class ErrorTagChipRow extends StatelessWidget {
  final String? selectedTag;
  final ValueChanged<String> onSelected;
  final Color unselectedBackground;

  const ErrorTagChipRow({
    super.key,
    required this.selectedTag,
    required this.onSelected,
    required this.unselectedBackground,
  });

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    return Wrap(
      spacing: GraterTokens.xs,
      runSpacing: GraterTokens.xs,
      children: [
        for (final (code, label) in kErrorTags)
          ChoiceChip(
            label: Text(label),
            selected: selectedTag == code,
            backgroundColor: unselectedBackground,
            selectedColor: cs.primary,
            labelStyle: tt.labelMedium?.copyWith(
              color: selectedTag == code ? cs.onPrimary : cs.onSurface,
            ),
            side: BorderSide(
              color: selectedTag == code ? cs.primary : cs.outlineVariant,
            ),
            onSelected: (_) => onSelected(code),
          ),
      ],
    );
  }
}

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
