import 'package:shared_preferences/shared_preferences.dart';

import 'platform_services.dart';

class _StubContentAssetExtractor implements ContentAssetExtractor {
  const _StubContentAssetExtractor();

  @override
  Future<void> ensureContentDbExtracted({
    required String contentDbPath,
    required SharedPreferences prefs,
  }) async {
    throw UnsupportedError(
      'Local SQLite extraction requires a dart:io platform.',
    );
  }

  @override
  Future<(String path, int offset, int length)?>
  resolveAssetsPackLocation() async => null;
}

class _StubBackupStorage implements BackupStorage {
  const _StubBackupStorage();

  @override
  Future<String?> saveJsonBackup({
    required String fileName,
    required String json,
  }) async {
    throw UnsupportedError('Local file backup requires a dart:io platform.');
  }

  @override
  Future<String?> pickJsonBackup() async {
    throw UnsupportedError('Local file import requires a dart:io platform.');
  }
}

PlatformServices createDefaultPlatformServices() => PlatformServices(
  extractor: const _StubContentAssetExtractor(),
  feedback: const NoopFeedbackService(),
  backupStorage: const _StubBackupStorage(),
  resolveDbPaths: () async =>
      throw UnsupportedError('Local SQLite paths require a dart:io platform.'),
);
