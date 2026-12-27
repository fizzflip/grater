import 'dart:typed_data';

import 'package:material_ui/material_ui.dart';

import '../theme/grater_theme.dart';
import '../widgets/grater_widgets.dart';
import 'ast_model.dart';

/// Renders pre-compiled AST JSON blocks emitted by gate_pack.
/// Upstream corpus has zero LaTeX, so math blocks are shown as monospace text.
class AstView extends StatelessWidget {
  final String astJson;
  final List<Map<String, dynamic>>? predecodedBlocks;
  final TextStyle? baseStyle;
  final AstAssetLoader assetLoader;
  final AstAssetCache? assetCache;

  const AstView({
    super.key,
    required this.astJson,
    this.predecodedBlocks,
    this.baseStyle,
    required this.assetLoader,
    this.assetCache,
  });

  @override
  Widget build(BuildContext context) {
    final blocks = predecodedBlocks ?? decodeAstBlocks(astJson);
    if (blocks == null) {
      final dark = Theme.of(context).brightness == Brightness.dark;
      return Text(
        astJson,
        style: TextStyle(
          fontFamily: GraterTokens.fontMono,
          color: GraterTokens.warning(dark),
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
    final cs = Theme.of(ctx).colorScheme;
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
            color: cs.surfaceContainerHighest,
            borderRadius: BorderRadius.circular(GraterTokens.radius),
            border: Border.all(color: cs.outlineVariant),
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
          'trap' => cs.error,
          'formula' => cs.primary,
          _ => cs.secondary,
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
            border: TableBorder.all(color: cs.outlineVariant),
            children: [
              if (headers.isNotEmpty)
                TableRow(
                  decoration: BoxDecoration(color: cs.surfaceContainerHighest),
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
          loader: assetLoader,
          cache: assetCache ?? defaultAstAssetCache,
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
    final cs = Theme.of(ctx).colorScheme;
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
                  color: cs.surfaceContainerHighest,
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

class _CompressedAssetImage extends StatefulWidget {
  final String assetId;
  final String alt;
  final AstAssetLoader loader;
  final AstAssetCache cache;
  const _CompressedAssetImage({
    required this.assetId,
    required this.alt,
    required this.loader,
    required this.cache,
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
        oldWidget.cache != widget.cache) {
      _resolve();
    }
  }

  void _resolve() {
    _future = widget.assetId.isEmpty
        ? null
        : widget.cache.load(widget.assetId, widget.loader);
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
