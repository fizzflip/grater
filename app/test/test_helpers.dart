import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:grater/bridge/bridge.dart' as rust_api;
import 'package:grater/core/formatters.dart';
import 'package:grater/state/providers.dart';
import 'package:material_ui/material_ui.dart';

import 'fake_bridge.dart';

rust_api.QuestionDetailDto makeQuestion({
  required String id,
  String topicId = 'coa.cache_mem',
  String qType = 'MCQ',
  int? marks = 2,
  double? negMarks,
  int expectedSecs = 165,
  String? sourceLabel,
  int year = 2025,
  String answerSource = 'OFFICIAL',
  bool gradeable = true,
  bool deprecated2027 = false,
  String? promptAst,
  String? optionsJson,
  String? solutionAst,
}) => rust_api.QuestionDetailDto(
  id: id,
  topicId: topicId,
  qType: qType,
  marks: marks,
  negMarks: negMarks ?? (qType == 'MCQ' ? -0.6667 : 0),
  expectedSecs: expectedSecs,
  sourceLabel: sourceLabel ?? 'GATE $id',
  year: year,
  answerSource: answerSource,
  gradeable: gradeable,
  deprecated2027: deprecated2027,
  promptAst:
      promptAst ??
      '[{"t":"paragraph","inlines":[{"t":"text","v":"Prompt for $id"}]}]',
  optionsJson: optionsJson,
  solutionAst:
      solutionAst ??
      '[{"t":"paragraph","inlines":[{"t":"text","v":"Solution for $id"}]}]',
);

void setViewport(
  WidgetTester tester,
  Size size, {
  double devicePixelRatio = 1.0,
}) {
  tester.view.physicalSize = size;
  tester.view.devicePixelRatio = devicePixelRatio;
  addTearDown(tester.view.reset);
}

String isoOffsetDays(int delta) =>
    formatIsoDate(DateTime.now().add(Duration(days: delta)));

Future<ProviderContainer> pumpGrater(
  WidgetTester tester,
  Widget child, {
  FakeGraterBridge? bridge,
  ProviderContainer? container,
  bool wrapMaterialApp = true,
  bool settle = true,
}) async {
  final c =
      container ??
      ProviderContainer(
        overrides: [
          if (bridge != null) bridgeProvider.overrideWithValue(bridge),
        ],
      );
  if (container == null) addTearDown(c.dispose);
  await tester.pumpWidget(
    UncontrolledProviderScope(
      container: c,
      child: wrapMaterialApp ? MaterialApp(home: child) : child,
    ),
  );
  if (settle) await tester.pumpAndSettle();
  return c;
}
