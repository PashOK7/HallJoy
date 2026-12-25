package org.halljoy.android;

import android.app.NativeActivity;
import android.content.Intent;
import android.hardware.input.InputManager;
import android.view.ViewGroup;
import java.util.ArrayDeque;
import android.net.Uri;
import android.media.midi.MidiDevice;
import android.media.midi.MidiDeviceInfo;
import android.media.midi.MidiManager;
import android.media.midi.MidiReceiver;
import java.io.IOException;

// NativeActivity supplies the window, lifecycle callbacks and native input
// queue. These are framework entry points that require a Java class.
public final class HallJoyActivity extends NativeActivity {
    private static final int DOCUMENT = 4207;
    private DocumentRequest picker;
    private final ArrayDeque<String> callbacks = new ArrayDeque<>();
    private HallJoyIme input;
    private InputManager devices;

    // Registered against this class by the Rust session. No key data or
    // callbacks cross the boundary while Android is initializing the app.
    private native void wakeNative();

    // In-process instrumentation only. No exported action or startup work.
    public native boolean verifyCatalog();

    synchronized void enqueue(String event) {
        boolean notify = callbacks.isEmpty();
        if (callbacks.size() >= 128) {
            callbacks.clear();
            callbacks.add("reset");
        }
        callbacks.addLast(event);
        if (notify) wakeNative();
    }

    public synchronized String nextEvent() {
        return callbacks.pollFirst();
    }

    private final InputManager.InputDeviceListener listener = new InputManager.InputDeviceListener() {
        @Override public void onInputDeviceAdded(int id) {}
        @Override public void onInputDeviceChanged(int id) { enqueue("change:" + id); }
        @Override public void onInputDeviceRemoved(int id) { enqueue("remove:" + id); }
    };

    public void startInput() {
        runOnUiThread(new Runnable() {
            @Override public void run() {
                if (isDestroyed() || isFinishing() || input != null) return;
                input = new HallJoyIme(HallJoyActivity.this, getCurrentFocus());
                addContentView(input, new ViewGroup.LayoutParams(1, 1));
                devices = getSystemService(InputManager.class);
                if (devices != null) devices.registerInputDeviceListener(listener, null);
            }
        });
    }

    public void editText(final int token) {
        runOnUiThread(new Runnable() {
            @Override public void run() {
                if (input != null && !isDestroyed() && !isFinishing()) input.select(token);
            }
        });
    }

    @Override protected void onDestroy() {
        if (devices != null) devices.unregisterInputDeviceListener(listener);
        if (input != null) input.select(0);
        super.onDestroy();
    }

    public static final class DocumentRequest {
        public volatile Uri uri;
        public volatile boolean failed;
        public volatile boolean ready;
    }

    // Only bridge Android callbacks. Rust owns the bounded I/O, profile
    // parsing and commit. No persistent document or tree grants are taken.
    public DocumentRequest selectDocument(final String title) {
        final DocumentRequest request = new DocumentRequest();
        runOnUiThread(new Runnable() {
            @Override public void run() {
                if (picker != null || isFinishing() || isDestroyed()) {
                    request.failed = true;
                    request.ready = true;
                    return;
                }
                boolean save = !title.isEmpty();
                Intent intent = new Intent(save ? Intent.ACTION_CREATE_DOCUMENT : Intent.ACTION_OPEN_DOCUMENT);
                intent.addCategory(Intent.CATEGORY_OPENABLE);
                intent.setType(save ? "application/octet-stream" : "*/*");
                if (save) intent.putExtra(Intent.EXTRA_TITLE, title);
                picker = request;
                try {
                    startActivityForResult(intent, DOCUMENT);
                } catch (RuntimeException error) {
                    picker = null;
                    request.failed = true;
                    request.ready = true;
                }
            }
        });
        return request;
    }

    @Override protected void onActivityResult(int code, int result, Intent data) {
        super.onActivityResult(code, result, data);
        if (code != DOCUMENT || picker == null) return;
        DocumentRequest request = picker;
        picker = null;
        if (result == RESULT_OK) {
            Uri uri = data == null ? null : data.getData();
            if (uri != null && "content".equals(uri.getScheme())) request.uri = uri;
            else request.failed = true;
        }
        request.ready = true;
    }

    public MidiReceiver virtualSource() {
        return HallJoyMidiService.source();
    }

    public PortRequest openMidi(MidiManager manager, MidiDeviceInfo info) {
        PortRequest request = new PortRequest();
        manager.openDevice(info, request, null);
        return request;
    }

    // One callback per request. A late callback after an output change
    // releases its own device without touching the new request.
    public static final class PortRequest implements MidiManager.OnDeviceOpenedListener {
        private boolean cancelled;
        public volatile boolean complete;
        public volatile MidiDevice device;

        @Override public synchronized void onDeviceOpened(MidiDevice opened) {
            if (cancelled) {
                if (opened != null) {
                    try { opened.close(); } catch (IOException ignored) {}
                }
                return;
            }
            device = opened;
            complete = true;
        }

        public synchronized void close() throws IOException {
            cancelled = true;
            MidiDevice current = device;
            device = null;
            if (current != null) current.close();
        }
    }
}
