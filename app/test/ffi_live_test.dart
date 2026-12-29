import 'dart:convert';
import 'dart:io';

import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:grater/bridge/bridge.dart' as api;
import 'package:grater/bridge/frb_generated.dart';

String _relativeIso(int daysAhead) {
  final d = DateTime.now().toUtc().add(Duration(days: daysAhead));
  return '${d.year.toString().padLeft(4, '0')}-'
      '${d.month.toString().padLeft(2, '0')}-'
      '${d.day.toString().padLeft(2, '0')}';
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test(
    'live Dart <-> Rust full sprint, UTF-8 search, null marks, and restart',
    () async {
      final root = Directory.current.path;
      final so = '$root/../target/debug/libgate_ffi.so';
      final content = '$root/../out/content.db';
      final assetsPack = '$root/../out/assets.bin';
      if (!File(so).existsSync() ||
          !File(content).existsSync() ||
          !File(assetsPack).existsSync()) {
        return; // skip when native artifacts are absent (CI)
      }

      await RustLib.init(externalLibrary: ExternalLibrary.open(so));
      final tmp = await Directory.systemTemp.createTemp('grater_dart_ffi_');
      addTearDown(() => tmp.deleteSync(recursive: true));
      final userPath = '${tmp.path}/user.db';

      expect(
        await api.initEngine(
          userDbPath: userPath,
          contentDbPath: content,
          assetsPackPath: assetsPack,
          assetsPackOffset: 0,
          assetsPackLen: -1,
          deviceId: 'dev_dart_test',
          examDateIso: '',
        ),
        'ready',
      );
      expect(await api.getExamDate(), isNull);
      final examIso = _relativeIso(45);
      expect(await api.setExamDate(examDateIso: examIso), examIso);

      // Re-init with empty examDateIso -> restores saved pref and 0.90 ratchet.
      await api.initEngine(
        userDbPath: userPath,
        contentDbPath: content,
        assetsPackPath: assetsPack,
        assetsPackOffset: 0,
        assetsPackLen: -1,
        deviceId: 'dev_dart_test',
        examDateIso: '',
      );
      expect(await api.getExamDate(), examIso);

      final plan = await api.getDailyPlan(budgetMins: 30);
      expect(plan.items, isNotEmpty);
      expect(plan.targetRetention, closeTo(0.90, 1e-6));

      // Fetch first planned item, verify crop asset, and submit a real wrong answer.
      final firstId = plan.items.first.itemId;
      final detail = await api.getQuestionDetail(questionId: firstId);
      expect(detail.id, firstId);
      final blocks = jsonDecode(detail.promptAst) as List<dynamic>;
      final cropId =
          (blocks.firstWhere((b) => b['t'] == 'asset_image')
                  as Map<String, dynamic>)['asset_id']
              as String;
      final Uint8List bytes = await api.getAssetBytes(assetId: cropId);
      expect(String.fromCharCodes(bytes.sublist(0, 4)), 'RIFF');

      final wrongResp = switch (detail.qType) {
        'MCQ' => '{"mode":"mcq","idx":9}',
        'MSQ' => '{"mode":"msq","mask":0}',
        _ => '{"mode":"nat","value":999999999.0}',
      };
      final verdict = await api.submitAttempt(
        itemId: firstId,
        responseJson: wrongResp,
        confidenceStr: 'SURE',
        elapsedMs: BigInt.from(45000),
      );
      expect(verdict.isCorrect, isFalse);
      expect(verdict.falseMastery, isTrue);
      expect(verdict.fsrsRating, 1);
      await api.tagAttemptError(
        attemptId: verdict.attemptId,
        errorTag: 'CONCEPT_GAP',
      );

      final dash = await api.getDiagnostics(windowDays: 14);
      expect(dash.topRoi, isNotEmpty);
      expect(dash.calibration, isNotEmpty);

      final topicIds = await api.getTopicQuestionIds(
        topicId: 'coa.cache_mem',
        limit: 5,
      );
      expect(topicIds, isNotEmpty);

      // Multi-byte UTF-8 search query ("the" previously panicked on 105 rows).
      final hits = await api.searchOffline(query: 'the', limit: 10);
      expect(hits, isNotEmpty);

      // Concurrent calls through spawn_blocking + Mutex stay clean.
      final concurrent = await Future.wait([
        api.searchOffline(query: 'cache', limit: 5),
        api.getTopicTitles(),
        api.getDiagnostics(windowDays: 14),
      ]);
      expect((concurrent[0] as List).isNotEmpty, isTrue);

      // Legacy question with NULL marks decodes cleanly as null.
      final legacy = await api.getQuestionDetail(questionId: 'CS-1991-Q45');
      expect(legacy.marks, isNull);
      expect(legacy.gradeable, isFalse);

      // Human-readable titles come from content.topics (syllabus.yaml).
      final titles = await api.getTopicTitles();
      expect(titles.length, greaterThanOrEqualTo(54));
      expect(
        titles.firstWhere((t) => t.id == 'ga.verbal').title,
        'Verbal Aptitude',
      );
    },
  );
}
