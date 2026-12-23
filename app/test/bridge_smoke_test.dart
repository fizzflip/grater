import 'package:flutter_test/flutter_test.dart';
import 'package:grater/bridge/api.dart' as api;

void main() {
  test('generated FRB bindings expose value DTOs and enums', () {
    const detail = api.QuestionDetailDto(
      id: 'CS-2026-S1-Q1',
      topicId: 'cn.tcp_sockets',
      qType: 'NAT',
      marks: 2,
      negMarks: 0,
      expectedSecs: 165,
      sourceLabel: 'GATE CS-2026-S1 Q1',
      year: 2026,
      answerSource: 'OFFICIAL',
      gradeable: true,
      deprecated2027: false,
      promptAst: '[]',
      solutionAst: '[]',
    );
    expect(detail.id, 'CS-2026-S1-Q1');
    expect(detail.gradeable, isTrue);
    expect(api.PlanBucketDto.decayRescue, isNotNull);
    expect(api.DetoxPrescriptionDto.speedLadder, isNotNull);
  });
}
