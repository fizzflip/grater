import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:grater/main.dart';

void main() {
  testWidgets('AppShell shows 3 tabs and renders without native init',
      (tester) async {
    await tester.pumpWidget(const ProviderScope(child: GraterApp()));
    await tester.pump();
    expect(find.byType(NavigationBar), findsOneWidget);
    expect(find.text('Today'), findsOneWidget);
    expect(find.text('Sprint'), findsOneWidget);
    expect(find.text('Analytics'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });
}
