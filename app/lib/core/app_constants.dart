import 'dart:convert';

/// Shared root-cause tags across Sprint, Answer Review, and Mistakes & History.
const kErrorTags = [
  ('CONCEPT_GAP', 'Concept'),
  ('FORGOT_FORMULA', 'Formula'),
  ('SILLY_CALC', 'Calc'),
  ('MISREAD', 'Misread'),
  ('MSQ_PARTIAL', 'MSQ-1'),
  ('TIME_PRESSURE', 'Time'),
];

/// Daily study budget choices (minutes).
const kBudgetOptions = [30, 60, 90, 120];

/// Syllabus domains aligned 1:1 with `content_repo/syllabus.yaml`.
const kSubjectOptions = [
  ('coa', 'COA', 'Cache, pipelining, ISA'),
  ('os', 'Operating Systems', 'Sync, deadlocks, paging'),
  ('alg', 'Algorithms', 'DP, graphs, recurrences'),
  ('db', 'DBMS', 'SQL, B+ trees, serializability'),
  ('cn', 'Computer Networks', 'TCP, routing, subnetting'),
  ('toc', 'TOC', 'DFA, CFG, decidability'),
  ('cd', 'Compiler Design', 'Parsing, SDT, optimization'),
  ('pds', 'Prog. & Data Structures', 'C pointers, trees, heaps'),
  ('dl', 'Digital Logic', 'Boolean, K-map, sequential'),
  ('em', 'Eng. & Discrete Math', 'Logic, combinatorics, linear'),
  ('ga', 'General Aptitude', 'Quant, verbal, spatial'),
];

/// Corpus display metadata constants (single source of truth across UI).
const kCorpusYearsLabel = '1991–2026';
const kCorpusQuestionCountLabel = '3,406';
const kCorpusPackSizeLabel = '61.3 MB (58.5 MiB)';
const kCorpusSummaryLabel =
    '$kCorpusYearsLabel · $kCorpusQuestionCountLabel questions · $kCorpusPackSizeLabel';
const kCorpusSearchEmptyLabel =
    'Type keywords to search all $kCorpusQuestionCountLabel questions offline.';

/// Decodes a JSON-encoded string user pref (e.g. `'"dark"'`), tolerating legacy
/// unquoted values such as `'dark'`.
String? decodeJsonStringPref(String? raw) {
  if (raw == null || raw.isEmpty) return null;
  try {
    final decoded = jsonDecode(raw);
    if (decoded is String) return decoded;
  } on FormatException {
    // Fall back to raw value for legacy unquoted prefs.
  }
  return raw;
}

/// First Saturday of the next upcoming February (GATE CS exam window).
DateTime nextGateExamFallback(DateTime now) {
  final year = now.month <= 2 ? now.year : now.year + 1;
  final feb1 = DateTime(year, 2, 1);
  final offset = (DateTime.saturday - feb1.weekday + 7) % 7;
  var candidate = DateTime(year, 2, 1 + offset);
  if (!candidate.isAfter(DateTime(now.year, now.month, now.day))) {
    final nextFeb1 = DateTime(year + 1, 2, 1);
    final nextOffset = (DateTime.saturday - nextFeb1.weekday + 7) % 7;
    candidate = DateTime(year + 1, 2, 1 + nextOffset);
  }
  return candidate;
}
