import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';
import 'package:phosphoricons_flutter/phosphoricons_flutter.dart';

import '../../bridge/api.dart' as rust_api;
import '../../render/ast_renderer.dart';
import '../../state/providers.dart';
import '../../state/sprint_launcher.dart';
import '../../theme/grater_theme.dart';
import '../../widgets/grater_widgets.dart';
import '../../widgets/question_widgets.dart';

/// Standalone, read-only reference viewer pushed on top of SearchScreen.
///
/// Leaves active sprints, stopwatch, FSRS intervals, and Sprint History
/// completely untouched. Answers are lazy-fetched via `getQuestionAnswer`
/// only when the user explicitly taps `Show answer`, preserving Sprint
/// anti-leak guarantees on `QuestionDetailDto`.
class QuestionViewerScreen extends ConsumerStatefulWidget {
  final String questionId;
  final String topicId;
  final String topicTitle;

  const QuestionViewerScreen({
    super.key,
    required this.questionId,
    required this.topicId,
    required this.topicTitle,
  });

  @override
  ConsumerState<QuestionViewerScreen> createState() =>
      _QuestionViewerScreenState();
}

class _QuestionViewerScreenState extends ConsumerState<QuestionViewerScreen> {
  rust_api.QuestionDetailDto? _q;
  List<Map<String, dynamic>>? _promptImages;
  List<Map<String, dynamic>>? _promptText;
  List<Map<String, dynamic>>? _solutionBlocks;
  List<String>? _optionLabels;
  String? _loadError;
  bool _showSolution = false;

  bool _showAnswer = false;
  bool _answerLoading = false;
  bool _answerLoaded = false;
  String? _answerText;
  String? _answerError;
  bool _launchingDrill = false;

  @override
  void initState() {
    super.initState();
    _loadQuestion();
  }

  Future<void> _loadQuestion() async {
    setState(() {
      _q = null;
      _loadError = null;
    });
    try {
      final q = await ref
          .read(bridgeProvider)
          .getQuestionDetail(questionId: widget.questionId);
      if (!mounted) return;
      final split = splitPromptAst(q.promptAst);
      setState(() {
        _q = q;
        _promptImages = split.images;
        _promptText = split.rest;
        _solutionBlocks = decodeAstBlocks(q.solutionAst);
        _optionLabels = decodeOptionLabels(q.optionsJson, questionId: q.id);
      });
    } catch (e) {
      if (!mounted) return;
      setState(() => _loadError = '$e');
    }
  }

  Future<void> _toggleAnswer() async {
    if (_showAnswer) {
      setState(() => _showAnswer = false);
      return;
    }
    if (_answerLoaded) {
      setState(() => _showAnswer = true);
      return;
    }
    if (_answerLoading) return;
    setState(() {
      _answerLoading = true;
      _answerError = null;
    });
    try {
      final ans = await ref
          .read(bridgeProvider)
          .getQuestionAnswer(questionId: widget.questionId);
      if (!mounted) return;
      setState(() {
        _answerText = ans;
        _answerLoaded = true;
        _answerLoading = false;
        _showAnswer = true;
      });
    } catch (e) {
      if (!mounted) return;
      setState(() {
        _answerLoading = false;
        _answerError = 'Failed to load answer: $e';
      });
    }
  }

  Future<void> _practiceTopic() async {
    if (_launchingDrill) return;
    setState(() => _launchingDrill = true);
    try {
      final ids = await ref
          .read(bridgeProvider)
          .getTopicQuestionIds(topicId: widget.topicId, limit: 8);
      if (!mounted) return;
      if (ids.isEmpty) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(
            content: Text('No active questions for ${widget.topicTitle}'),
          ),
        );
        return;
      }
      final launched = await launchSprintQueue(
        context,
        ref,
        questionIds: ids,
        mode: 'TOPIC_DRILL',
        originTab: 2,
      );
      if (launched && mounted && Navigator.of(context).canPop()) {
        Navigator.of(context).pop();
      }
    } catch (e) {
      if (!mounted) return;
      ScaffoldMessenger.of(
        context,
      ).showSnackBar(SnackBar(content: Text('Error: $e')));
    } finally {
      if (mounted) setState(() => _launchingDrill = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    final dark = Theme.of(context).brightness == Brightness.dark;
    final bridge = ref.watch(bridgeProvider);
    final assetCache = ref.watch(astAssetCacheProvider);
    final q = _q;
    final readOnly = q != null && (!q.gradeable || q.deprecated2027);

    return Scaffold(
      appBar: AppBar(
        leading: IconButton(
          tooltip: 'Back to Search',
          icon: PhosphorIcon(PhosphorIconsRegular.arrowLeft, size: 20),
          onPressed: () => Navigator.pop(context),
        ),
        title: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(
              widget.topicTitle,
              style: tt.titleSmall,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
            ),
            Text(
              q?.sourceLabel ?? widget.questionId,
              style: tt.bodySmall,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
            ),
          ],
        ),
        actions: [
          if (q != null)
            Padding(
              padding: const EdgeInsets.only(right: GraterTokens.pageMargin),
              child: Center(
                child: StatusBadge(label: answerSourceLabel(q.answerSource)),
              ),
            ),
        ],
      ),
      body: _loadError != null
          ? Center(
              child: Padding(
                padding: const EdgeInsets.all(GraterTokens.xl),
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Text(
                      'Could not load question: $_loadError',
                      style: tt.bodyMedium?.copyWith(color: cs.error),
                      textAlign: TextAlign.center,
                    ),
                    const SizedBox(height: GraterTokens.md),
                    FilledButton(
                      onPressed: _loadQuestion,
                      child: const Text('Retry'),
                    ),
                  ],
                ),
              ),
            )
          : q == null
          ? const Center(child: CircularProgressIndicator())
          : ResponsiveColumn(
              maxWidth: GraterTokens.sprintMaxWidth,
              child: ListView(
                children: [
                  Text(
                    [
                      q.qType,
                      if (q.marks != null) '${q.marks}m',
                      if (q.negMarks < 0)
                        '${q.negMarks.toStringAsFixed(2)} neg',
                      '${q.year}',
                      if (qTypeLabel(q.qType).isNotEmpty) qTypeLabel(q.qType),
                    ].join(' · '),
                    style: tt.bodySmall?.copyWith(
                      fontFeatures: const [FontFeature.tabularFigures()],
                    ),
                  ),
                  if (readOnly) ...[
                    const SizedBox(height: GraterTokens.md),
                    ReadOnlyNoticeBanner(deprecated2027: q.deprecated2027),
                  ],
                  const SizedBox(height: GraterTokens.lg),
                  QuestionPromptSection(
                    promptAst: q.promptAst,
                    promptImages: _promptImages,
                    promptText: _promptText,
                    assetLoader: (id) => bridge.getAssetBytes(assetId: id),
                    assetCache: assetCache,
                  ),
                  if (_optionLabels != null) ...[
                    const SizedBox(height: GraterTokens.lg),
                    GraterCard(
                      surfaceColor: cs.surfaceContainerLow,
                      borderRadius: BorderRadius.circular(
                        GraterTokens.radiusMd,
                      ),
                      padding: const EdgeInsets.all(GraterTokens.md),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          for (var i = 0; i < _optionLabels!.length; i++) ...[
                            if (i > 0) const SizedBox(height: GraterTokens.sm),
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
                  ],
                  const SizedBox(height: GraterTokens.lg),
                  // Explicit lazy anti-leak answer reveal
                  GraterCard(
                    surfaceColor: cs.surfaceContainerLow,
                    borderRadius: BorderRadius.circular(GraterTokens.radius),
                    padding: const EdgeInsets.symmetric(
                      horizontal: GraterTokens.lg,
                      vertical: GraterTokens.sm,
                    ),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Row(
                          children: [
                            Expanded(
                              child: Text('Answer', style: tt.titleMedium),
                            ),
                            TextButton(
                              onPressed: _answerLoading ? null : _toggleAnswer,
                              child: Text(
                                _answerLoading
                                    ? 'Loading…'
                                    : _showAnswer
                                    ? 'Hide'
                                    : 'Show answer',
                              ),
                            ),
                          ],
                        ),
                        if (_showAnswer) ...[
                          const SizedBox(height: GraterTokens.xs),
                          if (_answerText != null)
                            StatusBadge(
                              label: _answerText!,
                              background: GraterTokens.successContainer(dark),
                              foreground: GraterTokens.onSuccessContainer(dark),
                            )
                          else
                            Text('No verified answer key', style: tt.bodySmall),
                          const SizedBox(height: GraterTokens.xs),
                        ],
                        if (_answerError != null) ...[
                          const SizedBox(height: GraterTokens.xs),
                          Text(
                            _answerError!,
                            style: tt.bodySmall?.copyWith(color: cs.error),
                          ),
                        ],
                      ],
                    ),
                  ),
                  const SizedBox(height: GraterTokens.md),
                  SolutionCard(
                    solutionAst: q.solutionAst,
                    predecodedBlocks: _solutionBlocks,
                    expanded: _showSolution,
                    onToggle: () =>
                        setState(() => _showSolution = !_showSolution),
                    assetLoader: (id) => bridge.getAssetBytes(assetId: id),
                    assetCache: assetCache,
                  ),
                  const SizedBox(height: GraterTokens.lg),
                ],
              ),
            ),
      bottomNavigationBar: q == null
          ? null
          : GraterBottomActionBar(
              maxWidth: GraterTokens.sprintMaxWidth,
              child: SizedBox(
                width: double.infinity,
                child: OutlinedButton.icon(
                  onPressed: _launchingDrill ? null : _practiceTopic,
                  icon: PhosphorIcon(PhosphorIconsRegular.lightning, size: 18),
                  label: Text(
                    'Practice ${widget.topicTitle} drill',
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                  ),
                ),
              ),
            ),
    );
  }
}
