import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../bridge/bridge.dart' as rust_api;
import '../../state/providers.dart';
import '../../theme/app_icons.dart';
import '../../theme/grater_theme.dart';
import '../../widgets/grater_widgets.dart';
import '../../widgets/shared_components.dart';
import '../../widgets/sprint_dialogs.dart';
import '../search/question_viewer_screen.dart';

/// Filterable per-topic PYQ sheet (`All` / `2020–2026` / `2011–2026`,
/// `Gradeable only`, and status filters `Due` / `Missed` / `Unseen` / `Saved`).
/// Opens rows read-only in `QuestionViewerScreen` and refreshes on pop.
class TopicPyqSheetScreen extends ConsumerStatefulWidget {
  final rust_api.TopicProgressDto? topic;
  final String? topicId;
  final String? topicTitle;

  const TopicPyqSheetScreen({
    super.key,
    this.topic,
    this.topicId,
    this.topicTitle,
  }) : assert(topic != null || topicId != null);

  @override
  ConsumerState<TopicPyqSheetScreen> createState() =>
      _TopicPyqSheetScreenState();
}

class _TopicPyqSheetScreenState extends ConsumerState<TopicPyqSheetScreen> {
  String _yearFilter = 'all';
  String _statusFilter = 'all'; // all | due | missed | unseen | saved
  bool _gradeableOnly = false;
  bool _loading = true;
  bool _drilling = false;
  int _loadSeq = 0;
  String? _error;
  List<rust_api.TopicQuestionRowDto> _rows = const [];

  String get _effectiveTopicId => widget.topic?.id ?? widget.topicId!;

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    final seq = ++_loadSeq;
    setState(() {
      _loading = true;
      _error = null;
    });
    final (yearMin, yearMax) = switch (_yearFilter) {
      'recent' => (2020, 2026),
      'modern' => (2011, 2026),
      _ => (null, null),
    };
    try {
      final rows = await ref
          .read(bridgeProvider)
          .getTopicQuestions(
            topicId: _effectiveTopicId,
            yearMin: yearMin,
            yearMax: yearMax,
            gradeableOnly: _gradeableOnly,
            limit: 300,
          );
      if (!mounted || seq != _loadSeq) return;
      setState(() {
        _rows = rows;
        _loading = false;
      });
    } catch (e) {
      if (!mounted || seq != _loadSeq) return;
      setState(() {
        _error = '$e';
        _loading = false;
      });
    }
  }

  List<rust_api.TopicQuestionRowDto> _applyStatusFilter() =>
      switch (_statusFilter) {
        'due' => _rows.where((r) => r.isDue).toList(),
        'missed' => _rows.where((r) => r.lastCorrect == false).toList(),
        'unseen' => _rows.where((r) => !r.attempted).toList(),
        'saved' => _rows.where((r) => r.isBookmarked || r.hasNote).toList(),
        _ => _rows,
      };

  Future<void> _openViewer(
    rust_api.TopicQuestionRowDto row,
    String topicTitle,
  ) async {
    await Navigator.of(context).push<void>(
      MaterialPageRoute<void>(
        builder: (_) => QuestionViewerScreen(
          questionId: row.id,
          topicId: _effectiveTopicId,
          topicTitle: topicTitle,
          originTab: 3,
          backTooltip: 'Back to $topicTitle',
        ),
      ),
    );
    if (mounted) _load();
  }

  Future<void> _drillTopic(String topicTitle) async {
    if (_drilling) return;
    setState(() => _drilling = true);
    try {
      final launched = await launchTopicDrillWithFeedback(
        context,
        ref,
        topicId: _effectiveTopicId,
        topicTitle: topicTitle,
        originTab: 3,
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
    final titles = ref.watch(topicTitlesProvider).value ?? const {};
    rust_api.TopicProgressDto? resolvedTopic = widget.topic;
    if (resolvedTopic == null) {
      final allTopics =
          ref.watch(syllabusProgressProvider).value ??
          const <rust_api.TopicProgressDto>[];
      for (final item in allTopics) {
        if (item.id == _effectiveTopicId) {
          resolvedTopic = item;
          break;
        }
      }
    }
    final displayTitle =
        resolvedTopic?.title ??
        widget.topicTitle ??
        titles[_effectiveTopicId] ??
        _effectiveTopicId;
    final deprecatedTopic = resolvedTopic?.deprecated2027 ?? false;
    final subtitle = resolvedTopic != null
        ? '${resolvedTopic.seenN}/${resolvedTopic.gradeableN} seen · '
              '${resolvedTopic.recallPct.toStringAsFixed(0)}% recall'
        : '${_rows.length} questions';
    final visibleRows = _applyStatusFilter();

    return Scaffold(
      appBar: AppBar(
        leading: IconButton(
          tooltip: 'Back to Syllabus',
          icon: PhosphorIcon(PhosphorIconsRegular.arrowLeft, size: 20),
          onPressed: () => Navigator.pop(context),
        ),
        title: TwoLineAppBarTitle(title: displayTitle, subtitle: subtitle),
        actions: [
          TopicRevisionAction(
            topicId: _effectiveTopicId,
            topicTitle: displayTitle,
            compact: true,
          ),
          const SizedBox(width: GraterTokens.xs),
        ],
      ),
      body: ResponsiveColumn(
        maxWidth: GraterTokens.dashboardMaxWidth,
        child: Column(
          children: [
            if (deprecatedTopic)
              Padding(
                padding: const EdgeInsets.fromLTRB(
                  GraterTokens.pageMargin,
                  GraterTokens.sm,
                  GraterTokens.pageMargin,
                  0,
                ),
                child: Container(
                  width: double.infinity,
                  padding: const EdgeInsets.all(GraterTokens.md),
                  decoration: BoxDecoration(
                    color: GraterTokens.warningContainer(dark),
                    borderRadius: BorderRadius.circular(GraterTokens.radiusMd),
                  ),
                  child: Row(
                    children: [
                      PhosphorIcon(
                        PhosphorIconsRegular.warning,
                        size: 18,
                        color: GraterTokens.onWarningContainer(dark),
                      ),
                      const SizedBox(width: GraterTokens.sm),
                      Expanded(
                        child: Text(
                          'Deprecated for GATE 2027 — PYQs are kept for read-only reference.',
                          style: tt.bodySmall?.copyWith(
                            color: GraterTokens.onWarningContainer(dark),
                          ),
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            Padding(
              padding: const EdgeInsets.fromLTRB(
                GraterTokens.pageMargin,
                GraterTokens.sm,
                GraterTokens.pageMargin,
                GraterTokens.xs,
              ),
              child: SingleChildScrollView(
                scrollDirection: Axis.horizontal,
                child: Row(
                  children: [
                    for (final (code, label) in const [
                      ('all', 'All years'),
                      ('recent', '2020–2026'),
                      ('modern', '2011–2026'),
                    ]) ...[
                      ChoiceChip(
                        label: Text(label),
                        selected: _yearFilter == code,
                        onSelected: (_) {
                          if (_yearFilter == code) return;
                          _yearFilter = code;
                          _load();
                        },
                      ),
                      const SizedBox(width: GraterTokens.sm),
                    ],
                    FilterChip(
                      label: const Text('Gradeable only'),
                      selected: _gradeableOnly,
                      onSelected: (v) {
                        _gradeableOnly = v;
                        _load();
                      },
                    ),
                  ],
                ),
              ),
            ),
            Padding(
              padding: const EdgeInsets.fromLTRB(
                GraterTokens.pageMargin,
                0,
                GraterTokens.pageMargin,
                GraterTokens.xs,
              ),
              child: Row(
                children: [
                  Expanded(
                    child: SingleChildScrollView(
                      scrollDirection: Axis.horizontal,
                      child: Row(
                        children: [
                          for (final (code, label) in const [
                            ('all', 'All status'),
                            ('due', 'Due'),
                            ('missed', 'Missed'),
                            ('unseen', 'Unseen'),
                            ('saved', 'Saved'),
                          ]) ...[
                            ChoiceChip(
                              label: Text(label),
                              selected: _statusFilter == code,
                              onSelected: (_) =>
                                  setState(() => _statusFilter = code),
                            ),
                            const SizedBox(width: GraterTokens.xs),
                          ],
                        ],
                      ),
                    ),
                  ),
                  if (!_loading && _error == null) ...[
                    const SizedBox(width: GraterTokens.sm),
                    Text(
                      '${visibleRows.length} shown',
                      style: GraterTokens.captionMono.copyWith(
                        color: cs.onSurfaceVariant,
                      ),
                    ),
                  ],
                ],
              ),
            ),
            Expanded(
              child: _loading
                  ? const Center(child: CircularProgressIndicator())
                  : _error != null
                  ? AsyncErrorRetryView(
                      message: 'Could not load questions: $_error',
                      onRetry: _load,
                    )
                  : visibleRows.isEmpty
                  ? EmptyStateView(
                      icon: PhosphorIconsRegular.funnel,
                      title: 'No matching questions',
                      subtitle: 'Try clearing a year or status filter.',
                      action:
                          (_yearFilter != 'all' ||
                              _statusFilter != 'all' ||
                              _gradeableOnly)
                          ? OutlinedButton(
                              onPressed: () {
                                setState(() {
                                  _statusFilter = 'all';
                                  _yearFilter = 'all';
                                  _gradeableOnly = false;
                                });
                                _load();
                              },
                              child: const Text('Clear filters'),
                            )
                          : null,
                    )
                  : ListView.separated(
                      padding: const EdgeInsets.fromLTRB(
                        GraterTokens.pageMargin,
                        GraterTokens.xs,
                        GraterTokens.pageMargin,
                        GraterTokens.lg,
                      ),
                      itemCount: visibleRows.length,
                      separatorBuilder: (_, _) => const Divider(height: 1),
                      itemBuilder: (ctx, i) {
                        final row = visibleRows[i];
                        final statusLabel = row.isDue
                            ? 'Due'
                            : row.lastCorrect == true
                            ? 'Right'
                            : row.lastCorrect == false
                            ? 'Missed'
                            : row.attempted
                            ? 'Seen'
                            : '';
                        return InkWell(
                          onTap: () => _openViewer(row, displayTitle),
                          child: Padding(
                            padding: const EdgeInsets.symmetric(
                              vertical: GraterTokens.md,
                            ),
                            child: Row(
                              children: [
                                Expanded(
                                  child: Column(
                                    crossAxisAlignment:
                                        CrossAxisAlignment.start,
                                    children: [
                                      Text(
                                        row.searchTitle,
                                        style: tt.titleSmall,
                                        maxLines: 2,
                                        overflow: TextOverflow.ellipsis,
                                      ),
                                      const SizedBox(height: GraterTokens.xs),
                                      Wrap(
                                        spacing: GraterTokens.sm,
                                        runSpacing: GraterTokens.xs,
                                        crossAxisAlignment:
                                            WrapCrossAlignment.center,
                                        children: [
                                          Text(
                                            [
                                              row.sourceLabel,
                                              row.qType,
                                              if (row.marks != null)
                                                '${row.marks}m',
                                              if (!row.gradeable) 'Read-only',
                                            ].join(' · '),
                                            style: GraterTokens.captionMono
                                                .copyWith(
                                                  color: cs.onSurfaceVariant,
                                                ),
                                          ),
                                          if (row.deprecated2027)
                                            StatusBadge(
                                              label: 'Deprecated 2027',
                                              background:
                                                  GraterTokens.warningContainer(
                                                    dark,
                                                  ),
                                              foreground:
                                                  GraterTokens.onWarningContainer(
                                                    dark,
                                                  ),
                                            ),
                                          if (row.repeatOf != null)
                                            RepeatOfBadge(
                                              repeatQuestionId: row.repeatOf!,
                                              topicId: _effectiveTopicId,
                                              topicTitle: displayTitle,
                                              originTab: 3,
                                            ),
                                          if (row.isBookmarked || row.hasNote)
                                            StatusBadge(
                                              label: row.hasNote
                                                  ? 'Note'
                                                  : 'Saved',
                                              background: cs.secondaryContainer,
                                              foreground:
                                                  cs.onSecondaryContainer,
                                            ),
                                        ],
                                      ),
                                    ],
                                  ),
                                ),
                                if (statusLabel.isNotEmpty) ...[
                                  const SizedBox(width: GraterTokens.sm),
                                  StatusBadge(
                                    label: statusLabel,
                                    background: row.isDue
                                        ? GraterTokens.warningContainer(dark)
                                        : row.lastCorrect == true
                                        ? GraterTokens.successContainer(dark)
                                        : row.lastCorrect == false
                                        ? cs.errorContainer
                                        : cs.surfaceContainerHigh,
                                    foreground: row.isDue
                                        ? GraterTokens.onWarningContainer(dark)
                                        : row.lastCorrect == true
                                        ? GraterTokens.onSuccessContainer(dark)
                                        : row.lastCorrect == false
                                        ? cs.onErrorContainer
                                        : cs.onSurface,
                                  ),
                                ],
                              ],
                            ),
                          ),
                        );
                      },
                    ),
            ),
          ],
        ),
      ),
      bottomNavigationBar: deprecatedTopic
          ? null
          : GraterBottomActionBar(
              maxWidth: GraterTokens.dashboardMaxWidth,
              child: SizedBox(
                width: double.infinity,
                child: FilledButton.icon(
                  onPressed: _drilling ? null : () => _drillTopic(displayTitle),
                  icon: PhosphorIcon(PhosphorIconsFill.play, size: 16),
                  label: Text('Drill $displayTitle'),
                ),
              ),
            ),
    );
  }
}
