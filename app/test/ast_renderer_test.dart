import 'dart:typed_data';

import 'package:flutter_math_fork/flutter_math.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:grater/render/ast_model.dart';
import 'package:grater/render/ast_view.dart';

import 'fake_bridge.dart';

Future<Uint8List> _unusedLoader(String id) async =>
    throw StateError('unexpected asset load: $id');

void main() {
  setUp(clearAstAssetCache);

  testWidgets(
    'renders paragraph with strong, emphasis, code, math, line_break',
    (tester) async {
      const ast = '''
[
  {"t":"paragraph","inlines":[
    {"t":"text","v":"Hello "},
    {"t":"strong","children":[{"t":"text","v":"world"}]},
    {"t":"text","v":" "},
    {"t":"emphasis","children":[{"t":"text","v":"fast"}]},
    {"t":"line_break"},
    {"t":"inline_math","tex":"O(n log n)"},
    {"t":"text","v":" in "},
    {"t":"inline_code","v":"C"}
  ]}
]
''';
      await tester.pumpWidget(
        const MaterialApp(
          home: Scaffold(
            body: AstView(astJson: ast, assetLoader: _unusedLoader),
          ),
        ),
      );
      expect(
        find.byWidgetPredicate(
          (w) =>
              w is RichText &&
              w.text.toPlainText().contains('Hello world fast\n'),
        ),
        findsOneWidget,
      );
      expect(find.byType(Math), findsOneWidget);
      expect(find.text('C'), findsOneWidget);
    },
  );

  testWidgets('renders heading, display_math, code, list, callout, and table', (
    tester,
  ) async {
    const ast = '''
[
  {"t":"heading","level":2,"inlines":[{"t":"text","v":"Key Idea"}]},
  {"t":"display_math","tex":"T(n) = 2T(n/2) + n"},
  {"t":"code_block","lang":"c","code":"int main() { return 0; }"},
  {"t":"bullet_list","items":[[{"t":"text","v":"first"}],[{"t":"text","v":"second"}]]},
  {"t":"callout","style":"trap","blocks":[
    {"t":"paragraph","inlines":[{"t":"text","v":"Watch off-by-one!"}]}
  ]},
  {"t":"table",
   "headers":[[{"t":"text","v":"Algo"}],[{"t":"text","v":"Time"}]],
   "rows":[[[{"t":"text","v":"BFS"}],[{"t":"text","v":"O(V+E)"}]]]}
]
''';
    await tester.pumpWidget(
      const MaterialApp(
        home: Scaffold(
          body: SingleChildScrollView(
            child: AstView(astJson: ast, assetLoader: _unusedLoader),
          ),
        ),
      ),
    );
    expect(find.text('Key Idea'), findsOneWidget);
    expect(find.byType(Math), findsOneWidget);
    expect(find.text('int main() { return 0; }'), findsOneWidget);
    expect(find.text('first'), findsOneWidget);
    expect(find.text('second'), findsOneWidget);
    expect(find.text('Common trap'), findsOneWidget);
    expect(find.text('Watch off-by-one!'), findsOneWidget);
    expect(find.text('Algo'), findsOneWidget);
    expect(find.text('O(V+E)'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'asset_image loads, evicts failed futures for retry, and handles corrupt bytes',
    (tester) async {
      const ast = '[{"t":"asset_image","asset_id":"img1","alt":"Crop 1"}]';
      var calls = 0;

      // 1. First load fails -> shows unavailable text & evicts from cache.
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: AstView(
              astJson: ast,
              assetLoader: (_) async {
                calls++;
                throw StateError('transient failure');
              },
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(calls, 1);
      expect(find.text('[image unavailable: Crop 1]'), findsOneWidget);

      // 2. Retry succeeds with valid PNG bytes.
      await tester.pumpWidget(
        MaterialApp(
          key: const ValueKey('retry'),
          home: Scaffold(
            body: AstView(
              astJson: ast,
              assetLoader: (_) async {
                calls++;
                return kTestPngBytes;
              },
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(calls, 2);
      expect(find.byType(Image), findsOneWidget);

      // 3. Corrupt image bytes fall back to errorBuilder without throwing.
      const corruptAst =
          '[{"t":"asset_image","asset_id":"corrupt","alt":"Corrupt"}]';
      await tester.pumpWidget(
        MaterialApp(
          key: const ValueKey('corrupt'),
          home: Scaffold(
            body: AstView(
              astJson: corruptAst,
              assetLoader: (_) async => Uint8List.fromList([1, 2, 3, 4]),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('[image unavailable: Corrupt]'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('handles empty, non-list, and malformed nested JSON gracefully', (
    tester,
  ) async {
    for (final raw in [
      '',
      'not-json',
      '{}',
      '["oops", {"t":"bullet_list","items":["bad"]}, {"t":"callout","blocks":[42]}]',
    ]) {
      await tester.pumpWidget(
        MaterialApp(
          key: ValueKey(raw),
          home: Scaffold(
            body: AstView(astJson: raw, assetLoader: _unusedLoader),
          ),
        ),
      );
      expect(tester.takeException(), isNull, reason: 'input: $raw');
    }
  });

  testWidgets('asset cache stays bounded to kAstAssetCacheMaxEntries', (
    tester,
  ) async {
    final loaded = <String>[];
    for (var i = 0; i < kAstAssetCacheMaxEntries + 5; i++) {
      final id = 'asset_$i';
      await tester.pumpWidget(
        MaterialApp(
          key: ValueKey(id),
          home: Scaffold(
            body: AstView(
              astJson: '[{"t":"asset_image","asset_id":"$id","alt":"$id"}]',
              assetLoader: (key) async {
                loaded.add(key);
                return kTestPngBytes;
              },
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
    }
    expect(astAssetCacheLength, kAstAssetCacheMaxEntries);
    expect(loaded.length, kAstAssetCacheMaxEntries + 5);

    // Re-requesting the evicted oldest entry reloads it.
    await tester.pumpWidget(
      MaterialApp(
        key: const ValueKey('recheck_oldest'),
        home: Scaffold(
          body: AstView(
            astJson: '[{"t":"asset_image","asset_id":"asset_0","alt":"0"}]',
            assetLoader: (key) async {
              loaded.add(key);
              return kTestPngBytes;
            },
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(loaded.last, 'asset_0');
    expect(loaded.length, kAstAssetCacheMaxEntries + 6);
    expect(astAssetCacheLength, kAstAssetCacheMaxEntries);
  });

  testWidgets('AstAssetCache enforces byte cap and scope isolation', (
    tester,
  ) async {
    final cache = AstAssetCache(maxEntries: 10, maxBytes: 12);
    var calls = 0;
    Future<Uint8List> loader(String id) async {
      calls++;
      return Uint8List(8);
    }

    await cache.load('a', loader, scope: 's1');
    await cache.load('b', loader, scope: 's1');
    expect(cache.length, 1);
    expect(cache.totalBytes, 8);
    expect(calls, 2);

    // Same assetId in another scope does not collide.
    await cache.load('b', loader, scope: 's2');
    expect(calls, 3);
    expect(cache.length, 1);

    // Dark-mode framing uses a white Container around Image.memory.
    await tester.pumpWidget(
      MaterialApp(
        theme: ThemeData.dark(useMaterial3: true),
        home: Scaffold(
          body: AstView(
            astJson: '[{"t":"asset_image","asset_id":"crop1","alt":"Crop"}]',
            assetCache: AstAssetCache(),
            assetLoader: (_) async => kTestPngBytes,
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    final frameFinder = find.ancestor(
      of: find.byType(Image),
      matching: find.byType(Container),
    );
    final box =
        tester.widget<Container>(frameFinder.first).decoration
            as BoxDecoration?;
    expect(box?.color, Colors.white);
    expect(tester.takeException(), isNull);
  });
}
