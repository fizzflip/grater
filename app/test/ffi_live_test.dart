import 'dart:convert';
import 'dart:io';

import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:grater/bridge/api.dart' as api;
import 'package:grater/bridge/frb_generated.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test('live Dart <-> Rust full sprint loop', () async {
    final root = Directory.current.path;
    final so = '$root/../target/debug/libgate_ffi.so';
    final content = '$root/../out/content.db';
    if (!File(so).existsSync() || !File(content).existsSync()) {
      return; // skip when native artifacts are absent (CI)
    }

    await RustLib.init(externalLibrary: ExternalLibrary.open(so));
    final tmp = await Directory.systemTemp.createTemp('grater_dart_ffi_');
    addTearDown(() => tmp.deleteSync(recursive: true));

    expect(
      await api.initEngine(
        userDbPath: '${tmp.path}/user.db',
        contentDbPath: content,
        deviceId: 'dev_dart_test',
        examDateIso: '',
      ),
      'ready',
    );
    expect(await api.getExamDate(), isNull);
    expect(await api.setExamDate(examDateIso: '2027-02-21'), '2027-02-21');

    final plan = await api.getDailyPlan(budgetMins: 30);
    expect(plan.items, isNotEmpty);
    expect(plan.targetRetention, greaterThanOrEqualTo(0.88));

    final firstId = plan.items.first.itemId;
    final detail = await api.getQuestionDetail(questionId: firstId);
    expect(detail.id, firstId);
    final blocks = jsonDecode(detail.promptAst) as List<dynamic>;
    final cropId = (blocks.firstWhere((b) => b['t'] == 'asset_image')
        as Map<String, dynamic>)['asset_id'] as String;
    final (_, Uint8List bytes) = await api.getAssetBytes(assetId: cropId);
    expect(String.fromCharCodes(bytes.sublist(0, 4)), 'RIFF');

    final verdict = await api.submitAttempt(
      itemId: firstId,
      responseJson: '{"mode":"skipped"}',
      confidenceStr: 'SURE',
      elapsedMs: BigInt.from(0),
    );
    expect(verdict.fsrsRating, 1);
    await api.tagAttemptError(
        attemptId: verdict.attemptId, errorTag: 'CONCEPT_GAP');

    final dash = await api.getDiagnostics(windowDays: 14);
    expect(dash.topRoi, isNotEmpty);
  });
}
