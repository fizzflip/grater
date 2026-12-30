import 'dart:convert';
import 'dart:io';

import 'package:file_selector/file_selector.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:path_provider/path_provider.dart';
import 'package:shared_preferences/shared_preferences.dart';

import 'platform_services.dart';
import 'sha256.dart';

const _contentShaPrefKey = 'content_db_sha256';
const _contentLenPrefKey = 'content_db_bytes';
const _contentChannel = MethodChannel('com.grater.grater/content_asset');
const _audioChannel = MethodChannel('com.grater.grater/audio');
const _backupChannel = MethodChannel('com.grater.grater/backup');
const _maxImportBytes = 64 * 1024 * 1024;
const _jsonTypeGroup = XTypeGroup(
  label: 'JSON backups',
  extensions: ['json'],
  mimeTypes: [
    'application/json',
    'text/json',
    'text/plain',
    'application/octet-stream',
  ],
);

void _tryDelete(File? file) {
  if (file == null) return;
  try {
    if (file.existsSync()) file.deleteSync();
  } on FileSystemException {
    // Best-effort cleanup; never mask the original extraction error.
  }
}

String? _desktopFlutterAssetsDir() {
  if (!Platform.isLinux && !Platform.isWindows) return null;
  final sep = Platform.pathSeparator;
  final exeDir = File(Platform.resolvedExecutable).parent.path;
  return '$exeDir${sep}data${sep}flutter_assets${sep}assets';
}

Future<String?> _safeDocumentsDirPath() async {
  try {
    final docsDir = await getApplicationDocumentsDirectory();
    if (!docsDir.existsSync()) {
      await docsDir.create(recursive: true);
    }
    return docsDir.path;
  } on Object {
    return null;
  }
}

/// Streams the bundled asset to `<contentDb>.tmp` via Android's AssetManager
/// or desktop's on-disk flutter_assets copy (constant RAM + SHA-256); falls back
/// to rootBundle.load when neither is available (e.g. tests or Android debug).
Future<(File, int, String?)> _stageContentDb(
  File contentDb, {
  required AssetBundle bundle,
  required MethodChannel channel,
  required bool useAndroidChannel,
  required File? desktopAssetFile,
  required int? expectedBytes,
  required String? expectedSha,
}) async {
  final tmpFile = File('${contentDb.path}.tmp');
  _tryDelete(tmpFile);
  if (useAndroidChannel) {
    final staged = await channel.invokeMethod<String>('extractContentDb', {
      'destPath': contentDb.path,
      'expectedBytes': ?expectedBytes,
      'expectedSha256': ?expectedSha,
    });
    if (staged != null) {
      final stagedFile = File(staged);
      // Native ContentAssetChannel verifies SHA-256 in the same streaming pass.
      return (stagedFile, stagedFile.lengthSync(), expectedSha);
    }
  }
  if (desktopAssetFile != null && desktopAssetFile.existsSync()) {
    final digest = Sha256Sink();
    final sink = tmpFile.openWrite();
    var total = 0;
    try {
      await for (final chunk in desktopAssetFile.openRead()) {
        sink.add(chunk);
        digest.add(chunk);
        total += chunk.length;
      }
      await sink.flush();
    } finally {
      await sink.close();
    }
    return (tmpFile, total, digest.finalizeHex());
  }
  final data = await bundle.load('assets/content.db');
  final bundled = data.buffer.asUint8List(
    data.offsetInBytes,
    data.lengthInBytes,
  );
  final digest = sha256Hex(bundled);
  await tmpFile.writeAsBytes(bundled, flush: true);
  return (tmpFile, bundled.length, digest);
}

/// Extracts `assets/content.db` when missing or stale vs `pack_manifest.json`.
@visibleForTesting
Future<void> ensureContentDbExtracted(
  File contentDb,
  SharedPreferences prefs, {
  AssetBundle? bundle,
  MethodChannel? channel,
  bool? useAndroidChannel,
  File? bundledAssetFile,
}) => _extractContentDb(
  contentDb,
  prefs,
  bundle: bundle,
  channel: channel,
  useAndroidChannel: useAndroidChannel,
  bundledAssetFile: bundledAssetFile,
);

Future<void> _extractContentDb(
  File contentDb,
  SharedPreferences prefs, {
  AssetBundle? bundle,
  MethodChannel? channel,
  bool? useAndroidChannel,
  File? bundledAssetFile,
}) async {
  final assetBundle = bundle ?? rootBundle;
  final manifestRaw = await assetBundle.loadString('assets/pack_manifest.json');
  final manifest = jsonDecode(manifestRaw) as Map<String, dynamic>;
  final expectedSha = manifest['db_sha256'] as String?;
  final expectedBytes = (manifest['db_bytes'] as num?)?.toInt();

  final alreadyCurrent =
      contentDb.existsSync() &&
      expectedSha != null &&
      expectedBytes != null &&
      prefs.getString(_contentShaPrefKey) == expectedSha &&
      prefs.getInt(_contentLenPrefKey) == expectedBytes &&
      contentDb.lengthSync() == expectedBytes;
  if (alreadyCurrent) return;

  await contentDb.parent.create(recursive: true);
  final tmpFile = File('${contentDb.path}.tmp');
  final desktopAssetsDir = _desktopFlutterAssetsDir();
  final desktopAsset =
      bundledAssetFile ??
      (desktopAssetsDir != null
          ? File('$desktopAssetsDir${Platform.pathSeparator}content.db')
          : null);
  File? stagedFile;
  var renamed = false;
  try {
    final (file, stagedBytes, stagedSha) = await _stageContentDb(
      contentDb,
      bundle: assetBundle,
      channel: channel ?? _contentChannel,
      useAndroidChannel: useAndroidChannel ?? Platform.isAndroid,
      desktopAssetFile: desktopAsset,
      expectedBytes: expectedBytes,
      expectedSha: expectedSha,
    );
    stagedFile = file;
    if (expectedBytes != null && stagedBytes != expectedBytes) {
      _tryDelete(stagedFile);
      throw StateError('Extracted content.db size mismatch');
    }
    if (expectedSha != null &&
        stagedSha != null &&
        stagedSha.toLowerCase() != expectedSha.toLowerCase()) {
      _tryDelete(stagedFile);
      throw StateError(
        'Extracted content.db SHA-256 mismatch: expected $expectedSha, got $stagedSha',
      );
    }
    await stagedFile.rename(contentDb.path);
    renamed = true;

    if (expectedSha != null) {
      await prefs.setString(_contentShaPrefKey, expectedSha);
    }
    await prefs.setInt(_contentLenPrefKey, stagedBytes);
  } catch (_) {
    if (!renamed) {
      _tryDelete(stagedFile);
      _tryDelete(tmpFile);
    }
    rethrow;
  }
}

class _IoContentAssetExtractor implements ContentAssetExtractor {
  const _IoContentAssetExtractor();

  @override
  Future<void> ensureContentDbExtracted({
    required String contentDbPath,
    required SharedPreferences prefs,
  }) => _extractContentDb(File(contentDbPath), prefs);

  @override
  Future<(String path, int offset, int length)?>
  resolveAssetsPackLocation() async {
    final desktopAssetsDir = _desktopFlutterAssetsDir();
    if (desktopAssetsDir != null) {
      final path = '$desktopAssetsDir${Platform.pathSeparator}assets.bin';
      if (File(path).existsSync()) return (path, 0, -1);
      return null;
    }
    if (!Platform.isAndroid) return null;
    final map = await _contentChannel.invokeMapMethod<String, dynamic>(
      'getAssetsPackLocation',
    );
    if (map == null) return null;
    final path = map['path'] as String?;
    final offset = (map['offset'] as num?)?.toInt();
    final length = (map['length'] as num?)?.toInt();
    if (path == null || offset == null || length == null) return null;
    return (path, offset, length);
  }
}

class _IoFeedbackService implements FeedbackService {
  const _IoFeedbackService();

  @override
  Future<void> tap() => HapticFeedback.selectionClick();

  @override
  Future<void> success() => HapticFeedback.mediumImpact();

  @override
  Future<void> playSound(String name) async {
    if (!Platform.isAndroid) return;
    try {
      await _audioChannel.invokeMethod<void>('play', {'name': name});
    } on PlatformException catch (e) {
      if (kDebugMode) {
        debugPrint('AudioChannel play($name) failed: ${e.code} ${e.message}');
      }
    } on MissingPluginException {
      // No native audio channel registered (e.g. desktop / headless test runner).
    }
  }
}

class _IoBackupStorage implements BackupStorage {
  const _IoBackupStorage();

  @override
  Future<String> createTempExportPath({required String fileName}) async {
    final sep = Platform.pathSeparator;
    final tmpDir = await getTemporaryDirectory();
    if (!tmpDir.existsSync()) {
      await tmpDir.create(recursive: true);
    }
    return '${tmpDir.path}${sep}export-${DateTime.now().microsecondsSinceEpoch}-$fileName';
  }

  @override
  Future<void> deleteTempFile(String path) async {
    _tryDelete(File(path));
  }

  @override
  Future<String?> saveBackupFile({
    required String fileName,
    required String sourcePath,
  }) async {
    if (Platform.isAndroid) {
      return _backupChannel.invokeMethod<String>('saveFile', {
        'fileName': fileName,
        'sourcePath': sourcePath,
      });
    }
    final initialDir = await _safeDocumentsDirPath();
    final loc = await getSaveLocation(
      suggestedName: fileName,
      initialDirectory: initialDir,
      acceptedTypeGroups: const [_jsonTypeGroup],
    );
    if (loc == null) return null;
    final src = File(sourcePath);
    final dst = File(loc.path);
    await dst.parent.create(recursive: true);
    final tmp = File('${dst.path}.tmp');
    try {
      final sink = tmp.openWrite();
      try {
        await sink.addStream(src.openRead());
        await sink.flush();
      } finally {
        await sink.close();
      }
      await tmp.rename(dst.path);
      return dst.path;
    } catch (_) {
      _tryDelete(tmp);
      rethrow;
    }
  }

  @override
  Future<PickedBackupFile?> pickBackupFile() async {
    if (Platform.isAndroid) {
      final tempPath = await _backupChannel.invokeMethod<String>('openFile');
      if (tempPath == null || tempPath.isEmpty) return null;
      return (path: tempPath, isTemp: true);
    }
    final initialDir = await _safeDocumentsDirPath();
    final xfile = await openFile(
      initialDirectory: initialDir,
      acceptedTypeGroups: const [_jsonTypeGroup],
    );
    if (xfile == null) return null;
    final len = await xfile.length();
    if (len > _maxImportBytes) {
      throw const FormatException('Backup file exceeds 64 MiB limit');
    }
    return (path: xfile.path, isTemp: false);
  }
}

Future<AppDbPaths> _resolveIoDbPaths() async {
  final sep = Platform.pathSeparator;
  final supportDir = await getApplicationSupportDirectory();
  await supportDir.create(recursive: true);
  final flutterAssetsDir = _desktopFlutterAssetsDir();
  if (flutterAssetsDir != null) {
    final bundledDb = File('$flutterAssetsDir${sep}content.db');
    final bundledAssets = File('$flutterAssetsDir${sep}assets.bin');
    if (bundledDb.existsSync() && bundledAssets.existsSync()) {
      return AppDbPaths(
        userDbPath: '${supportDir.path}${sep}user_state.db',
        contentDbPath: bundledDb.path,
        assetsPackPath: bundledAssets.path,
        assetsPackOffset: 0,
        assetsPackLen: -1,
        contentDbBundledInPlace: true,
        deviceIdPrefix: 'dev_${Platform.operatingSystem}_',
      );
    }
  }
  return AppDbPaths(
    userDbPath: '${supportDir.path}${sep}user_state.db',
    contentDbPath: '${supportDir.path}${sep}content.db',
    assetsPackPath: '${supportDir.path}${sep}assets.bin',
    contentDbBundledInPlace: false,
    deviceIdPrefix: 'dev_${Platform.operatingSystem}_',
  );
}

PlatformServices createDefaultPlatformServices() => const PlatformServices(
  extractor: _IoContentAssetExtractor(),
  feedback: _IoFeedbackService(),
  backupStorage: _IoBackupStorage(),
  resolveDbPaths: _resolveIoDbPaths,
);
