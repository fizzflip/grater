import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:grater/render/ast_renderer.dart';

void main() {
  testWidgets('renders paragraph with strong and code inline', (tester) async {
    const ast = '''
[
  {"t":"paragraph","inlines":[
    {"t":"text","v":"Hello "},
    {"t":"strong","children":[{"t":"text","v":"world"}]},
    {"t":"text","v":" in "},
    {"t":"inline_code","v":"C"}
  ]}
]
''';
    await tester.pumpWidget(
        const MaterialApp(home: Scaffold(body: AstView(astJson: ast))));
    expect(
      find.byWidgetPredicate(
        (w) => w is RichText && w.text.toPlainText().contains('Hello world in'),
      ),
      findsOneWidget,
    );
  });

  testWidgets('renders code block and bullet list', (tester) async {
    const ast = '''
[
  {"t":"code_block","lang":"c","code":"int main() { return 0; }"},
  {"t":"bullet_list","items":[[{"t":"text","v":"first"}],[{"t":"text","v":"second"}]]}
]
''';
    await tester.pumpWidget(
        const MaterialApp(home: Scaffold(body: AstView(astJson: ast))));
    expect(find.text('int main() { return 0; }'), findsOneWidget);
    expect(find.text('first'), findsOneWidget);
    expect(find.text('second'), findsOneWidget);
  });

  testWidgets('handles empty and malformed JSON gracefully', (tester) async {
    await tester.pumpWidget(
        const MaterialApp(home: Scaffold(body: AstView(astJson: 'not-json'))));
    expect(tester.takeException(), isNull);
  });
}
