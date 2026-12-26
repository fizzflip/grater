import 'package:material_ui/material_ui.dart';

import '../../bridge/api.dart' as rust_api;
import '../../core/app_constants.dart';
import '../../render/ast_renderer.dart';
import '../../theme/app_icons.dart';
import '../../theme/grater_theme.dart';
import '../../widgets/grater_widgets.dart';

/// "Sprint (Answer Review)" matching the Stitch HTML spec, including the
/// 2-column `Your pick` vs `Correct answer` outcome summary.
class AnswerReviewScreen extends StatefulWidget {
  final rust_api.QuestionDetailDto question;
  final rust_api.AttemptVerdictDto verdict;
  final String confidence;
  final String? userSelectionLabel;
  final String? taggedError;
  final int elapsedMs;
  final int index;
  final int total;
  final String topicTitle;
  final List<Map<String, dynamic>>? predecodedPromptBlocks;
  final List<Map<String, dynamic>>? predecodedSolutionBlocks;
  final AstAssetLoader assetLoader;
  final AstAssetCache assetCache;
  final Future<void> Function(String) onTag;
  final VoidCallback? onPrevious;
  final VoidCallback? onNext;

  const AnswerReviewScreen({
    super.key,
    required this.question,
    required this.verdict,
    required this.confidence,
    this.userSelectionLabel,
    this.taggedError,
    required this.elapsedMs,
    required this.index,
    required this.total,
    required this.topicTitle,
    this.predecodedPromptBlocks,
    this.predecodedSolutionBlocks,
    required this.assetLoader,
    required this.assetCache,
    required this.onTag,
    this.onPrevious,
    this.onNext,
  });

  @override
  State<AnswerReviewScreen> createState() => _AnswerReviewScreenState();
}

class _AnswerReviewScreenState extends State<AnswerReviewScreen> {
  bool _showPrompt = false;
  String? _taggedError;
  String? _tagError;
  List<Map<String, dynamic>>? _promptBlocks;
  List<Map<String, dynamic>>? _solutionBlocks;

  void _syncDecodedAst() {
    _promptBlocks =
        widget.predecodedPromptBlocks ??
        decodeAstBlocks(widget.question.promptAst);
    _solutionBlocks =
        widget.predecodedSolutionBlocks ??
        decodeAstBlocks(widget.question.solutionAst);
  }

  @override
  void initState() {
    super.initState();
    _taggedError = widget.taggedError;
    _syncDecodedAst();
  }

  @override
  void didUpdateWidget(covariant AnswerReviewScreen oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.question.id != widget.question.id) {
      _showPrompt = false;
      _taggedError = widget.taggedError;
      _tagError = null;
      _syncDecodedAst();
    }
  }

  Future<void> _selectTag(String code) async {
    try {
      await widget.onTag(code);
      if (!mounted) return;
      setState(() {
        _taggedError = code;
        _tagError = null;
      });
    } catch (e) {
      if (!mounted) return;
      setState(() => _tagError = 'Failed to tag error: $e');
    }
  }

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    final v = widget.verdict;
    final dark = Theme.of(context).brightness == Brightness.dark;
    final confLabel = formatConfidenceLabel(widget.confidence);

    final (bg, fg, borderCol, icon) = v.isSkipped
        ? (
            GraterTokens.warningContainer(dark),
            GraterTokens.onWarningContainer(dark),
            GraterTokens.warning(dark),
            PhosphorIconsFill.skipForward,
          )
        : v.isCorrect
        ? (
            GraterTokens.successContainer(dark),
            GraterTokens.onSuccessContainer(dark),
            GraterTokens.success(dark),
            PhosphorIconsFill.checkCircle,
          )
        : (
            cs.errorContainer,
            cs.onErrorContainer,
            cs.error,
            PhosphorIconsFill.xCircle,
          );

    final outcomeTitle = v.isSkipped
        ? 'Skipped (0.00)'
        : v.isCorrect
        ? 'Correct (${formatSignedMarks(v.scoreDelta)})'
        : 'Incorrect (${formatSignedMarks(v.scoreDelta)})';

    final pickColor = v.isSkipped
        ? GraterTokens.warning(dark)
        : v.isCorrect
        ? GraterTokens.success(dark)
        : cs.error;

    return Scaffold(
      appBar: AppBar(
        leading: IconButton(
          tooltip: 'Back to question',
          icon: PhosphorIcon(PhosphorIconsRegular.arrowLeft, size: 20),
          onPressed: () => Navigator.pop(context),
        ),
        title: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text('Answer Review', style: tt.titleSmall),
            Text(
              'Question ${widget.index + 1} of ${widget.total} · ${widget.question.qType}',
              style: tt.bodySmall,
            ),
          ],
        ),
        actions: [
          if (v.falseMastery)
            Padding(
              padding: const EdgeInsets.only(right: GraterTokens.pageMargin),
              child: Center(
                child: StatusBadge(
                  label: 'FALSE MASTERY',
                  background: GraterTokens.warningContainer(dark),
                  foreground: GraterTokens.onWarningContainer(dark),
                  border: Border.all(
                    color: GraterTokens.warning(dark).withValues(alpha: 0.4),
                  ),
                ),
              ),
            ),
        ],
      ),
      body: ResponsiveColumn(
        maxWidth: GraterTokens.sprintMaxWidth,
        child: ListView(
          children: [
            // 1. Outcome Summary card with 2-col Your pick vs Correct answer
            GraterCard(
              surfaceColor: bg,
              borderRadius: BorderRadius.circular(GraterTokens.radius),
              border: Border.all(color: borderCol),
              padding: const EdgeInsets.all(GraterTokens.lg),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Row(
                    children: [
                      PhosphorIcon(icon, size: 24, color: fg),
                      const SizedBox(width: GraterTokens.sm),
                      Expanded(
                        child: Text(
                          outcomeTitle,
                          style: tt.headlineLarge?.copyWith(
                            color: fg,
                            fontFeatures: const [FontFeature.tabularFigures()],
                          ),
                        ),
                      ),
                      Text(
                        '${(widget.elapsedMs / 1000).round()}s',
                        style: GraterTokens.captionMono.copyWith(color: fg),
                      ),
                    ],
                  ),
                  const SizedBox(height: GraterTokens.md),
                  Divider(height: 1, color: borderCol.withValues(alpha: 0.25)),
                  const SizedBox(height: GraterTokens.md),
                  Row(
                    children: [
                      Expanded(
                        child: Container(
                          padding: const EdgeInsets.all(GraterTokens.sm),
                          decoration: BoxDecoration(
                            color: cs.surfaceContainerLowest,
                            borderRadius: BorderRadius.circular(
                              GraterTokens.radiusMd,
                            ),
                          ),
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            children: [
                              Text(
                                v.isSkipped
                                    ? 'Your pick'
                                    : 'Your pick · $confLabel',
                                style: tt.labelSmall?.copyWith(
                                  color: cs.onSurfaceVariant,
                                ),
                              ),
                              const SizedBox(height: GraterTokens.xs),
                              Text(
                                widget.userSelectionLabel ??
                                    (v.isSkipped ? 'Skipped' : confLabel),
                                style: tt.titleSmall?.copyWith(
                                  color: pickColor,
                                ),
                              ),
                            ],
                          ),
                        ),
                      ),
                      const SizedBox(width: GraterTokens.sm),
                      Expanded(
                        child: Container(
                          padding: const EdgeInsets.all(GraterTokens.sm),
                          decoration: BoxDecoration(
                            color: cs.surfaceContainerLowest,
                            borderRadius: BorderRadius.circular(
                              GraterTokens.radiusMd,
                            ),
                          ),
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            children: [
                              Text(
                                'Correct answer',
                                style: tt.labelSmall?.copyWith(
                                  color: cs.onSurfaceVariant,
                                ),
                              ),
                              const SizedBox(height: GraterTokens.xs),
                              Text(
                                v.correctAnswerDisplay,
                                style: tt.titleSmall?.copyWith(
                                  color: GraterTokens.success(dark),
                                ),
                              ),
                            ],
                          ),
                        ),
                      ),
                    ],
                  ),
                ],
              ),
            ),
            const SizedBox(height: GraterTokens.xl),
            // 2. Trap breakdown & Solution
            Row(
              mainAxisAlignment: MainAxisAlignment.spaceBetween,
              children: [
                Expanded(child: Text('Trap breakdown', style: tt.titleMedium)),
                TextButton(
                  onPressed: () => setState(() => _showPrompt = !_showPrompt),
                  child: Text(_showPrompt ? 'Hide prompt' : 'View prompt'),
                ),
              ],
            ),
            if (_showPrompt) ...[
              const SizedBox(height: GraterTokens.sm),
              CropPaperFrame(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    AstView(
                      astJson: widget.question.promptAst,
                      predecodedBlocks: _promptBlocks,
                      assetLoader: widget.assetLoader,
                      assetCache: widget.assetCache,
                    ),
                    const SizedBox(height: GraterTokens.xs),
                    Text(
                      widget.question.sourceLabel,
                      style: GraterTokens.captionMono.copyWith(
                        color: cs.onSurfaceVariant,
                      ),
                    ),
                  ],
                ),
              ),
            ],
            const SizedBox(height: GraterTokens.sm),
            GraterCard(
              surfaceColor: cs.surfaceContainerLow,
              borderRadius: BorderRadius.circular(GraterTokens.radius),
              padding: const EdgeInsets.all(GraterTokens.lg),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(widget.topicTitle, style: tt.titleSmall),
                  const SizedBox(height: GraterTokens.xs),
                  Text(widget.question.sourceLabel, style: tt.bodySmall),
                  const SizedBox(height: GraterTokens.md),
                  AstView(
                    astJson: widget.question.solutionAst,
                    predecodedBlocks: _solutionBlocks,
                    assetLoader: widget.assetLoader,
                    assetCache: widget.assetCache,
                  ),
                ],
              ),
            ),
            const SizedBox(height: GraterTokens.xl),
            const Divider(height: 1),
            const SizedBox(height: GraterTokens.lg),
            // 3. Root-cause tags + compact FSRS scheduling row
            Text('Tag root cause', style: tt.titleSmall),
            const SizedBox(height: GraterTokens.sm),
            Wrap(
              spacing: GraterTokens.xs,
              runSpacing: GraterTokens.xs,
              children: [
                for (final (code, label) in kErrorTags)
                  ChoiceChip(
                    label: Text(label),
                    selected: _taggedError == code,
                    backgroundColor: cs.surfaceContainerLow,
                    selectedColor: cs.primary,
                    labelStyle: tt.labelMedium?.copyWith(
                      color: _taggedError == code ? cs.onPrimary : cs.onSurface,
                    ),
                    side: BorderSide(
                      color: _taggedError == code
                          ? cs.primary
                          : cs.outlineVariant,
                    ),
                    onSelected: (_) => _selectTag(code),
                  ),
              ],
            ),
            if (_tagError != null) ...[
              const SizedBox(height: GraterTokens.sm),
              Text(_tagError!, style: tt.bodySmall?.copyWith(color: cs.error)),
            ],
            const SizedBox(height: GraterTokens.md),
            Container(
              width: double.infinity,
              padding: const EdgeInsets.symmetric(
                horizontal: GraterTokens.md,
                vertical: GraterTokens.sm,
              ),
              decoration: BoxDecoration(
                color: cs.surfaceContainerLow,
                borderRadius: BorderRadius.circular(GraterTokens.radiusMd),
                border: Border.all(color: cs.outlineVariant),
              ),
              child: Wrap(
                alignment: WrapAlignment.spaceBetween,
                crossAxisAlignment: WrapCrossAlignment.center,
                spacing: GraterTokens.sm,
                runSpacing: GraterTokens.xs,
                children: [
                  Text(
                    'FSRS scheduling',
                    style: tt.bodySmall?.copyWith(color: cs.onSurfaceVariant),
                  ),
                  Text(
                    v.falseMastery
                        ? 'Next due: ${v.nextIntervalDays.toStringAsFixed(1)}d (Reset)'
                        : 'Next due: ${v.nextIntervalDays.toStringAsFixed(1)}d',
                    style: GraterTokens.captionMono.copyWith(
                      color: cs.onSurface,
                    ),
                  ),
                ],
              ),
            ),
            const SizedBox(height: GraterTokens.lg),
          ],
        ),
      ),
      bottomNavigationBar: (widget.onPrevious == null && widget.onNext == null)
          ? null
          : GraterBottomActionBar(
              maxWidth: GraterTokens.sprintMaxWidth,
              child: Row(
                children: [
                  if (widget.onPrevious != null) ...[
                    Expanded(
                      child: OutlinedButton(
                        onPressed: widget.onPrevious,
                        style: OutlinedButton.styleFrom(
                          minimumSize: const Size.fromHeight(44),
                        ),
                        child: const Text('Previous'),
                      ),
                    ),
                    if (widget.onNext != null)
                      const SizedBox(width: GraterTokens.sm),
                  ],
                  if (widget.onNext != null)
                    Expanded(
                      child: FilledButton(
                        onPressed: widget.onNext,
                        style: FilledButton.styleFrom(
                          minimumSize: const Size.fromHeight(44),
                        ),
                        child: Row(
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            const Text('Next question'),
                            const SizedBox(width: GraterTokens.sm),
                            PhosphorIcon(
                              PhosphorIconsRegular.arrowRight,
                              size: 18,
                            ),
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
