import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';
import 'package:phosphoricons_flutter/phosphoricons_flutter.dart';

import '../../bridge/api.dart' as rust_api;
import '../../state/providers.dart';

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

  void _openHit(String questionId) {
    ref.read(sprintSessionModeProvider.notifier).set('TOPIC_DRILL');
    ref.read(sprintOriginTabProvider.notifier).set(2);
    ref.read(sprintStartIndexProvider.notifier).set(0);
    ref.read(sprintQueueProvider.notifier).set([questionId]);
    ref.read(tabIndexProvider.notifier).set(1);
  }

  @override
  Widget build(BuildContext context) {
    final titles = ref.watch(topicTitlesProvider).value ?? const {};
    return Scaffold(
      appBar: AppBar(title: const Text('Search')),
      body: Align(
        alignment: Alignment.topCenter,
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 900),
          child: Column(
            children: [
              Padding(
                padding: const EdgeInsets.fromLTRB(16, 12, 16, 8),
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
                      hintText: 'Search topics, algorithms, keywords',
                      prefixIcon: PhosphorIcon(
                        PhosphorIconsFill.magnifyingGlass,
                        size: 20,
                      ),
                      suffixIcon: value.text.isEmpty
                          ? null
                          : IconButton(
                              tooltip: 'Clear search',
                              icon: PhosphorIcon(PhosphorIconsFill.x, size: 18),
                              onPressed: () {
                                _ctrl.clear();
                                _onQueryChanged('');
                              },
                            ),
                    ),
                  ),
                ),
              ),
              if (_loading) const LinearProgressIndicator(),
              Expanded(
                child: _error != null
                    ? Center(
                        child: Padding(
                          padding: const EdgeInsets.all(24),
                          child: Text('Search error: $_error'),
                        ),
                      )
                    : _lastQuery.isEmpty
                    ? const Center(
                        child: Text(
                          'Type keywords to search all 3,406 questions offline.',
                        ),
                      )
                    : _hits.isEmpty && !_loading
                    ? Center(child: Text('No matches for "$_lastQuery".'))
                    : ListView.separated(
                        padding: const EdgeInsets.fromLTRB(12, 4, 12, 16),
                        itemCount: _hits.length,
                        separatorBuilder: (_, _) => const Divider(height: 1),
                        itemBuilder: (ctx, i) {
                          final hit = _hits[i];
                          final topic = titles[hit.topicId] ?? hit.topicId;
                          return ListTile(
                            title: Text(hit.title),
                            subtitle: Column(
                              crossAxisAlignment: CrossAxisAlignment.start,
                              children: [
                                Text(
                                  '$topic · ${hit.entityId}',
                                  style: Theme.of(ctx).textTheme.labelSmall,
                                ),
                                const SizedBox(height: 2),
                                Text(
                                  hit.snippet,
                                  maxLines: 2,
                                  overflow: TextOverflow.ellipsis,
                                ),
                              ],
                            ),
                            onTap: () => _openHit(hit.entityId),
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
