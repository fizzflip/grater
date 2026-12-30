import 'package:material_ui/material_ui.dart';

import '../../bridge/bridge.dart' as rust_api;
import '../../core/formatters.dart';
import '../../render/ast_model.dart';
import '../../theme/app_icons.dart';
import '../../theme/grater_theme.dart';
import '../../widgets/grater_widgets.dart';
import '../../widgets/question_widgets.dart';
import '../../widgets/shared_components.dart';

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
  final String backTooltip;
  final int originTab;
  final AstAssetLoader assetLoader;
  final AstAssetCache assetCache;
  final Future<void> Function(String) onTag;
  final VoidCallback? onPrevious;
  final VoidCallback? onNext;
  final Widget? annotationBar;
  final VoidCallback? onOpenTopicRevision;
  final Future<void> Function()? onPracticeSimilar;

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
    this.backTooltip = 'Back to question',
    this.originTab = 0,
    required this.assetLoader,
    required this.assetCache,
    required this.onTag,
    this.onPrevious,
    this.onNext,
    this.annotationBar,
    this.onOpenTopicRevision,
    this.onPracticeSimilar,
  });

  @override
  State<AnswerReviewScreen> createState() => _AnswerReviewScreenState();
}

class _AnswerReviewScreenState extends State<AnswerReviewScreen> {
  bool _showPrompt = false;
  String? _taggedError;
  String? _tagError;
  List<Map<String, dynamic>>? _promptImages;
  List<Map<String, dynamic>>? _promptText;
  List<Map<String, dynamic>>? _solutionBlocks;
  List<String>? _optionLabels;
  bool _solutionExpanded = true;
  bool _busySimilar = false;
  int _tagSeq = 0;

  void _syncDecodedAst() {
    final decoded = decodeQuestionAst(
      promptAst: widget.question.promptAst,
      solutionAst: widget.question.solutionAst,
      optionsJson: widget.question.optionsJson,
      questionId: widget.question.id,
    );
    _promptImages = decoded.promptImages;
    _promptText = decoded.promptText;
    _solutionBlocks = decoded.solutionBlocks;
    _optionLabels = decoded.optionLabels;
    _solutionExpanded = true;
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
      _busySimilar = false;
      _tagSeq++;
      _syncDecodedAst();
    }
  }

  Future<void> _selectTag(String code) async {
    final targetId = widget.question.id;
    final seq = ++_tagSeq;
    try {
      await widget.onTag(code);
      if (!mounted || seq != _tagSeq || widget.question.id != targetId) return;
      setState(() {
        _taggedError = code;
        _tagError = null;
      });
    } catch (e) {
      if (!mounted || seq != _tagSeq || widget.question.id != targetId) return;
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
    final style = verdictStyle(v, cs, dark);
    final hasBottomBar = widget.onPrevious != null || widget.onNext != null;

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
          tooltip: widget.backTooltip,
          icon: PhosphorIcon(PhosphorIconsRegular.arrowLeft, size: 20),
          onPressed: () => Navigator.pop(context),
        ),
        title: TwoLineAppBarTitle(
          title: 'Answer Review',
          subtitle:
              'Question ${widget.index + 1} of ${widget.total} · ${widget.question.qType}',
        ),
        actions: [
          if (v.falseMastery)
            const Padding(
              padding: EdgeInsets.only(right: GraterTokens.pageMargin),
              child: Center(child: FalseMasteryBadge()),
            ),
        ],
      ),
      body: ResponsiveColumn(
        maxWidth: GraterTokens.sprintMaxWidth,
        child: ListView(
          padding: EdgeInsets.fromLTRB(
            GraterTokens.pageMargin,
            GraterTokens.pageMargin,
            GraterTokens.pageMargin,
            GraterTokens.lg +
                (hasBottomBar ? 0 : MediaQuery.paddingOf(context).bottom),
          ),
          children: [
            // 1. Outcome Summary card with 2-col Your pick vs Correct answer
            GraterCard(
              surfaceColor: style.background,
              borderRadius: BorderRadius.circular(GraterTokens.radius),
              border: Border.all(color: style.border),
              padding: const EdgeInsets.all(GraterTokens.lg),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Row(
                    children: [
                      PhosphorIcon(
                        style.icon,
                        size: 24,
                        color: style.foreground,
                      ),
                      const SizedBox(width: GraterTokens.sm),
                      Expanded(
                        child: Text(
                          outcomeTitle,
                          style: tt.headlineLarge?.copyWith(
                            color: style.foreground,
                            fontFeatures: const [FontFeature.tabularFigures()],
                          ),
                        ),
                      ),
                      Text(
                        '${(widget.elapsedMs / 1000).round()}s',
                        style: GraterTokens.captionMono.copyWith(
                          color: style.foreground,
                        ),
                      ),
                    ],
                  ),
                  const SizedBox(height: GraterTokens.md),
                  Divider(
                    height: 1,
                    color: style.border.withValues(alpha: 0.25),
                  ),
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
              QuestionPromptSection(
                promptAst: widget.question.promptAst,
                promptImages: _promptImages,
                promptText: _promptText,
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
            const SizedBox(height: GraterTokens.sm),
            if (_optionLabels != null && _optionLabels!.isNotEmpty) ...[
              GraterCard(
                surfaceColor: cs.surfaceContainerLow,
                borderRadius: BorderRadius.circular(GraterTokens.radiusMd),
                padding: const EdgeInsets.all(GraterTokens.md),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    for (var i = 0; i < _optionLabels!.length; i++) ...[
                      if (i > 0) const SizedBox(height: GraterTokens.xs),
                      Row(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(
                            '${String.fromCharCode(65 + i)}.',
                            style: GraterTokens.mono(
                              size: 13,
                            ).copyWith(color: cs.onSurfaceVariant),
                          ),
                          const SizedBox(width: GraterTokens.sm),
                          Expanded(
                            child: Text(
                              _optionLabels![i],
                              style: tt.bodyMedium,
                            ),
                          ),
                        ],
                      ),
                    ],
                  ],
                ),
              ),
              const SizedBox(height: GraterTokens.sm),
            ],
            Row(
              children: [
                Expanded(child: Text(widget.topicTitle, style: tt.titleSmall)),
                Text(widget.question.sourceLabel, style: tt.bodySmall),
              ],
            ),
            if (widget.question.repeatOf != null) ...[
              const SizedBox(height: GraterTokens.xs),
              Align(
                alignment: Alignment.centerLeft,
                child: RepeatOfBadge(
                  repeatQuestionId: widget.question.repeatOf!,
                  topicId: widget.question.topicId,
                  topicTitle: widget.topicTitle,
                  originTab: widget.originTab,
                ),
              ),
            ],
            const SizedBox(height: GraterTokens.sm),
            SolutionCard(
              solutionAst: widget.question.solutionAst,
              predecodedBlocks: _solutionBlocks,
              expanded: _solutionExpanded,
              onToggle: () =>
                  setState(() => _solutionExpanded = !_solutionExpanded),
              assetLoader: widget.assetLoader,
              assetCache: widget.assetCache,
            ),
            const SizedBox(height: GraterTokens.xl),
            const Divider(height: 1),
            const SizedBox(height: GraterTokens.lg),
            // 3. Root-cause tags + compact FSRS scheduling row
            Text('Tag root cause', style: tt.titleSmall),
            const SizedBox(height: GraterTokens.sm),
            ErrorTagChipRow(
              selectedTag: _taggedError,
              onSelected: _selectTag,
              unselectedBackground: cs.surfaceContainerLow,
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
            if (widget.annotationBar != null) ...[
              const SizedBox(height: GraterTokens.md),
              widget.annotationBar!,
            ],
            if (widget.onOpenTopicRevision != null ||
                widget.onPracticeSimilar != null) ...[
              const SizedBox(height: GraterTokens.md),
              QuestionActionBar(
                topicId: widget.question.topicId,
                topicTitle: widget.topicTitle,
                onOpenTopicRevision: widget.onOpenTopicRevision,
                busySimilar: _busySimilar,
                onPracticeSimilar: widget.onPracticeSimilar == null
                    ? null
                    : () async {
                        if (_busySimilar) return;
                        setState(() => _busySimilar = true);
                        try {
                          await widget.onPracticeSimilar!();
                        } finally {
                          if (mounted) setState(() => _busySimilar = false);
                        }
                      },
              ),
            ],
          ],
        ),
      ),
      bottomNavigationBar: !hasBottomBar
          ? null
          : ReviewNavFooter(
              onPrevious: widget.onPrevious,
              onNext: widget.onNext,
            ),
    );
  }
}

/// Shared Previous / Next footer reused by AnswerReviewScreen and loading/error
/// states in SavedAttemptsReviewRoute.
class ReviewNavFooter extends StatelessWidget {
  final VoidCallback? onPrevious;
  final VoidCallback? onNext;

  const ReviewNavFooter({
    super.key,
    required this.onPrevious,
    required this.onNext,
  });

  @override
  Widget build(BuildContext context) {
    return GraterBottomActionBar(
      maxWidth: GraterTokens.sprintMaxWidth,
      child: Row(
        children: [
          if (onPrevious != null) ...[
            Expanded(
              child: OutlinedButton(
                onPressed: onPrevious,
                style: OutlinedButton.styleFrom(
                  minimumSize: const Size.fromHeight(44),
                  padding: const EdgeInsets.symmetric(
                    horizontal: GraterTokens.md,
                  ),
                ),
                child: const Text('Previous', maxLines: 1),
              ),
            ),
            if (onNext != null) const SizedBox(width: GraterTokens.sm),
          ],
          if (onNext != null)
            Expanded(
              child: FilledButton(
                onPressed: onNext,
                style: FilledButton.styleFrom(
                  minimumSize: const Size.fromHeight(44),
                  padding: const EdgeInsets.symmetric(
                    horizontal: GraterTokens.md,
                  ),
                ),
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    const Flexible(
                      child: Text(
                        'Next question',
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                      ),
                    ),
                    const SizedBox(width: GraterTokens.xs),
                    PhosphorIcon(PhosphorIconsRegular.arrowRight, size: 18),
                  ],
                ),
              ),
            ),
        ],
      ),
    );
  }
}
