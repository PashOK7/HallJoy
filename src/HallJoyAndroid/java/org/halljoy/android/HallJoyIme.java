package org.halljoy.android;

import android.text.InputType;
import android.view.KeyEvent;
import android.view.View;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;

// A non-drawing bridge for Android keyboards that commit whole words
// or composition updates instead of generating hardware key events.
// Rust renders and owns all user-visible controls and text state.
final class HallJoyIme extends View {
    private final HallJoyActivity owner;
    private final View previous;
    private int token;

    HallJoyIme(HallJoyActivity owner, View previous) {
        super(owner);
        this.owner = owner;
        this.previous = previous;
        setWillNotDraw(true);
        setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
        setFocusableInTouchMode(true);
        setVisibility(GONE);
    }

    void select(int session) {
        token = session;
        InputMethodManager manager = owner.getSystemService(InputMethodManager.class);
        if (token == 0) {
            if (manager != null) manager.hideSoftInputFromWindow(getWindowToken(), 0);
            clearFocus();
            setVisibility(GONE);
            if (previous != null) previous.requestFocus();
        } else {
            setVisibility(VISIBLE);
            requestFocus();
            if (manager != null) {
                manager.restartInput(this);
                manager.showSoftInput(this, InputMethodManager.SHOW_IMPLICIT);
            }
        }
    }

    @Override public boolean onCheckIsTextEditor() { return token != 0; }

    @Override public boolean onKeyPreIme(int code, KeyEvent event) {
        if (code == KeyEvent.KEYCODE_BACK && token != 0 && event.getAction() == KeyEvent.ACTION_UP) {
            owner.enqueue(token + ":hide");
        }
        return super.onKeyPreIme(code, event);
    }

    @Override public InputConnection onCreateInputConnection(EditorInfo info) {
        if (token == 0) return null;
        final int editing = token;
        info.inputType = InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS;
        info.imeOptions = EditorInfo.IME_ACTION_DONE | EditorInfo.IME_FLAG_NO_EXTRACT_UI
                | EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING;
        info.initialSelStart = info.initialSelEnd = 0;
        return new BaseInputConnection(this, true) {
            private boolean closed;
            private String composing;

            private boolean emit(String event) {
                if (editing != token || closed) return false;
                owner.enqueue(editing + ":" + event);
                return true;
            }

            @Override public boolean commitText(CharSequence text, int cursor) {
                if (text == null || text.length() > 4096) return false;
                composing = null;
                return emit("text:" + text);
            }

            @Override public boolean setComposingText(CharSequence text, int cursor) {
                if (text == null || text.length() > 4096) return false;
                composing = text.toString();
                return emit("mark:" + composing);
            }

            @Override public boolean finishComposingText() {
                return composing == null || commitText(composing, 1);
            }

            @Override public boolean deleteSurroundingText(int left, int right) {
                if (left < 0 || left > 256 || right < 0 || right > 256) return false;
                return emit("delete:" + left + ":" + right);
            }

            @Override public boolean deleteSurroundingTextInCodePoints(int left, int right) {
                return deleteSurroundingText(left, right);
            }

            @Override public boolean performEditorAction(int action) {
                return finishComposingText() && emit("done");
            }

            @Override public boolean sendKeyEvent(KeyEvent key) {
                int code = key.getKeyCode();
                if (code == KeyEvent.KEYCODE_DEL || code == KeyEvent.KEYCODE_FORWARD_DEL
                        || code == KeyEvent.KEYCODE_ENTER) {
                    if (key.getAction() != KeyEvent.ACTION_DOWN) return true;
                    if (code == KeyEvent.KEYCODE_ENTER) return performEditorAction(EditorInfo.IME_ACTION_DONE);
                    return emit(code == KeyEvent.KEYCODE_DEL ? "delete:1:0" : "delete:0:1");
                }
                return super.sendKeyEvent(key);
            }

            @Override public void closeConnection() {
                closed = true;
                composing = null;
                super.closeConnection();
            }
        };
    }
}
