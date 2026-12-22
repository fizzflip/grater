import 'package:flutter/material.dart';

/// TODO(T7): cropped question image + paraphrase text, MCQ/MSQ/NAT input,
/// confidence tag, verdict, 1-tap error tag, hint, worked solution.
class SprintRunnerScreen extends StatelessWidget {
  final List<String> questionIds;
  const SprintRunnerScreen({super.key, required this.questionIds});

  @override
  Widget build(BuildContext context) => Scaffold(
        body: Center(
          child: Text('Sprint (T7): ${questionIds.length} questions'),
        ),
      );
}
