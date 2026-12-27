import 'dart:convert';

import 'package:flutter/foundation.dart';

typedef AstAssetLoader = Future<Uint8List> Function(String assetId);

/// Decodes a JSON-encoded list of AST block maps, returning `null` if invalid.
List<Map<String, dynamic>>? decodeAstBlocks(String astJson) {
  try {
    final dynamic decoded = jsonDecode(astJson);
    if (decoded is! List) return null;
    return [
      for (final raw in decoded)
        if (raw is Map<String, dynamic>) raw,
    ];
  } catch (e) {
    if (kDebugMode) {
      debugPrint('AstView JSON decode failed: $e');
    }
    return null;
  }
}

/// Splits a decoded prompt AST into crop-paper `asset_image` blocks and
/// remaining text blocks (used as a collapsible transcript under crops).
({List<Map<String, dynamic>>? images, List<Map<String, dynamic>>? rest})
splitPromptAst(String astJson) {
  final prompt = decodeAstBlocks(astJson);
  if (prompt == null) return (images: null, rest: null);
  final images = <Map<String, dynamic>>[];
  final rest = <Map<String, dynamic>>[];
  for (final block in prompt) {
    if (block['t'] == 'asset_image') {
      images.add(block);
    } else {
      rest.add(block);
    }
  }
  if (images.isEmpty) {
    return (images: null, rest: prompt);
  }
  return (images: images, rest: rest.isEmpty ? null : rest);
}

/// Decodes `options_json` (JSON list or `A`-`D`/`0`-`3` map) into 4 option labels.
/// Returns `null` when options text is absent or empty.
List<String>? decodeOptionLabels(String? optionsJson, {String? questionId}) {
  if (optionsJson == null || optionsJson.trim().isEmpty) return null;
  try {
    final dynamic decoded = jsonDecode(optionsJson);
    if (decoded is List && decoded.isNotEmpty) {
      return [
        for (var i = 0; i < 4; i++)
          if (i < decoded.length)
            decoded[i].toString()
          else
            'Option ${String.fromCharCode(65 + i)}',
      ];
    }
    if (decoded is Map && decoded.isNotEmpty) {
      return [
        for (var i = 0; i < 4; i++)
          (decoded[String.fromCharCode(65 + i)] ?? decoded[i.toString()])
                  ?.toString() ??
              'Option ${String.fromCharCode(65 + i)}',
      ];
    }
  } catch (e) {
    if (kDebugMode) {
      debugPrint(
        'Failed to parse optionsJson${questionId == null ? '' : ' for $questionId'}: $e',
      );
    }
  }
  return null;
}

/// Maximum number of decoded image asset futures retained in memory.
const int kAstAssetCacheMaxEntries = 64;

/// Maximum cumulative decoded byte size retained by [AstAssetCache].
const int kAstAssetCacheMaxBytes = 24 * 1024 * 1024;

final Object _defaultCacheScope = Object();

class _CachedAssetEntry {
  final Future<Uint8List> future;
  int bytes = 0;
  _CachedAssetEntry(this.future);
}

/// Bounded LRU cache for decoded crop asset futures, capped by both entry count
/// and total decoded byte size. Keyed by `(scope, assetId)` so inline loader
/// closures still hit cache across rebuilds while separate scopes stay isolated.
class AstAssetCache {
  final int maxEntries;
  final int maxBytes;
  final Map<(Object, String), _CachedAssetEntry> _entries = {};
  int _totalBytes = 0;

  AstAssetCache({
    this.maxEntries = kAstAssetCacheMaxEntries,
    this.maxBytes = kAstAssetCacheMaxBytes,
  });

  int get length => _entries.length;
  int get totalBytes => _totalBytes;

  Future<Uint8List> load(
    String assetId,
    AstAssetLoader loader, {
    Object? scope,
  }) {
    final key = (scope ?? _defaultCacheScope, assetId);
    final existing = _entries.remove(key);
    if (existing != null) {
      // Re-insert at the end to keep least-recently-used ordering.
      _entries[key] = existing;
      return existing.future;
    }
    while (_entries.length >= maxEntries && _entries.isNotEmpty) {
      _evictOldest();
    }
    late final _CachedAssetEntry entry;
    final future = loader(assetId)
        .then((bytes) {
          if (identical(_entries[key], entry)) {
            final len = bytes.lengthInBytes;
            entry.bytes = len;
            _totalBytes += len;
            while (_totalBytes > maxBytes && _entries.length > 1) {
              _evictOldest(preserveKey: key);
            }
          }
          return bytes;
        })
        .catchError((Object err, StackTrace st) {
          // Evict failed loads so transient errors can retry on next render.
          if (identical(_entries[key], entry)) {
            _entries.remove(key);
            _totalBytes -= entry.bytes;
          }
          Error.throwWithStackTrace(err, st);
        });
    entry = _CachedAssetEntry(future);
    _entries[key] = entry;
    return future;
  }

  void _evictOldest({(Object, String)? preserveKey}) {
    for (final k in _entries.keys) {
      if (k == preserveKey) continue;
      final removed = _entries.remove(k);
      if (removed != null) _totalBytes -= removed.bytes;
      return;
    }
  }

  void clear() {
    _entries.clear();
    _totalBytes = 0;
  }
}

/// Shared fallback cache used when a widget does not inject an [AstAssetCache].
final AstAssetCache defaultAstAssetCache = AstAssetCache();

/// Clears the fallback in-memory decoded asset cache (for widget tests).
@visibleForTesting
void clearAstAssetCache() => defaultAstAssetCache.clear();

/// Returns the current number of entries in the fallback cache (for tests).
@visibleForTesting
int get astAssetCacheLength => defaultAstAssetCache.length;
