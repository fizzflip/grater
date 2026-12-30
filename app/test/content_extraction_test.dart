import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:grater/platform/platform_services_io.dart';
import 'package:grater/platform/sha256.dart';
import 'package:shared_preferences/shared_preferences.dart';

class _FakeAssetBundle extends CachingAssetBundle {
  final String manifestJson;
  final Uint8List contentBytes;
  int contentLoadCount = 0;

  _FakeAssetBundle({required this.manifestJson, required this.contentBytes});

  @override
  Future<ByteData> load(String key) async {
    if (key == 'assets/pack_manifest.json') {
      final bytes = Uint8List.fromList(utf8.encode(manifestJson));
      return ByteData.sublistView(bytes);
    }
    if (key == 'assets/content.db') {
      contentLoadCount++;
      return ByteData.sublistView(contentBytes);
    }
    throw StateError('Unexpected asset key: $key');
  }
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  const channel = MethodChannel('com.grater.grater/content_asset_test');
  final payload = Uint8List.fromList(utf8.encode('sqlite-db-bytes-1234'));
  final expectedSha = sha256Hex(payload);
  final manifestJson = jsonEncode({
    'db_sha256': expectedSha,
    'db_bytes': payload.length,
  });

  late Directory tmpDir;

  setUp(() async {
    tmpDir = await Directory.systemTemp.createTemp('grater_extract_test_');
    SharedPreferences.setMockInitialValues({});
  });

  tearDown(() async {
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(channel, null);
    if (tmpDir.existsSync()) tmpDir.deleteSync(recursive: true);
  });

  test(
    'cold Android extraction passes sha/bytes, renames staged, saves prefs',
    () async {
      final prefs = await SharedPreferences.getInstance();
      final contentDb = File('${tmpDir.path}/content.db');
      final bundle = _FakeAssetBundle(
        manifestJson: manifestJson,
        contentBytes: payload,
      );
      Map<dynamic, dynamic>? capturedArgs;
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(channel, (call) async {
            expect(call.method, 'extractContentDb');
            capturedArgs = call.arguments as Map<dynamic, dynamic>;
            final staged = File('${contentDb.path}.tmp');
            await staged.writeAsBytes(payload, flush: true);
            return staged.path;
          });

      await ensureContentDbExtracted(
        contentDb,
        prefs,
        bundle: bundle,
        channel: channel,
        useAndroidChannel: true,
      );

      expect(capturedArgs?['destPath'], contentDb.path);
      expect(capturedArgs?['expectedBytes'], payload.length);
      expect(capturedArgs?['expectedSha256'], expectedSha);
      expect(bundle.contentLoadCount, 0);
      expect(contentDb.existsSync(), isTrue);
      expect(contentDb.readAsBytesSync(), payload);
      expect(File('${contentDb.path}.tmp').existsSync(), isFalse);
      expect(prefs.getString('content_db_sha256'), expectedSha);
      expect(prefs.getInt('content_db_bytes'), payload.length);
    },
  );

  test(
    'warm launch skips extraction when sha256 and file size match',
    () async {
      SharedPreferences.setMockInitialValues({
        'content_db_sha256': expectedSha,
        'content_db_bytes': payload.length,
      });
      final prefs = await SharedPreferences.getInstance();
      final contentDb = File('${tmpDir.path}/content.db')
        ..writeAsBytesSync(payload);
      final bundle = _FakeAssetBundle(
        manifestJson: manifestJson,
        contentBytes: payload,
      );
      var channelCalls = 0;
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(channel, (_) async {
            channelCalls++;
            return null;
          });

      await ensureContentDbExtracted(
        contentDb,
        prefs,
        bundle: bundle,
        channel: channel,
        useAndroidChannel: true,
      );

      expect(channelCalls, 0);
      expect(bundle.contentLoadCount, 0);
    },
  );

  test(
    'truncated existing db forces re-extraction even when prefs match',
    () async {
      SharedPreferences.setMockInitialValues({
        'content_db_sha256': expectedSha,
        'content_db_bytes': payload.length,
      });
      final prefs = await SharedPreferences.getInstance();
      final contentDb = File('${tmpDir.path}/content.db')
        ..writeAsBytesSync(const [1, 2, 3]);
      final bundle = _FakeAssetBundle(
        manifestJson: manifestJson,
        contentBytes: payload,
      );

      await ensureContentDbExtracted(
        contentDb,
        prefs,
        bundle: bundle,
        channel: channel,
        useAndroidChannel: false,
      );

      expect(bundle.contentLoadCount, 1);
      expect(contentDb.readAsBytesSync(), payload);
    },
  );

  test('null channel result falls back cleanly to rootBundle load', () async {
    final prefs = await SharedPreferences.getInstance();
    final contentDb = File('${tmpDir.path}/content.db');
    final bundle = _FakeAssetBundle(
      manifestJson: manifestJson,
      contentBytes: payload,
    );
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(channel, (_) async => null);

    await ensureContentDbExtracted(
      contentDb,
      prefs,
      bundle: bundle,
      channel: channel,
      useAndroidChannel: true,
    );

    expect(bundle.contentLoadCount, 1);
    expect(contentDb.readAsBytesSync(), payload);
  });

  test(
    'size mismatch deletes tmp and leaves existing content.db untouched',
    () async {
      final prefs = await SharedPreferences.getInstance();
      final oldBytes = utf8.encode('old-good-db');
      final contentDb = File('${tmpDir.path}/content.db')
        ..writeAsBytesSync(oldBytes);
      final bundle = _FakeAssetBundle(
        manifestJson: manifestJson,
        contentBytes: payload,
      );
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(channel, (_) async {
            final staged = File('${contentDb.path}.tmp')
              ..writeAsBytesSync(const [9, 8, 7]);
            return staged.path;
          });

      await expectLater(
        ensureContentDbExtracted(
          contentDb,
          prefs,
          bundle: bundle,
          channel: channel,
          useAndroidChannel: true,
        ),
        throwsA(isA<StateError>()),
      );
      expect(File('${contentDb.path}.tmp').existsSync(), isFalse);
      expect(contentDb.readAsBytesSync(), oldBytes);
    },
  );

  test(
    'PlatformException propagates and cleans up leftover tmp file',
    () async {
      final prefs = await SharedPreferences.getInstance();
      final contentDb = File('${tmpDir.path}/content.db');
      final bundle = _FakeAssetBundle(
        manifestJson: manifestJson,
        contentBytes: payload,
      );
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(channel, (_) async {
            File('${contentDb.path}.tmp').writeAsBytesSync(const [1, 2]);
            throw PlatformException(
              code: 'SHA_MISMATCH',
              message: 'corrupt asset',
            );
          });

      await expectLater(
        ensureContentDbExtracted(
          contentDb,
          prefs,
          bundle: bundle,
          channel: channel,
          useAndroidChannel: true,
        ),
        throwsA(isA<PlatformException>()),
      );
      expect(File('${contentDb.path}.tmp').existsSync(), isFalse);
      expect(contentDb.existsSync(), isFalse);
    },
  );

  test(
    'desktop bundledAssetFile stream-copies without calling rootBundle.load',
    () async {
      final prefs = await SharedPreferences.getInstance();
      final src = File('${tmpDir.path}/bundled_content.db')
        ..writeAsBytesSync(payload);
      final contentDb = File('${tmpDir.path}/content.db');
      final bundle = _FakeAssetBundle(
        manifestJson: manifestJson,
        contentBytes: payload,
      );

      await ensureContentDbExtracted(
        contentDb,
        prefs,
        bundle: bundle,
        channel: channel,
        useAndroidChannel: false,
        bundledAssetFile: src,
      );

      expect(bundle.contentLoadCount, 0);
      expect(contentDb.readAsBytesSync(), payload);
      expect(prefs.getString('content_db_sha256'), expectedSha);
      expect(prefs.getInt('content_db_bytes'), payload.length);
    },
  );

  test('Sha256Sink matches FIPS 180-4 test vectors', () {
    expect(
      sha256Hex(const []),
      'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855',
    );
    expect(
      sha256Hex(utf8.encode('abc')),
      'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad',
    );
    expect(
      sha256Hex(
        utf8.encode(
          'abcdefghbcdefghicdefghijdefghijkefghijklfghijklmghijklmnhijklmno'
          'ijklmnopjklmnopqklmnopqrlmnopqrsmnopqrstnopqrstu',
        ),
      ),
      'cf5b16a778af8380036ce59e7b0492370b249b11e8f07a51afac45037afee9d1',
    );
  });

  test(
    'desktop bundledAssetFile rejects SHA-256 mismatch and deletes tmp file',
    () async {
      final prefs = await SharedPreferences.getInstance();
      final corrupt = Uint8List.fromList(utf8.encode('corrupt-db-bytes-999'));
      final src = File('${tmpDir.path}/corrupt_content.db')
        ..writeAsBytesSync(corrupt);
      final contentDb = File('${tmpDir.path}/content.db');
      final bundle = _FakeAssetBundle(
        manifestJson: manifestJson,
        contentBytes: payload,
      );

      await expectLater(
        ensureContentDbExtracted(
          contentDb,
          prefs,
          bundle: bundle,
          channel: channel,
          useAndroidChannel: false,
          bundledAssetFile: src,
        ),
        throwsA(isA<StateError>()),
      );
      expect(File('${contentDb.path}.tmp').existsSync(), isFalse);
      expect(contentDb.existsSync(), isFalse);
    },
  );
}
