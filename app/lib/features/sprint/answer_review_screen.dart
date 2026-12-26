import 'dart:typed_data';

import 'package:material_ui/material_ui.dart';
import 'package:phosphoricons_flutter/phosphoricons_flutter.dart';

import '../../bridge/api.dart' as rust_api;
import '../../core/app_constants.dart';
import '../../render/ast_renderer.dart';
import '../../theme/grater_theme.dart';
import '../../widgets/grater_widgets.dart';

/// "Sprint (3/12 · Answer Review)" from the Stitch design.
class AnswerReviewScreen extends StatefulWidget {
  final rust_api.QuestionDetailDto question;
  final rust_api.AttemptVerdictDto verdict;
  final String confidence;
  final String? taggedError;
  final int elapsedMs;
  final int index;
  final int total;
  final String topicTitle;
  final Future<(String, Uint8List)> Function(String) assetLoader;
  final AstAssetCache assetCache;
  final Future<void> Function(String) onTag;
  final VoidCallback? onPrevious;
  final VoidCallback? onNext;

  const AnswerReviewScreen({
    super.key,
    required this.question,
    required this.verdict,
    required this.confidence,
    this.taggedError,
    required this.elapsedMs,
    required this.index,
    required this.total,
    required this.topicTitle,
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

  @override
  void initState() {
    super.initState();
    _taggedError = widget.taggedError;
  }

  @override
  void didUpdateWidget(covariant AnswerReviewScreen oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.question.id != widget.question.id) {
      _showPrompt = false;
      _taggedError = widget.taggedError;
      _tagError = null;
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

    return Scaffold(
      appBar: AppBar(
        leading: IconButton(
          tooltip: 'Back to question',
          icon: PhosphorIcon(PhosphorIconsFill.arrowLeft, size: 20),
          onPressed: () => Navigator.pop(context),
        ),
        title: const Text('Answer Review'),
      ),
      body: ResponsiveColumn(
        maxWidth: 760,
        child: ListView(
          children: [
            const SizedBox(height: GraterTokens.lg),
            Text(
              'Question ${widget.index + 1} of ${widget.total} · ${widget.question.qType}',
              style: tt.bodySmall,
            ),
            const SizedBox(height: GraterTokens.sm),
            Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(widget.topicTitle, style: tt.headlineMedium),
                if (v.falseMastery) ...[
                  const SizedBox(height: GraterTokens.sm),
                  StatusBadge(
                    label: 'FALSE MASTERY',
                    background: cs.errorContainer,
                    foreground: cs.onErrorContainer,
                  ),
                ],
              ],
            ),
            const SizedBox(height: GraterTokens.md),
            GraterCard(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    v.isSkipped
                        ? 'Skipped (0.0 marks)'
                        : v.isCorrect
                        ? 'Correct (${formatSignedMarks(v.scoreDelta)})'
                        : 'Incorrect (${formatSignedMarks(v.scoreDelta)})',
                    style: tt.headlineMedium?.copyWith(
                      color: v.isCorrect
                          ? GraterTokens.success(dark)
                          : cs.error,
                    ),
                  ),
                  const SizedBox(height: GraterTokens.xs),
                  Text(formatElapsedMs(widget.elapsedMs), style: tt.bodySmall),
                  const SizedBox(height: GraterTokens.md),
                  Wrap(
                    spacing: GraterTokens.sm,
                    runSpacing: GraterTokens.sm,
                    children: [
                      StatusBadge(label: 'Confidence · $confLabel'),
                      StatusBadge(
                        label: v.isCorrect ? 'Correct' : 'Needs review',
                        background: v.isCorrect
                            ? GraterTokens.successContainer(dark)
                            : cs.errorContainer,
                        foreground: v.isCorrect
                            ? GraterTokens.success(dark)
                            : cs.onErrorContainer,
                      ),
                    ],
                  ),
                ],
              ),
            ),
            const SizedBox(height: GraterTokens.lg),
            Text('Trap breakdown', style: tt.titleMedium),
            const SizedBox(height: GraterTokens.sm),
            GraterCard(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  TextButton.icon(
                    onPressed: () => setState(() => _showPrompt = !_showPrompt),
                    icon: PhosphorIcon(PhosphorIconsFill.eye, size: 18),
                    label: Text(_showPrompt ? 'Hide prompt' : 'View prompt'),
                  ),
                  if (_showPrompt) ...[
                    const SizedBox(height: GraterTokens.sm),
                    CropPaperFrame(
                      child: AstView(
                        astJson: widget.question.promptAst,
                        assetLoader: widget.assetLoader,
                        assetCache: widget.assetCache,
                      ),
                    ),
                  ],
                  const SizedBox(height: GraterTokens.sm),
                  Text(widget.question.sourceLabel, style: tt.bodySmall),
                  const SizedBox(height: GraterTokens.md),
                  AstView(
                    astJson: widget.question.solutionAst,
                    assetLoader: widget.assetLoader,
                    assetCache: widget.assetCache,
                  ),
                ],
              ),
            ),
            const SizedBox(height: GraterTokens.lg),
            Text('Tag root cause', style: tt.titleMedium),
            const SizedBox(height: GraterTokens.sm),
            Wrap(
              spacing: GraterTokens.sm,
              runSpacing: GraterTokens.sm,
              children: [
                for (final (code, label) in kErrorTags)
                  ChoiceChip(
                    label: Text(label),
                    selected: _taggedError == code,
                    onSelected: (_) => _selectTag(code),
                  ),
              ],
            ),
            if (_tagError != null) ...[
              const SizedBox(height: GraterTokens.sm),
              Text(_tagError!, style: tt.bodySmall?.copyWith(color: cs.error)),
            ],
            const SizedBox(height: GraterTokens.lg),
            Text('FSRS scheduling', style: tt.titleMedium),
            const SizedBox(height: GraterTokens.sm),
            GraterCard(
              child: Text(
                v.falseMastery
                    ? 'Next due: ${v.nextIntervalDays.toStringAsFixed(1)}d (Reset)'
                    : 'Next due: ${v.nextIntervalDays.toStringAsFixed(1)}d',
                style: GraterTokens.mono(),
              ),
            ),
            const SizedBox(height: GraterTokens.lg),
            if (widget.onPrevious != null || widget.onNext != null)
              Row(
                children: [
                  if (widget.onPrevious != null)
                    OutlinedButton.icon(
                      onPressed: widget.onPrevious,
                      icon: PhosphorIcon(PhosphorIconsFill.caretLeft, size: 16),
                      label: const Text('Previous'),
                    ),
                  const Spacer(),
                  if (widget.onNext != null)
                    FilledButton(
                      onPressed: widget.onNext,
                      child: const Text('Next question'),
                    ),
                ],
              ),
            const SizedBox(height: GraterTokens.section),
          ],
        ),
      ),
    );
  }
}
