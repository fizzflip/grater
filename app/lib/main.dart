import 'package:flutter/material.dart';

/// grater — GATE 2027 CS offline revision app.
///
/// TODO(T6/T7): RustLib.init(), extract bundled assets/content.db to app support
/// directory, persistent device_id, initEngine(examDateIso: '2027-02-07'),
/// responsive 3-tab shell (Today / Sprint / Analytics).
void main() {
  runApp(const GraterApp());
}

class GraterApp extends StatelessWidget {
  const GraterApp({super.key});

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: 'grater · GATE CS 2027',
      debugShowCheckedModeBanner: false,
      theme: ThemeData(colorSchemeSeed: Colors.indigo, useMaterial3: true),
      darkTheme: ThemeData(
        colorSchemeSeed: Colors.indigo,
        useMaterial3: true,
        brightness: Brightness.dark,
      ),
      home: const Scaffold(
        body: Center(child: Text('grater — initialized (T0)')),
      ),
    );
  }
}
