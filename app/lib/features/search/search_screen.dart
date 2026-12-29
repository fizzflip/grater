import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../bridge/bridge.dart' as rust_api;
import '../../core/app_constants.dart';
import '../../state/providers.dart';
import '../../theme/app_icons.dart';
import '../../theme/grater_theme.dart';
import '../../widgets/grater_widgets.dart';
import '../../widgets/shared_components.dart';
import '../../widgets/topic_quick_revision_sheet.dart';
import 'question_viewer_screen.dart';

/// Offline FTS5 BM25-ranked question and pattern-card search (top-level tab).
class SearchScreen extends ConsumerStatefulWidget {
  const SearchScreen({super.key});

  @override
  ConsumerState<SearchScreen> createState() => _SearchScreenState();
}

class _SearchScreenState extends ConsumerState<SearchScreen> {
  final TextEditingController _ctrl = TextEditingController();
  Timer? _debounce;
  int _searchSeq = 0;
  bool _loading = false;
  String? _error;
  String _lastQuery = '';
  String _entityFilter = 'ALL'; // ALL | QUESTION | CARD
  List<rust_api.SearchHitDto> _hits = const [];

  @override
  void dispose() {
    _debounce?.cancel();
    _ctrl.dispose();
    super.dispose();
  }

  void _onQueryChanged(String raw) {
    _debounce?.cancel();
    final trimmed = raw.trim();
    if (trimmed.isEmpty) {
      _searchSeq++;
      setState(() {
        _lastQuery = '';
        _hits = const [];
        _loading = false;
        _error = null;
      });
      return;
    }
    _debounce = Timer(const Duration(milliseconds: 200), () {
      _runSearch(trimmed);
    });
  }

  Future<void> _runSearch(String query) async {
    final seq = ++_searchSeq;
    setState(() {
      _loading = true;
      _error = null;
      _lastQuery = query;
    });
    try {
      final results = await ref
          .read(bridgeProvider)
          .searchOffline(query: query, limit: 30);
      if (!mounted || seq != _searchSeq) return;
      setState(() {
        _hits = results;
        _loading = false;
      });
    } catch (e) {
      if (!mounted || seq != _searchSeq) return;
      setState(() {
        _error = '$e';
        _loading = false;
      });
    }
  }

  String _cleanSnippet(rust_api.SearchHitDto hit) {
    final raw = hit.snippet.trim();
    final title = hit.title.trim();
    if (title.isNotEmpty && raw.toLowerCase().startsWith(title.toLowerCase())) {
      final rest = raw
          .substring(title.length)
          .replaceFirst(RegExp(r'^[\s·:.\-—]+'), '');
      return rest.isEmpty ? raw : rest;
    }
    return raw;
  }

  Future<void> _openHit(rust_api.SearchHitDto hit) async {
    final titles = ref.read(topicTitlesProvider).value ?? const {};
    if (hit.entityType == 'CARD') {
      try {
        final cards = await ref
            .read(bridgeProvider)
            .getTopicCards(topicId: hit.topicId);
        if (!mounted) return;
        final match = cards.where((c) => c.id == hit.entityId).firstOrNull;
        if (match == null) {
          ScaffoldMessenger.of(context).showSnackBar(
            const SnackBar(content: Text('Card not found in pack')),
          );
          return;
        }
        await showConceptCardSheet(
          context,
          card: match,
          siblingCards: cards,
          assetLoader: ref.read(astAssetLoaderProvider),
          assetCache: ref.read(astAssetCacheProvider),
          topicTitle: titles[hit.topicId] ?? hit.topicId,
        );
      } catch (e) {
        if (!mounted) return;
        ScaffoldMessenger.of(
          context,
        ).showSnackBar(SnackBar(content: Text('Could not open card: $e')));
      }
      return;
    }
    if (hit.entityType != 'QUESTION') {
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text('Unsupported search result: ${hit.entityType}')),
      );
      return;
    }
    Navigator.of(context).push<void>(
      MaterialPageRoute<void>(
        builder: (_) => QuestionViewerScreen(
          questionId: hit.entityId,
          topicId: hit.topicId,
          topicTitle: titles[hit.topicId] ?? hit.topicId,
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final titles = ref.watch(topicTitlesProvider).value ?? const {};
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    final qCount = _hits.where((h) => h.entityType == 'QUESTION').length;
    final cCount = _hits.where((h) => h.entityType == 'CARD').length;
    final visibleHits = _entityFilter == 'ALL'
        ? _hits
        : _hits.where((h) => h.entityType == _entityFilter).toList();

    return Scaffold(
      appBar: AppBar(title: Text('Search', style: tt.headlineMedium)),
      body: ResponsiveColumn(
        maxWidth: GraterTokens.readingMaxWidth,
        child: Column(
          children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(
                GraterTokens.pageMargin,
                GraterTokens.md,
                GraterTokens.pageMargin,
                GraterTokens.sm,
              ),
              child: ValueListenableBuilder<TextEditingValue>(
                valueListenable: _ctrl,
                builder: (_, value, _) => TextField(
                  controller: _ctrl,
                  onChanged: _onQueryChanged,
                  onSubmitted: (v) {
                    _debounce?.cancel();
                    final trimmed = v.trim();
                    if (trimmed.isNotEmpty) _runSearch(trimmed);
                  },
                  textInputAction: TextInputAction.search,
                  decoration: InputDecoration(
                    hintText: 'Search topics, formulas, PYQs…',
                    prefixIcon: PhosphorIcon(
                      PhosphorIconsRegular.magnifyingGlass,
                      size: 20,
                    ),
                    suffixIcon: value.text.isEmpty
                        ? null
                        : IconButton(
                            tooltip: 'Clear search',
                            icon: PhosphorIcon(
                              PhosphorIconsRegular.x,
                              size: 18,
                            ),
                            onPressed: () {
                              _ctrl.clear();
                              _onQueryChanged('');
                            },
                          ),
                  ),
                ),
              ),
            ),
            if (_lastQuery.isNotEmpty)
              Padding(
                padding: const EdgeInsets.fromLTRB(
                  GraterTokens.pageMargin,
                  0,
                  GraterTokens.pageMargin,
                  GraterTokens.sm,
                ),
                child: GraterSegmentedControl<String>(
                  semanticLabel: 'Search result type',
                  segments: [
                    ('ALL', 'All (${_hits.length})'),
                    ('QUESTION', 'Questions ($qCount)'),
                    ('CARD', 'Cards ($cCount)'),
                  ],
                  selected: _entityFilter,
                  onChanged: (v) => setState(() => _entityFilter = v),
                ),
              ),
            if (_loading)
              LinearProgressIndicator(
                minHeight: 4,
                backgroundColor: cs.surfaceContainerHigh,
                color: cs.primary,
              ),
            Expanded(
              child: _error != null
                  ? AsyncErrorRetryView(
                      message: 'Search error: $_error',
                      onRetry: () => _runSearch(_lastQuery),
                    )
                  : _lastQuery.isEmpty
                  ? EmptyStateView(
                      icon: PhosphorIconsRegular.magnifyingGlass,
                      title: 'Search offline corpus',
                      subtitle:
                          '$kCorpusSearchEmptyLabel · 11 subjects · 23 Pattern Cards',
                    )
                  : visibleHits.isEmpty && !_loading
                  ? EmptyStateView(
                      icon: PhosphorIconsRegular.magnifyingGlass,
                      title: 'No matches found',
                      subtitle: _entityFilter == 'ALL'
                          ? 'No matches for "$_lastQuery".'
                          : 'No ${_entityFilter.toLowerCase()} matches for "$_lastQuery".',
                    )
                  : ListView.separated(
                      keyboardDismissBehavior:
                          ScrollViewKeyboardDismissBehavior.onDrag,
                      padding: const EdgeInsets.fromLTRB(
                        GraterTokens.pageMargin,
                        GraterTokens.xs,
                        GraterTokens.pageMargin,
                        GraterTokens.lg,
                      ),
                      itemCount: visibleHits.length,
                      separatorBuilder: (_, _) => const Divider(height: 1),
                      itemBuilder: (ctx, i) {
                        final hit = visibleHits[i];
                        final topic = titles[hit.topicId] ?? hit.topicId;
                        final isCard = hit.entityType == 'CARD';
                        final snippet = _cleanSnippet(hit);
                        return InkWell(
                          onTap: () => _openHit(hit),
                          borderRadius: BorderRadius.circular(
                            GraterTokens.radius,
                          ),
                          child: Padding(
                            padding: const EdgeInsets.symmetric(
                              horizontal: GraterTokens.sm,
                              vertical: GraterTokens.md,
                            ),
                            child: Column(
                              crossAxisAlignment: CrossAxisAlignment.start,
                              children: [
                                Row(
                                  children: [
                                    Expanded(
                                      child: Text(
                                        hit.title,
                                        style: tt.titleSmall,
                                      ),
                                    ),
                                    if (isCard) ...[
                                      const SizedBox(width: GraterTokens.sm),
                                      StatusBadge(
                                        label: 'Card',
                                        background: cs.secondaryContainer,
                                        foreground: cs.onSecondaryContainer,
                                      ),
                                    ],
                                  ],
                                ),
                                const SizedBox(height: GraterTokens.xs),
                                Text(
                                  isCard ? topic : '$topic · ${hit.entityId}',
                                  style: tt.labelSmall?.copyWith(
                                    color: cs.onSurfaceVariant,
                                    fontFeatures: const [
                                      FontFeature.tabularFigures(),
                                    ],
                                  ),
                                ),
                                if (snippet.isNotEmpty) ...[
                                  const SizedBox(height: GraterTokens.xs),
                                  Text(
                                    snippet,
                                    maxLines: 2,
                                    overflow: TextOverflow.ellipsis,
                                    style: tt.bodyMedium?.copyWith(
                                      color: cs.onSurfaceVariant,
                                    ),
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
    );
  }
}
