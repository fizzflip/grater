import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';
import 'package:phosphoricons_flutter/phosphoricons_flutter.dart';

import '../../bridge/api.dart' as rust_api;
import '../../state/providers.dart';
import '../../theme/grater_theme.dart';
import 'question_viewer_screen.dart';

/// Offline FTS5 BM25-ranked question search (4th top-level tab).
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

  void _openHit(rust_api.SearchHitDto hit) {
    if (hit.entityType != 'QUESTION') {
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text('Unsupported search result: ${hit.entityType}')),
      );
      return;
    }
    final titles = ref.read(topicTitlesProvider).value ?? const {};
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

    return Scaffold(
      appBar: AppBar(title: Text('Search', style: tt.headlineMedium)),
      body: Align(
        alignment: Alignment.topCenter,
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 768),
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
                      filled: true,
                      fillColor: cs.surfaceContainerLowest,
                      hintText: 'Search topics, algorithms, keywords…',
                      border: OutlineInputBorder(
                        borderRadius: BorderRadius.circular(
                          GraterTokens.radiusMd,
                        ),
                        borderSide: BorderSide(color: cs.outline),
                      ),
                      enabledBorder: OutlineInputBorder(
                        borderRadius: BorderRadius.circular(
                          GraterTokens.radiusMd,
                        ),
                        borderSide: BorderSide(color: cs.outline),
                      ),
                      focusedBorder: OutlineInputBorder(
                        borderRadius: BorderRadius.circular(
                          GraterTokens.radiusMd,
                        ),
                        borderSide: BorderSide(color: cs.primary, width: 1.5),
                      ),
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
              if (_loading)
                LinearProgressIndicator(
                  minHeight: 4,
                  backgroundColor: cs.surfaceContainerHigh,
                  color: cs.primary,
                ),
              Expanded(
                child: _error != null
                    ? Center(
                        child: Padding(
                          padding: const EdgeInsets.all(GraterTokens.xl),
                          child: Text(
                            'Search error: $_error',
                            style: tt.bodyMedium?.copyWith(color: cs.error),
                            textAlign: TextAlign.center,
                          ),
                        ),
                      )
                    : _lastQuery.isEmpty
                    ? Center(
                        child: Padding(
                          padding: const EdgeInsets.all(GraterTokens.xl),
                          child: Text(
                            'Type keywords to search all 3,406 questions offline.',
                            style: tt.bodyMedium?.copyWith(
                              color: cs.onSurfaceVariant,
                            ),
                            textAlign: TextAlign.center,
                          ),
                        ),
                      )
                    : _hits.isEmpty && !_loading
                    ? Center(
                        child: Padding(
                          padding: const EdgeInsets.all(GraterTokens.xl),
                          child: Text(
                            'No matches for "$_lastQuery".',
                            style: tt.bodyMedium?.copyWith(
                              color: cs.onSurfaceVariant,
                            ),
                            textAlign: TextAlign.center,
                          ),
                        ),
                      )
                    : ListView.separated(
                        padding: const EdgeInsets.fromLTRB(
                          GraterTokens.pageMargin,
                          GraterTokens.xs,
                          GraterTokens.pageMargin,
                          GraterTokens.lg,
                        ),
                        itemCount: _hits.length,
                        separatorBuilder: (_, _) => const Divider(height: 1),
                        itemBuilder: (ctx, i) {
                          final hit = _hits[i];
                          final topic = titles[hit.topicId] ?? hit.topicId;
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
                                  Text(hit.title, style: tt.titleSmall),
                                  const SizedBox(height: GraterTokens.xs),
                                  Text(
                                    '$topic · ${hit.entityId}',
                                    style: tt.labelSmall?.copyWith(
                                      color: cs.onSurfaceVariant,
                                      fontFeatures: const [
                                        FontFeature.tabularFigures(),
                                      ],
                                    ),
                                  ),
                                  const SizedBox(height: GraterTokens.xs),
                                  Text(
                                    hit.snippet,
                                    maxLines: 2,
                                    overflow: TextOverflow.ellipsis,
                                    style: tt.bodyMedium?.copyWith(
                                      color: cs.onSurfaceVariant,
                                    ),
                                  ),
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
      ),
    );
  }
}
