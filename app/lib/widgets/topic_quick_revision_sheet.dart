import 'dart:convert';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../bridge/bridge.dart' as rust_api;
import '../features/search/question_viewer_screen.dart';
import '../features/syllabus/topic_pyq_sheet_screen.dart';
import '../render/ast_model.dart';
import '../render/ast_view.dart';
import '../state/providers.dart';
import '../theme/app_icons.dart';
import '../theme/grater_theme.dart';
import 'grater_widgets.dart';
import 'shared_components.dart';
import 'sprint_dialogs.dart';

/// Opens a focused concept card bottom sheet rendering `AstView` callout/table
/// blocks with typeset LaTeX formulas (`flutter_math_fork`) and Prev/Next nav.
Future<void> showConceptCardSheet(
  BuildContext context, {
  required rust_api.ConceptCardDto card,
  required AstAssetLoader assetLoader,
  required AstAssetCache assetCache,
  String? topicTitle,
  List<rust_api.ConceptCardDto>? siblingCards,
}) {
  final cards = (siblingCards != null && siblingCards.isNotEmpty)
      ? siblingCards
      : [card];
  final initialIndex = cards
      .indexWhere((c) => c.id == card.id)
      .clamp(0, cards.length - 1);
  return showGraterBottomSheet<void>(
    context,
    initialChildSize: 0.74,
    maxChildSize: 0.94,
    builder: (_, controller) => _ConceptCardSheetBody(
      cards: cards,
      initialIndex: initialIndex,
      assetLoader: assetLoader,
      assetCache: assetCache,
      topicTitle: topicTitle,
      scrollController: controller,
    ),
  );
}

class _ConceptCardSheetBody extends StatefulWidget {
  final List<rust_api.ConceptCardDto> cards;
  final int initialIndex;
  final AstAssetLoader assetLoader;
  final AstAssetCache assetCache;
  final String? topicTitle;
  final ScrollController scrollController;

  const _ConceptCardSheetBody({
    required this.cards,
    required this.initialIndex,
    required this.assetLoader,
    required this.assetCache,
    required this.topicTitle,
    required this.scrollController,
  });

  @override
  State<_ConceptCardSheetBody> createState() => _ConceptCardSheetBodyState();
}

class _ConceptCardSheetBodyState extends State<_ConceptCardSheetBody> {
  late int _idx = widget.initialIndex;

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    final card = widget.cards[_idx];
    final hasNav = widget.cards.length > 1;
    // Strip redundant leading formula callout heading duplication only at header level:
    // show single category chip once and card counter when browsing multiple cards.
    return Column(
      children: [
        Expanded(
          child: ListView(
            controller: widget.scrollController,
            padding: EdgeInsets.fromLTRB(
              GraterTokens.pageMargin,
              0,
              GraterTokens.pageMargin,
              hasNav
                  ? GraterTokens.lg
                  : GraterTokens.xl + MediaQuery.paddingOf(context).bottom,
            ),
            children: [
              Row(
                children: [
                  Expanded(
                    child: Wrap(
                      spacing: GraterTokens.sm,
                      runSpacing: GraterTokens.xs,
                      crossAxisAlignment: WrapCrossAlignment.center,
                      children: [
                        StatusBadge(
                          label: formatCardCategory(card.cardCategory),
                        ),
                        if (widget.topicTitle != null)
                          Text(
                            widget.topicTitle!,
                            style: tt.labelSmall?.copyWith(
                              color: cs.onSurfaceVariant,
                            ),
                          ),
                      ],
                    ),
                  ),
                  if (hasNav)
                    Text(
                      '${_idx + 1} / ${widget.cards.length}',
                      style: GraterTokens.captionMono.copyWith(
                        color: cs.onSurfaceVariant,
                      ),
                    ),
                ],
              ),
              const SizedBox(height: GraterTokens.sm),
              Text(card.title, style: tt.headlineSmall),
              const SizedBox(height: GraterTokens.md),
              AstView(
                astJson: card.astJson,
                assetLoader: widget.assetLoader,
                assetCache: widget.assetCache,
              ),
            ],
          ),
        ),
        if (hasNav)
          GraterBottomActionBar(
            maxWidth: GraterTokens.readingMaxWidth,
            child: Row(
              children: [
                Expanded(
                  child: OutlinedButton(
                    onPressed: _idx > 0 ? () => setState(() => _idx--) : null,
                    child: const Text('Previous'),
                  ),
                ),
                const SizedBox(width: GraterTokens.sm),
                Expanded(
                  child: FilledButton(
                    onPressed: _idx + 1 < widget.cards.length
                        ? () => setState(() => _idx++)
                        : null,
                    child: const Text('Next card'),
                  ),
                ),
              ],
            ),
          ),
      ],
    );
  }
}

/// Extracts a concise 1-line cue from a card AST so the Quick Revision list
/// stays scannable without rendering full inline `AstView` trees.
String _extractCardCue(String astJson) {
  try {
    final decoded = jsonDecode(astJson);
    if (decoded is List) {
      for (final block in decoded) {
        if (block is Map && block['t'] == 'paragraph') {
          final inlines = block['inlines'];
          if (inlines is List) {
            final text = inlines
                .whereType<Map>()
                .map((n) => n['v']?.toString() ?? '')
                .join()
                .trim();
            if (text.isNotEmpty) return text;
          }
        }
      }
    }
  } catch (_) {
    // Non-JSON synthetic test card falls back to empty cue.
  }
  return 'Tap to open formula, trap, and exam checklist.';
}

/// Opens the 2-minute Quick Revision drawer for any topic using live FSRS-7
/// progress, prerequisite navigation stack, topic-scoped misses/saved notes,
/// and compact `concept_cards` rows. Never opened pre-submit in Sprint.
Future<void> showTopicQuickRevisionSheet(
  BuildContext context, {
  required String topicId,
  String? topicTitle,
  int originTab = 3,
}) {
  return showGraterBottomSheet<void>(
    context,
    initialChildSize: 0.80,
    maxChildSize: 0.94,
    builder: (_, controller) => _TopicQuickRevisionSheet(
      initialTopicId: topicId,
      initialTopicTitle: topicTitle,
      originTab: originTab,
      scrollController: controller,
    ),
  );
}

class _TopicQuickRevisionSheet extends ConsumerStatefulWidget {
  final String initialTopicId;
  final String? initialTopicTitle;
  final int originTab;
  final ScrollController scrollController;

  const _TopicQuickRevisionSheet({
    required this.initialTopicId,
    this.initialTopicTitle,
    required this.originTab,
    required this.scrollController,
  });

  @override
  ConsumerState<_TopicQuickRevisionSheet> createState() =>
      _TopicQuickRevisionSheetState();
}

class _TopicQuickRevisionSheetState
    extends ConsumerState<_TopicQuickRevisionSheet> {
  late final List<String> _topicStack = [widget.initialTopicId];
  int _loadSeq = 0;
  bool _loading = true;
  bool _drilling = false;
  String? _error;
  List<rust_api.ConceptCardDto> _cards = const [];
  List<rust_api.MistakeRowDto> _misses = const [];
  List<rust_api.SavedQuestionRowDto> _saved = const [];

  String get _topicId => _topicStack.last;

  @override
  void initState() {
    super.initState();
    _loadTopic(_topicId);
  }

  void _pushTopic(String tid) {
    if (tid == _topicId) return;
    _topicStack.add(tid);
    _loadTopic(tid);
  }

  void _popTopic() {
    if (_topicStack.length <= 1) return;
    _topicStack.removeLast();
    _loadTopic(_topicId);
  }

  Future<void> _loadTopic(String tid) async {
    final seq = ++_loadSeq;
    setState(() {
      _loading = true;
      _error = null;
    });
    try {
      final bridge = ref.read(bridgeProvider);
      final results = await Future.wait([
        bridge.getTopicCards(topicId: tid),
        bridge.getMistakes(
          windowDays: 3650,
          errorTag: null,
          dueOnly: false,
          topicId: tid,
          limit: 5,
        ),
        bridge.getSavedQuestions(topicId: tid, limit: 5),
      ]);
      if (!mounted || seq != _loadSeq || _topicId != tid) return;
      setState(() {
        _cards = results[0] as List<rust_api.ConceptCardDto>;
        _misses = results[1] as List<rust_api.MistakeRowDto>;
        _saved = results[2] as List<rust_api.SavedQuestionRowDto>;
        _loading = false;
      });
    } catch (e) {
      if (!mounted || seq != _loadSeq || _topicId != tid) return;
      setState(() {
        _error = '$e';
        _loading = false;
      });
    }
  }

  Future<void> _drillTopic(String displayTitle) async {
    if (_drilling) return;
    setState(() => _drilling = true);
    try {
      final launched = await launchTopicDrillWithFeedback(
        context,
        ref,
        topicId: _topicId,
        topicTitle: displayTitle,
        originTab: widget.originTab,
      );
      if (launched && mounted) {
        Navigator.of(context).popUntil((r) => r.isFirst);
      }
    } finally {
      if (mounted) setState(() => _drilling = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    final dark = Theme.of(context).brightness == Brightness.dark;
    final syllabusAsync = ref.watch(syllabusProgressProvider);
    final titles = ref.watch(topicTitlesProvider).value ?? const {};
    final assetLoader = ref.watch(astAssetLoaderProvider);
    final assetCache = ref.watch(astAssetCacheProvider);

    rust_api.TopicProgressDto? topic;
    final allTopics =
        syllabusAsync.value ?? const <rust_api.TopicProgressDto>[];
    for (final t in allTopics) {
      if (t.id == _topicId) {
        topic = t;
        break;
      }
    }
    final displayTitle =
        topic?.title ??
        titles[_topicId] ??
        (_topicId == widget.initialTopicId ? widget.initialTopicTitle : null) ??
        _topicId;

    return Column(
      children: [
        Expanded(
          child: ListView(
            controller: widget.scrollController,
            padding: const EdgeInsets.fromLTRB(
              GraterTokens.pageMargin,
              0,
              GraterTokens.pageMargin,
              GraterTokens.lg,
            ),
            children: [
              Row(
                children: [
                  if (_topicStack.length > 1) ...[
                    IconButton(
                      tooltip: 'Back to previous topic',
                      icon: PhosphorIcon(
                        PhosphorIconsRegular.arrowLeft,
                        size: 18,
                      ),
                      onPressed: _popTopic,
                    ),
                  ],
                  Expanded(
                    child: Text(
                      _topicStack.length > 1
                          ? _topicStack
                                .map((id) => titles[id] ?? id)
                                .join(' › ')
                          : 'Quick revision',
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: tt.labelMedium?.copyWith(color: cs.primary),
                    ),
                  ),
                ],
              ),
              const SizedBox(height: GraterTokens.xs),
              Text(displayTitle, style: tt.headlineMedium),
              if (topic != null) ...[
                const SizedBox(height: GraterTokens.sm),
                Wrap(
                  spacing: GraterTokens.sm,
                  runSpacing: GraterTokens.xs,
                  children: [
                    StatusBadge(
                      label: '${topic.csWeight.toStringAsFixed(1)}m weight',
                    ),
                    StatusBadge(
                      label: '${topic.recallPct.toStringAsFixed(0)}% recall',
                      background: topic.mastered
                          ? GraterTokens.successContainer(dark)
                          : cs.surfaceContainerHigh,
                      foreground: topic.mastered
                          ? GraterTokens.onSuccessContainer(dark)
                          : cs.onSurface,
                    ),
                    StatusBadge(
                      label: '${topic.seenN}/${topic.gradeableN} seen',
                      background: cs.surfaceContainerHigh,
                      foreground: cs.onSurface,
                    ),
                    if (topic.dueN > 0)
                      StatusBadge(
                        label: '${topic.dueN} due',
                        background: GraterTokens.warningContainer(dark),
                        foreground: GraterTokens.onWarningContainer(dark),
                      ),
                  ],
                ),
                if (topic.prereqIds.isNotEmpty) ...[
                  const SizedBox(height: GraterTokens.md),
                  Text('Prerequisites', style: tt.titleSmall),
                  const SizedBox(height: GraterTokens.xs),
                  Wrap(
                    spacing: GraterTokens.xs,
                    runSpacing: GraterTokens.xs,
                    children: [
                      for (final pid in topic.prereqIds)
                        ActionChip(
                          avatar: topic.weakPrereqIds.contains(pid)
                              ? PhosphorIcon(
                                  PhosphorIconsRegular.warning,
                                  size: 16,
                                  color: GraterTokens.warning(dark),
                                )
                              : PhosphorIcon(
                                  PhosphorIconsRegular.treeStructure,
                                  size: 16,
                                ),
                          label: Text(titles[pid] ?? pid),
                          onPressed: () => _pushTopic(pid),
                        ),
                    ],
                  ),
                ],
                if (topic.unlockIds.isNotEmpty) ...[
                  const SizedBox(height: GraterTokens.md),
                  Text('Unlocks', style: tt.titleSmall),
                  const SizedBox(height: GraterTokens.xs),
                  Wrap(
                    spacing: GraterTokens.xs,
                    runSpacing: GraterTokens.xs,
                    children: [
                      for (final uid in topic.unlockIds)
                        ActionChip(
                          avatar: PhosphorIcon(
                            PhosphorIconsRegular.arrowRight,
                            size: 14,
                          ),
                          label: Text(titles[uid] ?? uid),
                          onPressed: () => _pushTopic(uid),
                        ),
                    ],
                  ),
                ],
              ],
              const SizedBox(height: GraterTokens.lg),
              if (_loading)
                const Padding(
                  padding: EdgeInsets.symmetric(vertical: GraterTokens.xl),
                  child: Center(child: CircularProgressIndicator()),
                )
              else if (_error != null)
                AsyncErrorRetryView(
                  message: 'Could not load topic summary: $_error',
                  onRetry: () => _loadTopic(_topicId),
                )
              else ...[
                if (_cards.isNotEmpty) ...[
                  Text('Pattern & Formula Cards', style: tt.titleMedium),
                  const SizedBox(height: GraterTokens.sm),
                  for (final card in _cards) ...[
                    GraterCard(
                      onTap: () => showConceptCardSheet(
                        context,
                        card: card,
                        siblingCards: _cards,
                        assetLoader: assetLoader,
                        assetCache: assetCache,
                        topicTitle: displayTitle,
                      ),
                      surfaceColor: cs.surfaceContainerLow,
                      padding: const EdgeInsets.all(GraterTokens.md),
                      child: Row(
                        children: [
                          Expanded(
                            child: Column(
                              crossAxisAlignment: CrossAxisAlignment.start,
                              children: [
                                StatusBadge(
                                  label: formatCardCategory(card.cardCategory),
                                ),
                                const SizedBox(height: GraterTokens.xs),
                                Text(card.title, style: tt.titleSmall),
                                const SizedBox(height: 2),
                                Text(
                                  _extractCardCue(card.astJson),
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                  style: tt.bodySmall?.copyWith(
                                    color: cs.onSurfaceVariant,
                                  ),
                                ),
                              ],
                            ),
                          ),
                          const SizedBox(width: GraterTokens.xs),
                          PhosphorIcon(
                            PhosphorIconsRegular.caretRight,
                            size: 16,
                            color: cs.onSurfaceVariant,
                          ),
                        ],
                      ),
                    ),
                    const SizedBox(height: GraterTokens.sm),
                  ],
                  const SizedBox(height: GraterTokens.md),
                ],
                if (_saved.isNotEmpty) ...[
                  Text('Your Saved Notes & Bookmarks', style: tt.titleMedium),
                  const SizedBox(height: GraterTokens.sm),
                  for (final s in _saved) ...[
                    GraterCard(
                      onTap: () => Navigator.of(context).push<void>(
                        MaterialPageRoute<void>(
                          builder: (_) => QuestionViewerScreen(
                            questionId: s.itemId,
                            topicId: _topicId,
                            topicTitle: displayTitle,
                            originTab: widget.originTab,
                            backTooltip: 'Back',
                          ),
                        ),
                      ),
                      surfaceColor: cs.surfaceContainerLow,
                      padding: const EdgeInsets.all(GraterTokens.md),
                      child: Row(
                        children: [
                          Expanded(
                            child: Column(
                              crossAxisAlignment: CrossAxisAlignment.start,
                              children: [
                                Text(
                                  s.sourceLabel,
                                  style: GraterTokens.captionMono,
                                ),
                                if (s.noteText.isNotEmpty) ...[
                                  const SizedBox(height: GraterTokens.xs),
                                  Text(
                                    s.noteText,
                                    maxLines: 2,
                                    overflow: TextOverflow.ellipsis,
                                    style: tt.bodyMedium,
                                  ),
                                ],
                              ],
                            ),
                          ),
                          PhosphorIcon(
                            PhosphorIconsRegular.caretRight,
                            size: 16,
                            color: cs.onSurfaceVariant,
                          ),
                        ],
                      ),
                    ),
                    const SizedBox(height: GraterTokens.sm),
                  ],
                  const SizedBox(height: GraterTokens.md),
                ],
                if (_misses.isNotEmpty) ...[
                  Text('Recent Missed Questions', style: tt.titleMedium),
                  const SizedBox(height: GraterTokens.sm),
                  for (final m in _misses) ...[
                    GraterCard(
                      onTap: () => Navigator.of(context).push<void>(
                        MaterialPageRoute<void>(
                          builder: (_) => QuestionViewerScreen(
                            questionId: m.itemId,
                            topicId: _topicId,
                            topicTitle: displayTitle,
                            originTab: widget.originTab,
                            backTooltip: 'Back',
                          ),
                        ),
                      ),
                      surfaceColor: cs.surfaceContainerLow,
                      padding: const EdgeInsets.symmetric(
                        horizontal: GraterTokens.md,
                        vertical: GraterTokens.sm,
                      ),
                      child: Row(
                        children: [
                          Expanded(
                            child: Text(
                              '${m.sourceLabel} · ${m.errorTag ?? 'Untagged'}'
                              '${m.falseMastery ? ' · False mastery' : ''}',
                              style: tt.bodySmall?.copyWith(
                                color: cs.onSurface,
                              ),
                            ),
                          ),
                          PhosphorIcon(
                            PhosphorIconsRegular.caretRight,
                            size: 16,
                            color: cs.onSurfaceVariant,
                          ),
                        ],
                      ),
                    ),
                    const SizedBox(height: GraterTokens.xs),
                  ],
                ],
                if (_cards.isEmpty && _saved.isEmpty && _misses.isEmpty)
                  EmptyStateView(
                    icon: PhosphorIconsRegular.bookOpen,
                    title: 'No revision notes yet',
                    subtitle:
                        'Bookmark tricky PYQs or log a mistake to build your topic cheat sheet.',
                  ),
              ],
            ],
          ),
        ),
        GraterBottomActionBar(
          maxWidth: GraterTokens.readingMaxWidth,
          child: Row(
            children: [
              Expanded(
                child: OutlinedButton(
                  onPressed: () {
                    final nav = Navigator.of(context);
                    final tid = _topicId;
                    nav.pop();
                    nav.push<void>(
                      MaterialPageRoute<void>(
                        builder: (_) => TopicPyqSheetScreen(
                          topicId: tid,
                          topicTitle: displayTitle,
                        ),
                      ),
                    );
                  },
                  child: const Text('Open PYQ sheet'),
                ),
              ),
              const SizedBox(width: GraterTokens.sm),
              Expanded(
                child: FilledButton(
                  onPressed: _drilling ? null : () => _drillTopic(displayTitle),
                  child: const Text('Drill topic'),
                ),
              ),
            ],
          ),
        ),
      ],
    );
  }
}
