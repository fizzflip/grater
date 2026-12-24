import 'dart:convert';
import 'dart:typed_data';

import 'package:material_ui/material_ui.dart';

import '../bridge/api.dart' as rust_api;

typedef AstAssetLoader = Future<(String, Uint8List)> Function(String assetId);

/// Renders pre-compiled AST JSON blocks emitted by gate_pack.
/// Upstream corpus has zero LaTeX, so math blocks are shown as monospace text.
class AstView extends StatelessWidget {
  final String astJson;
  final TextStyle? baseStyle;
  final AstAssetLoader? assetLoader;

  const AstView({
    super.key,
    required this.astJson,
    this.baseStyle,
    this.assetLoader,
  });

  @override
  Widget build(BuildContext context) {
    List<dynamic> blocks;
    try {
      final dynamic decoded = jsonDecode(astJson);
      if (decoded is! List) {
        return SelectableText(
          astJson,
          style: const TextStyle(fontFamily: 'monospace', color: Colors.orange),
        );
      }
      blocks = decoded;
    } catch (_) {
      return SelectableText(
        astJson,
        style: const TextStyle(fontFamily: 'monospace', color: Colors.orange),
      );
    }
    final style = baseStyle ??
        Theme.of(context).textTheme.bodyLarge?.copyWith(height: 1.55);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        for (final raw in blocks)
          if (raw is Map<String, dynamic>)
            Padding(
              padding: const EdgeInsets.only(bottom: 10),
              child: _buildBlock(
                context,
                raw,
                style ?? const TextStyle(height: 1.55),
              ),
            ),
      ],
    );
  }

  Widget _buildBlock(
      BuildContext ctx, Map<String, dynamic> b, TextStyle style) {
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
            child: SelectableText(
              b['tex']?.toString() ?? '',
              style: style.copyWith(fontFamily: 'monospace'),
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
            child: SelectableText(
              (b['code']?.toString() ?? '').trimRight(),
              style: const TextStyle(
                fontFamily: 'monospace',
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
      BuildContext ctx, List<dynamic> nodes, TextStyle style) {
    final spans = <InlineSpan>[];
    for (final raw in nodes) {
      if (raw is! Map<String, dynamic>) continue;
      switch (raw['t']) {
        case 'text':
          spans.add(TextSpan(text: raw['v']?.toString() ?? ''));
        case 'strong':
          spans.add(TextSpan(
            style: style.copyWith(fontWeight: FontWeight.bold),
            children: _inlineSpans(
              ctx,
              raw['children'] is List ? raw['children'] as List : const [],
              style.copyWith(fontWeight: FontWeight.bold),
            ),
          ));
        case 'emphasis':
          spans.add(TextSpan(
            style: style.copyWith(fontStyle: FontStyle.italic),
            children: _inlineSpans(
              ctx,
              raw['children'] is List ? raw['children'] as List : const [],
              style.copyWith(fontStyle: FontStyle.italic),
            ),
          ));
        case 'inline_code':
          spans.add(WidgetSpan(
            alignment: PlaceholderAlignment.middle,
            child: Container(
              padding: const EdgeInsets.symmetric(horizontal: 5, vertical: 1),
              decoration: BoxDecoration(
                color: Theme.of(ctx).colorScheme.surfaceContainerHighest,
                borderRadius: BorderRadius.circular(4),
              ),
              child: Text(
                raw['v']?.toString() ?? '',
                style: const TextStyle(fontFamily: 'monospace', fontSize: 13.5),
              ),
            ),
          ));
        case 'inline_math':
          spans.add(TextSpan(
            text: raw['tex']?.toString() ?? '',
            style: style.copyWith(fontFamily: 'monospace'),
          ));
        case 'line_break':
          spans.add(const TextSpan(text: '\n'));
      }
    }
    return spans;
  }
}

Future<(String, Uint8List)> _defaultAssetLoader(String assetId) =>
    rust_api.getAssetBytes(assetId: assetId);

/// Maximum number of decoded image asset futures retained in memory.
const int kAstAssetCacheMaxEntries = 64;

final Map<String, Future<(String, Uint8List)>> _assetCache = {};

Future<(String, Uint8List)> _loadCachedAsset(
  String assetId,
  AstAssetLoader loader,
) {
  final existing = _assetCache.remove(assetId);
  if (existing != null) {
    // Re-insert at the end to keep least-recently-used ordering.
    _assetCache[assetId] = existing;
    return existing;
  }
  if (_assetCache.length >= kAstAssetCacheMaxEntries) {
    _assetCache.remove(_assetCache.keys.first);
  }
  late final Future<(String, Uint8List)> created;
  created = loader(assetId).catchError((Object err, StackTrace st) {
    // Evict failed loads so transient errors can retry on next render.
    if (identical(_assetCache[assetId], created)) {
      _assetCache.remove(assetId);
    }
    Error.throwWithStackTrace(err, st);
  });
  _assetCache[assetId] = created;
  return created;
}

/// Clears the in-memory decoded asset future cache (for widget tests).
@visibleForTesting
void clearAstAssetCache() => _assetCache.clear();

/// Returns the current number of cached asset futures (for widget tests).
@visibleForTesting
int get astAssetCacheLength => _assetCache.length;

class _CompressedAssetImage extends StatelessWidget {
  final String assetId;
  final String alt;
  final AstAssetLoader loader;
  const _CompressedAssetImage({
    required this.assetId,
    required this.alt,
    required this.loader,
  });

  @override
  Widget build(BuildContext context) {
    if (assetId.isEmpty) return const SizedBox.shrink();
    final future = _loadCachedAsset(assetId, loader);
    return FutureBuilder<(String, Uint8List)>(
      future: future,
      builder: (ctx, snap) {
        if (snap.hasError) {
          return Padding(
            padding: const EdgeInsets.symmetric(vertical: 6),
            child: Text(
              '[image unavailable: $alt]',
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
        final (_, bytes) = snap.data!;
        return ClipRRect(
          borderRadius: BorderRadius.circular(8),
          child: Image.memory(
            bytes,
            semanticLabel: alt,
            fit: BoxFit.contain,
            errorBuilder: (ctx, _, __) => Padding(
              padding: const EdgeInsets.symmetric(vertical: 6),
              child: Text(
                '[image unavailable: $alt]',
                style: TextStyle(
                  fontSize: 12,
                  color: Theme.of(ctx).colorScheme.error,
                ),
              ),
            ),
          ),
        );
      },
    );
  }
}
