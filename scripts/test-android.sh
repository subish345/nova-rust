#!/usr/bin/env bash
set -euo pipefail
adb install -r -t Nova-Android.apk
adb install -r -t apps/android/build/outputs/apk/androidTest/debug/Nova-debug-androidTest.apk
adb shell am instrument -w io.nova.music.dev.test/androidx.test.runner.AndroidJUnitRunner | tee android-test.log
grep -Eq '^OK \([1-9][0-9]* tests?\)' android-test.log
