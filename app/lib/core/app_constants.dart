import 'dart:convert';

import 'package:material_ui/material_ui.dart';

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

String formatConfidenceLabel(String raw) => switch (raw) {
  'SURE' => 'Sure',
  'FIFTY' => '50-50',
  'GUESS' => 'Guess',
  _ => raw,
};

String formatSessionModeLabel(String raw) => switch (raw) {
  'DAILY_SPRINT' => 'Daily Sprint',
  'TOPIC_DRILL' => 'Topic Drill',
  'FULL_CBT' => 'Full CBT',
  'DETOX' => 'Detox Drill',
  _ => raw,
};

/// Decodes a JSON-encoded string user pref (e.g. `'"dark"'`), tolerating legacy
/// unquoted values such as `'dark'`.
String? decodeJsonStringPref(String? raw) {
  if (raw == null || raw.isEmpty) return null;
  try {
    final decoded = jsonDecode(raw);
    if (decoded is String) return decoded;
  } catch (_) {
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

/// Shared midnight-normalized date picker returning canonical `YYYY-MM-DD`.
Future<String?> pickGateExamDate(
  BuildContext context, {
  String? currentExamIso,
}) async {
  final now = DateTime.now();
  final firstDate = DateTime(now.year, now.month, now.day);
  final lastDate = DateTime(now.year + 2, now.month, now.day);
  final parsedCurrent = currentExamIso == null
      ? null
      : DateTime.tryParse(currentExamIso);
  final fallback = nextGateExamFallback(now);
  var initialDate = parsedCurrent ?? fallback;
  if (initialDate.isBefore(firstDate)) initialDate = firstDate;
  if (initialDate.isAfter(lastDate)) initialDate = lastDate;

  final picked = await showDatePicker(
    context: context,
    initialDate: initialDate,
    firstDate: firstDate,
    lastDate: lastDate,
    helpText: 'Select your GATE 2027 exam date',
  );
  if (picked == null) return null;
  return '${picked.year.toString().padLeft(4, '0')}-'
      '${picked.month.toString().padLeft(2, '0')}-'
      '${picked.day.toString().padLeft(2, '0')}';
}
