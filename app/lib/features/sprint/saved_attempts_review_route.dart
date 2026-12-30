import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../bridge/bridge.dart' as rust_api;
import '../../state/providers.dart';
import '../../theme/app_icons.dart';
import '../../theme/grater_theme.dart';
import '../../widgets/question_bookmark_note_bar.dart';
import '../../widgets/shared_components.dart';
import '../../widgets/sprint_dialogs.dart';
import '../../widgets/topic_quick_revision_sheet.dart';
import 'answer_review_screen.dart';
import 'sprint_models.dart';

/// Multi-item Prev/Next review flow launched from `SprintSummarySheet`.
class SavedAttemptsReviewRoute extends ConsumerStatefulWidget {
  final List<SavedAttempt> attempts;
  final int initialIndex;
  final List<String> questionIds;
  final String backTooltip;
  final int originTab;
  final Future<void> Function(String itemId, String attemptId, String tag)
  onTag;

  const SavedAttemptsReviewRoute({
    super.key,
    required this.attempts,
    required this.initialIndex,
    required this.questionIds,
    this.backTooltip = 'Back to question',
    this.originTab = 0,
    required this.onTag,
  });

  @override
  ConsumerState<SavedAttemptsReviewRoute> createState() =>
      _SavedAttemptsReviewRouteState();
}

class _SavedAttemptsReviewRouteState
    extends ConsumerState<SavedAttemptsReviewRoute> {
  late int _pos = widget.attempts.isEmpty
      ? 0
      : widget.initialIndex.clamp(0, widget.attempts.length - 1);
  late final List<SavedAttempt> _attempts = List.of(widget.attempts);
  final Map<String, rust_api.QuestionDetailDto> _details = {};
  int _loadSeq = 0;
  String? _error;

  @override
  void initState() {
    super.initState();
    if (_attempts.isNotEmpty) {
      _loadCurrent();
    }
  }

  Future<void> _loadCurrent() async {
    if (_attempts.isEmpty) return;
    final attempt = _attempts[_pos];
    if (_details.containsKey(attempt.itemId)) return;
    final seq = ++_loadSeq;
    setState(() => _error = null);
    try {
      final q = await ref
          .read(bridgeProvider)
          .getQuestionDetail(questionId: attempt.itemId);
      if (!mounted || seq != _loadSeq) return;
      setState(() => _details[attempt.itemId] = q);
    } catch (e) {
      if (!mounted || seq != _loadSeq) return;
      setState(() => _error = 'Failed to load question: $e');
    }
  }

  void _step(int delta) {
    setState(() => _pos += delta);
    _loadCurrent();
  }

  @override
  Widget build(BuildContext context) {
    if (_attempts.isEmpty) {
      return Scaffold(
        appBar: AppBar(
          leading: IconButton(
            tooltip: widget.backTooltip,
            icon: PhosphorIcon(PhosphorIconsRegular.arrowLeft, size: 20),
            onPressed: () => Navigator.pop(context),
          ),
          title: const Text('Answer Review'),
        ),
        body: const EmptyStateView(
          icon: PhosphorIconsRegular.cards,
          title: 'No attempts to review',
          subtitle: 'Answer or skip a question in a sprint to review it here.',
        ),
      );
    }
    final attempt = _attempts[_pos];
    final q = _details[attempt.itemId];
    final queueIdx = widget.questionIds.indexOf(attempt.itemId);
    final displayIdx = queueIdx < 0 ? _pos : queueIdx;
    final total = widget.questionIds.length;
    final onPrev = _pos > 0 ? () => _step(-1) : null;
    final onNext = _pos + 1 < _attempts.length ? () => _step(1) : null;

    if (q == null) {
      final tt = Theme.of(context).textTheme;
      final cs = Theme.of(context).colorScheme;
      return Scaffold(
        appBar: AppBar(
          leading: IconButton(
            tooltip: widget.backTooltip,
            icon: PhosphorIcon(PhosphorIconsRegular.arrowLeft, size: 20),
            onPressed: () => Navigator.pop(context),
          ),
          title: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text('Answer Review', style: tt.titleSmall),
              Text(
                'Question ${displayIdx + 1} of $total · ${attempt.qType}',
                style: tt.bodySmall,
              ),
            ],
          ),
        ),
        body: Center(
          child: _error != null
              ? Padding(
                  padding: const EdgeInsets.all(GraterTokens.xl),
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      Text(
                        _error!,
                        style: tt.bodyMedium?.copyWith(color: cs.error),
                        textAlign: TextAlign.center,
                      ),
                      const SizedBox(height: GraterTokens.md),
                      FilledButton(
                        onPressed: _loadCurrent,
                        child: const Text('Retry'),
                      ),
                    ],
                  ),
                )
              : const CircularProgressIndicator(),
        ),
        bottomNavigationBar: (onPrev == null && onNext == null)
            ? null
            : ReviewNavFooter(onPrevious: onPrev, onNext: onNext),
      );
    }

    final assetLoader = ref.watch(astAssetLoaderProvider);
    final assetCache = ref.watch(astAssetCacheProvider);
    final userLabel = formatUserSelection(
      qType: attempt.qType,
      isSkipped: attempt.verdict.isSkipped,
      mcqSelected: attempt.mcqSelected,
      msqMask: attempt.msqMask,
      natText: attempt.natText,
    );
    return AnswerReviewScreen(
      question: q,
      verdict: attempt.verdict,
      confidence: attempt.confidence,
      userSelectionLabel: userLabel,
      taggedError: attempt.taggedError,
      elapsedMs: attempt.elapsed.inMilliseconds,
      index: displayIdx,
      total: total,
      topicTitle: attempt.topicTitle,
      backTooltip: widget.backTooltip,
      originTab: widget.originTab,
      assetLoader: assetLoader,
      assetCache: assetCache,
      onTag: (tag) async {
        final idx = _pos;
        final itemId = attempt.itemId;
        final attemptId = attempt.verdict.attemptId;
        await widget.onTag(itemId, attemptId, tag);
        if (!mounted ||
            idx >= _attempts.length ||
            _attempts[idx].itemId != itemId) {
          return;
        }
        setState(() {
          _attempts[idx] = _attempts[idx].copyWith(taggedError: tag);
        });
      },
      onPrevious: onPrev,
      onNext: onNext,
      annotationBar: QuestionBookmarkNoteBar(itemId: q.id),
      onOpenTopicRevision: () => showTopicQuickRevisionSheet(
        context,
        topicId: q.topicId,
        topicTitle: attempt.topicTitle,
      ),
      onPracticeSimilar: () async {
        final launched = await launchSimilarDrillWithFeedback(
          context,
          ref,
          questionId: q.id,
          originTab: widget.originTab,
        );
        if (launched && context.mounted) {
          Navigator.of(context).popUntil((r) => r.isFirst);
        }
      },
    );
  }
}
