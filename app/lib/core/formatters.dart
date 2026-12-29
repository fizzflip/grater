/// Pure non-UI formatting helpers shared across screens and widgets.
library;

import 'app_constants.dart';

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

String formatClock(Duration d) {
  final m = d.inMinutes.toString().padLeft(2, '0');
  final s = (d.inSeconds % 60).toString().padLeft(2, '0');
  return '$m:$s';
}

String formatElapsedMs(int ms) => formatClock(Duration(milliseconds: ms));

String formatSignedMarks(double value, {int decimals = 2}) =>
    '${value >= 0 ? '+' : ''}${value.toStringAsFixed(decimals)}';

String formatRelativeDate(int ms) {
  final then = DateTime.fromMillisecondsSinceEpoch(ms);
  final now = DateTime.now();
  final days = DateTime.utc(
    now.year,
    now.month,
    now.day,
  ).difference(DateTime.utc(then.year, then.month, then.day)).inDays;
  final time =
      '${then.hour.toString().padLeft(2, '0')}:${then.minute.toString().padLeft(2, '0')}';
  if (days == 0) return 'Today · $time';
  if (days == 1) return 'Yesterday · $time';
  return '${then.day} ${_monthShort(then.month)} · $time';
}

String _monthShort(int m) => const [
  '',
  'Jan',
  'Feb',
  'Mar',
  'Apr',
  'May',
  'Jun',
  'Jul',
  'Aug',
  'Sep',
  'Oct',
  'Nov',
  'Dec',
][m];

String answerSourceLabel(String raw) => switch (raw) {
  'OFFICIAL' => 'OFFICIAL',
  'DERIVED' => 'DERIVED',
  'DISCREPANCY' => 'DISPUTED',
  'EXCLUDED' => 'EXCLUDED',
  _ => raw,
};

String qTypeLabel(String qType) => switch (qType) {
  'MSQ' => 'Select all that apply',
  'NAT' => 'Numeric Answer',
  _ => '',
};

/// Formats a local calendar date as canonical `YYYY-MM-DD`.
String formatIsoDate(DateTime date) =>
    '${date.year.toString().padLeft(4, '0')}-'
    '${date.month.toString().padLeft(2, '0')}-'
    '${date.day.toString().padLeft(2, '0')}';

/// Estimated questions per day at the default 5 minutes/question pace.
int estimatedQuestionsPerDay(int budgetMins) => (budgetMins / 5).round();

/// Human-readable domain title derived from `kSubjectOptions` (single source of truth).
String formatDomainLabel(String domain) {
  for (final (code, title, _) in kSubjectOptions) {
    if (code == domain) return title;
  }
  return domain.toUpperCase();
}
