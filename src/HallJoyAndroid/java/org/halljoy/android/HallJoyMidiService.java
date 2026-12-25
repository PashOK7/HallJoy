package org.halljoy.android;

import android.media.midi.MidiDeviceService;
import android.media.midi.MidiDeviceStatus;
import android.media.midi.MidiReceiver;

// The Android MIDI framework instantiates this service on demand for
// incoming subscriptions. HallJoy publishes exactly one MIDI 1.0 output.
public final class HallJoyMidiService extends MidiDeviceService {
    private static volatile HallJoyMidiService current;
    private volatile int readers;

    @Override public void onCreate() {
        super.onCreate();
        current = this;
    }

    @Override public MidiReceiver[] onGetInputPortReceivers() {
        return new MidiReceiver[0];
    }

    @Override public void onDeviceStatusChanged(MidiDeviceStatus status) {
        readers = status.getOutputPortOpenCount(0);
    }

    static MidiReceiver source() {
        HallJoyMidiService service = current;
        if (service == null || service.readers == 0) return null;
        MidiReceiver[] ports = service.getOutputPortReceivers();
        return ports != null && ports.length == 1 ? ports[0] : null;
    }

    @Override public void onDestroy() {
        if (current == this) current = null;
        super.onDestroy();
    }
}
