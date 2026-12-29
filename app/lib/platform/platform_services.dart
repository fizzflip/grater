import 'package:shared_preferences/shared_preferences.dart';

export 'platform_services_stub.dart'
    if (dart.library.io) 'platform_services_io.dart';

/// Paths resolved for the local offline SQLite stores, assets pack, and device identifier.
class AppDbPaths {
  final String userDbPath;
  final String contentDbPath;
  final String assetsPackPath;
  final int assetsPackOffset;
  final int assetsPackLen;
  final bool contentDbBundledInPlace;
  final String deviceIdPrefix;

  const AppDbPaths({
    required this.userDbPath,
    required this.contentDbPath,
    String? assetsPackPath,
    this.assetsPackOffset = 0,
    this.assetsPackLen = -1,
    this.contentDbBundledInPlace = false,
    required this.deviceIdPrefix,
  }) : assetsPackPath = assetsPackPath ?? '';
}

/// Platform-agnostic interface for extracting the bundled content.db asset
/// (and locating uncompressed `assets.bin` for zero-copy `pread` in Rust).
abstract interface class ContentAssetExtractor {
  Future<void> ensureContentDbExtracted({
    required String contentDbPath,
    required SharedPreferences prefs,
  });

  Future<(String path, int offset, int length)?> resolveAssetsPackLocation() =>
      Future.value(null);
}

/// Platform-agnostic interface for haptics and offline sound effects.
abstract interface class FeedbackService {
  Future<void> tap();
  Future<void> success();
  Future<void> playSound(String name);
}

/// Platform-agnostic interface for lossless JSON backup export and import.
abstract interface class BackupStorage {
  /// Writes `json` to a user-selected location; returns `null` if cancelled.
  Future<String?> saveJsonBackup({
    required String fileName,
    required String json,
  });

  /// Prompts the user to pick a JSON backup file; returns `null` if cancelled.
  Future<String?> pickJsonBackup();
}

/// Bundle of platform-specific services injected via Riverpod so all screens
/// and unit/widget tests remain free of `dart:io` and `MethodChannel` globals.
class PlatformServices {
  final ContentAssetExtractor extractor;
  final FeedbackService feedback;
  final BackupStorage backupStorage;
  final Future<AppDbPaths> Function() resolveDbPaths;

  const PlatformServices({
    required this.extractor,
    required this.feedback,
    required this.backupStorage,
    required this.resolveDbPaths,
  });
}

/// Safe no-op feedback implementation for tests and non-IO platforms.
class NoopFeedbackService implements FeedbackService {
  const NoopFeedbackService();

  @override
  Future<void> tap() async {}

  @override
  Future<void> success() async {}

  @override
  Future<void> playSound(String name) async {}
}
