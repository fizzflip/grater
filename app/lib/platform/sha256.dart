import 'dart:typed_data';

/// Minimal zero-dependency FIPS 180-4 streaming SHA-256 implementation.
/// Used to verify desktop and `rootBundle` fallback `content.db` staging in
/// constant memory without adding external package dependencies.
class Sha256Sink {
  static const List<int> _k = <int>[
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1,
    0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3,
    0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786,
    0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147,
    0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13,
    0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
    0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a,
    0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208,
    0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2, //
  ];

  int _h0 = 0x6a09e667;
  int _h1 = 0xbb67ae85;
  int _h2 = 0x3c6ef372;
  int _h3 = 0xa54ff53a;
  int _h4 = 0x510e527f;
  int _h5 = 0x9b05688c;
  int _h6 = 0x1f83d9ab;
  int _h7 = 0x5be0cd19;

  final Uint8List _block = Uint8List(64);
  final Uint32List _w = Uint32List(64);
  int _blockLen = 0;
  int _totalBytes = 0;
  bool _finalized = false;

  static int _rotr(int x, int n) => ((x >>> n) | (x << (32 - n))) & 0xffffffff;

  void add(List<int> data) {
    if (_finalized) {
      throw StateError('Sha256Sink already finalized');
    }
    var offset = 0;
    final len = data.length;
    _totalBytes += len;
    while (offset < len) {
      final take = (64 - _blockLen).clamp(0, len - offset);
      _block.setRange(_blockLen, _blockLen + take, data, offset);
      _blockLen += take;
      offset += take;
      if (_blockLen == 64) {
        _compress();
        _blockLen = 0;
      }
    }
  }

  void _compress() {
    final bd = ByteData.sublistView(_block);
    for (var i = 0; i < 16; i++) {
      _w[i] = bd.getUint32(i * 4, Endian.big);
    }
    for (var i = 16; i < 64; i++) {
      final x = _w[i - 15];
      final y = _w[i - 2];
      final s0 = _rotr(x, 7) ^ _rotr(x, 18) ^ (x >>> 3);
      final s1 = _rotr(y, 17) ^ _rotr(y, 19) ^ (y >>> 10);
      _w[i] = (_w[i - 16] + s0 + _w[i - 7] + s1) & 0xffffffff;
    }

    var a = _h0;
    var b = _h1;
    var c = _h2;
    var d = _h3;
    var e = _h4;
    var f = _h5;
    var g = _h6;
    var h = _h7;

    for (var i = 0; i < 64; i++) {
      final s1 = _rotr(e, 6) ^ _rotr(e, 11) ^ _rotr(e, 25);
      final ch = (e & f) ^ ((~e & 0xffffffff) & g);
      final temp1 = (h + s1 + ch + _k[i] + _w[i]) & 0xffffffff;
      final s0 = _rotr(a, 2) ^ _rotr(a, 13) ^ _rotr(a, 22);
      final maj = (a & b) ^ (a & c) ^ (b & c);
      final temp2 = (s0 + maj) & 0xffffffff;

      h = g;
      g = f;
      f = e;
      e = (d + temp1) & 0xffffffff;
      d = c;
      c = b;
      b = a;
      a = (temp1 + temp2) & 0xffffffff;
    }

    _h0 = (_h0 + a) & 0xffffffff;
    _h1 = (_h1 + b) & 0xffffffff;
    _h2 = (_h2 + c) & 0xffffffff;
    _h3 = (_h3 + d) & 0xffffffff;
    _h4 = (_h4 + e) & 0xffffffff;
    _h5 = (_h5 + f) & 0xffffffff;
    _h6 = (_h6 + g) & 0xffffffff;
    _h7 = (_h7 + h) & 0xffffffff;
  }

  String finalizeHex() {
    if (_finalized) {
      throw StateError('Sha256Sink already finalized');
    }
    _finalized = true;
    final bitLen = _totalBytes * 8;
    _block[_blockLen++] = 0x80;
    if (_blockLen > 56) {
      _block.fillRange(_blockLen, 64, 0);
      _compress();
      _blockLen = 0;
    }
    _block.fillRange(_blockLen, 56, 0);
    final hi = (bitLen ~/ 0x100000000) & 0xffffffff;
    final lo = bitLen & 0xffffffff;
    final bd = ByteData.sublistView(_block);
    bd.setUint32(56, hi, Endian.big);
    bd.setUint32(60, lo, Endian.big);
    _compress();

    String hex32(int v) => v.toRadixString(16).padLeft(8, '0');
    return '${hex32(_h0)}${hex32(_h1)}${hex32(_h2)}${hex32(_h3)}'
        '${hex32(_h4)}${hex32(_h5)}${hex32(_h6)}${hex32(_h7)}';
  }
}

/// Convenience helper for small in-memory payloads and tests.
String sha256Hex(List<int> bytes) {
  final sink = Sha256Sink();
  sink.add(bytes);
  return sink.finalizeHex();
}
