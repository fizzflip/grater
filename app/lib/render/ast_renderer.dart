import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:material_ui/material_ui.dart';

import '../bridge/api.dart' as rust_api;
import '../theme/grater_theme.dart';
import '../widgets/grater_widgets.dart';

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

/// Renders pre-compiled AST JSON blocks emitted by gate_pack.
/// Upstream corpus has zero LaTeX, so math blocks are shown as monospace text.
class AstView extends StatelessWidget {
  final String astJson;
  final List<Map<String, dynamic>>? predecodedBlocks;
  final TextStyle? baseStyle;
  final AstAssetLoader? assetLoader;
  final AstAssetCache? assetCache;
  final Object? cacheScope;

  const AstView({
    super.key,
    required this.astJson,
    this.predecodedBlocks,
    this.baseStyle,
    this.assetLoader,
    this.assetCache,
    this.cacheScope,
  });

  @override
  Widget build(BuildContext context) {
    final blocks = predecodedBlocks ?? decodeAstBlocks(astJson);
    if (blocks == null) {
      return Text(
        astJson,
        style: const TextStyle(
          fontFamily: GraterTokens.fontMono,
          color: Colors.orange,
        ),
      );
    }
    final style =
        baseStyle ??
        Theme.of(context).textTheme.bodyLarge?.copyWith(height: 1.55);
    return SelectionArea(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          for (final raw in blocks)
            Padding(
              padding: const EdgeInsets.only(bottom: 10),
              child: _buildBlock(
                context,
                raw,
                style ?? const TextStyle(height: 1.55),
              ),
            ),
        ],
      ),
    );
  }

  Widget _buildBlock(
    BuildContext ctx,
    Map<String, dynamic> b,
    TextStyle style,
  ) {
    switch (b['t']) {
      case 'heading':
        final lvl = (b['level'] as num?)?.toInt() ?? 3;
        final hStyle = lvl <= 2
            ? Theme.of(ctx).textTheme.titleLarge
            : Theme.of(ctx).textTheme.titleMedium;
        return _buildInlines(
          ctx,
          (b['inlines'] is List ? b['inlines'] as List : const []),
          hStyle ?? style,
        );

      case 'paragraph':
        return _buildInlines(
          ctx,
          (b['inlines'] is List ? b['inlines'] as List : const []),
          style,
        );

      case 'display_math':
        return Container(
          width: double.infinity,
          padding: const EdgeInsets.symmetric(vertical: 6, horizontal: 8),
          child: SingleChildScrollView(
            scrollDirection: Axis.horizontal,
            child: Text(
              b['tex']?.toString() ?? '',
              style: style.copyWith(fontFamily: GraterTokens.fontMono),
            ),
          ),
        );

      case 'code_block':
        return Container(
          width: double.infinity,
          padding: const EdgeInsets.all(12),
          decoration: BoxDecoration(
            color: Theme.of(ctx).colorScheme.surfaceContainerHighest,
            borderRadius: BorderRadius.circular(8),
            border: Border.all(color: Theme.of(ctx).dividerColor),
          ),
          child: SingleChildScrollView(
            scrollDirection: Axis.horizontal,
            child: Text(
              (b['code']?.toString() ?? '').trimRight(),
              style: const TextStyle(
                fontFamily: GraterTokens.fontMono,
                fontSize: 13.5,
                height: 1.4,
              ),
            ),
          ),
        );

      case 'bullet_list':
        final items = b['items'] is List ? b['items'] as List : const [];
        return Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            for (final item in items)
              if (item is List)
                Padding(
                  padding: const EdgeInsets.only(bottom: 4, left: 6),
                  child: Row(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      const Text('•  '),
                      Expanded(child: _buildInlines(ctx, item, style)),
                    ],
                  ),
                ),
          ],
        );

      case 'callout':
        final callStyle = b['style']?.toString() ?? 'intuition';
        final accent = switch (callStyle) {
          'trap' => Colors.redAccent,
          'formula' => Colors.indigoAccent,
          _ => Colors.teal,
        };
        final children = b['blocks'] is List ? b['blocks'] as List : const [];
        return Container(
          width: double.infinity,
          padding: const EdgeInsets.all(12),
          decoration: BoxDecoration(
            color: accent.withValues(alpha: 0.08),
            border: Border(left: BorderSide(color: accent, width: 3.5)),
            borderRadius: BorderRadius.circular(6),
          ),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                callStyle.toUpperCase(),
                style: TextStyle(
                  fontWeight: FontWeight.bold,
                  fontSize: 11,
                  color: accent,
                ),
              ),
              const SizedBox(height: 4),
              for (final child in children)
                if (child is Map<String, dynamic>)
                  _buildBlock(ctx, child, style),
            ],
          ),
        );

      case 'table':
        final headers = b['headers'] is List ? b['headers'] as List : const [];
        final rows = b['rows'] is List ? b['rows'] as List : const [];
        return SingleChildScrollView(
          scrollDirection: Axis.horizontal,
          child: Table(
            defaultColumnWidth: const IntrinsicColumnWidth(),
            border: TableBorder.all(color: Theme.of(ctx).dividerColor),
            children: [
              if (headers.isNotEmpty)
                TableRow(
                  decoration: BoxDecoration(
                    color: Theme.of(ctx).colorScheme.surfaceContainerHighest,
                  ),
                  children: [
                    for (final h in headers)
                      Padding(
                        padding: const EdgeInsets.all(8),
                        child: _buildInlines(
                          ctx,
                          h is List ? h : const [],
                          style.copyWith(fontWeight: FontWeight.bold),
                        ),
                      ),
                  ],
                ),
              for (final r in rows)
                if (r is List)
                  TableRow(
                    children: [
                      for (final cell in r)
                        Padding(
                          padding: const EdgeInsets.all(8),
                          child: _buildInlines(
                            ctx,
                            cell is List ? cell : const [],
                            style,
                          ),
                        ),
                    ],
                  ),
            ],
          ),
        );

      case 'asset_image':
        return _CompressedAssetImage(
          assetId: b['asset_id']?.toString() ?? '',
          alt: b['alt']?.toString() ?? '',
          loader: assetLoader ?? _defaultAssetLoader,
          cache: assetCache ?? _defaultAssetCache,
          cacheScope: cacheScope,
        );

      default:
        return const SizedBox.shrink();
    }
  }

  Widget _buildInlines(BuildContext ctx, List<dynamic> nodes, TextStyle style) {
    return Text.rich(
      TextSpan(style: style, children: _inlineSpans(ctx, nodes, style)),
    );
  }

  List<InlineSpan> _inlineSpans(
    BuildContext ctx,
    List<dynamic> nodes,
    TextStyle style,
  ) {
    final spans = <InlineSpan>[];
    for (final raw in nodes) {
      if (raw is! Map<String, dynamic>) continue;
      switch (raw['t']) {
        case 'text':
          spans.add(TextSpan(text: raw['v']?.toString() ?? ''));
        case 'strong':
          spans.add(
            TextSpan(
              style: style.copyWith(fontWeight: FontWeight.bold),
              children: _inlineSpans(
                ctx,
                raw['children'] is List ? raw['children'] as List : const [],
                style.copyWith(fontWeight: FontWeight.bold),
              ),
            ),
          );
        case 'emphasis':
          spans.add(
            TextSpan(
              style: style.copyWith(fontStyle: FontStyle.italic),
              children: _inlineSpans(
                ctx,
                raw['children'] is List ? raw['children'] as List : const [],
                style.copyWith(fontStyle: FontStyle.italic),
              ),
            ),
          );
        case 'inline_code':
          spans.add(
            WidgetSpan(
              alignment: PlaceholderAlignment.middle,
              child: Container(
                padding: const EdgeInsets.symmetric(horizontal: 5, vertical: 1),
                decoration: BoxDecoration(
                  color: Theme.of(ctx).colorScheme.surfaceContainerHighest,
                  borderRadius: BorderRadius.circular(4),
                ),
                child: Text(
                  raw['v']?.toString() ?? '',
                  style: TextStyle(
                    fontFamily: GraterTokens.fontMono,
                    fontSize: (style.fontSize ?? 15) * 0.90,
                  ),
                ),
              ),
            ),
          );
        case 'inline_math':
          spans.add(
            TextSpan(
              text: raw['tex']?.toString() ?? '',
              style: style.copyWith(fontFamily: GraterTokens.fontMono),
            ),
          );
        case 'line_break':
          spans.add(const TextSpan(text: '\n'));
      }
    }
    return spans;
  }
}

Future<Uint8List> _defaultAssetLoader(String assetId) =>
    rust_api.getAssetBytes(assetId: assetId);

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

final AstAssetCache _defaultAssetCache = AstAssetCache();

/// Clears the fallback in-memory decoded asset cache (for widget tests).
@visibleForTesting
void clearAstAssetCache() => _defaultAssetCache.clear();

/// Returns the current number of entries in the fallback cache (for tests).
@visibleForTesting
int get astAssetCacheLength => _defaultAssetCache.length;

class _CompressedAssetImage extends StatefulWidget {
  final String assetId;
  final String alt;
  final AstAssetLoader loader;
  final AstAssetCache cache;
  final Object? cacheScope;
  const _CompressedAssetImage({
    required this.assetId,
    required this.alt,
    required this.loader,
    required this.cache,
    this.cacheScope,
  });

  @override
  State<_CompressedAssetImage> createState() => _CompressedAssetImageState();
}

class _CompressedAssetImageState extends State<_CompressedAssetImage> {
  Future<Uint8List>? _future;

  @override
  void initState() {
    super.initState();
    _resolve();
  }

  @override
  void didUpdateWidget(covariant _CompressedAssetImage oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.assetId != widget.assetId ||
        oldWidget.cache != widget.cache ||
        oldWidget.cacheScope != widget.cacheScope) {
      _resolve();
    }
  }

  void _resolve() {
    _future = widget.assetId.isEmpty
        ? null
        : widget.cache.load(
            widget.assetId,
            widget.loader,
            scope: widget.cacheScope,
          );
  }

  @override
  Widget build(BuildContext context) {
    final future = _future;
    if (future == null) return const SizedBox.shrink();
    return FutureBuilder<Uint8List>(
      future: future,
      builder: (ctx, snap) {
        if (snap.hasError) {
          return Padding(
            padding: const EdgeInsets.symmetric(vertical: 6),
            child: Text(
              '[image unavailable: ${widget.alt}]',
              style: TextStyle(
                fontSize: 12,
                color: Theme.of(ctx).colorScheme.error,
              ),
            ),
          );
        }
        if (!snap.hasData) {
          return const SizedBox(
            height: 120,
            child: Center(child: CircularProgressIndicator()),
          );
        }
        final bytes = snap.data!;
        final dpr = MediaQuery.devicePixelRatioOf(ctx);
        // White rounded framing keeps dark-mode diagrams readable without
        // inverting colored lines or plots; cacheWidth bounds RGBA bitmap RAM.
        return LayoutBuilder(
          builder: (_, constraints) {
            final maxLogical = constraints.maxWidth.isFinite
                ? constraints.maxWidth.clamp(1.0, GraterTokens.sprintMaxWidth)
                : GraterTokens.sprintMaxWidth;
            final cacheWidth = (maxLogical * dpr).round().clamp(1, 2048);
            return CropPaperFrame(
              child: Image.memory(
                bytes,
                semanticLabel: widget.alt,
                fit: BoxFit.scaleDown,
                gaplessPlayback: true,
                cacheWidth: cacheWidth,
                errorBuilder: (errCtx, _, _) => Padding(
                  padding: const EdgeInsets.symmetric(vertical: 6),
                  child: Text(
                    '[image unavailable: ${widget.alt}]',
                    style: TextStyle(
                      fontSize: 12,
                      color: Theme.of(errCtx).colorScheme.error,
                    ),
                  ),
                ),
              ),
            );
          },
        );
      },
    );
  }
}
