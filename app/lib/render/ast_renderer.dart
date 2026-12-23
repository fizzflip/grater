import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter/material.dart';

import '../bridge/api.dart' as rust_api;

/// Renders pre-compiled AST JSON blocks emitted by gate_pack.
/// Upstream corpus has zero LaTeX, so math blocks are shown as monospace text.
class AstView extends StatelessWidget {
  final String astJson;
  final TextStyle? baseStyle;

  const AstView({super.key, required this.astJson, this.baseStyle});

  @override
  Widget build(BuildContext context) {
    List<dynamic> blocks;
    try {
      final dynamic decoded = jsonDecode(astJson);
      blocks = decoded is List ? decoded : <dynamic>[];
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
          Padding(
            padding: const EdgeInsets.only(bottom: 10),
            child: _buildBlock(context, raw as Map<String, dynamic>,
                style ?? const TextStyle(height: 1.55)),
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
            ctx, (b['inlines'] as List?) ?? [], hStyle ?? style);

      case 'paragraph':
        return _buildInlines(ctx, (b['inlines'] as List?) ?? [], style);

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
                  fontFamily: 'monospace', fontSize: 13.5, height: 1.4),
            ),
          ),
        );

      case 'bullet_list':
        final items = (b['items'] as List?) ?? [];
        return Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            for (final item in items)
              Padding(
                padding: const EdgeInsets.only(bottom: 4, left: 6),
                child: Row(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    const Text('•  '),
                    Expanded(child: _buildInlines(ctx, item as List, style)),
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
              Text(callStyle.toUpperCase(),
                  style: TextStyle(
                      fontWeight: FontWeight.bold,
                      fontSize: 11,
                      color: accent)),
              const SizedBox(height: 4),
              for (final child in (b['blocks'] as List?) ?? [])
                _buildBlock(ctx, child as Map<String, dynamic>, style),
            ],
          ),
        );

      case 'table':
        final headers = (b['headers'] as List?) ?? [];
        final rows = (b['rows'] as List?) ?? [];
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
                        child: _buildInlines(ctx, h as List,
                            style.copyWith(fontWeight: FontWeight.bold)),
                      ),
                  ],
                ),
              for (final r in rows)
                TableRow(
                  children: [
                    for (final cell in (r as List))
                      Padding(
                        padding: const EdgeInsets.all(8),
                        child: _buildInlines(ctx, cell as List, style),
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
      final n = raw as Map<String, dynamic>;
      switch (n['t']) {
        case 'text':
          spans.add(TextSpan(text: n['v']?.toString() ?? ''));
        case 'strong':
          spans.add(TextSpan(
            style: style.copyWith(fontWeight: FontWeight.bold),
            children: _inlineSpans(
              ctx,
              (n['children'] as List?) ?? [],
              style.copyWith(fontWeight: FontWeight.bold),
            ),
          ));
        case 'emphasis':
          spans.add(TextSpan(
            style: style.copyWith(fontStyle: FontStyle.italic),
            children: _inlineSpans(
              ctx,
              (n['children'] as List?) ?? [],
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
              child: Text(n['v']?.toString() ?? '',
                  style:
                      const TextStyle(fontFamily: 'monospace', fontSize: 13.5)),
            ),
          ));
        case 'inline_math':
          spans.add(TextSpan(
            text: n['tex']?.toString() ?? '',
            style: style.copyWith(fontFamily: 'monospace'),
          ));
        case 'line_break':
          spans.add(const TextSpan(text: '\n'));
      }
    }
    return spans;
  }
}

final Map<String, Future<(String, Uint8List)>> _assetCache = {};

class _CompressedAssetImage extends StatelessWidget {
  final String assetId;
  final String alt;
  const _CompressedAssetImage({required this.assetId, required this.alt});

  @override
  Widget build(BuildContext context) {
    if (assetId.isEmpty) return const SizedBox.shrink();
    final future = _assetCache.putIfAbsent(
        assetId, () => rust_api.getAssetBytes(assetId: assetId));
    return FutureBuilder<(String, Uint8List)>(
      future: future,
      builder: (ctx, snap) {
        if (snap.hasError) {
          return Padding(
            padding: const EdgeInsets.symmetric(vertical: 6),
            child: Text('[image unavailable: $alt]',
                style: TextStyle(
                    fontSize: 12, color: Theme.of(ctx).colorScheme.error)),
          );
        }
        if (!snap.hasData) {
          return const SizedBox(
              height: 120, child: Center(child: CircularProgressIndicator()));
        }
        final (_, bytes) = snap.data!;
        return ClipRRect(
          borderRadius: BorderRadius.circular(8),
          child: Image.memory(bytes, semanticLabel: alt, fit: BoxFit.contain),
        );
      },
    );
  }
}
