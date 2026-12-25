package org.halljoy.tests;

import android.app.Activity;
import android.app.Instrumentation;
import android.content.ContentResolver;
import android.content.ContentValues;
import android.provider.MediaStore;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.ActivityInfo;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.graphics.Bitmap;
import android.media.midi.MidiDevice;
import android.media.midi.MidiDeviceInfo;
import android.media.midi.MidiManager;
import android.media.midi.MidiOutputPort;
import android.media.midi.MidiReceiver;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.view.InputDevice;
import android.view.MotionEvent;
import android.view.PixelCopy;
import android.view.View;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import java.io.File;
import java.util.Arrays;
import java.util.concurrent.ArrayBlockingQueue;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicReference;
import java.util.function.BooleanSupplier;
import org.halljoy.android.HallJoyActivity;

// A separate instrumentation package for a disposable Android emulator.
// No instrumentation code, test keys or test activities enter the main APK.
public final class HallJoyChecks extends Instrumentation {
    private HallJoyActivity app;

    @Override public void onCreate(Bundle options) {
        super.onCreate(options);
        start();
    }

    private static void check(boolean ok, String message) {
        if (!ok) throw new AssertionError(message);
    }

    private void waitFor(BooleanSupplier ok, String name) {
        long end = SystemClock.uptimeMillis() + 24000L;
        while (!ok.getAsBoolean()) {
            check(SystemClock.uptimeMillis() < end, name);
            SystemClock.sleep(24);
        }
    }

    private void step(String value) {
        Bundle report = new Bundle();
        report.putString("halljoy", value);
        sendStatus(0, report);
    }

    private void rotate(int direction, int orientation) {
        runOnMainSync(() -> app.setRequestedOrientation(direction));
        waitFor(() -> app.getResources().getConfiguration().orientation == orientation, "rotation");
        waitForIdleSync();
        check(!app.isDestroyed(), "rotation replaced activity");
    }

    // Only copy HallJoy's own window. No capture is saved or sent anywhere.
    // TabChrome draws a capped two-pixel accent line under the active tab.
    private static final class Strip {
        int left, right, y;
        int panel;
        int[] sample;
        int screenX, screenY;
        float density;
        int status = -1;
        int width, height;

        void scan(Bitmap frame) {
            int[] row = new int[width];
            sample = new int[((width + 3) / 4) * ((height + 3) / 4)];
            int at = 0;
            for (int j = 0; j < height; j++) {
                frame.getPixels(row, 0, width, 0, j, width, 1);
                int start = 0;
                for (int x = 0; x < width; x++) {
                    int value = row[x];
                    if (((x | j) & 3) == 0) sample[at++] = value;
                    int r = (value >> 16) & 255, g = (value >> 8) & 255, b = value & 255;
                    if (Math.abs(r - 26) < 4 && Math.abs(g - 26) < 4 && Math.abs(b - 26) < 4) {
                        panel++;
                    }
                    if (Math.abs(r - 80) <= 8 && Math.abs(g - 160) <= 8 && b >= 245) {
                        if (x + 1 - start > right - left) {
                            left = start;
                            right = x + 1;
                            y = j;
                        }
                    } else {
                        start = x + 1;
                    }
                }
            }
        }

        int changesSince(Strip previous) {
            if (previous == null || width != previous.width || height != previous.height
                    || sample == null || previous.sample == null) return Integer.MAX_VALUE;
            int changed = 0;
            for (int i = 0; i < sample.length; i++) {
                if (sample[i] != previous.sample[i]) changed++;
            }
            return changed;
        }

        boolean contains(int x) {
            return left <= x && x < right;
        }

        @Override public String toString() {
            return width + "x" + height + " status=" + status + " pixels=" + panel
                    + " selected=" + left + ".." + right + " y=" + y
                    + " origin=" + screenX + "," + screenY + " density=" + density;
        }

        boolean stableSince(Strip previous) {
            return previous != null && previous.width == width && previous.height == height
                    && previous.left == left && previous.right == right && previous.y == y
                    && previous.screenX == screenX && previous.screenY == screenY;
        }
    }

    private Strip frame() throws Exception {
        Strip strip = new Strip();
        ArrayBlockingQueue<Integer> ready = new ArrayBlockingQueue<>(1);
        AtomicReference<Bitmap> frame = new AtomicReference<>();
        runOnMainSync(() -> {
            View view = app.getWindow().getDecorView();
            int[] xy = new int[2];
            view.getLocationOnScreen(xy);
            strip.screenX = xy[0];
            strip.screenY = xy[1];
            strip.density = view.getResources().getDisplayMetrics().density;
            strip.width = view.getWidth();
            strip.height = view.getHeight();
            if (!app.hasWindowFocus() || strip.width < 1 || strip.height < 1) return;
            Bitmap image = Bitmap.createBitmap(strip.width, strip.height, Bitmap.Config.ARGB_8888);
            frame.set(image);
            try {
                PixelCopy.request(app.getWindow(), image, ready::offer, new Handler(Looper.getMainLooper()));
            } catch (IllegalArgumentException notReady) {
                ready.offer(PixelCopy.ERROR_SOURCE_INVALID);
            }
        });
        Bitmap image = frame.get();
        if (image != null) {
            Integer status = ready.poll(12, TimeUnit.SECONDS);
            check(status != null, "window copy timeout");
            try {
                strip.status = status;
                if (status == PixelCopy.SUCCESS) strip.scan(image);
            } finally {
                image.recycle();
            }
        }
        return strip;
    }

    private Strip selected(int x, int excluded, String name) throws Exception {
        // Window focus and the new Configuration can arrive before the first
        // buffer at the new size. Never tap a transient or animated layout.
        long end = SystemClock.uptimeMillis() + 12000L;
        Strip previous = null;
        Strip last;
        do {
            last = frame();
            if (last.height > last.width && last.panel > last.width * last.height / 12
                    && last.right - last.left >= 16 && last.y > 12 * last.density
                    && (x < 0 ? last.left < 38 * last.density : last.contains(x))
                    && !last.contains(excluded) && last.stableSince(previous)) {
                step(name + " ready " + last);
                return last;
            }
            previous = last;
            SystemClock.sleep(180);
        } while (SystemClock.uptimeMillis() < end);
        throw new AssertionError(name + " not drawn " + last);
    }

    private void tap(Strip strip, int x, float y) {
        check(app.hasWindowFocus() && !app.isFinishing(), "tap outside test activity");
        check(x > 0 && x < strip.width && y > 0 && y < strip.height, "tap bounds");
        step("tap " + x + " " + y);
        long start = SystemClock.uptimeMillis();
        for (int action : new int[]{MotionEvent.ACTION_DOWN, MotionEvent.ACTION_UP}) {
            MotionEvent event = MotionEvent.obtain(start, SystemClock.uptimeMillis(), action,
                    strip.screenX + x, strip.screenY + y, 0);
            try {
                event.setSource(InputDevice.SOURCE_TOUCHSCREEN);
                sendPointerSync(event);
            } finally {
                event.recycle();
            }
            if (action == MotionEvent.ACTION_DOWN) SystemClock.sleep(45);
        }
    }

    private void tabs() throws Exception {
        waitForIdleSync();
        Strip remap = selected(-1, -1, "Remap");
        if (remap.height / remap.density >= 460) {
            check(remap.height - remap.y >= 120 * remap.density, "no room below navigation " + remap);
        }
        int keyboardX = remap.right + Math.round(14 * remap.density);
        int remapX = (remap.left + remap.right) / 2;
        tap(remap, keyboardX, remap.y - 10 * remap.density);
        Strip keyboard = selected(keyboardX, remapX, "Keyboard");
        tap(keyboard, remapX, keyboard.y - 10 * keyboard.density);
        Strip restored = selected(remapX, keyboardX, "Remap restore");
        // On this AVD, the profile icon and USB share the second tab row.
        // Leave other sizes to the responsive geometry test in Rust.
        if (restored.width == 480 && restored.height == 800 && restored.density == 1.5f) {
            panel(restored, 73, "profile menu");
            panel(restored, 30, "USB");
            step("back_layers_ok");
        }
    }

    private void panel(Strip base, int fromRight, String name) throws Exception {
        tap(base, base.width - Math.round(fromRight * base.density), base.y + 13 * base.density);
        for (boolean open : new boolean[]{true, false}) {
            long end = SystemClock.uptimeMillis() + 12000L;
            Strip last = null;
            while (true) {
                check(!app.isDestroyed() && !app.isFinishing(), "Back closed app on " + name);
                Strip current = frame();
                int diff = current.changesSince(base);
                if (current.panel > 0 && current.changesSince(last) < 70
                        && (open ? diff > 200 : diff < 100)) {
                    step(name + (open ? " visible " : " dismissed ") + diff);
                    break;
                }
                check(SystemClock.uptimeMillis() < end, name + " open=" + open + " changed=" + diff);
                last = current;
                SystemClock.sleep(160);
            }
            if (open) sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_BACK);
        }
    }

    // Keep the Activity and its App alive, but discard EGL and the glyph atlas.
    // Wait for the previous window to be gone before simulating memory pressure.
    private void graphicsRecovery(Intent intent) throws Exception {
        Strip before = selected(-1, -1, "before low memory");
        AtomicReference<Boolean> moved = new AtomicReference<>();
        runOnMainSync(() -> moved.set(app.moveTaskToBack(true)));
        check(Boolean.TRUE.equals(moved.get()), "backgrounding task");
        waitFor(() -> !app.hasWindowFocus()
                && app.getWindow().getDecorView().getWindowVisibility() != View.VISIBLE,
                "releasing native window");
        waitForIdleSync();
        check(!app.isDestroyed() && !app.isFinishing(), "background closed activity");
        runOnMainSync(app::onLowMemory);
        // singleTask resumes the existing activity. startActivitySync waits
        // for a newly created instance and would never complete here.
        runOnMainSync(() -> getTargetContext().startActivity(intent));
        waitFor(() -> app.hasWindowFocus() && !app.isDestroyed(), "resume after low memory");
        Strip after = selected(-1, -1, "after low memory");
        int changed = after.changesSince(before);
        check(after.stableSince(before) && changed < 100,
                "recreated window changed " + changed + " samples " + after);
        step("graphics_recovery_ok changed=" + changed);
    }

    private void text() {
        // The token is private to the test. No visible profile is edited.
        AtomicReference<Throwable> failure = new AtomicReference<>();
        runOnMainSync(() -> {
            try {
                app.editText(37);
                View view = app.getCurrentFocus();
                check(view != null && view.onCheckIsTextEditor(), "IME did not take focus");
                EditorInfo info = new EditorInfo();
                InputConnection first = view.onCreateInputConnection(info);
                check(first != null, "IME input connection");
                check(first.setComposingText("は", 1), "composition");
                check(first.commitText("Ход 鍵 🎹", 1), "Unicode commit");
                check(first.deleteSurroundingTextInCodePoints(1, 0), "backspace");
                app.editText(38);
                check(!first.commitText("stale", 1), "old editor accepted text");
                first.closeConnection();
                InputConnection second = view.onCreateInputConnection(new EditorInfo());
                check(second != null && second.commitText("42", 1), "new editor");
                check(second.performEditorAction(EditorInfo.IME_ACTION_DONE), "editor done");
                second.closeConnection();
                check(!second.commitText("closed", 1), "closed editor accepted text");
            } catch (Throwable ex) {
                failure.set(ex);
            } finally {
                app.editText(0);
            }
        });
        if (failure.get() != null) throw new AssertionError(failure.get());
    }

    private void picker(String action, String name, Uri result, boolean failed) throws Exception {
        IntentFilter filter = new IntentFilter(action);
        filter.addCategory(Intent.CATEGORY_OPENABLE);
        filter.addDataType("*/*");
        ActivityResult answer = result == null
                ? new ActivityResult(Activity.RESULT_CANCELED, null)
                : new ActivityResult(Activity.RESULT_OK, new Intent().setData(result));
        // Block the external chooser and substitute only its result.
        ActivityMonitor monitor = addMonitor(filter, answer, true);
        try {
            HallJoyActivity.DocumentRequest request = app.selectDocument(name);
            waitFor(() -> request.ready, "document callback");
            check(monitor.getHits() == 1, "unexpected chooser intent");
            check(request.failed == failed, "document result");
            check(java.util.Objects.equals(request.uri, failed ? null : result), "document URI");
        } finally {
            removeMonitor(monitor);
        }
    }

    // Implemented by the Rust example library in this test APK only.
    private static native int checkTransfer(HallJoyActivity app, int mode);

    private void transfer(int mode, Uri result) throws Exception {
        IntentFilter filter = new IntentFilter(
                mode == 0 ? Intent.ACTION_CREATE_DOCUMENT : Intent.ACTION_OPEN_DOCUMENT);
        filter.addCategory(Intent.CATEGORY_OPENABLE);
        filter.addDataType("*/*");
        ActivityResult answer = result == null
                ? new ActivityResult(Activity.RESULT_CANCELED, null)
                : new ActivityResult(Activity.RESULT_OK, new Intent().setData(result));
        ActivityMonitor monitor = addMonitor(filter, answer, true);
        try {
            int failure = checkTransfer(app, mode);
            check(failure == 0, "native transfer " + mode + " failed at " + failure);
            check(monitor.getHits() == 1, "unexpected chooser count");
        } finally {
            removeMonitor(monitor);
        }
    }

    private void storageProvider() throws Exception {
        System.loadLibrary("halljoy_checks");
        transfer(4, null);
        transfer(3, Uri.parse("https://invalid.invalid/"));
        if (Build.VERSION.SDK_INT < 29) {
            step("provider_requires_api29");
            return;
        }

        // A private pending row owned by this disposable application. Never
        // enumerate, replace or delete an existing download.
        ContentResolver resolver = app.getContentResolver();
        ContentValues info = new ContentValues();
        info.put(MediaStore.MediaColumns.DISPLAY_NAME, "HallJoy-" + System.nanoTime() + ".hjprofile");
        info.put(MediaStore.MediaColumns.MIME_TYPE, "application/octet-stream");
        info.put(MediaStore.MediaColumns.IS_PENDING, 1);
        Uri test = resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, info);
        check(test != null, "pending test document");
        try {
            // Reject an empty stream and one byte beyond the maximum. Reuse
            // that row to verify truncation and the multi-chunk UTF-8 read.
            try (java.io.OutputStream stream = resolver.openOutputStream(test, "wt")) {
                check(stream != null, "empty document");
            }
            transfer(2, test);
            try (java.io.OutputStream stream = resolver.openOutputStream(test, "wt")) {
                check(stream != null, "oversize document");
                byte[] block = new byte[16384];
                for (int i = 0; i < 64; i++) stream.write(block);
                stream.write(1);
            }
            transfer(2, test);
            transfer(0, test);
            transfer(1, test);
        } finally {
            check(resolver.delete(test, null, null) == 1, "pending document cleanup");
        }
        step("provider_ok");
    }

    private void midi() throws Exception {
        MidiManager manager = app.getSystemService(MidiManager.class);
        check(manager != null, "MIDI manager");
        AtomicReference<MidiDeviceInfo> match = new AtomicReference<>();
        waitFor(() -> {
            for (MidiDeviceInfo d : manager.getDevices()) {
                if (d.getType() == MidiDeviceInfo.TYPE_VIRTUAL && d.getOutputPortCount() == 1
                        && d.getInputPortCount() == 0
                        && "HallJoy MIDI".equals(d.getProperties().getString(MidiDeviceInfo.PROPERTY_PRODUCT))
                        && "HallJoy".equals(d.getProperties().getString(MidiDeviceInfo.PROPERTY_MANUFACTURER))) {
                    match.set(d);
                    return true;
                }
            }
            return false;
        }, "HallJoy virtual MIDI port");
        check(app.virtualSource() == null, "unexpected initial subscriber");
        ArrayBlockingQueue<MidiDevice> devices = new ArrayBlockingQueue<>(1);
        manager.openDevice(match.get(), device -> {
            if (device != null) devices.offer(device);
        }, new Handler(Looper.getMainLooper()));
        try (MidiDevice device = devices.poll(25, TimeUnit.SECONDS)) {
            check(device != null, "MIDI device did not open");
            try (MidiOutputPort port = device.openOutputPort(0)) {
                check(port != null, "MIDI port did not open");
                ArrayBlockingQueue<byte[]> packets = new ArrayBlockingQueue<>(8);
                MidiReceiver listener = new MidiReceiver() {
                    @Override public void onSend(byte[] bytes, int start, int count, long when) {
                        packets.offer(Arrays.copyOfRange(bytes, start, start + count));
                    }
                };
                port.connect(listener);
                try {
                    waitFor(() -> app.virtualSource() != null, "MIDI subscription");
                    MidiReceiver receiver = app.virtualSource();
                    for (int[] msg : new int[][] {{0x90,60,101}, {0xa0,60,65}, {0x80,60,0}}) {
                        byte[] packet = {(byte)msg[0], (byte)msg[1], (byte)msg[2]};
                        receiver.send(packet, 0, packet.length);
                        check(Arrays.equals(packet, packets.poll(12, TimeUnit.SECONDS)), "MIDI bytes");
                    }
                } finally {
                    port.disconnect(listener);
                }
            }
        }
        waitFor(() -> app.virtualSource() == null, "MIDI release");
    }

    @Override public void onStart() {
        Bundle result = new Bundle();
        int code = Activity.RESULT_CANCELED;
        try {
            check("ranchu".equals(Build.HARDWARE) || "goldfish".equals(Build.HARDWARE),
                    "use a disposable Android emulator");
            check("org.halljoy.android".equals(getTargetContext().getPackageName()), "target");
            Intent intent = new Intent(getTargetContext(), HallJoyActivity.class)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            app = (HallJoyActivity)startActivitySync(intent);
            waitFor(() -> app.hasWindowFocus() && !app.isFinishing(), "window focus");
            File settings = new File(getTargetContext().getFilesDir(), "HallJoy/settings.ini");
            waitFor(() -> settings.isFile() && settings.length() > 0, "private settings");
            step("storage_ok");
            rotate(ActivityInfo.SCREEN_ORIENTATION_LANDSCAPE, Configuration.ORIENTATION_LANDSCAPE);
            rotate(ActivityInfo.SCREEN_ORIENTATION_PORTRAIT, Configuration.ORIENTATION_PORTRAIT);
            step("rotation_ok");
            tabs();
            step("touch_tabs_ok");
            check(app.verifyCatalog(), "incomplete HallJoy application catalog");
            step("catalog_ok");
            graphicsRecovery(intent);
            text();
            step("ime_ok");
            picker(Intent.ACTION_OPEN_DOCUMENT, "", null, false);
            picker(Intent.ACTION_CREATE_DOCUMENT, "test.ini", Uri.parse("content://org.halljoy.tests/out"), false);
            picker(Intent.ACTION_OPEN_DOCUMENT, "", Uri.parse("https://invalid.invalid/"), true);
            step("picker_ok");
            storageProvider();
            if (app.getPackageManager().hasSystemFeature(PackageManager.FEATURE_MIDI)) {
                midi();
                step("midi_ok");
            } else {
                step("midi_unavailable_on_image");
            }
            runOnMainSync(() -> app.finish());
            waitFor(() -> app.isDestroyed(), "activity shutdown");
            result.putString("halljoy", "android_checks_passed");
            code = Activity.RESULT_OK;
        } catch (Throwable failure) {
            result.putString("error", failure.toString());
            for (StackTraceElement spot : failure.getStackTrace()) {
                if (spot.getClassName().startsWith("org.halljoy.")) {
                    result.putString("where", spot.toString());
                    break;
                }
            }
        } finally {
            finish(code, result);
        }
    }
}
