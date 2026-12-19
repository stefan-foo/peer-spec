package app.peerspec.phone;

import android.Manifest;
import android.app.Activity;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.speech.RecognitionListener;
import android.speech.RecognizerIntent;
import android.speech.SpeechRecognizer;
import android.text.TextWatcher;
import android.view.Menu;
import android.view.View;
import android.widget.EditText;
import android.widget.PopupMenu;

import java.util.List;
import java.util.function.Consumer;

/** One foreground draft's on-device recognizer, with partial words rendered in that draft. */
final class ComposerDictation {
    enum Phase { IDLE, STARTING, LISTENING, FINISHING }

    private final Activity activity;
    private final EditText field;
    private final Consumer<String> notice;
    private final Consumer<Phase> stateChanged;
    private final Consumer<Float> soundLevel;
    private final Handler main = new Handler(Looper.getMainLooper());
    private final TextWatcher draftWatcher = new android.text.TextWatcher() {
        @Override public void beforeTextChanged(CharSequence s, int start, int count, int after) { }

        @Override public void onTextChanged(CharSequence s, int start, int before, int count) {
            if (!applyingResult && recognizer != null) {
                fail("The draft changed during dictation. Tap the microphone to try again.");
            }
        }

        @Override public void afterTextChanged(android.text.Editable s) { }
    };
    private SpeechRecognizer recognizer;
    private DictationDraft draft;
    // No override asks the system recognizer to use the device language.
    private String languageTag;
    private boolean applyingResult;
    private Phase phase = Phase.IDLE;

    ComposerDictation(Activity activity, EditText field, Consumer<String> notice,
            Consumer<Phase> stateChanged, Consumer<Float> soundLevel) {
        this.activity = activity;
        this.field = field;
        this.notice = notice;
        this.stateChanged = stateChanged;
        this.soundLevel = soundLevel;
        field.addTextChangedListener(draftWatcher);
    }

    void chooseLanguage(View microphone) {
        if (active()) return;
        PopupMenu popup = new PopupMenu(activity, microphone);
        Menu menu = popup.getMenu();
        menu.add(1, 1, 0, "Device language").setChecked(languageTag == null);
        menu.add(1, 2, 1, "Serbian (srpski)").setChecked(languageTag != null);
        menu.setGroupCheckable(1, true, true);
        popup.setOnMenuItemClickListener(item -> {
            languageTag = item.getItemId() == 2 ? "sr-RS" : null;
            if (Build.VERSION.SDK_INT >= 30) microphone.setStateDescription(item.getTitle());
            return true;
        });
        popup.show();
    }

    void begin(Runnable requestPermission) {
        if (Build.VERSION.SDK_INT < 31 || !SpeechRecognizer.isOnDeviceRecognitionAvailable(activity)) {
            notice.accept("On-device dictation is unavailable on this phone.");
        } else if (activity.checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
            requestPermission.run();
        } else {
            listen();
        }
    }

    void listen() {
        if (Build.VERSION.SDK_INT < 31 || recognizer != null) return;
        String original = field.getText().toString();
        int anchor = field.getSelectionStart(), focus = field.getSelectionEnd();
        int replaceStart = anchor < 0 || focus < 0 ? original.length() : Math.min(anchor, focus);
        int replaceEnd = anchor < 0 || focus < 0 ? original.length() : Math.max(anchor, focus);
        draft = new DictationDraft(original, replaceStart, replaceEnd);
        try {
            SpeechRecognizer session = SpeechRecognizer.createOnDeviceSpeechRecognizer(activity);
            recognizer = session;
            setPhase(Phase.STARTING);
            session.setRecognitionListener(new RecognitionListener() {
                @Override public void onReadyForSpeech(Bundle params) {
                    if (recognizer == session && phase == Phase.STARTING) setPhase(Phase.LISTENING);
                }
                @Override public void onEndOfSpeech() {
                    if (recognizer == session) setPhase(Phase.FINISHING);
                }
                @Override public void onResults(Bundle result) {
                    if (recognizer != session) return;
                    String words = firstTranscript(result);
                    boolean empty = words.isEmpty() && !draft.renderedWords();
                    if (!words.isEmpty() && !render(words)) return;
                    close(false);
                    if (empty) notice.accept("No speech recognized. Try again.");
                }
                @Override public void onError(int code) {
                    if (recognizer == session) fail(switch (code) {
                        case SpeechRecognizer.ERROR_LANGUAGE_NOT_SUPPORTED ->
                                "This phone’s speech service doesn’t support " + languageName()
                                        + " offline. Hold the microphone to change language.";
                        case SpeechRecognizer.ERROR_LANGUAGE_UNAVAILABLE ->
                                "On-device dictation for " + languageName()
                                        + " isn’t ready. Check the speech pack in Android settings.";
                        case SpeechRecognizer.ERROR_INSUFFICIENT_PERMISSIONS -> "Allow microphone access to dictate.";
                        case SpeechRecognizer.ERROR_NO_MATCH, SpeechRecognizer.ERROR_SPEECH_TIMEOUT -> "No speech recognized. Try again.";
                        case SpeechRecognizer.ERROR_RECOGNIZER_BUSY -> "The microphone is busy. Try again.";
                        default -> "On-device dictation couldn’t finish. Try again.";
                    });
                }
                @Override public void onPartialResults(Bundle partial) {
                    if (recognizer != session) return;
                    String words = firstTranscript(partial);
                    if (!words.isEmpty()) {
                        if (phase == Phase.STARTING) setPhase(Phase.LISTENING);
                        render(words);
                    }
                }
                @Override public void onBeginningOfSpeech() {
                    if (recognizer == session && phase == Phase.STARTING) setPhase(Phase.LISTENING);
                }
                @Override public void onRmsChanged(float rms) {
                    if (recognizer == session && phase == Phase.LISTENING) soundLevel.accept(rms);
                }
                @Override public void onBufferReceived(byte[] buffer) { }
                @Override public void onEvent(int event, Bundle params) { }
            });
            session.startListening(recognitionRequest());
            main.postDelayed(() -> {
                if (recognizer == session) {
                    fail("Dictation timed out. Tap the microphone to try again.");
                }
            }, 60_000);
        } catch (SecurityException | UnsupportedOperationException | IllegalStateException error) {
            fail("On-device dictation is unavailable. Check microphone access and the speech service.");
        }
    }

    private String languageName() {
        return languageTag == null ? "the device language" : "Serbian";
    }

    private Intent recognitionRequest() {
        Intent request = new Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH)
                .putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
                .putExtra(RecognizerIntent.EXTRA_PARTIAL_RESULTS, true);
        if (languageTag != null) request.putExtra(RecognizerIntent.EXTRA_LANGUAGE, languageTag);
        if (Build.VERSION.SDK_INT >= 33) {
            request.putExtra(RecognizerIntent.EXTRA_MASK_OFFENSIVE_WORDS, false)
                    .putExtra(RecognizerIntent.EXTRA_ENABLE_FORMATTING, RecognizerIntent.FORMATTING_OPTIMIZE_QUALITY);
        } else {
            request.putExtra(RecognizerIntent.EXTRA_MAX_RESULTS, 1);
        }
        return request;
    }

    private static String firstTranscript(Bundle result) {
        List<String> alternatives = result == null ? null : result.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION);
        // With formatting enabled Android supplies the formatted hypothesis first, then the raw one.
        return alternatives == null || alternatives.isEmpty() || alternatives.get(0) == null
                ? "" : alternatives.get(0).trim();
    }

    private boolean render(String words) {
        DictationDraft.Result result = draft.apply(field.getText().toString(), words);
        if (result == null) {
            fail("The draft changed during dictation. Tap the microphone to try again.");
            return false;
        }
        apply(result, false);
        return true;
    }

    private void apply(DictationDraft.Result result, boolean selectReplacement) {
        applyingResult = true;
        try {
            field.getText().replace(result.start(), result.end(), result.replacement());
            int end = result.start() + result.replacement().length();
            field.setSelection(selectReplacement ? result.start() : end, end);
        } finally {
            applyingResult = false;
        }
    }

    void finish() {
        if (phase != Phase.LISTENING) return;
        setPhase(Phase.FINISHING);
        recognizer.stopListening();
    }

    boolean active() {
        return phase != Phase.IDLE;
    }

    private void setPhase(Phase next) {
        if (phase == next) return;
        phase = next;
        stateChanged.accept(next);
    }

    private void fail(String message) {
        cancel();
        notice.accept(message);
    }

    void cancel() {
        close(true);
    }

    void discard() {
        if (draft != null) {
            DictationDraft.Result result = draft.discard(field.getText().toString());
            if (result != null) apply(result, true);
        }
        cancel();
    }

    private void close(boolean cancelCapture) {
        main.removeCallbacksAndMessages(null);
        SpeechRecognizer previous = recognizer;
        recognizer = null;
        draft = null;
        if (previous != null) {
            if (cancelCapture) previous.cancel();
            previous.destroy();
        }
        setPhase(Phase.IDLE);
    }
}
