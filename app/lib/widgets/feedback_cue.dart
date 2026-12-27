import '../platform/platform_services.dart';

/// Local-only feedback helper routed through injectable [FeedbackService].
class FeedbackCue {
  static Future<void> tap({
    required FeedbackService service,
    required bool haptics,
    required bool sound,
  }) async {
    if (haptics) await service.tap();
    if (sound) await service.playSound('tap');
  }

  static Future<void> success({
    required FeedbackService service,
    required bool haptics,
    required bool sound,
  }) async {
    if (haptics) await service.success();
    if (sound) await service.playSound('success');
  }
}
