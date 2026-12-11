import 'package:flutter_test/flutter_test.dart';
import 'package:rc_mobile/models/app_state.dart';

void main() {
  test('formatDeviceId groups 9-digit IDs into 3x3 blocks', () {
    expect(formatDeviceId('123456789'), '123 456 789');
    expect(formatDeviceId('123-456-789'), '123 456 789');
  });

  test('formatDurationSec formats seconds, minutes and hours', () {
    expect(formatDurationSec(42), '42s');
    expect(formatDurationSec(125), '2m 5s');
    expect(formatDurationSec(3665), '1h 1m');
  });
}
