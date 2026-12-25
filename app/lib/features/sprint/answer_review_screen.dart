import 'dart:typed_data';

import 'package:material_ui/material_ui.dart';
import 'package:phosphoricons_flutter/phosphoricons_flutter.dart';

import '../../bridge/api.dart' as rust_api;
import '../../render/ast_renderer.dart';
import '../../theme/grater_theme.dart';
import '../../widgets/grater_widgets.dart';

const _reviewErrorTags = [
  ('CONCEPT_GAP', 'Concept'),
  ('FORGOT_FORMULA', 'Formula'),
  ('SILLY_CALC', 'Calc'),
  ('MISREAD', 'Misread'),
  ('MSQ_PARTIAL', 'MSQ-1'),
  ('TIME_PRESSURE', 'Time'),
];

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
    this.onNext,
  });

  @override
  State<AnswerReviewScreen> createState() => _AnswerReviewScreenState();
}

class _AnswerReviewScreenState extends State<AnswerReviewScreen> {
  bool _showPrompt = false;
  String? _taggedError;

  @override
  void initState() {
    super.initState();
    _taggedError = widget.taggedError;
  }

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    final v = widget.verdict;
    final dark = Theme.of(context).brightness == Brightness.dark;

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
                        ? 'Correct (+${v.scoreDelta.toStringAsFixed(2)})'
                        : 'Incorrect (${v.scoreDelta.toStringAsFixed(2)})',
                    style: tt.headlineMedium?.copyWith(
                      color: v.isCorrect
                          ? GraterTokens.success(dark)
                          : cs.error,
                    ),
                  ),
                  const SizedBox(height: GraterTokens.xs),
                  Text(
                    '${formatElapsedMs(widget.elapsedMs)} · Your pick · ${widget.confidence}',
                    style: tt.bodySmall,
                  ),
                  const SizedBox(height: GraterTokens.md),
                  Wrap(
                    spacing: GraterTokens.sm,
                    runSpacing: GraterTokens.sm,
                    children: [
                      StatusBadge(label: 'Your pick · ${widget.confidence}'),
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
                for (final (code, label) in _reviewErrorTags)
                  ChoiceChip(
                    label: Text(label),
                    selected: _taggedError == code,
                    onSelected: (_) async {
                      await widget.onTag(code);
                      if (mounted) setState(() => _taggedError = code);
                    },
                  ),
              ],
            ),
            const SizedBox(height: GraterTokens.lg),
            Text('FSRS scheduling', style: tt.titleMedium),
            const SizedBox(height: GraterTokens.sm),
            GraterCard(
              child: Text(
                v.falseMastery
                    ? 'Next due: ${v.nextIntervalDays.toStringAsFixed(0)}d (Reset)'
                    : 'Next due: ${v.nextIntervalDays.toStringAsFixed(0)}d',
                style: GraterTokens.mono(),
              ),
            ),
            const SizedBox(height: GraterTokens.lg),
            if (widget.onNext != null)
              FilledButton(
                onPressed: widget.onNext,
                child: const Text('Next question'),
              ),
            const SizedBox(height: GraterTokens.section),
          ],
        ),
      ),
    );
  }
}
