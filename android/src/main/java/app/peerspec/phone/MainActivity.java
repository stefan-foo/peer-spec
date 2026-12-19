package app.peerspec.phone;

import android.app.Activity;
import android.content.Context;
import android.content.Intent;
import android.content.res.Configuration;
import android.graphics.Insets;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.os.Bundle;
import android.os.CancellationSignal;
import android.os.Handler;
import android.os.Looper;
import android.text.Editable;
import android.text.InputFilter;
import android.text.InputType;
import android.text.TextUtils;
import android.text.TextWatcher;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.ActionMode;
import android.view.Menu;
import android.view.MenuItem;
import android.view.View;
import android.view.ViewGroup;
import android.view.ViewTreeObserver;
import android.view.Window;
import android.view.WindowInsets;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.PopupMenu;
import android.widget.RadioButton;
import android.widget.ScrollView;
import android.widget.TextView;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.IOException;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Collections;
import java.util.Deque;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Set;
import java.util.StringJoiner;
import java.util.UUID;
import java.util.concurrent.Callable;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.ThreadPoolExecutor;
import java.util.concurrent.TimeUnit;
import java.util.function.Consumer;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * Native Android shell for PeerSpec Phone access. It owns navigation and view state only. The
 * computer remains the authority for documents, conversations and agent runs. Documents and
 * transcripts stay in this process, while only drafts and the approved endpoint are persisted.
 */
public final class MainActivity extends Activity {
    private static final Pattern LIST_TAG = Pattern.compile("(?is)<\\s*(/?)\\s*(ol|ul|li)\\b[^>]*>");
    private static final int SCAN_NEARBY_QR = 41;
    private static final long SCANNED_ROUTE_WAIT_MS = 4_000L;
    private static final int MAX_RECONNECT_ATTEMPTS = 6;
    private static final long RECONNECT_FIRST_DELAY_MS = 1_000L;
    private static final long RECONNECT_MAX_DELAY_MS = 30_000L;
    private static final long CATALOG_REFRESH_MS = 5_000L;

    private final Handler main = new Handler(Looper.getMainLooper());
    private final ReaderImages readerImages = new ReaderImages(main);
    private final WifiLink.Observer networkChanges = new WifiLink.Observer(this::wifiChanged);
    private final ThreadPoolExecutor network = new ThreadPoolExecutor(
            1, 1, 0L, TimeUnit.MILLISECONDS, new LinkedBlockingQueue<>());
    // Let a queued withdrawal finish after the screen closes, independently of document requests.
    private final ExecutorService pairingNetwork = Executors.newSingleThreadExecutor();
    private final Map<String, Integer> readingPositions = new HashMap<>();
    private final Map<String, Integer> discussionPositions = new HashMap<>();
    private final Map<String, MessageRow> messageViews = new LinkedHashMap<>();

    private LinearLayout screen;
    private ScrollView screenScroll;
    private String connectionMessage = "";
    enum Connection { IDLE, CONNECTING, ONLINE, ERROR }
    private Connection connectionState = Connection.IDLE;
    private android.app.AlertDialog addressDialog;
    private android.app.Dialog connectionsDialog;
    private TextView connectionsDeviceStatus;
    private long addressProbeToken;
    private Connection addressPreviousState;
    private String addressPreviousMessage;
    private LinearLayout toolbarActions;
    private LinearLayout composerDock;
    private BoundedQuestionPanel pendingQuestionPanel;
    private LinearLayout pendingQuestionDock;
    private WorkbenchTabs workbenchTabs;
    private boolean keyboardVisible;
    private TextView pairingAddress;
    private TextView pairingHeading;
    private TextView pairingInstruction;
    private EditText pairingLinkInput;
    private TextView toolbarTitle;
    private TextView activeComputer;
    private PhoneIconButton themeButton;
    private PhoneIconButton connectionDot;
    private PhoneIconButton latestMessage;
    private PhoneIconButton toolbarBack;
    private Runnable backAction;
    private android.window.OnBackInvokedCallback systemBack;
    private LinearLayout statusActions;
    private PhoneClient client;
    private HotspotLinks hotspotLinks;
    private PhoneClient.SavedConnection saved;
    private PhoneClient.PendingUnpair pendingUnpair;
    private boolean computerPaused;
    private CancellationSignal openingRequest;
    /** In memory only. A rotation can restore a deliberate selection, a fresh launch cannot. */
    private record ComputerOpening(String pcPin, String host, Exception error) {}
    private ComputerOpening opening;
    private boolean unpairing;
    private long connectionActionToken;
    private PairingInvite pairingInvite;
    private PhoneClient.PairingAttempt nearbyAttempt;
    private PhoneClient.SavedConnection pendingScannedComputer;
    private Runnable scannedRouteTimeout;
    private boolean resumed;
    private WifiLink currentWifiLink;
    private long wifiRevision;
    private NearbyComputers discovery;
    private NearbyComputers hotspotDiscovery;
    private Runnable discoveryTimeout;
    private Runnable hotspotDiscoveryTimeout;
    private boolean nearbySearchRequested;
    private ConnectionGroup nearbyList;
    private TextView nearbyHint;
    private final Map<String, ConnectionGroup.Row> nearbyRows = new HashMap<>();
    private record NearbyRoute(String advertisementKey, String name, PhoneClient.SavedConnection endpoint,
            boolean hotspot, long revision) {}
    private final Map<String, NearbyRoute> nearbyRoutes = new LinkedHashMap<>();
    private long wifiSearchRevision;
    private long hotspotSearchRevision;
    private boolean hotspotSearchAttempted;
    private boolean checkingDiscoveredAddress;
    private Runnable delayedPoll;
    private Runnable reconnectCheck;
    private int reconnectAttempt;
    private String currentSpecification;
    private String currentSpecificationTitle;
    private String currentDocument;
    private String currentDocumentTitle;
    private String currentDiscussion;
    private volatile long screenGeneration;
    private String loadedDocumentRevision;
    private TextView documentView;
    private MarkdownReader markdownReader;
    private String linkedHeading;
    private record PreviousDocument(String path, String title) {}
    private final Deque<PreviousDocument> documentTrail = new ArrayDeque<>();
    private android.app.Dialog designPreview;
    private long designPreviewGeneration;
    private android.widget.ImageView fileImageView;
    private LinearLayout messageList;
    private TranscriptPage latestPage;
    private long olderCursor;
    private boolean pollingActive;
    private EditText composerView;
    private PhoneIconButton sendButton;
    private PhoneIconButton microphoneButton;
    private ComposerModelPicker modelPicker;
    private ComposerDictation dictation;
    private ComposerDictation microphonePermissionOwner;
    private boolean microphoneJustGranted;
    private static final int REQUEST_DICTATION_MICROPHONE = 42;
    private Button moreMessagesButton;
    private EditText catalogSearchField;
    private PhoneCatalog displayedCatalog;
    private CancellationSignal catalogRead;
    private ArrayList<CatalogGroupView> catalogGroups;
    private CatalogProjectChoices catalogChoices = new CatalogProjectChoices();
    private LinearLayout catalogRecent;
    private TextView catalogEmpty;
    private boolean catalogSearchOpen;
    private Button messageModeButton;
    private TextView threadStateView;
    private TextView composerFailureView;
    private TextView approvalNotice;
    private Boolean commandsAllowed;
    private ComposerImages composerImages;
    private String pendingQuestionFailure;
    private Button pendingQuestionSubmit;
    private TextView pendingQuestionHeading;
    private PendingQuestion pendingQuestion;
    private record QuestionScope(String pcPin, String spec, String discussion) {}
    private QuestionScope pendingQuestionScope;
    private final Map<QuestionScope, PendingQuestion> questionDrafts = new HashMap<>();
    private boolean answeringQuestion;
    private ComposerMode composerMode = ComposerMode.ANSWER_ONLY;
    private boolean editingAllowed;
    private boolean chatAvailable;
    private boolean sending;
    private int pendingSubmissions;
    private boolean composerOptionsLoaded;
    private long composerGeneration;
    private String composerPassage;
    private String composerDocumentPath;
    private LinearLayout composerContext;
    // Keep reader context tied to the intended new conversation while draft persistence is active.
    private enum Page {
        HOME, NEARBY, OPENING, LINK, PAIR, PAIR_RECOVERY, CATALOG, SPECIFICATION, DOCUMENT, DISCUSSION_CATALOG, DISCUSSIONS, WORK, THREAD;

        boolean catalog() { return this == CATALOG || this == DISCUSSION_CATALOG; }
        boolean reading() { return this == CATALOG || this == SPECIFICATION || this == DOCUMENT; }
        boolean discussions() { return this == DISCUSSION_CATALOG || this == DISCUSSIONS || this == WORK || this == THREAD; }
    }
    private enum ReaderOrigin { CATALOG, SPECIFICATION }
    private ReaderOrigin readerOrigin;
    private boolean pairingFromLink;
    private Page page = Page.HOME;

    /** Keeps the old Explain and Refine wire values and persisted choices. */
    private enum ComposerMode {
        ANSWER_ONLY("explain", 0, "Your agent"), REQUEST_EDIT("refine", 1, "Your agent"), CHAT("chat", 2, "Chat");

        final String wire;
        final int stored;
        final String label;

        ComposerMode(String wire, int stored, String label) {
            this.wire = wire;
            this.stored = stored;
            this.label = label;
        }

        static ComposerMode restored(int value) {
            return switch (value) {
                case 1 -> REQUEST_EDIT;
                case 2 -> CHAT;
                default -> ANSWER_ONLY;
            };
        }
    }

    /** Describes a route without retaining a view or cached response from the PC. */
    private record WorkbenchLocation(Page page, String spec, String specTitle,
            String document, String documentTitle, String discussion, String toolbarTitle,
            ThreadAnchor threadAnchor, ReaderOrigin readerOrigin, CatalogPosition catalogPosition,
            DiscussionListPosition listPosition, List<PreviousDocument> documentTrail, String linkedHeading,
            Page workOrigin) {}

    private Page workOrigin;
    private AgentWork activeWork;
    private View workEntry;
    private String stoppableRun;
    private String stoppingRun;
    private android.app.Dialog changesDialog;
    private android.app.Dialog diffDialog;

    private record CatalogPosition(String query, int scrollY) {}
    private CatalogPosition pendingCatalogPosition;
    private CatalogPosition specificationCatalogPosition;
    private CatalogPosition discussionChooserPosition;
    private record DiscussionListPosition(int pages, int scrollY) {}
    private DiscussionListPosition pendingListPosition;
    private DiscussionListPosition threadListPosition;
    private int discussionPagesLoaded;
    private Long pendingDiscussionCursor;
    private String tabsPcPin;
    private WorkbenchLocation readingLocation;
    private WorkbenchLocation discussionsLocation;
    /** The workbench behind Add connection, valid only while this PC remains paired. */
    private record ConnectionOrigin(String pcPin, WorkbenchLocation workbench) {}
    private ConnectionOrigin connectionOrigin;
    private final Map<String, RetainedWorkbench> computerLocations = new HashMap<>();
    private record RetainedComputerState(String pcPin, ConnectionOrigin origin, Object screen,
            Map<QuestionScope, PendingQuestion> questionDrafts, Map<String, RetainedWorkbench> locations) {}
    private record FolderChoices(String pcPin, String specId, Set<String> expanded) {}
    private FolderChoices folderChoices;

    /** Kept in memory through rotation and restored only for the same approved computer. */
    private record RetainedWorkbench(String pcPin, CatalogProjectChoices choices,
            WorkbenchLocation active, WorkbenchLocation reading, WorkbenchLocation discussions,
            CatalogPosition chooser, FolderChoices folders, CatalogPosition specifications) {}

    private record CatalogEntry(PhoneCatalog.Specification specification, String searchText) {}
    private record CatalogGroupView(String id, String title, LinearLayout root, TextView heading,
            List<CatalogEntry> specifications, LinearLayout rows, TextView footer) {}

    private record ThreadAnchor(String key, long ordinal, int offset) {}
    private ThreadAnchor restoringThreadAnchor;

    @Override protected void attachBaseContext(Context base) {
        super.attachBaseContext(base);
        PhoneTheme.attach(this, base);
    }

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        composerImages = new ComposerImages(this, state, this::updateSendButton);
        // The launcher is exported, but pairing links are accepted only through the private form.
        // Discard any data supplied by an explicit external intent before restoring the screen.
        setIntent(new Intent(this, MainActivity.class));
        if (getActionBar() != null) {
            getActionBar().hide();
        }
        Window window = getWindow();
        window.setSoftInputMode(android.view.WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE);
        applyWindowAppearance(window);
        buildShell();
        try {
            hotspotLinks = new HotspotLinks(this);
            client = new PhoneClient(this, hotspotLinks);
            saved = client.savedConnection();
            computerPaused = client.isPaused(saved);
            client.applySavedPause(saved);
        } catch (Exception error) {
            setStatus("Phone identity is unavailable. Clear the app's storage and try again.");
            addErrorDetails(error);
            return;
        }
        try {
            pendingUnpair = client.pendingUnpair();
        } catch (IOException error) {
            showHome();
            setStatus("Unpair recovery is unavailable. Clear the interrupted request and try again.");
            addErrorDetails(error);
            return;
        }
        Object retained = getLastNonConfigurationInstance();
        if (retained instanceof RetainedComputerState previous) {
            boolean samePc = Objects.equals(saved == null ? null : saved.hostPin, previous.pcPin());
            if (samePc) {
                connectionOrigin = previous.origin();
                questionDrafts.putAll(previous.questionDrafts());
                computerLocations.putAll(previous.locations());
            }
            retained = samePc ? previous.screen() : null;
        }
        RetainedWorkbench workbench = retained instanceof RetainedWorkbench previous && saved != null
                && saved.hostPin.equals(previous.pcPin()) ? previous : null;
        if (workbench != null) restoreComputerState(workbench);
        PhoneClient.PendingFinish pending;
        try {
            pending = client.pendingFinish();
        } catch (IOException error) {
            showHome();
            showError(error, () -> { client.discardPendingFinish(); showHome(); });
            return;
        }
        if (pending != null && !(retained instanceof PhoneClient.PairingAttempt)) {
            showFinishRecovery(pending);
        } else if (state != null && state.containsKey("nearby_pairing")) {
            pairingFromLink = state.getBoolean("pairing_from_link");
            restoreNearbyPairing(retained);
        } else if (retained instanceof String linkDraft) {
            showPairingForm();
            pairingLinkInput.setText(linkDraft);
            pairingLinkInput.setSelection(linkDraft.length());
        } else if (retained instanceof ComputerOpening selection && saved != null
                && saved.hostPin.equals(selection.pcPin())) {
            showComputerOpening(selection);
        } else if (state != null && state.getBoolean("nearby_computers") && pendingUnpair == null) {
            showNearby();
        } else if (computerPaused) {
            showHome();
            if (pendingUnpair != null && saved != null
                    && saved.hostPin.equals(pendingUnpair.endpoint().hostPin)) {
                showPendingUnpairRecovery(saved);
            }
        } else if (workbench != null && workbench.active() != null) {
            restoreWorkbenchLocation(workbench.active());
        } else {
            showHome();
        }
    }

    @Override protected void onSaveInstanceState(Bundle state) {
        super.onSaveInstanceState(state);
        composerImages.savePicker(state);
        if (page == Page.PAIR && pairingInvite == null) {
            state.putBoolean("nearby_pairing", true);
            state.putBoolean("pairing_from_link", pairingFromLink);
        }
        if (page == Page.NEARBY) state.putBoolean("nearby_computers", true);
    }

    @Override public Object onRetainNonConfigurationInstance() {
        Object screen = retainedScreen();
        if (connectionOrigin == null && questionDrafts.isEmpty() && computerLocations.isEmpty()) return screen;
        // A Bundle can be written to disk. Keep edited ordinary answers in this process only.
        return new RetainedComputerState(saved == null ? null : saved.hostPin, connectionOrigin,
                screen, questionDrafts, computerLocations);
    }

    private Object retainedScreen() {
        // Android can write instance-state bundles to disk. Keep pairing secrets in memory.
        if (page == Page.LINK && pairingLinkInput != null) return pairingLinkInput.getText().toString();
        if (page == Page.OPENING) return opening;
        if (page == Page.PAIR) {
            return pendingScannedComputer != null ? pendingScannedComputer : nearbyAttempt;
        }
        if (saved == null) return null;
        return rememberWorkbench(captureWorkbenchLocation());
    }

    private RetainedWorkbench rememberWorkbench(WorkbenchLocation location) {
        return new RetainedWorkbench(saved.hostPin, catalogChoices, location,
                readingLocation, discussionsLocation, discussionChooserPosition, folderChoices, specificationCatalogPosition);
    }

    private void restoreComputerState(RetainedWorkbench state) {
        tabsPcPin = state.pcPin();
        catalogChoices = state.choices();
        readingLocation = state.reading();
        discussionsLocation = state.discussions();
        discussionChooserPosition = state.chooser();
        specificationCatalogPosition = state.specifications();
        folderChoices = state.folders();
    }

    private void rememberLocation() {
        if (saved == null) return;
        WorkbenchLocation location = captureWorkbenchLocation();
        if (location == null && connectionOrigin != null && saved.hostPin.equals(connectionOrigin.pcPin())) {
            location = connectionOrigin.workbench();
        }
        if (location != null) computerLocations.put(saved.hostPin, rememberWorkbench(location));
    }

    private WorkbenchLocation captureWorkbenchLocation() {
        if (!page.reading() && !page.discussions()) return null;
        return new WorkbenchLocation(page, currentSpecification, currentSpecificationTitle,
                currentDocument, currentDocumentTitle, currentDiscussion, toolbarTitle.getText().toString(),
                page == Page.THREAD ? visibleThreadAnchor() : null, readerOrigin, page.catalog() ? catalogPosition() : null,
                discussionListPosition(), currentDocument == null ? Collections.emptyList() : new ArrayList<>(documentTrail),
                page == Page.DOCUMENT ? linkedHeading : null, workOrigin);
    }

    private void restoreWorkbenchLocation(WorkbenchLocation location) {
        currentSpecificationTitle = location.specTitle();
        workOrigin = location.workOrigin();
        documentTrail.clear();
        documentTrail.addAll(location.documentTrail());
        switch (location.page()) {
            case CATALOG, DISCUSSION_CATALOG -> openCatalog(location.page(), location.catalogPosition());
            case SPECIFICATION -> showSpecification(location.spec(), location.specTitle());
            case DOCUMENT -> openReaderDocument(location.spec(), location.document(), location.documentTitle(),
                    location.readerOrigin(), location.linkedHeading());
            case DISCUSSIONS -> showDiscussions(location.spec(), location.specTitle(), location.listPosition());
            case WORK -> showWork();
            case THREAD -> {
                readerOrigin = location.readerOrigin();
                currentDocument = location.document();
                currentDocumentTitle = location.documentTitle();
                showThread(location.spec(), location.discussion(), location.toolbarTitle(), location.listPosition());
                restoringThreadAnchor = location.threadAnchor();
            }
            default -> throw new IllegalStateException("Invalid workbench location");
        }
    }

    private void selectSpecifications() {
        if (!page.discussions() || saved == null || pendingSubmissions > 0) return;
        discussionsLocation = captureWorkbenchLocation();
        if (readingLocation == null) showCatalog();
        else restoreWorkbenchLocation(readingLocation);
    }

    private void selectDiscussions() {
        if (!page.reading() || saved == null || sending) return;
        readingLocation = captureWorkbenchLocation();
        if (discussionsLocation != null && (currentSpecification == null
                || currentSpecification.equals(discussionsLocation.spec()))) {
            restoreWorkbenchLocation(discussionsLocation);
        } else if (currentSpecification != null) {
            showDiscussions(currentSpecification, currentSpecificationTitle, null);
        } else {
            openCatalog(Page.DISCUSSION_CATALOG, null);
        }
    }

    private void restoreNearbyPairing(Object screenState) {
        if (screenState instanceof PhoneClient.PairingAttempt retained
                && retained.phonePin.equals(client.clientPin())) {
            showNearbyAttempt(retained);
            return;
        }
        if (screenState instanceof PhoneClient.SavedConnection scanned) {
            queueScannedPairing(scanned);
            return;
        }
        page = Page.PAIR;
        clearScreen();
        updateToolbar("Pair computer", "Back", this::returnFromPairing);
        LinearLayout prompt = showPairingPrompt(getString(R.string.pair_interrupted_title),
                R.string.pair_interrupted_instruction);
        addIconRow(prompt, PhoneIconButton.Kind.COMPUTER, getString(R.string.pair_devices), v -> showNearby());
    }

    private void showFinishRecovery(PhoneClient.PendingFinish pending) {
        clearScreen();
        page = Page.PAIR_RECOVERY;
        updateToolbar("Pair computer", "Back", this::leaveRecovery);
        showPairingPrompt(getString(R.string.pair_recover_title), R.string.pair_recover_instruction);
        long generation = screenGeneration;
        Runnable check = () -> pairingNetwork.execute(() -> {
            try {
                PhoneClient.PairingState state = client.pairingStatus(pending);
                main.post(() -> {
                    if (generation != screenGeneration) return;
                    if (state == PhoneClient.PairingState.APPROVED) {
                        openApprovedComputer(pending.endpoint());
                    } else {
                        showError(new IOException("Pairing did not finish. Start a new request on the PC."), this::leaveRecovery);
                    }
                });
            } catch (Exception error) {
                main.post(() -> {
                    if (generation == screenGeneration) showError(
                            new IOException("Couldn’t check the pairing. Turn on Remote control on your PC."),
                            () -> showFinishRecovery(pending));
                });
            }
        });
        schedulePoll(check, 0);
    }

    private void leaveRecovery() {
        long generation = screenGeneration;
        new android.app.AlertDialog.Builder(this)
                .setTitle("Discard this pairing attempt?")
                .setMessage("If the PC saved this phone, you can remove it in Remote control.")
                .setNegativeButton("Keep", null)
                .setPositiveButton("Discard", (dialog, which) -> {
                    if (generation != screenGeneration) return;
                    client.discardPendingFinish();
                    showHome();
                })
                .show();
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(new Intent(this, MainActivity.class));
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (ComposerImages.handles(requestCode)) {
            composerImages.picked(requestCode, resultCode, data);
            return;
        }
        if (requestCode != SCAN_NEARBY_QR || resultCode != RESULT_OK || data == null) return;
        NearbyQrInvite qr;
        try {
            qr = NearbyQrInvite.parse(data.getStringExtra(QrScannerActivity.RESULT_QR));
        } catch (IllegalArgumentException error) {
            showError(new IOException(error.getMessage()), this::openQrScanner);
            return;
        }
        PhoneClient.SavedConnection candidate =
                new PhoneClient.SavedConnection(qr.host, PairingInvite.PORT, qr.hostPin);
        pairingFromLink = page == Page.LINK;
        queueScannedPairing(candidate);
    }

    private void queueScannedPairing(PhoneClient.SavedConnection candidate) {
        page = Page.PAIR;
        clearScreen();
        cancelPolling();
        pendingScannedComputer = candidate;
        PhoneClient.SavedConnection known = computerWithPin(candidate.hostPin);
        if (known != null && client.isPaused(known)) {
            updateToolbar("Connections", "Back", this::returnFromPairing);
            connectionState = Connection.IDLE;
            setStatus("Disconnected");
            LinearLayout prompt = showPairingPrompt(computerLabel(known), "Disconnected");
            Button reconnect = button("Reconnect");
            reconnect.setBackgroundResource(R.drawable.pairing_primary);
            reconnect.setTextColor(accentColor());
            reconnect.setOnClickListener(v -> {
                if (pendingScannedComputer == candidate && client.isPaused(known)) {
                    openKnownComputer(known, candidate.host);
                }
            });
            LinearLayout.LayoutParams action = matchWrapInline();
            action.topMargin = dp(12);
            prompt.addView(reconnect, action);
            return;
        }
        updateToolbar("Pair computer", "Cancel", this::exitPairing);
        showPairingPrompt(getString(R.string.pair_scanned_computer), R.string.pair_checking_route);
        connectionState = Connection.CONNECTING;
        setStatus(getString(R.string.pair_checking_route));
        resumeScannedPairing();
    }

    private void resumeScannedPairing() {
        PhoneClient.SavedConnection candidate = pendingScannedComputer;
        if (candidate == null || !resumed || !pollingActive || client.isPaused(candidate)) return;
        HotspotNetwork.Match hotspot = hotspotLinks.matchFor(candidate.host);
        boolean directWifi = currentWifiLink != null && WifiLink.admits(getSystemService(
                android.net.ConnectivityManager.class).getLinkProperties(currentWifiLink.network()),
                candidate.host);
        if (hotspot.network() != null || hotspot.ambiguous() || directWifi) {
            startScannedPairing(candidate);
        } else if (scannedRouteTimeout == null) {
            // Returning from the scanner can precede the initial tethering callback. The deadline
            // still lets PhoneClient try a valid routed Wi-Fi endpoint after observations settle.
            scannedRouteTimeout = () -> {
                scannedRouteTimeout = null;
                if (resumed && pollingActive && pendingScannedComputer == candidate) {
                    startScannedPairing(candidate);
                }
            };
            main.postDelayed(scannedRouteTimeout, SCANNED_ROUTE_WAIT_MS);
        }
    }

    private void clearPendingScannedPairing() {
        pendingScannedComputer = null;
        if (scannedRouteTimeout != null) main.removeCallbacks(scannedRouteTimeout);
        scannedRouteTimeout = null;
    }

    private void startScannedPairing(PhoneClient.SavedConnection candidate) {
        clearPendingScannedPairing();
        PhoneClient.SavedConnection known = computerWithPin(candidate.hostPin);
        if (known != null) {
            if (client.isPaused(known)) {
                queueScannedPairing(candidate);
                return;
            }
            openKnownComputer(known, candidate.host);
        } else {
            beginNearbyPair(getString(R.string.pair_scanned_computer), candidate,
                    () -> queueScannedPairing(candidate));
        }
    }

    private PhoneClient.SavedConnection computerWithPin(String pin) {
        for (PhoneClient.SavedConnection pc : client.savedComputers()) {
            if (pin.equals(pc.hostPin)) return pc;
        }
        return null;
    }

    private void openQrScanner() {
        startActivityForResult(new Intent(this, QrScannerActivity.class), SCAN_NEARBY_QR);
    }

    @Override
    public void onBackPressed() {
        if (backAction != null) backAction.run();
        else super.onBackPressed();
    }

    private void syncSystemBack() {
        if (android.os.Build.VERSION.SDK_INT < 33) return;
        // Let Android handle Back at the root. Keep the same callback while moving between
        // child screens so a redraw cannot take priority over the keyboard or a dialog.
        if (backAction != null) {
            if (systemBack == null) {
                systemBack = () -> { if (backAction != null) backAction.run(); };
                getOnBackInvokedDispatcher().registerOnBackInvokedCallback(
                        android.window.OnBackInvokedDispatcher.PRIORITY_DEFAULT, systemBack);
            }
        } else if (systemBack != null) {
            getOnBackInvokedDispatcher().unregisterOnBackInvokedCallback(systemBack);
            systemBack = null;
        }
    }

    @Override
    protected void onDestroy() {
        closeReview();
        if (connectionsDialog != null) connectionsDialog.dismiss();
        backAction = null;
        syncSystemBack();
        if (dictation != null) dictation.cancel();
        microphonePermissionOwner = null;
        dictation = null;
        screenGeneration++;
        cancelOpening();
        readerImages.close();
        composerImages.unbind();
        if (client != null) client.cancelRequests();
        clearPendingScannedPairing();
        if (modelPicker != null) modelPicker.close();
        cancelPolling();
        cancelReconnect();
        network.shutdownNow();
        // An outstanding begin posts its result to the main thread. Let that callback enqueue a
        // withdrawal for the abandoned attempt before closing this activity's pairing executor.
        pairingNetwork.execute(() -> main.post(pairingNetwork::shutdown));
        super.onDestroy();
    }

    @Override protected void onResume() {
        super.onResume();
        resumed = true;
        resumeDictationAfterPermission();
        startOpeningIfVisible();
        refreshDiscovery();
        resumeScannedPairing();
        if (nearbyAttempt != null) {
            nearbyAttempt.setVisible(true);
            scheduleNearbyStatus(nearbyAttempt, 0);
        }
    }

    @Override protected void onPause() {
        if (dictation != null) dictation.cancel();
        resumed = false;
        stopDiscovery();
        if (nearbyAttempt != null) {
            nearbyAttempt.setVisible(false);
            cancelPolling();
        }
        super.onPause();
    }

    @Override
    protected void onStart() {
        super.onStart();
        pollingActive = true;
        getSystemService(android.net.ConnectivityManager.class)
                .registerDefaultNetworkCallback(networkChanges, main);
        if (client != null) hotspotLinks.start(this::localLinksChanged);
        readerImages.foreground(!computerPaused);
        updatePairingNetwork();
        if (!computerPaused && page.catalog()) loadCatalog();
        else if (delayedPoll != null && canPoll()) main.post(delayedPoll);
    }

    @Override
    protected void onStop() {
        closeDesignPreview();
        microphonePermissionOwner = null;
        microphoneJustGranted = false;
        pollingActive = false;
        cancelCatalogRead();
        readerImages.foreground(false);
        if (page == Page.OPENING && openingRequest != null && !isChangingConfigurations()) showHome();
        if (page == Page.PAIR && pairingInvite == null && !isChangingConfigurations()
                && (nearbyAttempt == null || !nearbyAttempt.hasSentFinish())) {
            showHome();
        }
        wifiRevision++;
        currentWifiLink = null;
        if (client != null) hotspotLinks.stop();
        checkingDiscoveredAddress = false;
        stopDiscovery();
        getSystemService(android.net.ConnectivityManager.class).unregisterNetworkCallback(networkChanges);
        if (delayedPoll != null) main.removeCallbacks(delayedPoll);
        cancelReconnect();
        super.onStop();
    }

    private void buildShell() {
        LinearLayout root = vertical();
        root.setBackgroundColor(surfaceColor());
        root.setPadding(dp(12), dp(8), dp(12), dp(8));
        root.setOnApplyWindowInsetsListener((view, insets) -> {
            Insets bars = android.os.Build.VERSION.SDK_INT >= 30
                    ? insets.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.ime()
                            | WindowInsets.Type.displayCutout())
                    : insets.getSystemWindowInsets();
            view.setPadding(dp(12) + bars.left, dp(8) + bars.top,
                    dp(12) + bars.right, dp(8) + bars.bottom);
            keyboardVisible = android.os.Build.VERSION.SDK_INT >= 30
                    ? insets.isVisible(WindowInsets.Type.ime())
                    : insets.getSystemWindowInsetBottom() > insets.getStableInsetBottom();
            updateWorkbenchTabs();
            return insets;
        });

        LinearLayout toolbar = horizontal();
        toolbar.setGravity(Gravity.CENTER_VERTICAL);
        toolbar.setPadding(0, 0, 0, dp(4));
        toolbarBack = new PhoneIconButton(
                this, PhoneIconButton.Kind.BACK, "Back", primaryTextColor());
        toolbarBack.setVisibility(View.GONE);
        toolbar.addView(toolbarBack, new LinearLayout.LayoutParams(dp(48), dp(48)));

        toolbarTitle = text("PeerSpec", 18);
        toolbarTitle.setTypeface(Typeface.DEFAULT, Typeface.BOLD);
        toolbarTitle.setGravity(Gravity.CENTER_VERTICAL);
        toolbarTitle.setSingleLine(true);
        toolbarTitle.setEllipsize(TextUtils.TruncateAt.END);
        toolbar.addView(toolbarTitle, new LinearLayout.LayoutParams(0, dp(48), 1f));

        toolbarActions = horizontal();
        toolbar.addView(toolbarActions, matchWrapInline());
        themeButton = new PhoneIconButton(this, PhoneIconButton.Kind.THEME, "Theme", primaryTextColor());
        themeButton.setOnClickListener(v -> PhoneTheme.showPicker(this));
        toolbar.addView(themeButton, new LinearLayout.LayoutParams(dp(48), dp(48)));
        connectionDot = new PhoneIconButton(
                this, PhoneIconButton.Kind.COMPUTER, "Computer connection status", primaryTextColor());
        connectionDot.setOnClickListener(v -> showConnectionDetails());
        toolbar.addView(connectionDot, new LinearLayout.LayoutParams(dp(48), dp(48)));
        root.addView(toolbar, matchWrap());
        activeComputer = text("", 13);
        activeComputer.setTextColor(accentColor());
        activeComputer.setSingleLine(true);
        activeComputer.setEllipsize(TextUtils.TruncateAt.MIDDLE);
        activeComputer.setGravity(Gravity.CENTER);
        activeComputer.setPaddingRelative(dp(8), 0, dp(8), dp(5));
        root.addView(activeComputer, matchWrap());
        View divider = new View(this);
        divider.setBackgroundColor(dividerColor());
        root.addView(divider, new LinearLayout.LayoutParams(-1, dp(1)));

        statusActions = horizontal();
        statusActions.setGravity(Gravity.CENTER_VERTICAL);
        root.addView(statusActions, matchWrap());

        screenScroll = new ScrollView(this);
        screenScroll.setFillViewport(true);
        screen = vertical();
        screen.setPadding(0, dp(12), 0, dp(24));
        screenScroll.addView(screen, new ScrollView.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT));
        screenScroll.setOnScrollChangeListener((view, scrollX, scrollY, oldScrollX, oldScrollY) -> {
            if (page == Page.DOCUMENT && loadedDocumentRevision != null) {
                rememberReadingPosition(currentSpecification + ":" + currentDocument, scrollY);
            }
            if (page == Page.THREAD && messageList != null && currentDiscussion != null) {
                discussionPositions.put(readingMemoryKey(currentSpecification + ":" + currentDiscussion), scrollY);
                updateLatestAction();
            }
        });
        screen.addOnLayoutChangeListener((v, l, t, r, b, oldL, oldT, oldR, oldB) -> updateLatestAction());
        screenScroll.addOnLayoutChangeListener((v, l, t, r, b, oldL, oldT, oldR, oldB) -> updateLatestAction());
        LinearLayout pageArea = vertical();
        root.addView(pageArea, new LinearLayout.LayoutParams(-1, 0, 1f));
        pageArea.addView(screenScroll, new LinearLayout.LayoutParams(-1, 0, 1f));
        pendingQuestionPanel = new BoundedQuestionPanel(this);
        pendingQuestionPanel.setPadding(dp(8), dp(4), dp(8), dp(4));
        pendingQuestionPanel.setBackground(roundBackground(cardColor()));
        pendingQuestionPanel.setVisibility(View.GONE);
        pageArea.addView(pendingQuestionPanel, matchWrap());
        ScrollView questionScroll = new ScrollView(this);
        pendingQuestionDock = vertical();
        questionScroll.addView(pendingQuestionDock, new ScrollView.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
        pendingQuestionPanel.addView(questionScroll, new LinearLayout.LayoutParams(-1, -2, 1f));
        pendingQuestionSubmit = button("Send answers");
        pendingQuestionSubmit.setOnClickListener(view -> sendPendingQuestion());
        pendingQuestionPanel.addView(pendingQuestionSubmit, matchWrap());
        composerDock = vertical();
        composerDock.setVisibility(View.GONE);
        root.addView(composerDock, matchWrap());
        workbenchTabs = new WorkbenchTabs(this, this::selectSpecifications, this::selectDiscussions,
                this::showConnectionDetails);
        root.addView(workbenchTabs, matchWrap());
        setContentView(root);
        updateToolbar("PeerSpec", null, null);
    }

    private void applyWindowAppearance(Window window) {
        boolean dark = isDarkMode();
        int surface = surfaceColor();
        window.setStatusBarColor(surface);
        window.setNavigationBarColor(surface);
        if (android.os.Build.VERSION.SDK_INT >= 29) {
            window.setStatusBarContrastEnforced(false);
            window.setNavigationBarContrastEnforced(false);
        }
        if (android.os.Build.VERSION.SDK_INT >= 30 && window.getInsetsController() != null) {
            int mask = android.view.WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
                    | android.view.WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
            int appearance = dark ? 0 : mask;
            window.getInsetsController().setSystemBarsAppearance(appearance, mask);
        } else if (android.os.Build.VERSION.SDK_INT >= 23) {
            int flags = window.getDecorView().getSystemUiVisibility();
            flags &= ~View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR;
            if (android.os.Build.VERSION.SDK_INT >= 26) {
                flags &= ~View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR;
            }
            if (!dark) {
                flags |= View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR;
                if (android.os.Build.VERSION.SDK_INT >= 26) {
                    flags |= View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR;
                }
            }
            window.getDecorView().setSystemUiVisibility(flags);
        }
    }

    private boolean isDarkMode() {
        int mode = getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK;
        return mode == Configuration.UI_MODE_NIGHT_YES;
    }

    private int surfaceColor() {
        return getColor(R.color.phone_surface);
    }

    private int primaryTextColor() {
        return getColor(R.color.phone_text);
    }

    private int secondaryTextColor() {
        return getColor(R.color.phone_text_secondary);
    }

    private int cardColor() {
        return isDarkMode() ? 0xFF25262B : 0xFFEDEEF2;
    }

    private int accentColor() { return getColor(R.color.phone_accent); }
    private int dividerColor() { return isDarkMode() ? 0xFF35363C : 0xFFDFE0E6; }
    private int accentSurfaceColor() { return getColor(R.color.phone_accent_surface); }

    private LinearLayout.LayoutParams matchWrapInline() {
        return new LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, dp(48));
    }

    private PhoneIconButton addToolbarAction(PhoneIconButton.Kind kind, String label, View.OnClickListener action) {
        PhoneIconButton button = new PhoneIconButton(this, kind, label, primaryTextColor());
        button.setOnClickListener(action);
        toolbarActions.addView(button, new LinearLayout.LayoutParams(dp(48), dp(48)));
        return button;
    }

    private GradientDrawable roundBackground(int color) {
        GradientDrawable drawable = new GradientDrawable();
        drawable.setColor(color);
        drawable.setCornerRadius(dp(14));
        return drawable;
    }

    private void updateToolbar(String title, String backLabel, Runnable back) {
        updateWorkbenchTabs();
        backAction = back;
        syncSystemBack();
        themeButton.setVisibility(backLabel == null ? View.VISIBLE : View.GONE);
        connectionDot.setVisibility(page == Page.HOME ? View.GONE : page == Page.NEARBY ? View.INVISIBLE : View.VISIBLE);
        if (toolbarActions != null) {
            toolbarActions.removeAllViews();
            toolbarActions.setLayoutParams(matchWrapInline());
        }
        if (toolbarTitle != null) {
            toolbarTitle.setVisibility(View.VISIBLE);
            toolbarTitle.setText(title == null || title.trim().isEmpty() ? "PeerSpec" : title);
            toolbarTitle.setTooltipText(toolbarTitle.getText());
            toolbarTitle.setGravity(page == Page.HOME || page == Page.NEARBY || page == Page.PAIR || page == Page.PAIR_RECOVERY
                    ? Gravity.CENTER : Gravity.START | Gravity.CENTER_VERTICAL);
        }
        if (toolbarBack == null) {
            return;
        }
        if (backLabel == null) {
            toolbarBack.setVisibility(page == Page.HOME ? View.INVISIBLE : View.GONE);
            toolbarBack.setOnClickListener(null);
            toolbarBack.setContentDescription("Back");
        } else {
            toolbarBack.setVisibility(View.VISIBLE);
            toolbarBack.setContentDescription(backLabel);
            toolbarBack.setOnClickListener(v -> back.run());
        }
    }

    private void updateWorkbenchTabs() {
        if (workbenchTabs == null) return;
        String pin = saved == null ? null : saved.hostPin;
        if (!java.util.Objects.equals(tabsPcPin, pin)) {
            tabsPcPin = pin;
            readingLocation = null;
            discussionsLocation = null;
            discussionChooserPosition = null;
            specificationCatalogPosition = null;
            threadListPosition = null;
            pendingListPosition = null;
        }
        boolean visible = saved != null && !keyboardVisible && (page.reading() || page.discussions());
        boolean multiple = saved != null && client != null && (page.reading() || page.discussions())
                && client.savedComputers().size() > 1;
        workbenchTabs.showComputers(multiple);
        activeComputer.setVisibility(multiple ? View.VISIBLE : View.GONE);
        if (multiple) activeComputer.setText(savedComputerName());
        workbenchTabs.setVisibility(visible ? View.VISIBLE : View.GONE);
        workbenchTabs.select(page.discussions());
        workbenchTabs.setNavigationEnabled(pendingSubmissions == 0);
    }

    private String savedComputerName() {
        if (client == null || saved == null) return "Paired computer";
        return computerLabel(saved);
    }

    private String computerLabel(PhoneClient.SavedConnection pc) {
        String name = client.computerName(pc);
        for (PhoneClient.SavedConnection other : client.savedComputers()) {
            if (!other.hostPin.equals(pc.hostPin) && Objects.equals(name, client.computerName(other))) {
                return (name == null ? "Paired computer" : name) + " · " + pc.hostPin.substring(0, 8);
            }
        }
        return name == null ? "Paired computer" : name;
    }

    private void addOtherComputers(ConnectionGroup group) {
        if (unpairing || pendingUnpair != null) return;
        for (PhoneClient.SavedConnection pc : client.savedComputers()) {
            if (saved != null && saved.hostPin.equals(pc.hostPin)) continue;
            String name = computerLabel(pc);
            boolean paused = client.isPaused(pc);
            String label = paused ? "Reconnect to " + name : "Switch to " + name;
            group.addRow(PhoneIconButton.Kind.COMPUTER, name, paused ? "Disconnected · Reconnect" : "Switch to this PC",
                    v -> switchComputer(pc)).setContentDescription(label);
        }
    }

    private void switchComputer(PhoneClient.SavedConnection pc) {
        NearbyRoute route = availableRoute(pc.hostPin, pc.host);
        openKnownComputer(pc, route == null ? pc.host : route.endpoint().host);
    }

    /** Only store a scanned or discovered address after the selected PC authenticates it. */
    private void openKnownComputer(PhoneClient.SavedConnection pc, String host) {
        if (pendingSubmissions != 0 || unpairing || pendingUnpair != null || !resumed) return;
        if (sameSavedConnection(pc, saved)) {
            openSavedComputer(saved, host);
            return;
        }
        rememberLocation();
        invalidateComputerWork();
        try {
            client.selectComputer(pc);
        } catch (IOException failure) {
            showHome();
            showError(failure, this::showHome);
            return;
        }
        selectWorkspace(pc);
        openSavedComputer(pc, host);
    }

    private void selectWorkspace(PhoneClient.SavedConnection pc) {
        saved = pc;
        computerPaused = client.isPaused(pc);
        catalogChoices = new CatalogProjectChoices();
        folderChoices = null;
        currentSpecification = currentSpecificationTitle = currentDocument = currentDocumentTitle = currentDiscussion = null;
        documentTrail.clear();
        workOrigin = null;
        readingLocation = discussionsLocation = null;
        discussionChooserPosition = specificationCatalogPosition = pendingCatalogPosition = null;
        threadListPosition = null;
        restoringThreadAnchor = null;
    }

    private void showConnectionDetails() {
        PhoneClient.SavedConnection expected = saved;
        boolean workspace = page.reading() || page.discussions();
        boolean canManage = workspace && expected != null && !unpairing && pendingSubmissions == 0;
        android.app.Dialog dialog;
        if (canManage) {
            ConnectionGroup group = new ConnectionGroup(this);
            dialog = workspaceDialog("Connections", group);
            String name = savedComputerName();
            connectionsDeviceStatus = group.device(name, workspaceConnectionStatus(), true, "Disconnect from " + name, () -> {
                dialog.dismiss();
                disconnectFromComputer(expected);
            }, "Saved computer options", anchor -> showSavedComputerOptions(anchor, expected, dialog::dismiss));
            addOtherComputers(group);
            group.action(PhoneIconButton.Kind.ADD_COMPUTER, "Add connection", () -> {
                connectionOrigin = new ConnectionOrigin(expected.hostPin, captureWorkbenchLocation());
                dialog.dismiss();
                showNearby();
            });
        } else {
            dialog = new android.app.AlertDialog.Builder(this)
                    .setTitle("Connections")
                    .setMessage(connectionMessage)
                    .setPositiveButton("Done", null)
                    .create();
        }
        connectionsDialog = dialog;
        dialog.setOnDismissListener(closed -> {
            if (connectionsDialog == closed) {
                connectionsDialog = null;
                connectionsDeviceStatus = null;
            }
        });
        dialog.show();
    }

    /** Keep the reader or chat mounted behind this settings screen, including its scroll position. */
    private android.app.Dialog workspaceDialog(String heading, View body) {
        android.app.Dialog dialog = new android.app.Dialog(this, isDarkMode()
                ? android.R.style.Theme_DeviceDefault_NoActionBar : android.R.style.Theme_DeviceDefault_Light_NoActionBar);
        dialog.setTitle(heading);
        LinearLayout surface = vertical();
        surface.setBackgroundColor(surfaceColor());
        surface.setFitsSystemWindows(true);
        LinearLayout content = vertical();
        content.setPadding(dp(12), dp(8), dp(12), dp(8));
        surface.addView(content, new LinearLayout.LayoutParams(-1, -1));

        android.widget.FrameLayout header = new android.widget.FrameLayout(this);
        content.addView(header, new LinearLayout.LayoutParams(-1, dp(52)));
        TextView title = text(heading, 18);
        title.setSingleLine(true);
        title.setEllipsize(TextUtils.TruncateAt.END);
        title.setPaddingRelative(dp(48), 0, dp(48), 0);
        title.setTypeface(Typeface.DEFAULT, Typeface.BOLD);
        title.setGravity(Gravity.CENTER);
        title.setAccessibilityHeading(true);
        header.addView(title, new android.widget.FrameLayout.LayoutParams(-1, dp(48)));
        PhoneIconButton back = new PhoneIconButton(this, PhoneIconButton.Kind.BACK, "Back", primaryTextColor());
        back.setOnClickListener(v -> dialog.dismiss());
        header.addView(back, new android.widget.FrameLayout.LayoutParams(dp(48), dp(48), Gravity.START));
        ScrollView list = new ScrollView(this);
        list.setPadding(0, dp(12), 0, dp(16));
        list.addView(body);
        content.addView(list, matchWrap());
        dialog.setContentView(surface);
        applyWindowAppearance(dialog.getWindow());
        return dialog;
    }

    private String workspaceConnectionStatus() {
        return switch (connectionState) {
            case ONLINE -> "Connected";
            case ERROR -> "Connection interrupted";
            case CONNECTING -> "Connecting…";
            case IDLE -> "Disconnected";
        };
    }

    private void showSavedComputerOptions(View anchor, PhoneClient.SavedConnection expected, Runnable beforeAction) {
        if (unpairing || !sameSavedConnection(saved, expected)) return;
        PopupMenu menu = new PopupMenu(this, anchor);
        menu.getMenu().add("Change address…").setOnMenuItemClickListener(item -> {
            beforeAction.run();
            if (sameSavedConnection(saved, expected)) showAddressDialog();
            return true;
        });
        menu.getMenu().add("Unpair both devices…").setOnMenuItemClickListener(item -> {
            beforeAction.run();
            confirmUnpair(expected);
            return true;
        });
        menu.getMenu().add("Forget on this phone…").setOnMenuItemClickListener(item -> {
            beforeAction.run();
            if (sameSavedConnection(saved, expected)) confirmForgetOnPhone(expected);
            return true;
        });
        menu.show();
    }

    private void showAddressDialog() {
        if (saved == null || client == null) {
            return;
        }
        final PhoneClient.SavedConnection expected = saved;
        LinearLayout content = vertical();
        content.setPadding(dp(24), dp(12), dp(24), 0);
        TextView explanation = text(
                "Enter the PC’s private Wi-Fi address. PeerSpec will verify the encrypted connection before saving it.",
                15);
        explanation.setTextColor(secondaryTextColor());
        explanation.setLineSpacing(dp(2), 1.05f);
        content.addView(explanation, matchWrap());

        EditText address = edit("192.168.1.20", false);
        address.setKeyListener(android.text.method.DigitsKeyListener.getInstance("0123456789."));
        address.setRawInputType(InputType.TYPE_CLASS_NUMBER | InputType.TYPE_NUMBER_FLAG_DECIMAL);
        address.setText(expected.host);
        address.setSelectAllOnFocus(false);
        address.setContentDescription("PC address");
        address.setBackground(roundBackground(cardColor()));
        LinearLayout.LayoutParams addressParams = matchWrap();
        addressParams.setMargins(0, dp(14), 0, 0);
        content.addView(address, addressParams);

        android.app.AlertDialog dialog = new android.app.AlertDialog.Builder(this)
                .setTitle("Change PC address")
                .setView(content)
                .setNegativeButton("Cancel", null)
                .setPositiveButton("Check address", null)
                .create();
        addressDialog = dialog;
        if (page.catalog()) {
            cancelCatalogRead();
            cancelPolling();
        }
        ++addressProbeToken;
        dialog.setOnDismissListener(ignored -> {
            if (addressDialog == dialog) {
                addressDialog = null;
                ++addressProbeToken;
                if (connectionState == Connection.CONNECTING && !address.isEnabled()) {
                    connectionState = addressPreviousState == null ? Connection.IDLE : addressPreviousState;
                    setStatus(addressPreviousMessage);
                }
                if (connectionState == Connection.ERROR) scheduleReconnect();
                else if (page.catalog()) schedulePoll(this::loadCatalog, 0);
            }
        });
        dialog.setOnShowListener(ignored -> dialog.getButton(android.content.DialogInterface.BUTTON_POSITIVE)
                .setOnClickListener(v -> probeAddress(dialog, address, expected)));
        dialog.show();
    }

    private void probeAddress(
            android.app.AlertDialog dialog,
            EditText address,
            PhoneClient.SavedConnection expected) {
        String candidate = address.getText().toString().trim();
        if (!PairingInvite.isValidStoredEndpoint(candidate, expected.port, expected.hostPin)) {
            address.setError("Use a private IPv4 address such as 192.168.1.20.");
            address.requestFocus();
            return;
        }
        if (!sameSavedConnection(saved, expected)) {
            address.setError("The saved computer changed. Close this dialog and try again.");
            return;
        }
        final long token = ++addressProbeToken;
        final long generation = screenGeneration;
        addressPreviousState = connectionState;
        addressPreviousMessage = connectionMessage;
        Button checkButton = dialog.getButton(android.content.DialogInterface.BUTTON_POSITIVE);
        checkButton.setEnabled(false);
        checkButton.setText("Checking…");
        address.setEnabled(false);
        connectionState = Connection.CONNECTING;
        setStatus("Checking computer address…");
        JSONObject request = new JSONObject();
        try {
            request.put("op", "catalog");
        } catch (JSONException error) {
            handleAddressProbeFailure(dialog, address, expected, token, generation, error);
            return;
        }
        PhoneClient.SavedConnection candidateConnection = new PhoneClient.SavedConnection(
                candidate, expected.port, expected.hostPin);
        network.submit(() -> {
            try {
                JSONObject response = computerPaused
                        ? client.openSavedComputer(expected, candidate, null)
                        : client.request(candidateConnection, request);
                main.post(() -> completeAddressProbe(
                        dialog, address, expected, candidate, token, generation, response));
            } catch (Exception error) {
                main.post(() -> handleAddressProbeFailure(
                        dialog, address, expected, token, generation, error));
            }
        });
    }

    private void completeAddressProbe(
            android.app.AlertDialog dialog,
            EditText address,
            PhoneClient.SavedConnection expected,
            String candidate,
            long token,
            long generation,
            JSONObject response) {
        if (!isCurrentAddressProbe(dialog, expected, token, generation)) {
            if (dialog.isShowing()) {
                dialog.dismiss();
            }
            return;
        }
        try {
            JSONObject catalog = responseData(response);
            saved = client.rememberAddress(expected, candidate);
            addressDialog = null;
            dialog.dismiss();
            cancelReconnect();
            if (!page.reading() && !page.discussions()) {
                connectionState = Connection.IDLE;
                showHome();
                setStatus("PC address saved.");
                return;
            }
            showCatalog(catalog);
        } catch (Exception error) {
            handleAddressProbeFailure(dialog, address, expected, token, generation, error);
        }
    }

    private void handleAddressProbeFailure(
            android.app.AlertDialog dialog,
            EditText address,
            PhoneClient.SavedConnection expected,
            long token,
            long generation,
            Exception error) {
        if (!isCurrentAddressProbe(dialog, expected, token, generation)) {
            return;
        }
        connectionState = Connection.ERROR;
        String message = safeMessage(error);
        setStatus(message);
        address.setEnabled(true);
        address.setError(message);
        Button checkButton = dialog.getButton(android.content.DialogInterface.BUTTON_POSITIVE);
        checkButton.setEnabled(true);
        checkButton.setText("Check address");
    }

    private boolean isCurrentAddressProbe(
            android.app.AlertDialog dialog,
            PhoneClient.SavedConnection expected,
            long token,
            long generation) {
        return token == addressProbeToken
                && addressDialog == dialog
                && dialog.isShowing()
                && generation == screenGeneration
                && sameSavedConnection(saved, expected);
    }

    private boolean sameSavedConnection(
            PhoneClient.SavedConnection first,
            PhoneClient.SavedConnection second) {
        return first != null && second != null
                && first.port == second.port
                && first.host.equals(second.host)
                && first.hostPin.equals(second.hostPin);
    }

    private void showHome() {
        rememberLocation();
        workOrigin = null;
        connectionOrigin = null;
        page = Page.HOME;
        connectionState = unpairing ? Connection.CONNECTING : Connection.IDLE;
        pairingInvite = null;
        cancelPolling();
        currentSpecification = null;
        currentSpecificationTitle = null;
        currentDocument = null;
        currentDiscussion = null;
        documentTrail.clear();
        clearScreen();
        updateToolbar("Connections", null, null);
        ConnectionGroup connections = new ConnectionGroup(this);
        screen.addView(connections, matchWrap());
        if (unpairing) {
            setStatus("Unpairing…");
            connections.device(savedComputerName(), connectionMessage, false, connectionMessage, null, null, null);
            return;
        }
        setStatus(computerPaused ? "Disconnected" : "Choose a computer to connect.");
        if (saved != null) {
            PhoneClient.SavedConnection expected = saved;
            String name = savedComputerName();
            connections.device(name, computerPaused ? "Disconnected" : "Paired", false,
                    (computerPaused ? "Reconnect to " : "Connect to ") + name, () -> {
                        if (!resumed || !pollingActive || connections.getParent() != screen) return;
                        NearbyRoute route = availableRoute(expected.hostPin, expected.host);
                        openSavedComputer(expected, route == null ? expected.host : route.endpoint().host);
                    }, "Saved computer options", v -> showSavedComputerOptions(v, expected, () -> {}));
        }
        addOtherComputers(connections);
        if (pendingUnpair == null) {
            connections.action(PhoneIconButton.Kind.ADD_COMPUTER, "Add connection", this::showNearby);
        }
        if (saved == null && client.savedComputers().isEmpty()) {
            TextView setup = text("On your computer, open Settings → Remote control and choose Turn on and pair.", 14);
            setup.setTextColor(secondaryTextColor());
            setup.setPaddingRelative(dp(14), dp(12), dp(14), dp(4));
            screen.addView(setup, matchWrap());
        }
        if (!computerPaused && android.os.Build.VERSION.SDK_INT >= 31) addDiscoveryControls();
    }

    private void disconnectFromComputer(PhoneClient.SavedConnection expected) {
        if (computerPaused || unpairing || !sameSavedConnection(saved, expected)) return;
        try {
            client.pause(expected);
        } catch (IOException error) {
            showConnectionActionFailure("Couldn’t disconnect", error,
                    () -> disconnectFromComputer(expected), null, false);
            return;
        }
        computerPaused = true;
        unpairing = false;
        invalidateComputerWork();
        showHome();
    }

    /** Cancels all activity that could otherwise outlive a deliberate local disconnect. */
    private void invalidateComputerWork() {
        screenGeneration++;
        connectionActionToken++;
        cancelPolling();
        cancelReconnect();
        readerImages.clear();
        readerImages.foreground(false);
        checkingDiscoveredAddress = false;
        network.getQueue().clear();
        if (client != null) client.cancelRequests();
        stopDiscovery();
        if (addressDialog != null) {
            addressDialog.dismiss();
            addressDialog = null;
        }
    }

    private void openSavedComputer(PhoneClient.SavedConnection expected, String host) {
        if (unpairing || !sameSavedConnection(saved, expected)) return;
        connectionOrigin = null;
        showComputerOpening(new ComputerOpening(expected.hostPin, host, null));
    }

    private void openApprovedComputer(PhoneClient.SavedConnection approved) {
        rememberLocation();
        try {
            client.remember(approved);
        } catch (IOException error) {
            showError(error, () -> openApprovedComputer(approved));
            return;
        }
        selectWorkspace(approved);
        pendingUnpair = null;
        unpairing = false;
        computerPaused = false;
        pairingInvite = null;
        openSavedComputer(approved, approved.host);
    }

    private void showComputerOpening(ComputerOpening selection) {
        clearScreen();
        page = Page.OPENING;
        opening = selection;
        updateToolbar("Computer connection", "Back", this::showHome);
        if (selection.error() != null) {
            connectionState = Connection.ERROR;
            String reason = safeMessage(selection.error());
            setStatus(reason);
            boolean needsPairing = selection.error() instanceof PhoneClient.AdmissionRequired;
            ComputerConnectionView.failed(screen, reason, needsPairing ? R.string.pair_again : R.string.pair_retry,
                    needsPairing ? () -> pairSavedComputer(selection)
                            : () -> openSavedComputer(saved, selection.host()), this::showHome);
        } else {
            connectionState = Connection.CONNECTING;
            String name = savedComputerName();
            setStatus(getString(R.string.connection_opening, name));
            ComputerConnectionView.loading(screen, name, this::showHome);
            startOpeningIfVisible();
        }
    }

    private void startOpeningIfVisible() {
        if (!resumed || page != Page.OPENING || opening == null || opening.error() != null || openingRequest != null) return;
        ComputerOpening selection = opening;
        PhoneClient.SavedConnection expected = saved;
        CancellationSignal signal = new CancellationSignal();
        openingRequest = signal;
        runRequestWithFailure(() -> client.openSavedComputer(expected, selection.host(), signal), response -> {
            try {
                JSONObject catalog = responseData(response);
                if (!selection.host().equals(expected.host)) {
                    saved = client.rememberAddress(expected, selection.host());
                }
                if (computerPaused) {
                    client.reconnect(saved);
                    pendingUnpair = null;
                    computerPaused = false;
                }
                readerImages.foreground(pollingActive);
                openComputerCatalog(catalog);
            } catch (Exception error) {
                showOpeningFailure(selection, error);
            }
        }, error -> showOpeningFailure(selection, error));
    }

    private void showOpeningFailure(ComputerOpening selection, Exception error) {
        showComputerOpening(new ComputerOpening(selection.pcPin(), selection.host(), error));
    }

    private void pairSavedComputer(ComputerOpening selection) {
        if (saved == null || !saved.hostPin.equals(selection.pcPin())) return;
        if (android.os.Build.VERSION.SDK_INT < 31) {
            showPairingForm();
            return;
        }
        pairingFromLink = false;
        beginNearbyPair(savedComputerName(), new PhoneClient.SavedConnection(selection.host(), saved.port, saved.hostPin));
    }

    private void cancelOpening() {
        opening = null;
        if (openingRequest != null) {
            openingRequest.cancel();
            openingRequest = null;
        }
    }

    private void confirmUnpair(PhoneClient.SavedConnection expected) {
        if (unpairing || !sameSavedConnection(saved, expected)) return;
        new android.app.AlertDialog.Builder(this)
                .setTitle("Unpair?")
                .setMessage("PeerSpec will ask this computer to remove this phone. You’ll need to pair again to reconnect.")
                .setNegativeButton("Cancel", null)
                .setPositiveButton("Unpair", (dialog, which) -> unpairFromComputer(expected))
                .show();
    }

    private void unpairFromComputer(PhoneClient.SavedConnection expected) {
        if (unpairing || !sameSavedConnection(saved, expected)) return;
        if (!computerPaused) {
            try {
                client.pause(expected);
            } catch (IOException error) {
                showConnectionActionFailure("Couldn’t unpair", error,
                        () -> unpairFromComputer(expected), null, false);
                return;
            }
            computerPaused = true;
            invalidateComputerWork();
        }
        try {
            client.markUnpairPending(expected);
            pendingUnpair = client.pendingUnpair();
        } catch (IOException error) {
            showConnectionActionFailure("Couldn’t prepare unpair", error,
                    () -> unpairFromComputer(expected), null, true);
            return;
        }
        unpairing = true;
        showHome();
        final long token = ++connectionActionToken;
        final long generation = screenGeneration;
        network.getQueue().clear();
        client.cancelRequests();
        network.submit(() -> {
            if (generation != screenGeneration || !computerPaused || !sameSavedConnection(saved, expected)) return;
            try {
                client.unpair(expected);
                main.post(() -> completeUnpair(expected, token, generation));
            } catch (Exception error) {
                main.post(() -> failUnpair(expected, token, generation, error));
            }
        });
    }

    private void completeUnpair(PhoneClient.SavedConnection expected, long token, long generation) {
        if (token != connectionActionToken || generation != screenGeneration || !unpairing
                || !computerPaused || !sameSavedConnection(saved, expected)) return;
        try {
            client.forget(expected);
            showUnpairedHome();
            setStatus("Unpaired from the computer.");
        } catch (Exception error) {
            unpairing = false;
            showLocalUnpairCleanupFailure(expected, error);
        }
    }

    private void showLocalUnpairCleanupFailure(PhoneClient.SavedConnection expected, Exception error) {
        String pairingPin = expected.hostPin;
        showHome();
        connectionState = Connection.ERROR;
        setStatus("Computer unpaired; phone still has the saved pairing");
        clearStatusActions();
        TextView detail = text("Retry to clear the pairing from this phone. " + safeMessage(error), 14);
        detail.setPadding(dp(8), dp(8), dp(8), dp(8));
        LinearLayout recovery = vertical();
        recovery.setPadding(dp(8), dp(8), dp(8), dp(8));
        recovery.addView(detail, matchWrap());
        screen.addView(recovery, matchWrap());
        Button retry = button("Retry");
        retry.setOnClickListener(v -> forgetForPin(pairingPin));
        LinearLayout actions = horizontal();
        actions.setGravity(Gravity.END | Gravity.CENTER_VERTICAL);
        actions.addView(retry, matchWrapInline());
        recovery.addView(actions, matchWrap());
    }

    private void failUnpair(PhoneClient.SavedConnection expected, long token,
            long generation, Exception error) {
        if (token != connectionActionToken || generation != screenGeneration || !unpairing
                || !computerPaused || !sameSavedConnection(saved, expected)) return;
        unpairing = false;
        String pairingPin = expected.hostPin;
        showConnectionActionFailure("Couldn’t unpair on computer", error,
                () -> retryUnpairForPin(pairingPin), () -> confirmForgetForPin(pairingPin), true);
    }

    private void showPendingUnpairRecovery(PhoneClient.SavedConnection expected) {
        String pairingPin = expected.hostPin;
        showConnectionActionFailure("Couldn’t confirm unpair on computer",
                new IOException("The request may have reached the computer. Retry to check again, or forget the pairing on this phone."),
                () -> retryUnpairForPin(pairingPin), () -> confirmForgetForPin(pairingPin), true);
    }

    private void retryUnpairForPin(String pairingPin) {
        if (saved != null && pairingPin.equals(saved.hostPin)) unpairFromComputer(saved);
    }

    private void confirmForgetForPin(String pairingPin) {
        if (saved != null && pairingPin.equals(saved.hostPin)) confirmForgetOnPhone(saved);
    }

    private void forgetForPin(String pairingPin) {
        if (saved != null && pairingPin.equals(saved.hostPin)) forgetConnection(saved);
    }

    private void showConnectionActionFailure(String title, Exception error,
            Runnable retryAction, Runnable forgetAction, boolean navigateHome) {
        if (navigateHome) showHome();
        connectionState = Connection.ERROR;
        setStatus(title);
        LinearLayout recovery = navigateHome ? vertical() : statusActions;
        if (navigateHome) {
            recovery.setPadding(dp(8), dp(8), dp(8), dp(8));
            screen.addView(recovery, matchWrap());
        } else {
            clearStatusActions();
        }
        String message = (navigateHome ? "Still disconnected. " : "The phone is still connected. ")
                + safeMessage(error);
        if (forgetAction != null) {
            message += " If the PC still allows this phone, open Settings → Remote control → Remove access on Windows.";
        }
        TextView detail = text(message, 14);
        detail.setPadding(dp(8), dp(8), dp(8), dp(8));
        recovery.addView(detail, matchWrap());
        Button retry = button("Retry");
        retry.setOnClickListener(v -> { clearStatusActions(); retryAction.run(); });
        LinearLayout actions = horizontal();
        actions.setGravity(Gravity.START | Gravity.CENTER_VERTICAL);
        actions.addView(retry, matchWrapInline());
        if (forgetAction != null) {
            Button forget = inlineButton(secondaryTextColor());
            forget.setText("Forget on this phone");
            forget.setSingleLine(false);
            forget.setOnClickListener(v -> forgetAction.run());
            LinearLayout.LayoutParams params = matchWrapInline();
            params.setMarginStart(dp(8));
            actions.addView(forget, params);
        }
        recovery.addView(actions, matchWrap());
    }

    private void confirmForgetOnPhone(PhoneClient.SavedConnection expected) {
        if (unpairing || !sameSavedConnection(saved, expected)) return;
        String pairingPin = expected.hostPin;
        new android.app.AlertDialog.Builder(this)
                .setTitle("Forget on this phone?")
                .setMessage("This clears the saved pairing only on this phone. The PC may still allow this phone; on Windows, open Remote control and choose Remove access.")
                .setNegativeButton("Cancel", null)
                .setPositiveButton("Forget on this phone", (dialog, which) -> forgetForPin(pairingPin))
                .show();
    }

    private void showNearby() {
        if (unpairing || pendingUnpair != null) return;
        if (android.os.Build.VERSION.SDK_INT < 31) {
            showPairingForm();
            return;
        }
        clearScreen();
        page = Page.NEARBY;
        nearbySearchRequested = true;
        pairingFromLink = false;
        updateToolbar("Add connection", "Back", this::leaveAddConnection);
        TextView instruction = text("In Remote control on your computer, choose Turn on and pair or Pair a phone. Select the computer below or scan its QR code.", 14);
        instruction.setTextColor(secondaryTextColor());
        instruction.setPaddingRelative(dp(14), dp(8), dp(14), 0);
        screen.addView(instruction, matchWrap());
        addDiscoveryControls();
        ConnectionGroup pairing = new ConnectionGroup(this);
        screen.addView(pairing, matchWrap());
        pairing.action(PhoneIconButton.Kind.SCAN, "Scan QR code", this::openQrScanner);
        pairing.action(PhoneIconButton.Kind.ADD_COMPUTER, "Use a pairing link", this::showPairingForm);
    }

    private void leaveAddConnection() {
        ConnectionOrigin origin = connectionOrigin;
        connectionOrigin = null;
        if (origin == null || saved == null || computerPaused || !saved.hostPin.equals(origin.pcPin())) {
            showHome();
            return;
        }
        restoreWorkbenchLocation(origin.workbench());
        showConnectionDetails();
    }

    private void addDiscoveryControls() {
        LinearLayout nearby = vertical();
        screen.addView(nearby, matchWrap());
        LinearLayout header = horizontal();
        header.setGravity(Gravity.CENTER_VERTICAL);
        header.setPaddingRelative(dp(14), dp(12), 0, 0);
        nearby.addView(header, matchWrap());
        TextView heading = text(getString(R.string.pair_nearby_devices), 15);
        heading.setTypeface(Typeface.create("sans-serif-medium", Typeface.NORMAL));
        heading.setTextColor(secondaryTextColor());
        heading.setAccessibilityHeading(true);
        header.addView(heading, new LinearLayout.LayoutParams(0, -2, 1f));
        PhoneIconButton scan = new PhoneIconButton(this, PhoneIconButton.Kind.REFRESH,
                getString(R.string.pair_find_devices), secondaryTextColor());
        scan.setOnClickListener(v -> findComputers());
        header.addView(scan, new LinearLayout.LayoutParams(dp(48), dp(48)));
        nearbyList = new ConnectionGroup(this);
        nearby.addView(nearbyList, matchWrap());
        nearbyHint = text("", 14);
        nearbyHint.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        nearbyHint.setTextColor(secondaryTextColor());
        nearbyHint.setPaddingRelative(dp(14), 0, dp(14), dp(8));
        nearby.addView(nearbyHint, matchWrap());
        if (page == Page.HOME && saved != null) nearby.setVisibility(View.GONE);
        refreshDiscovery();
    }

    private void addPairingHeading() {
        pairingHeading = text("", 20);
        pairingHeading.setTypeface(Typeface.create("sans-serif-medium", Typeface.NORMAL));
        pairingHeading.setPadding(dp(8), dp(16), dp(8), dp(8));
        screen.addView(pairingHeading, matchWrap());
        pairingInstruction = text("", 16);
        pairingInstruction.setTextColor(secondaryTextColor());
        pairingInstruction.setPadding(dp(8), 0, dp(8), dp(16));
        screen.addView(pairingInstruction, matchWrap());
    }

    private LinearLayout showPairingPrompt(String title, int instruction) {
        return showPairingPrompt(title, getString(instruction));
    }

    private LinearLayout showPairingPrompt(String title, String instruction) {
        LinearLayout prompt = (LinearLayout) getLayoutInflater().inflate(R.layout.pairing_prompt, screen, false);
        TextView heading = prompt.findViewById(R.id.pairing_title);
        TextView body = prompt.findViewById(R.id.pairing_instruction);
        heading.setText(title);
        body.setText(instruction);
        screen.addView(prompt);
        return prompt;
    }

    private void refreshDiscovery() {
        if ((computerPaused && !nearbySearchRequested) || !pollingActive || !resumed || client == null
                || android.os.Build.VERSION.SDK_INT < 31) return;
        boolean recovering = connectionState == Connection.ERROR && saved != null && isReadOnlyPage();
        android.net.Network wifi = currentWifiLink == null ? null : currentWifiLink.network();
        if (nearbyList == null && !recovering) {
            stopDiscovery();
            return;
        }
        startHotspotDiscoveryIfAvailable();
        if (discovery != null && Objects.equals(discovery.wifi, wifi)) return;
        stopWifiDiscovery();
        if (wifi == null) {
            if (nearbyHint != null) {
                boolean hotspotOnly = android.os.Build.VERSION.SDK_INT >= 36
                        && !hotspotLinks.snapshot().isEmpty();
                nearbyHint.setText(hotspotOnly ? "" : "Join the same Wi-Fi as your PC.");
                nearbyHint.setVisibility(hotspotOnly || !nearbyRows.isEmpty()
                        ? View.GONE : View.VISIBLE);
                if (hotspotDiscovery != null) updateNearbySearchHint("");
            }
            return;
        }
        if (nearbyHint != null) nearbyHint.setText("Looking on Wi-Fi…");
        long run = ++wifiSearchRevision;
        discovery = new NearbyComputers(this, wifi, hotspotLinks, main, nearbyObserver(false, run));
        discovery.start();
        if (discovery != null) scheduleDiscoveryTimeout(false, run);
        if (hotspotDiscovery != null) updateNearbySearchHint("");
    }

    private void findComputers() {
        if (!pollingActive || !resumed || nearbyList == null || hotspotLinks == null) return;
        nearbySearchRequested = true;
        hotspotLinks.refresh();
        stopDiscovery();
        refreshDiscovery();
        updateNearbySearchHint(android.os.Build.VERSION.SDK_INT >= 36
                ? "Join the same Wi-Fi as your PC or turn on this phone’s hotspot."
                : "Join the same Wi-Fi as your PC.");
    }

    private void startHotspotDiscoveryIfAvailable() {
        if (android.os.Build.VERSION.SDK_INT < 36 || hotspotSearchAttempted
                || hotspotLinks.snapshot().isEmpty()) return;
        hotspotSearchAttempted = true;
        long run = ++hotspotSearchRevision;
        hotspotDiscovery = new NearbyComputers(this, hotspotLinks, main, nearbyObserver(true, run));
        hotspotDiscovery.start();
        if (hotspotDiscovery != null) scheduleDiscoveryTimeout(true, run);
    }

    private NearbyComputers.Observer nearbyObserver(boolean hotspot, long run) {
        return new NearbyComputers.Observer() {
            public void found(String name, PhoneClient.SavedConnection endpoint) {
                if (!currentSearch(hotspot, run)) return;
                if (computerPaused && saved != null && saved.hostPin.equals(endpoint.hostPin)) return;
                if (nearbyList != null) {
                    String scopeName = (hotspot ? "hotspot:" : "wifi:") + name;
                    String key = scopeName + ":" + endpoint.host + ":" + endpoint.port + ":" + endpoint.hostPin;
                    String displayName = ComputerName.from(name);
                    String label = displayName == null ? getString(R.string.pair_nearby_device) : displayName;
                    nearbyRoutes.put(key, new NearbyRoute(key, label, endpoint, hotspot, wifiRevision));
                    refreshNearbyLabels();
                } else if (isReadOnlyPage() && connectionState == Connection.ERROR
                        && saved != null && saved.hostPin.equals(endpoint.hostPin)
                        && !saved.host.equals(endpoint.host) && !checkingDiscoveredAddress) {
                    recoverDiscoveredAddress(saved, endpoint);
                }
            }
            public void lost(String name) {
                if (!currentSearch(hotspot, run)) return;
                removeNearbyRoutes((hotspot ? "hotspot:" : "wifi:") + name + ":");
            }
            public void failed() {
                if (!currentSearch(hotspot, run)) return;
                if (hotspot) stopHotspotDiscovery();
                else stopWifiDiscovery();
                updateNearbySearchHint(hotspot
                        ? "Couldn’t search this hotspot." : "Couldn’t search this Wi-Fi.");
            }
        };
    }

    private boolean currentSearch(boolean hotspot, long run) {
        return hotspot ? hotspotDiscovery != null && hotspotSearchRevision == run
                : discovery != null && wifiSearchRevision == run;
    }

    private boolean admitDiscoveredEndpoint(boolean hotspot, PhoneClient.SavedConnection endpoint) {
        if (hotspot) {
            return HotspotDiscoveryPolicy.accepts(true, hotspotLinks.matchFor(endpoint.host),
                    currentWifiLink != null && WifiLink.admits(getSystemService(
                            android.net.ConnectivityManager.class).getLinkProperties(
                            currentWifiLink.network()), endpoint.host));
        }
        if (currentWifiLink == null) return false;
        return HotspotDiscoveryPolicy.acceptsWifi(
                WifiLink.admits(getSystemService(android.net.ConnectivityManager.class)
                        .getLinkProperties(currentWifiLink.network()), endpoint.host),
                hotspotLinks.matchFor(endpoint.host));
    }

    private void scheduleDiscoveryTimeout(boolean hotspot, long run) {
        NearbyComputers active = hotspot ? hotspotDiscovery : discovery;
        long generation = screenGeneration;
        Runnable timeout = () -> {
            if (!currentSearch(hotspot, run) || active != (hotspot ? hotspotDiscovery : discovery)
                    || generation != screenGeneration) return;
            // Keep the original live Wi-Fi loss notices while a scoped Wi-Fi result is visible.
            // A hotspot-only result must not extend the Wi-Fi search.
            if (!hotspot && nearbyList != null && nearbyRoutes.keySet().stream()
                    .anyMatch(name -> name.startsWith("wifi:"))) return;
            if (hotspot) stopHotspotDiscovery();
            else stopWifiDiscovery();
            updateNearbySearchHint(getString(R.string.pair_no_devices));
        };
        if (hotspot) hotspotDiscoveryTimeout = timeout;
        else discoveryTimeout = timeout;
        main.postDelayed(timeout, 30_000);
    }

    private void wifiChanged(WifiLink next) {
        if (!pollingActive || client == null) return;
        if (Objects.equals(next, currentWifiLink)) return;
        currentWifiLink = next;
        localLinksChanged();
    }

    private void localLinksChanged() {
        if (!pollingActive || client == null) return;
        updatePairingNetwork();
        if (computerPaused && !nearbySearchRequested) return;
        wifiRevision++;
        checkingDiscoveredAddress = false;
        cancelReconnect();
        stopDiscovery();
        refreshDiscovery();
        resumeScannedPairing();
        if (connectionState == Connection.ERROR) scheduleReconnect();
    }

    private void stopDiscovery() {
        stopWifiDiscovery();
        stopHotspotDiscovery();
        hotspotSearchAttempted = false;
    }

    private void stopWifiDiscovery() {
        wifiSearchRevision++;
        if (discoveryTimeout != null) main.removeCallbacks(discoveryTimeout);
        discoveryTimeout = null;
        if (discovery != null) discovery.stop();
        discovery = null;
        removeNearbyRoutes("wifi:");
    }

    private void stopHotspotDiscovery() {
        hotspotSearchRevision++;
        if (hotspotDiscoveryTimeout != null) main.removeCallbacks(hotspotDiscoveryTimeout);
        hotspotDiscoveryTimeout = null;
        if (hotspotDiscovery != null) hotspotDiscovery.stop();
        hotspotDiscovery = null;
        removeNearbyRoutes("hotspot:");
    }

    private void removeNearbyRoutes(String prefix) {
        if (nearbyRoutes.keySet().removeIf(route -> route.startsWith(prefix))) refreshNearbyLabels();
    }

    private void refreshNearbyLabels() {
        if (nearbyList == null) return;
        Map<String, NearbyRoute> devices = new LinkedHashMap<>();
        HashSet<String> paired = new HashSet<>();
        if (page == Page.HOME) {
            for (PhoneClient.SavedConnection pc : client.savedComputers()) paired.add(pc.hostPin);
        }
        for (NearbyRoute route : nearbyRoutes.values()) {
            String pin = route.endpoint().hostPin;
            if (paired.contains(pin)) continue;
            devices.putIfAbsent(pin, route);
        }
        nearbyRows.entrySet().removeIf(entry -> {
            if (devices.containsKey(entry.getKey())) return false;
            nearbyList.removeView(entry.getValue());
            return true;
        });
        for (Map.Entry<String, NearbyRoute> entry : devices.entrySet()) {
            String pin = entry.getKey();
            String label = nearbyDisplayName(entry.getValue(), devices);
            ConnectionGroup.Row row = nearbyRows.get(pin);
            if (row == null) {
                nearbyRows.put(pin, nearbyList.addRow(PhoneIconButton.Kind.COMPUTER, label,
                        view -> selectNearbyComputer(view, pin)));
            } else {
                row.setLabel(label);
            }
        }
        if (page == Page.HOME && saved != null) {
            ((View) nearbyList.getParent()).setVisibility(devices.isEmpty() ? View.GONE : View.VISIBLE);
        }
        nearbyHint.setVisibility(devices.isEmpty() ? View.VISIBLE : View.GONE);
    }

    private String nearbyDisplayName(NearbyRoute device, Map<String, NearbyRoute> devices) {
        String pin = device.endpoint().hostPin;
        boolean duplicate = false;
        int prefix = 0;
        for (NearbyRoute other : devices.values()) {
            if (other == device || !other.name().equals(device.name())) continue;
            duplicate = true;
            if (other.hotspot() != device.hotspot()) continue;
            // Expand only when two devices also share their short public key prefix.
            String otherPin = other.endpoint().hostPin;
            int length = 8;
            while (length < pin.length() && pin.regionMatches(0, otherPin, 0, length)) length += 4;
            prefix = Math.max(prefix, length);
        }
        if (!duplicate) return device.name();
        String detail = prefix == 0 ? (device.hotspot() ? "Hotspot" : "Wi-Fi") : pin.substring(0, prefix);
        return device.name() + " · " + detail;
    }

    /** Select only a route still present on the current network. The TLS connection verifies the key. */
    private NearbyRoute availableRoute(String pin, String savedHost) {
        NearbyRoute first = null;
        for (NearbyRoute route : nearbyRoutes.values()) {
            PhoneClient.SavedConnection endpoint = route.endpoint();
            if (!pin.equals(endpoint.hostPin) || route.revision() != wifiRevision
                    || !admitDiscoveredEndpoint(route.hotspot(), endpoint)) continue;
            if (endpoint.host.equals(savedHost)) return route;
            if (first == null) first = route;
        }
        return first;
    }

    private void selectNearbyComputer(View view, String pin) {
        if (!pollingActive || !resumed || nearbyRows.get(pin) != view) return;
        PhoneClient.SavedConnection known = computerWithPin(pin);
        NearbyRoute route = availableRoute(pin, known == null ? null : known.host);
        if (route == null) return;
        PhoneClient.SavedConnection endpoint = route.endpoint();
        if (known == null) beginNearbyPair(route.name(), endpoint);
        else openKnownComputer(known, endpoint.host);
    }

    private void updateNearbySearchHint(String fallback) {
        if (nearbyHint == null || !nearbyRows.isEmpty()) return;
        nearbyHint.setText(discovery != null && hotspotDiscovery != null
                ? "Looking on Wi-Fi and this phone’s hotspot…"
                : hotspotDiscovery != null ? "Looking on this phone’s hotspot…"
                : discovery != null ? "Looking on Wi-Fi…" : fallback);
        nearbyHint.setVisibility(View.VISIBLE);
    }

    private void recoverDiscoveredAddress(PhoneClient.SavedConnection previous,
            PhoneClient.SavedConnection candidate) {
        if (checkingDiscoveredAddress) return;
        long generation = screenGeneration;
        long linkRevision = wifiRevision;
        checkingDiscoveredAddress = true;
        network.submit(() -> {
            try {
                responseData(client.request(candidate, new JSONObject().put("op", "catalog")));
                main.post(() -> {
                    if (linkRevision != wifiRevision) return;
                    checkingDiscoveredAddress = false;
                    if (!pollingActive || !sameSavedConnection(saved, previous)
                            || generation != screenGeneration || !isReadOnlyPage()
                            || addressDialog != null) return;
                    try {
                        saved = client.rememberAddress(previous, candidate.host);
                        cancelCatalogRead();
                        stopDiscovery();
                        cancelReconnect();
                        connectionState = Connection.ONLINE;
                        setStatus("Connected");
                        clearStatusActions();
                        refreshVisibleReadOnlyScreen();
                    } catch (IOException error) { showError(error, null); }
                });
            } catch (Exception error) {
                // A forged or unreachable advertisement may not change the saved endpoint.
                main.post(() -> {
                    if (linkRevision != wifiRevision) return;
                    checkingDiscoveredAddress = false;
                });
            }
        });
    }

    private void beginNearbyPair(String name, PhoneClient.SavedConnection candidate) {
        beginNearbyPair(name, candidate, () -> beginNearbyPair(name, candidate));
    }

    private void beginNearbyPair(String name, PhoneClient.SavedConnection candidate, Runnable retry) {
        page = Page.PAIR;
        clearScreen();
        cancelPolling();
        updateToolbar("Pair computer", "Cancel", this::exitPairing);
        showPairingPrompt(name, R.string.pair_connecting);
        connectionState = Connection.CONNECTING;
        setStatus("Connecting…");
        long generation = screenGeneration;
        pairingNetwork.execute(() -> {
            try {
                PhoneClient.PairingAttempt attempt = client.beginPairing(candidate);
                main.post(() -> {
                    if (generation != screenGeneration) {
                        withdrawNearbyAttempt(attempt);
                    } else if (resumed) {
                        showNearbyAttempt(attempt);
                    } else {
                        withdrawNearbyAttempt(attempt);
                        showNearbyPairFailure(getString(R.string.pair_retry_interrupted), retry);
                    }
                });
            } catch (Exception error) {
                main.post(() -> {
                    if (generation == screenGeneration) {
                        showNearbyPairFailure(PhoneClient.pairingFailureMessage(error), retry);
                    }
                });
            }
        });
    }

    private void showNearbyPairFailure(String reason, Runnable retry) {
        clearScreen();
        connectionState = Connection.ERROR;
        setStatus(reason);
        LinearLayout prompt = showPairingPrompt(getString(R.string.pair_failed), reason);
        prompt.findViewById(R.id.pairing_retry_actions).setVisibility(View.VISIBLE);
        updateToolbar("Pair computer", "Back", this::returnFromPairing);
        prompt.findViewById(R.id.pairing_find_devices).setOnClickListener(v -> {
            connectionState = Connection.IDLE;
            setStatus("Find your PC to pair.");
            showNearby();
            findComputers();
        });
        prompt.findViewById(R.id.pairing_retry).setOnClickListener(v -> retry.run());
    }

    private void showNearbyAttempt(PhoneClient.PairingAttempt attempt) {
        page = Page.PAIR;
        clearScreen();
        cancelPolling();
        nearbyAttempt = attempt;
        attempt.setVisible(resumed);
        updateToolbar("Pair computer", "Back", this::exitPairing);
        connectionState = Connection.CONNECTING;
        setStatus("Compare the code on your PC.");
        LinearLayout prompt = showPairingPrompt(getString(R.string.pair_compare_title),
                R.string.pair_compare_instruction);
        TextView digits = prompt.findViewById(R.id.pairing_digits);
        digits.setText(attempt.code);
        prompt.findViewById(R.id.pairing_comparison).setVisibility(View.VISIBLE);
        prompt.findViewById(R.id.pairing_cancel).setOnClickListener(v -> exitPairing());
        scheduleNearbyStatus(attempt, 0);
    }

    private void scheduleNearbyStatus(PhoneClient.PairingAttempt attempt, long delayMs) {
        if (resumed && nearbyAttempt == attempt) {
            schedulePoll(() -> pollNearbyPair(attempt), delayMs);
        }
    }

    private void exitPairing() {
        if (nearbyAttempt == null || withdrawNearbyAttempt(nearbyAttempt)) {
            nearbyAttempt = null;
            returnFromPairing();
            return;
        }
        // The final request may already have reached the PC even if its reply was lost.
        leaveRecovery();
    }

    private void returnFromPairing() {
        pairingInvite = null;
        cancelPolling();
        connectionState = Connection.IDLE;
        setStatus("Find your PC to pair.");
        if (pairingFromLink) showPairingForm();
        else showNearby();
    }

    private boolean withdrawNearbyAttempt(PhoneClient.PairingAttempt attempt) {
        if (!attempt.withdraw()) return false;
        if (pairingNetwork.isShutdown()) return true;
        pairingNetwork.execute(() -> {
            try {
                client.cancelPairing(attempt);
            } catch (Exception error) {
                // Without a finish request Windows cannot grant access. Expiry clears its prompt.
                main.post(() -> {
                    if (resumed && (page == Page.HOME || page == Page.NEARBY || page == Page.LINK)) {
                        showError(new IOException("Pairing stopped. Dismiss any remaining request on your PC."), null);
                    }
                });
            }
        });
        return true;
    }

    private void pollNearbyPair(PhoneClient.PairingAttempt attempt) {
        if (!resumed || nearbyAttempt != attempt) return;
        long generation = screenGeneration;
        pairingNetwork.execute(() -> {
            try {
                PhoneClient.PairingState state = client.pairingStatus(attempt);
                if (state == PhoneClient.PairingState.READY) {
                    state = client.finishPairing(attempt);
                }
                boolean approved = state == PhoneClient.PairingState.APPROVED && attempt.hasSentFinish();
                boolean pending = state == PhoneClient.PairingState.PENDING;
                main.post(() -> {
                    if (generation != screenGeneration || !resumed) return;
                    if (approved) {
                        nearbyAttempt = null;
                        openApprovedComputer(attempt.endpoint);
                    } else if (pending) {
                        scheduleNearbyStatus(attempt, 1500);
                    } else {
                        nearbyAttempt = null;
                        if (attempt.hasSentFinish()) client.discardPendingFinish();
                        showNearbyPairFailure("Open Remote control on your computer and start pairing again.",
                                () -> beginNearbyPair(getString(R.string.pair_nearby_device), attempt.endpoint));
                    }
                });
            } catch (Exception error) {
                main.post(() -> {
                    if (generation == screenGeneration && resumed) showError(
                            new IOException(PhoneClient.pairingFailureMessage(error)),
                            () -> pollNearbyPair(attempt));
                });
            }
        });
    }

    private void showPairingForm() {
        clearScreen();
        page = Page.LINK;
        Runnable back = android.os.Build.VERSION.SDK_INT >= 31 ? this::showNearby : this::leaveAddConnection;
        updateToolbar("Pairing link", "Back", back);
        addPairingHeading();
        TextView address = text("", 18);
        pairingAddress = address;
        updatePairingNetwork();
        address.setTypeface(Typeface.MONOSPACE);
        address.setTextColor(primaryTextColor());
        address.setTextIsSelectable(true);
        address.setPadding(dp(8), 0, dp(8), dp(10));
        address.setVisibility(View.GONE);
        Button reveal = inlineButton(accentColor());
        reveal.setText("Show phone address");
        reveal.setOnClickListener(v -> {
            boolean opening = address.getVisibility() != View.VISIBLE;
            address.setVisibility(opening ? View.VISIBLE : View.GONE);
            reveal.setText(opening ? "Hide phone address" : "Show phone address");
        });
        screen.addView(reveal, matchWrapInline());
        screen.addView(address, matchWrap());
        if (android.os.Build.VERSION.SDK_INT >= 31) {
            addIconRow(screen, PhoneIconButton.Kind.SCAN, "Scan QR code", v -> openQrScanner());
        }
        TextView linkLabel = text("Pairing link", 14);
        linkLabel.setPadding(dp(8), dp(26), dp(8), dp(6));
        screen.addView(linkLabel, matchWrap());

        EditText invitation = edit("Paste the link from your PC", false);
        pairingLinkInput = invitation;
        invitation.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_PASSWORD);
        invitation.setTypeface(Typeface.DEFAULT);
        invitation.setImportantForAutofill(View.IMPORTANT_FOR_AUTOFILL_NO);
        invitation.setSaveEnabled(false);
        invitation.setBackground(roundBackground(cardColor()));
        screen.addView(invitation, matchWrap());
        Button pairButton = addButton("Pair computer", v -> {
            try {
                chooseComputer(PairingInvite.parse(invitation.getText().toString()));
            } catch (IllegalArgumentException error) {
                invitation.setError(error.getMessage());
            }
        });
        pairButton.setBackground(roundBackground(accentSurfaceColor()));
        pairButton.setTextColor(accentColor());
        LinearLayout.LayoutParams action = matchWrapInline();
        action.gravity = Gravity.END;
        action.topMargin = dp(10);
        pairButton.setLayoutParams(action);
    }

    private void updatePairingNetwork() {
        if (page != Page.LINK || pairingHeading == null || hotspotLinks == null) return;
        List<HotspotNetwork> hotspots = hotspotLinks.snapshot();
        pairingHeading.setText("Pair with a link");
        pairingInstruction.setText("On your PC, open Remote control and choose Use a pairing link.");
        String addresses = phoneAddresses(hotspots);
        pairingAddress.setText(addresses.isEmpty() ? "No local connection" : addresses);
    }

    private String phoneAddresses(List<HotspotNetwork> hotspots) {
        if (hotspots.isEmpty()) {
            return currentWifiLink == null ? "" : currentWifiLink.address();
        }
        if (hotspots.size() == 1 && currentWifiLink == null) return hotspots.get(0).address();
        StringJoiner addresses = new StringJoiner("\n");
        for (HotspotNetwork hotspot : hotspots) addresses.add("Hotspot · " + hotspot.address());
        if (currentWifiLink != null) addresses.add("Wi-Fi · " + currentWifiLink.address());
        return addresses.toString();
    }

    private void chooseComputer(PairingInvite invitation) {
        String pin = groupedFingerprint(invitation.hostPin);
        new android.app.AlertDialog.Builder(this)
                .setTitle("Verify your computer")
                .setMessage("Match this computer fingerprint in PeerSpec on your PC.\n\n" + pin)
                .setNegativeButton("Cancel", null)
                .setPositiveButton("Fingerprints match", (dialog, which) -> beginPairing(invitation))
                .show();
    }

    private String groupedFingerprint(String pin) {
        return pin.substring(0, 16).replaceAll("(.{4})(?!$)", "$1 ");
    }

    private void beginPairing(PairingInvite invitation) {
        pairingFromLink = true;
        pairingInvite = invitation;
        cancelPolling();
        page = Page.PAIR;
        clearScreen();
        clearStatusActions();
        updateToolbar("Pair computer", "Cancel", this::exitPairing);
        setStatus("Waiting for approval on your computer…");
        TextView explanation = text(
                "Approve this phone in PeerSpec on your computer. Compare the fingerprint before "
                        + "you approve.", 16);
        explanation.setTextColor(secondaryTextColor());
        explanation.setLineSpacing(dp(2), 1.05f);
        explanation.setPadding(0, dp(16), 0, dp(18));
        screen.addView(explanation, matchWrap());
        String shortPin = groupedFingerprint(client.clientPin());
        TextView pin = text("Phone fingerprint\n" + shortPin, 16);
        pin.setTextIsSelectable(true);
        pin.setTypeface(Typeface.MONOSPACE);
        pin.setBackground(roundBackground(cardColor()));
        pin.setPadding(dp(16), dp(16), dp(16), dp(16));
        screen.addView(pin, matchWrap());
        pollPairing();
    }

    private void pollPairing() {
        PairingInvite invitation = pairingInvite;
        if (invitation == null) {
            return;
        }
        runRequest(
                () -> client.requestPairing(invitation),
                response -> {
                    try {
                        JSONObject data = responseData(response);
                        String state = data.optString("state", "");
                        if ("approved".equals(state)) {
                            openApprovedComputer(new PhoneClient.SavedConnection(invitation.host, invitation.port, invitation.hostPin));
                            return;
                        }
                        if (!"pending".equals(state)) {
                            throw new IOException("The computer returned an unknown pairing state.");
                        }
                        setStatus("Waiting for approval on your computer…");
                        schedulePoll(this::pollPairing, 2_000);
                    } catch (Exception error) {
                        showError(error, this::pollPairing);
                    }
                },
                this::pollPairing);
    }

    private void showCatalog() {
        openCatalog(Page.CATALOG, specificationCatalogPosition);
    }

    private void openCatalog(Page destination, CatalogPosition position) {
        if (saved == null) {
            showHome();
            return;
        }
        enterCatalog(destination, position);
        configureCatalogToolbar();
        setStatus("Loading projects…");
        loadCatalog();
    }

    /** Authenticate and refresh availability before re-opening a previous PC's route. */
    private void openComputerCatalog(JSONObject data) throws JSONException {
        RetainedWorkbench previous = computerLocations.get(saved.hostPin);
        if (previous == null) {
            showCatalog(data);
            return;
        }
        PhoneCatalog catalog = PhoneCatalog.read(data);
        client.rememberComputerName(saved, data);
        computerLocations.remove(saved.hostPin);
        WorkbenchLocation location = previous.active();
        if (location.spec() != null && catalog.groups().stream().flatMap(group -> group.specifications().stream())
                .noneMatch(spec -> spec.id().equals(location.spec()))) {
            enterCatalog(Page.CATALOG, null);
            renderCatalog(catalog);
            return;
        }
        restoreComputerState(previous);
        if (location.page().catalog()) {
            enterCatalog(location.page(), location.catalogPosition());
            renderCatalog(catalog);
        } else {
            restoreWorkbenchLocation(location);
        }
    }

    private void showCatalog(JSONObject data) throws JSONException {
        // Pairing and explicit address verification enter the Specifications catalog.
        PhoneCatalog catalog = PhoneCatalog.read(data);
        client.rememberComputerName(saved, data);
        specificationCatalogPosition = null;
        enterCatalog(Page.CATALOG, null);
        renderCatalog(catalog);
    }

    private void enterCatalog(Page destination, CatalogPosition position) {
        workOrigin = null;
        page = destination;
        pendingCatalogPosition = position;
        currentDocument = null;
        currentDiscussion = null;
        currentSpecification = null;
        cancelPolling();
        clearScreen();
    }

    private void renderCatalog(PhoneCatalog catalog) {
        updateWorkbenchTabs();
        if (displayedCatalog == null || connectionState != Connection.ONLINE) {
            connectionState = Connection.ONLINE;
            clearStatusActions();
            setStatus("Connected");
        }
        schedulePoll(this::loadCatalog, CATALOG_REFRESH_MS);
        if (catalog.equals(displayedCatalog)) return;
        CatalogPosition position = catalogPosition();
        pendingCatalogPosition = null;
        displayedCatalog = catalog;
        catalogChoices.useComputer(saved.hostPin);
        screen.removeAllViews();
        workEntry = addIconRow(screen, PhoneIconButton.Kind.WORK, "Active work", v -> {
            workOrigin = page;
            if (page == Page.CATALOG) {
                specificationCatalogPosition = catalogPosition();
                readingLocation = captureWorkbenchLocation();
            } else {
                discussionChooserPosition = catalogPosition();
            }
            showWork();
        });
        catalogRecent = vertical();
        screen.addView(catalogRecent, matchWrap());
        catalogGroups = new ArrayList<>();
        String previous = page == Page.CATALOG ? getPreferences(MODE_PRIVATE).getString(saved.hostPin + ":recentSpec", null) : null;
        for (PhoneCatalog.Group group : catalog.groups()) {
            catalogGroups.add(catalogGroup(group, previous, catalogRecent));
        }
        if (!catalogSearchOpen) {
            configureCatalogToolbar();
            addCatalogToolbarActions();
        }
        catalogEmpty = text("No specifications on this computer", 16);
        catalogEmpty.setPadding(dp(8), dp(16), dp(8), 0);
        screen.addView(catalogEmpty, matchWrap());
        if (!catalogSearchOpen && position != null && position.query() != null) {
            openCatalogSearch(false);
            catalogSearchField.setText(position.query());
            catalogSearchField.setSelection(catalogSearchField.length());
        } else {
            applyCatalogFilter();
        }
        long generation = screenGeneration;
        screenScroll.post(() -> {
            if (screenGeneration == generation) screenScroll.scrollTo(0, position == null ? 0 : position.scrollY());
        });
    }

    private CatalogPosition catalogPosition() {
        if (catalogGroups == null) return pendingCatalogPosition;
        String query = catalogSearchField == null ? null : catalogSearchField.getText().toString();
        return new CatalogPosition(query, screenScroll.getScrollY());
    }

    private void configureCatalogToolbar() {
        if (page == Page.DISCUSSION_CATALOG) {
            updateToolbar("Choose a specification", "Back to specifications", this::selectSpecifications);
        } else {
            updateToolbar("Your specifications", null, this::showHome);
        }
    }

    private void openCatalogSearch() {
        openCatalogSearch(true);
    }

    private void openCatalogSearch(boolean focus) {
        if (!page.catalog() || catalogSearchOpen) {
            return;
        }
        catalogSearchOpen = true;
        updateToolbar("Search specifications", "Close search", this::closeCatalogSearch);
        toolbarTitle.setVisibility(View.GONE);
        toolbarActions.setLayoutParams(new LinearLayout.LayoutParams(0, dp(48), 1f));
        catalogSearchField = edit("Find a specification", false);
        catalogSearchField.setSingleLine(true);
        catalogSearchField.setTextSize(16);
        catalogSearchField.setContentDescription("Find a specification");
        catalogSearchField.setBackground(roundBackground(cardColor()));
        catalogSearchField.setPadding(dp(12), 0, dp(12), 0);
        toolbarActions.addView(catalogSearchField, new LinearLayout.LayoutParams(-1, dp(48)));
        catalogSearchField.addTextChangedListener(new TextWatcher() {
            @Override public void beforeTextChanged(CharSequence s, int start, int count, int after) { }
            @Override public void onTextChanged(CharSequence s, int start, int before, int count) {
                applyCatalogFilter();
            }
            @Override public void afterTextChanged(Editable s) { }
        });
        if (focus) {
            catalogSearchField.requestFocus();
            getSystemService(android.view.inputmethod.InputMethodManager.class)
                    .showSoftInput(catalogSearchField, android.view.inputmethod.InputMethodManager.SHOW_IMPLICIT);
        }
    }

    private void closeCatalogSearch() {
        if (!page.catalog() || !catalogSearchOpen) {
            return;
        }
        dismissCatalogSearchField();
        configureCatalogToolbar();
        addCatalogToolbarActions();
        applyCatalogFilter();
    }

    private void dismissCatalogSearchField() {
        if (catalogSearchField != null) {
            getSystemService(android.view.inputmethod.InputMethodManager.class)
                    .hideSoftInputFromWindow(catalogSearchField.getWindowToken(), 0);
            catalogSearchField = null;
        }
        catalogSearchOpen = false;
    }

    private void addCatalogToolbarActions() {
        addToolbarAction(PhoneIconButton.Kind.SEARCH, "Find a specification", v -> openCatalogSearch());
        if (catalogGroups != null && !catalogGroups.isEmpty()) {
            addToolbarAction(PhoneIconButton.Kind.MORE, "Project options", this::showCatalogOptions);
        }
    }

    private void showCatalogOptions(View anchor) {
        if (!page.catalog() || catalogSearchOpen || catalogGroups == null) return;
        boolean anyExpanded = false;
        boolean anyCollapsed = false;
        ArrayList<String> ids = new ArrayList<>();
        for (CatalogGroupView group : catalogGroups) {
            ids.add(group.id());
            if (catalogChoices.expanded(group.id())) anyExpanded = true;
            else anyCollapsed = true;
        }
        android.widget.PopupMenu menu = new android.widget.PopupMenu(this, anchor);
        if (anyExpanded) {
            menu.getMenu().add("Collapse all").setOnMenuItemClickListener(item -> {
                catalogChoices.setAllExpanded(ids, false);
                applyCatalogFilter();
                return true;
            });
        }
        if (anyCollapsed) {
            menu.getMenu().add("Expand all").setOnMenuItemClickListener(item -> {
                catalogChoices.setAllExpanded(ids, true);
                applyCatalogFilter();
                return true;
            });
        }
        menu.show();
    }

    private void applyCatalogFilter() {
        if (!page.catalog()) {
            return;
        }
        String needle = catalogSearchField == null
                ? ""
                : catalogSearchField.getText().toString().trim().toLowerCase(java.util.Locale.ROOT);
        boolean searching = !needle.isEmpty();
        if (workEntry != null) workEntry.setVisibility(searching ? View.GONE : View.VISIBLE);
        if (catalogRecent != null) {
            catalogRecent.setVisibility(!searching && catalogRecent.getChildCount() > 0
                    ? View.VISIBLE : View.GONE);
        }
        boolean any = false;
        if (catalogGroups != null) {
            for (CatalogGroupView group : catalogGroups) {
                boolean hasRows = updateCatalogRows(group, needle);
                boolean matched = !searching || hasRows
                        || group.title().toLowerCase(java.util.Locale.ROOT).contains(needle);
                group.root().setVisibility(matched ? View.VISIBLE : View.GONE);
                boolean expanded = catalogChoices.expanded(group.id());
                group.heading().setClickable(!searching);
                group.heading().setFocusable(!searching);
                group.heading().setContentDescription(searching ? group.title()
                        : (expanded ? "Collapse " : "Expand ") + group.title());
                if (group.specifications().isEmpty()) {
                    group.footer().setVisibility(expanded || searching ? View.VISIBLE : View.GONE);
                } else {
                    boolean hasMore = group.specifications().size() > CatalogProjectChoices.INITIAL_SPECIFICATIONS;
                    group.footer().setVisibility(!searching && expanded && hasMore ? View.VISIBLE : View.GONE);
                    boolean showsAll = catalogChoices.showsAll(group.id());
                    group.footer().setText(showsAll ? "Show less" : "Show more");
                    group.footer().setContentDescription((showsAll ? "Show fewer" : "Show more")
                            + " specifications in " + group.title());
                }
                any |= matched;
            }
        }
        if (catalogEmpty != null) {
            catalogEmpty.setText(!searching
                    ? "No specifications on this computer" : "No matching specifications");
            catalogEmpty.setVisibility(any ? View.GONE : View.VISIBLE);
        }
    }

    private boolean updateCatalogRows(CatalogGroupView group, String needle) {
        boolean searching = !needle.isEmpty();
        LinearLayout rows = group.rows();
        int visibleCount = 0;
        for (int index = 0; index < group.specifications().size(); index++) {
            CatalogEntry entry = group.specifications().get(index);
            if (!catalogChoices.showsSpecification(group.id(), index, searching,
                    entry.searchText().contains(needle))) {
                // Outside search, each project's visible specifications form a prefix.
                if (!searching) break;
                continue;
            }
            View current = rows.getChildAt(visibleCount);
            if (current == null || current.getTag() != entry) {
                if (current != null) rows.removeViews(visibleCount, rows.getChildCount() - visibleCount);
                PhoneCatalog.Specification specification = entry.specification();
                addIconRow(rows, PhoneIconButton.Kind.FILE, specification.title(),
                        v -> openCatalogSpecification(specification)).setTag(entry);
            }
            visibleCount++;
        }
        if (visibleCount < rows.getChildCount()) {
            rows.removeViews(visibleCount, rows.getChildCount() - visibleCount);
        }
        return visibleCount > 0;
    }

    private void openCatalogSpecification(PhoneCatalog.Specification specification) {
        if (page == Page.DISCUSSION_CATALOG) {
            discussionChooserPosition = catalogPosition();
            showDiscussions(specification.id(), specification.title(), null);
        } else {
            specificationCatalogPosition = catalogPosition();
            showSpecification(specification.id(), specification.title());
        }
    }

    private CatalogGroupView catalogGroup(PhoneCatalog.Group projectGroup, String previous, LinearLayout recent) {
        String id = projectGroup.id();
        String project = projectGroup.title();
        LinearLayout group = vertical();
        TextView heading = text(project, 15);
        heading.setTypeface(Typeface.create("sans-serif-medium", Typeface.NORMAL));
        heading.setTextColor(secondaryTextColor());
        heading.setPadding(dp(8), dp(20), dp(8), dp(6));
        heading.setMinimumHeight(dp(48));
        heading.setGravity(Gravity.CENTER_VERTICAL);
        heading.setFocusable(true);
        TypedValue selectable = new TypedValue();
        getTheme().resolveAttribute(android.R.attr.selectableItemBackground, selectable, true);
        heading.setBackgroundResource(selectable.resourceId);
        heading.setOnClickListener(v -> {
            catalogChoices.setExpanded(id, !catalogChoices.expanded(id));
            applyCatalogFilter();
        });
        group.addView(heading, matchWrap());
        screen.addView(group, matchWrap());
        LinearLayout rows = vertical();
        group.addView(rows, matchWrap());
        ArrayList<CatalogEntry> entries = new ArrayList<>(projectGroup.specifications().size());
        for (PhoneCatalog.Specification specification : projectGroup.specifications()) {
            String specId = specification.id();
            String title = specification.title();
            entries.add(new CatalogEntry(specification,
                    (project + " " + title).toLowerCase(java.util.Locale.ROOT)));
            if (specId.equals(previous)) {
                String path = getPreferences(MODE_PRIVATE).getString(saved.hostPin + ":recentPath", null);
                String docTitle = getPreferences(MODE_PRIVATE).getString(saved.hostPin + ":recentTitle", null);
                if (path != null && docTitle != null) {
                    TextView label = text("Continue reading", 14);
                    label.setTextColor(accentColor());
                    label.setPadding(dp(12), dp(12), dp(12), 0);
                    recent.addView(label, matchWrap());
                    addIconRow(recent, PhoneIconButton.Kind.FILE, docTitle, v -> {
                        specificationCatalogPosition = catalogPosition();
                        currentSpecificationTitle = title;
                        showDocument(specId, path, docTitle, ReaderOrigin.CATALOG);
                    });
                    recent.setBackground(roundBackground(cardColor()));
                }
            }
        }
        if (entries.isEmpty()) {
            TextView empty = text("No specifications available", 14);
            empty.setTextColor(secondaryTextColor());
            empty.setPadding(dp(8), 0, dp(8), dp(8));
            group.addView(empty, matchWrap());
            return new CatalogGroupView(id, project, group, heading, entries, rows, empty);
        }
        TextView showMore = text("Show more", 15);
        showMore.setTextColor(accentColor());
        showMore.setGravity(Gravity.CENTER_VERTICAL);
        showMore.setMinimumHeight(dp(48));
        showMore.setPadding(dp(48), 0, dp(8), 0);
        showMore.setFocusable(true);
        showMore.setBackgroundResource(selectable.resourceId);
        showMore.setOnClickListener(v -> {
            catalogChoices.setShowAll(id, !catalogChoices.showsAll(id));
            applyCatalogFilter();
        });
        group.addView(showMore, matchWrap());
        return new CatalogGroupView(id, project, group, heading, entries, rows, showMore);
    }

    private void rememberReadDocument(String spec, String path, String title) {
        if (saved == null) return;
        String host = saved.hostPin;
        getPreferences(MODE_PRIVATE).edit().putString(host + ":recentSpec", spec)
                .putString(host + ":recentPath", path).putString(host + ":recentTitle", title).apply();
    }

    private void loadCatalog() {
        if (!page.catalog() || !pollingActive || computerPaused || catalogRead != null || saved == null) return;
        if (addressDialog != null && addressDialog.isShowing()) return;
        cancelPolling();
        PhoneClient.SavedConnection target = saved;
        CancellationSignal read = new CancellationSignal();
        catalogRead = read;
        runScreenWork(() -> {
            read.throwIfCanceled();
            JSONObject response = client.request(target, new JSONObject().put("op", "catalog"), read);
            JSONObject data = responseData(response);
            PhoneCatalog catalog = PhoneCatalog.read(data);
            client.rememberComputerName(target, data);
            return catalog;
        }, catalog -> {
            if (catalogRead != read) return;
            catalogRead = null;
            stopDiscovery();
            cancelReconnect();
            renderCatalog(catalog);
        }, error -> {
            if (catalogRead != read) return;
            catalogRead = null;
            showError(error, this::loadCatalog);
        });
    }

    private void cancelCatalogRead() {
        if (catalogRead != null) {
            catalogRead.cancel();
            catalogRead = null;
        }
    }

    private void showSpecification(String id, String title) {
        page = Page.SPECIFICATION;
        currentSpecification = id;
        currentSpecificationTitle = title;
        currentDocument = null;
        currentDiscussion = null;
        cancelPolling();
        clearScreen();
        updateToolbar(title, "Back to specifications", this::showCatalog);
        setStatus("Loading " + title + "…");
        JSONObject request = new JSONObject();
        try {
            request.put("op", "files");
            request.put("spec", id);
        } catch (JSONException error) {
            showError(error, () -> showSpecification(id, title));
            return;
        }
        requestFromSavedComputer(request, response -> {
            try {
                setStatus("Connected");
                JSONArray files = responseData(response).getJSONArray("files");
                if (files.length() == 0) {
                    screen.addView(text("This specification has no readable documents.", 16), matchWrap());
                    return;
                }
                List<SpecificationFileTree.File> inventory = new ArrayList<>(files.length());
                for (int i = 0; i < files.length(); i++) {
                    JSONObject file = files.getJSONObject(i);
                    String path = file.getString("path");
                    String fileTitle = file.optString("title", path);
                    String kind = file.optString("kind", "");
                    boolean readable = switch (kind) {
                        case "markdown", "source" -> true;
                        case "image" -> ReaderImageData.localImagePath(path);
                        case "" -> !file.has("kind") && file.optBoolean("readable", false);
                        default -> false;
                    };
                    inventory.add(new SpecificationFileTree.File(path, fileTitle, readable));
                }
                if (folderChoices == null || !saved.hostPin.equals(folderChoices.pcPin()) || !id.equals(folderChoices.specId())) {
                    folderChoices = new FolderChoices(saved.hostPin, id, new HashSet<>());
                }
                addFileTreeRows(screen, new SpecificationFileTree(inventory), "", folderChoices);
            } catch (Exception error) {
                showError(error, () -> showSpecification(id, title));
            }
        }, () -> showSpecification(id, title));
    }

    private void addFileTreeRows(LinearLayout parent, SpecificationFileTree tree, String folder, FolderChoices choices) {
        for (SpecificationFileTree.Row entry : tree.children(folder)) {
            if (entry.folder()) {
                LinearLayout children = vertical();
                LinearLayout row = addIconRow(parent, PhoneIconButton.Kind.FOLDER, entry.name(), null);
                parent.addView(children, matchWrap());
                Runnable update = () -> {
                    boolean open = choices.expanded().contains(entry.path());
                    row.getChildAt(0).setSelected(open);
                    row.getChildAt(0).invalidate();
                    row.setContentDescription((open ? "Collapse " : "Expand ") + entry.path());
                    children.removeAllViews();
                    if (open) addFileTreeRows(children, tree, entry.path(), choices);
                };
                row.setPaddingRelative(dp(Math.min(entry.depth(), 5) * 14), 0, 0, 0);
                row.setOnClickListener(v -> {
                    if (!choices.expanded().remove(entry.path())) choices.expanded().add(entry.path());
                    update.run();
                });
                update.run();
            } else {
                SpecificationFileTree.File file = entry.file();
                String label = file.readable() ? entry.name() : entry.name() + " · Desktop only";
                LinearLayout row = addIconRow(parent, PhoneIconButton.Kind.FILE, label,
                        v -> showDocument(choices.specId(), file.path(), file.title(), ReaderOrigin.SPECIFICATION),
                        TextUtils.TruncateAt.MIDDLE);
                row.setPaddingRelative(dp(Math.min(entry.depth(), 5) * 14), 0, 0, 0);
                row.setEnabled(file.readable());
                row.setContentDescription(file.readable() ? file.path() : file.path() + ", desktop only");
                row.setTooltipText(file.path());
            }
        }
    }

    private void showDocument(String spec, String path, String title, ReaderOrigin origin) {
        documentTrail.clear();
        openReaderDocument(spec, path, title, origin, null);
    }

    private void openReaderDocument(String spec, String path, String title, ReaderOrigin origin, String fragment) {
        linkedHeading = fragment;
        page = Page.DOCUMENT;
        readerOrigin = origin;
        currentSpecification = spec;
        currentDocument = path;
        currentDiscussion = null;
        loadedDocumentRevision = null;
        String specificationTitle = currentSpecificationTitle;
        cancelPolling();
        clearScreen();
        currentDocumentTitle = friendlyDocumentTitle(path, title);
        configureDocumentToolbar(spec, path, currentDocumentTitle, specificationTitle, false);
        setStatus("Loading " + currentDocumentTitle + "…");
        requestDocument(spec, path, currentDocumentTitle);
    }

    private String friendlyDocumentTitle(String path, String title) {
        String value = title == null || title.trim().isEmpty() ? path : title.trim();
        String withoutExtension = value.replaceFirst("(?i)\\.md$", "");
        if (withoutExtension.equalsIgnoreCase("requirements")) return "Requirements";
        if (withoutExtension.equalsIgnoreCase("design")) return "Design";
        if (withoutExtension.equalsIgnoreCase("tasks")) return "Tasks";
        return withoutExtension;
    }

    private void configureDocumentToolbar(
            String spec, String path, String title, String specificationTitle, boolean showOutline) {
        if (!documentTrail.isEmpty()) {
            updateToolbar(title, "Back to " + documentTrail.peek().title(), () -> {
                PreviousDocument previous = documentTrail.pop();
                openReaderDocument(spec, previous.path(), previous.title(), readerOrigin, null);
            });
        } else if (readerOrigin == ReaderOrigin.CATALOG) {
            updateToolbar(title, "Back to specifications", this::showCatalog);
        } else {
            updateToolbar(title, "Back to specification", () -> showSpecification(
                    spec, specificationTitle == null ? "Specification" : specificationTitle));
        }
        Runnable discuss = () -> openDocumentDiscussion("Discuss document", "", path);
        View toolbar = (View) toolbarTitle.getParent();
        int width = toolbar.getWidth();
        if (width == 0) width = dp(getResources().getConfiguration().screenWidthDp - 24);
        // Back, Outline, Discuss and connection status each take a 48dp touch target.
        float titleSpace = Math.min(toolbarTitle.getPaint().measureText(title), dp(160));
        if (showOutline && width - dp(4 * 48) < titleSpace) {
            addToolbarAction(PhoneIconButton.Kind.MORE, "Document actions", anchor -> {
                PopupMenu menu = new PopupMenu(this, anchor);
                menu.getMenu().add("Outline").setOnMenuItemClickListener(item -> {
                    showDocumentOutline();
                    return true;
                });
                menu.getMenu().add("Discuss this document").setOnMenuItemClickListener(item -> {
                    discuss.run();
                    return true;
                });
                menu.show();
            });
        } else {
            if (showOutline) addToolbarAction(PhoneIconButton.Kind.OUTLINE, "Outline", v -> showDocumentOutline());
            addToolbarAction(PhoneIconButton.Kind.DISCUSS, "Discuss this document", v -> discuss.run());
        }
    }

    private void requestDocument(String spec, String path, String title) {
        if (saved == null) {
            showHome();
            return;
        }
        if (ReaderImageData.localImagePath(path)) {
            requestImageFile(spec, path, title);
            return;
        }
        JSONObject request = new JSONObject();
        try {
            request.put("op", "document");
            request.put("spec", spec);
            request.put("path", path);
        } catch (JSONException error) {
            showError(error, () -> requestDocument(spec, path, title));
            return;
        }
        String positionKey = spec + ":" + path;
        requestFromSavedComputer(request, response -> {
            try {
                JSONObject data = responseData(response);
                String revision = data.getString("revision");
                boolean firstLoad = loadedDocumentRevision == null;
                if (firstLoad) {
                    rememberReadDocument(spec, path, title);
                }
                int previousPosition = firstLoad ? readReadingPosition(positionKey) : screenScroll.getScrollY();
                if (firstLoad) {
                    clearScreen();
                    configureDocumentToolbar(
                            spec, path, title,
                            currentSpecificationTitle == null ? "Specification" : currentSpecificationTitle,
                            !data.has("source"));
                }
                boolean changed = !revision.equals(loadedDocumentRevision);
                if (changed) {
                    renderDocument(data);
                    setStatus(firstLoad ? "Connected" : "Document updated");
                    long generation = screenGeneration;
                    screenScroll.post(() -> {
                        if (screenGeneration != generation) return;
                        String fragment = linkedHeading;
                        linkedHeading = null;
                        if (fragment == null || !scrollToHeading(fragment)) screenScroll.scrollTo(0, previousPosition);
                    });
                } else {
                    setStatus("Connected");
                }
                schedulePoll(() -> requestDocument(spec, path, title), 4_000);
            } catch (Exception error) {
                showError(error, () -> requestDocument(spec, path, title));
            }
        }, () -> requestDocument(spec, path, title));
    }

    private ReaderImages.Source imageSource(String spec) {
        PhoneClient.SavedConnection target = saved;
        return (path, revision, offset, cancellation) -> {
            if (!ReaderImageData.localImagePath(path)) throw ReaderImageData.invalid();
            JSONObject request = new JSONObject().put("op", "image").put("spec", spec).put("path", path)
                    .put("offset", offset);
            if (revision != null) request.put("revision", revision);
            JSONObject response = client.request(target, request, cancellation);
            if (!response.optBoolean("ok")) {
                throw new ReaderImages.Refused(response.optString("error", "The computer declined the image."));
            }
            JSONObject chunk = response.optJSONObject("data");
            if (chunk == null) throw ReaderImageData.invalid();
            return chunk;
        };
    }

    private void requestImageFile(String spec, String path, String title) {
        if (fileImageView != null) return;
        int width = screenScroll.getWidth();
        int height = screenScroll.getHeight();
        if (width <= 0) width = getResources().getDisplayMetrics().widthPixels;
        if (height <= 0) height = getResources().getDisplayMetrics().heightPixels;
        android.widget.ImageView preview = new android.widget.ImageView(this);
        fileImageView = preview;
        preview.setVisibility(View.INVISIBLE);
        preview.setScaleType(android.widget.ImageView.ScaleType.FIT_CENTER);
        android.widget.FrameLayout frame = new android.widget.FrameLayout(this);
        frame.addView(preview, new android.widget.FrameLayout.LayoutParams(-1, -1));
        android.widget.ProgressBar loading = new android.widget.ProgressBar(this);
        loading.setContentDescription("Loading image");
        frame.addView(loading, new android.widget.FrameLayout.LayoutParams(dp(32), dp(32), Gravity.CENTER));
        screen.addView(frame, new LinearLayout.LayoutParams(-1, Math.max(dp(96), height - dp(80))));
        clearStatusActions();
        ReaderImages.Job job = new ReaderImages.Job(path, null, width, height, bitmap -> {
            frame.removeView(loading);
            preview.setImageBitmap(bitmap);
            preview.setContentDescription(title);
            preview.setVisibility(View.VISIBLE);
            rememberReadDocument(spec, path, title);
            connectionState = Connection.ONLINE;
            cancelReconnect();
            clearStatusActions();
            setStatus("Connected");
        }, error -> {
            screen.removeView(frame);
            fileImageView = null;
            Runnable retry = () -> requestDocument(spec, path, title);
            if (error instanceof ReaderImageData.InvalidPreview || error instanceof JSONException) {
                // The authenticated read succeeded but the returned bytes cannot be previewed.
                connectionState = Connection.ONLINE;
                cancelReconnect();
                setStatus("Connected");
                statusActions.addView(text("Image preview unavailable.", 15), new LinearLayout.LayoutParams(0, -2, 1f));
                Button retryButton = button("Retry");
                retryButton.setOnClickListener(v -> retry.run());
                statusActions.addView(retryButton, matchWrapInline());
            } else {
                showError(error, retry);
            }
        });
        readerImages.show(imageSource(spec), Collections.singletonList(job), ReaderImages.FILE_PIXELS);
    }

    private void renderDocument(JSONObject data) throws JSONException {
        boolean source = data.has("source");
        Object content = data.get(source ? "source" : "html");
        if (!(content instanceof String body)) throw new JSONException("Missing document content.");
        String revision = data.getString("revision");
        if (revision.equals(loadedDocumentRevision)) return;
        closeDesignPreview();
        readerImages.clear();
        screen.removeAllViews();
        documentView = null;
        markdownReader = null;
        if (source) {
            if (HtmlDesign.isDesign(currentDocument)) {
                Button preview = button("Preview HTML");
                preview.setOnClickListener(v -> openDesignPreview(preview));
                screen.addView(preview, matchWrapInline());
            }
            documentView = selectableDocumentText();
            documentView.setPadding(dp(10), dp(12), dp(10), dp(12));
            documentView.setTypeface(Typeface.MONOSPACE);
            documentView.setText(body);
            screen.addView(documentView, matchWrap());
        } else {
            ReaderImageMarkup.Document doc = ReaderImageMarkup.prepare(body, currentSpecification);
            int width = screenScroll.getWidth();
            if (width <= 0) width = getResources().getDisplayMetrics().widthPixels;
            markdownReader = new MarkdownReader(this, doc, width - screen.getPaddingLeft() - screen.getPaddingRight(),
                    this::selectableDocumentText, this::normalizeNativeHtml, this::followReaderLink);
            screen.addView(markdownReader, matchWrap());
            readerImages.show(imageSource(currentSpecification), markdownReader.images(), ReaderImages.INLINE_PIXELS);
        }
        loadedDocumentRevision = revision;
    }

    private TextView selectableDocumentText() {
        TextView view = text("", 16);
        view.setLinkTextColor(accentColor());
        view.setTextIsSelectable(true);
        view.setLineSpacing(dp(3), 1.06f);
        view.setCustomSelectionActionModeCallback(new ActionMode.Callback() {
            @Override public boolean onCreateActionMode(ActionMode mode, Menu menu) {
                menu.add(Menu.NONE, R.id.selection_chat, 0, "Chat").setShowAsAction(MenuItem.SHOW_AS_ACTION_IF_ROOM);
                menu.add(Menu.NONE, R.id.selection_agent, 1, "Your agent").setShowAsAction(MenuItem.SHOW_AS_ACTION_IF_ROOM);
                return true;
            }

            @Override public boolean onPrepareActionMode(ActionMode mode, Menu menu) {
                return false;
            }

            @Override public boolean onActionItemClicked(ActionMode mode, MenuItem item) {
                int id = item.getItemId();
                if (id != R.id.selection_chat && id != R.id.selection_agent) return false;
                int anchor = view.getSelectionStart(), focus = view.getSelectionEnd();
                if (anchor < 0 || focus < 0) return false;
                String selected = view.getText().subSequence(Math.min(anchor, focus), Math.max(anchor, focus)).toString().trim();
                if (selected.isEmpty()) return false;
                ComposerMode target = id == R.id.selection_chat ? ComposerMode.CHAT : ComposerMode.ANSWER_ONLY;
                mode.finish();
                String key = draftKey(currentSpecification, null);
                android.content.SharedPreferences drafts = getPreferences(MODE_PRIVATE);
                if (drafts.getString(key, "").trim().isEmpty() && !composerImages.hasDraft(key)) {
                    drafts.edit().putInt("mode:" + key, target.stored).apply();
                } else {
                    target = ComposerMode.restored(drafts.getInt("mode:" + key, 0));
                }
                openDocumentDiscussion(target.label, selected, null);
                return true;
            }

            @Override public void onDestroyActionMode(ActionMode mode) { }
        });
        return view;
    }

    private void followReaderLink(ReaderLink link) {
        if (link.external() != null) {
            new android.app.AlertDialog.Builder(this)
                    .setTitle("External link")
                    .setMessage(link.external())
                    .setPositiveButton("Copy link", (dialog, which) -> {
                        android.content.ClipboardManager clipboard = getSystemService(android.content.ClipboardManager.class);
                        clipboard.setPrimaryClip(android.content.ClipData.newPlainText("Link", link.external()));
                    })
                    .setNegativeButton("Close", null).show();
        } else if (link.document() == null || link.document().equals(currentDocument)) {
            if (link.fragment().isEmpty()) screenScroll.scrollTo(0, 0);
            else scrollToHeading(link.fragment());
        } else {
            documentTrail.push(new PreviousDocument(currentDocument, currentDocumentTitle));
            String path = link.document();
            openReaderDocument(currentSpecification, path, path.substring(path.lastIndexOf('/') + 1), readerOrigin,
                    link.fragment().isEmpty() ? null : link.fragment());
        }
    }

    private boolean scrollToHeading(String fragment) {
        if (markdownReader != null && markdownReader.scrollTo(screenScroll, fragment)) return true;
        android.widget.Toast.makeText(this, "Heading unavailable", android.widget.Toast.LENGTH_SHORT).show();
        return false;
    }

    private void showDocumentOutline() {
        MarkdownReader reader = markdownReader;
        String[] headings = reader == null ? new String[0] : reader.headings();
        if (headings.length == 0) {
            new android.app.AlertDialog.Builder(this)
                    .setTitle("Outline")
                    .setMessage("This document has no headings.")
                    .setPositiveButton("Done", null)
                    .show();
            return;
        }
        new android.app.AlertDialog.Builder(this)
                .setTitle("Outline")
                .setItems(headings, (dialog, which) -> {
                    if (reader == markdownReader) reader.scrollTo(screenScroll, which);
                })
                .setNegativeButton("Close", null)
                .show();
    }

    private DiscussionListPosition discussionListPosition() {
        if (page == Page.THREAD) return threadListPosition;
        if (page != Page.DISCUSSIONS) return null;
        // During a restore the rows currently on screen represent only part of the requested list.
        if (pendingListPosition != null) return pendingListPosition;
        return new DiscussionListPosition(Math.max(1, discussionPagesLoaded), screenScroll.getScrollY());
    }

    private void showWork() {
        cancelPolling();
        clearScreen();
        page = Page.WORK;
        currentSpecification = currentSpecificationTitle = currentDiscussion = currentDocument = null;
        updateToolbar("Active work", "Back", () -> {
            if (workOrigin == Page.DISCUSSION_CATALOG) openCatalog(Page.DISCUSSION_CATALOG, discussionChooserPosition);
            else {
                discussionsLocation = null;
                showCatalog();
            }
        });
        screen.addView(text("Checking your computer…", 16), matchWrap());
        loadWork();
    }

    private void loadWork() {
        cancelPolling();
        clearStatusActions();
        requestFromSavedComputer(new JSONObject(Collections.singletonMap("op", "work")), response -> {
            try {
                AgentWork snapshot = AgentWork.read(responseData(response));
                if (!snapshot.equals(activeWork)) renderWork(snapshot);
                setStatus("Connected");
                schedulePoll(this::loadWork, CATALOG_REFRESH_MS);
            } catch (IOException | JSONException error) {
                showError(error, this::loadWork);
            }
        }, this::loadWork);
    }

    private void renderWork(AgentWork snapshot) {
        activeWork = snapshot;
        screen.removeAllViews();
        ConnectionGroup rows = new ConnectionGroup(this);
        screen.addView(rows, matchWrap());
        for (AgentWork.Item item : snapshot.items()) {
            rows.addRow(PhoneIconButton.Kind.DISCUSS, item.title(), item.specification() + "\n" + item.state(), v -> {
                currentSpecificationTitle = item.specification();
                showThread(item.spec(), item.discussion(), item.title(), null);
            });
        }
        if (snapshot.truncated() || snapshot.items().isEmpty()) {
            TextView note = text(snapshot.truncated() ? "Open PeerSpec on your PC to see more work."
                    : "No agents running or questions waiting.", 16);
            note.setTextColor(secondaryTextColor());
            note.setPadding(dp(12), dp(16), dp(12), dp(16));
            screen.addView(note, matchWrap());
        }
    }

    private void showDiscussions(String spec, String title, DiscussionListPosition position) {
        workOrigin = null;
        page = Page.DISCUSSIONS;
        currentSpecification = spec;
        currentSpecificationTitle = title;
        currentDocument = null;
        currentDiscussion = null;
        cancelPolling();
        clearScreen();
        pendingListPosition = position;
        discussionPagesLoaded = 0;
        screenScroll.scrollTo(0, 0);
        if (readingLocation != null && spec.equals(readingLocation.spec())) {
            String backLabel = readingLocation.page() == Page.DOCUMENT ? "Back to document" : "Back to specification";
            updateToolbar(title, backLabel, this::selectSpecifications);
        } else {
            updateToolbar(title, "Choose a specification", () -> openCatalog(Page.DISCUSSION_CATALOG, discussionChooserPosition));
        }
        setStatus("Loading conversations…");
        addIconRow(screen, PhoneIconButton.Kind.NEW_CHAT, "Start a conversation",
                v -> showThread(spec, null, "New discussion", discussionListPosition()));
        loadDiscussions(spec, 0);
    }

    private void loadDiscussions(String spec, long after) {
        clearStatusActions();
        pendingDiscussionCursor = after;
        Runnable retry = () -> loadDiscussions(spec, after);
        JSONObject request = new JSONObject();
        try {
            request.put("op", "discussions");
            request.put("spec", spec);
            request.put("after", after);
        } catch (JSONException error) {
            showError(error, retry);
            return;
        }
        requestFromSavedComputer(request, response -> {
            try {
                JSONObject pageData = responseData(response);
                JSONArray discussions = pageData.getJSONArray("discussions");
                boolean more = pageData.getBoolean("has_more");
                long next = more ? pageData.getLong("next_after") : 0;
                if (more && (next <= after || discussions.length() == 0)) {
                    throw new JSONException("The computer returned an invalid conversation page.");
                }
                setStatus("Connected");
                if (after == 0 && discussions.length() == 0) {
                    screen.addView(text("No conversations yet.", 16), matchWrap());
                }
                for (int i = 0; i < discussions.length(); i++) {
                    JSONObject discussion = discussions.optJSONObject(i);
                    if (discussion == null) {
                        continue;
                    }
                    String id = discussion.optString("id", "");
                    String discussionTitleValue = discussion.optString("title", "").trim();
                    final String discussionTitle = discussionTitleValue.isEmpty()
                            ? "Discussion" : discussionTitleValue;
                    LinearLayout row = addIconRow(screen, PhoneIconButton.Kind.DISCUSS,
                            discussionTitle, v -> showThread(spec, id, discussionTitle, discussionListPosition()));
                    boolean resolved = discussion.optBoolean("resolved");
                    if (resolved) {
                        TextView state = text("Resolved", 13);
                        state.setTextColor(secondaryTextColor());
                        state.setPaddingRelative(0, 0, dp(8), 0);
                        row.addView(state, new LinearLayout.LayoutParams(-2, -2));
                    }
                    row.setContentDescription("Conversation: " + discussionTitle + (resolved ? ", resolved" : ""));
                    row.setTooltipText(discussionTitle);
                }
                pendingDiscussionCursor = null;
                discussionPagesLoaded++;
                if (more && pendingListPosition != null && discussionPagesLoaded < pendingListPosition.pages()) {
                    loadDiscussions(spec, next);
                    return;
                }
                if (more) {
                    addIconRow(screen, PhoneIconButton.Kind.CHEVRON, "More conversations", v -> {
                        screen.removeView(v);
                        loadDiscussions(spec, next);
                    });
                }
                restoreDiscussionScroll();
            } catch (Exception error) {
                showError(error, retry);
            }
        }, retry);
    }

    private void restoreDiscussionScroll() {
        final DiscussionListPosition position = pendingListPosition;
        if (position == null) return;
        long generation = screenGeneration;
        screenScroll.getViewTreeObserver().addOnPreDrawListener(new ViewTreeObserver.OnPreDrawListener() {
            @Override public boolean onPreDraw() {
                screenScroll.getViewTreeObserver().removeOnPreDrawListener(this);
                if (generation == screenGeneration && pendingListPosition == position) {
                    screenScroll.scrollTo(0, position.scrollY());
                    pendingListPosition = null;
                }
                return true;
            }
        });
    }

    private void showThread(String spec, String discussion, String title, DiscussionListPosition parentList) {
        threadListPosition = parentList;
        restoringThreadAnchor = null;
        page = Page.THREAD;
        currentSpecification = spec;
        currentDiscussion = discussion;
        cancelPolling();
        clearScreen();
        configureThreadToolbar(title);
        setStatus("Loading conversation…");
        if (discussion == null) {
            renderComposer(spec, null);
            updateThreadState("open", null);
            setStatus("Ready");
            return;
        }
        requestThread(spec, discussion, title, false);
    }

    private void configureThreadToolbar(String title) {
        updateToolbar(title, workOrigin != null ? "Back to active work"
                : currentDocument == null ? "Back to conversations" : "Back to document", this::leaveThread);
        if (currentDiscussion != null) {
            latestMessage = addToolbarAction(PhoneIconButton.Kind.LATEST, "Jump to latest message", v -> {
                restoringThreadAnchor = null;
                screenScroll.scrollTo(0, screen.getHeight());
            });
            updateLatestAction();
            addToolbarAction(PhoneIconButton.Kind.MORE, "Conversation actions", this::showConversationActions);
        }
    }

    private void updateLatestAction() {
        if (latestMessage != null) {
            latestMessage.setVisibility(messageList != null && !isNearLatest() ? View.VISIBLE : View.GONE);
        }
    }

    private void showConversationActions(View anchor) {
        PopupMenu menu = new PopupMenu(this, anchor);
        long generation = screenGeneration;
        menu.getMenu().add("Review changes").setOnMenuItemClickListener(item -> {
            if (generation == screenGeneration) showChanges();
            return true;
        });
        String run = stoppableRun;
        if (run != null && stoppingRun == null) {
            menu.getMenu().add("Stop agent").setEnabled(!sending && !answeringQuestion)
                    .setOnMenuItemClickListener(item -> {
                        if (generation == screenGeneration && run.equals(stoppableRun)) confirmStop(run);
                        return true;
                    });
        }
        menu.show();
    }

    private void confirmStop(String run) {
        long generation = screenGeneration;
        new android.app.AlertDialog.Builder(this)
                .setTitle("Stop this agent turn?")
                .setMessage("Stop work in “" + toolbarTitle.getText() + "”? Changes already made will remain.")
                .setNegativeButton("Keep running", null)
                .setPositiveButton("Stop agent", (dialog, which) -> {
                    if (generation != screenGeneration) return;
                    if (run.equals(stoppableRun) && stoppingRun == null && pendingSubmissions == 0) {
                        requestStop(run);
                    } else {
                        android.widget.Toast.makeText(this, "The turn changed. Check its status before stopping.",
                                android.widget.Toast.LENGTH_SHORT).show();
                    }
                }).show();
    }

    private void requestStop(String run) {
        String spec = currentSpecification;
        String discussion = currentDiscussion;
        String title = visibleToolbarTitle("Conversation");
        Runnable refresh = () -> requestThread(spec, discussion, title, false);
        JSONObject request = conversationRequest("stop");
        try {
            request.put("run_id", run);
        } catch (JSONException error) {
            showError(error, refresh);
            return;
        }
        PhoneClient.SavedConnection computer = saved;
        stoppingRun = run;
        cancelPolling();
        updateThreadState("working", null);
        Consumer<Exception> unconfirmed = error -> {
            stoppingRun = null;
            stoppableRun = null;
            threadStateView.setVisibility(View.GONE);
            showError(error, refresh);
        };
        // A lost reply is ambiguous. Re-read the thread, never replay Stop on reconnect.
        runSubmission(() -> client.request(computer, request), response -> {
            try {
                if (!responseData(response).getBoolean("stop_requested")) {
                    throw new IOException("The computer did not confirm the stop request.");
                }
                refresh.run();
            } catch (IOException | JSONException error) {
                unconfirmed.accept(error);
            }
        }, error -> unconfirmed.accept(new IOException("Couldn’t confirm Stop. Refresh the conversation.")));
    }

    private JSONObject conversationRequest(String operation) {
        Map<String, String> fields = new HashMap<>();
        fields.put("op", operation);
        fields.put("spec", currentSpecification);
        fields.put("id", currentDiscussion);
        return new JSONObject(fields);
    }

    private void showChanges() {
        LinearLayout body = vertical();
        android.app.Dialog dialog = workspaceDialog("Changes", body);
        changesDialog = dialog;
        dialog.setOnDismissListener(closed -> {
            if (changesDialog == closed) changesDialog = null;
        });
        dialog.show();
        loadReview(dialog, body, conversationRequest("changes"), data -> renderChanges(body, data));
    }

    private void renderChanges(LinearLayout body, JSONObject data) throws JSONException {
        JSONArray changes = data.getJSONArray("changes");
        for (int index = 0; index < changes.length(); index++) {
            JSONObject change = changes.getJSONObject(index);
            String changeId = change.getString("change_id");
            TextView heading = text("Change " + change.getLong("ordinal") + " · " + change.getString("status"), 15);
            heading.setAccessibilityHeading(true);
            heading.setTextColor(secondaryTextColor());
            heading.setPaddingRelative(dp(12), dp(14), dp(12), dp(6));
            body.addView(heading, matchWrap());
            ConnectionGroup files = new ConnectionGroup(this);
            body.addView(files, matchWrap());
            JSONArray paths = change.getJSONArray("files");
            for (int file = 0; file < paths.length(); file++) {
                String path = paths.getString(file);
                JSONObject request = conversationRequest("diff").put("change_id", changeId).put("path", path);
                files.action(PhoneIconButton.Kind.FILE, path, () -> showDiff(path, request));
            }
        }
        if (data.getBoolean("truncated")) body.addView(text("Open PeerSpec on your PC for more changes.", 15));
        else if (changes.length() == 0) body.addView(text("No changes in this conversation.", 16));
    }

    private void showDiff(String path, JSONObject request) {
        LinearLayout body = vertical();
        android.app.Dialog dialog = workspaceDialog("File changes", body);
        diffDialog = dialog;
        dialog.setOnDismissListener(closed -> {
            if (diffDialog == closed) diffDialog = null;
        });
        dialog.show();
        loadReview(dialog, body, request, data -> renderDiff(body, path, data));
    }

    private void closeReview() {
        if (diffDialog != null) diffDialog.dismiss();
        if (changesDialog != null) changesDialog.dismiss();
    }

    private void renderDiff(LinearLayout body, String path, JSONObject data) throws JSONException {
        if (!path.equals(data.getString("path"))) throw new JSONException("The file changed. Reopen the comparison.");
        TextView heading = text(path + " · " + data.getString("kind"), 16);
        heading.setAccessibilityHeading(true);
        heading.setPadding(0, 0, 0, dp(12));
        body.addView(heading, matchWrap());
        if (data.isNull("diff")) {
            body.addView(text(data.getString("reason"), 16));
            return;
        }
        TextView lines = text("", 14);
        lines.setTypeface(Typeface.MONOSPACE);
        lines.setTextIsSelectable(true);
        lines.setText(PhoneDiff.colorLines(this, data.getString("diff")));
        body.addView(lines, matchWrap());
    }

    private interface ReviewContent { void render(JSONObject data) throws JSONException; }

    private void loadReview(android.app.Dialog dialog, LinearLayout body, JSONObject request, ReviewContent content) {
        body.removeAllViews();
        body.addView(text("Loading changes…", 16));
        PhoneClient.SavedConnection computer = saved;
        Consumer<Exception> failed = error -> {
            if (!dialog.isShowing()) return;
            body.removeAllViews();
            body.addView(text(safeMessage(error), 16));
            Button retry = button("Retry");
            retry.setOnClickListener(v -> loadReview(dialog, body, request, content));
            body.addView(retry, matchWrapInline());
        };
        runScreenWork(() -> client.request(computer, request), response -> {
            if (!dialog.isShowing()) return;
            body.removeAllViews();
            try {
                content.render(responseData(response));
            } catch (IOException | JSONException error) {
                failed.accept(error);
            }
        }, failed);
    }

    private void leaveThread() {
        if (pendingSubmissions > 0) {
            android.widget.Toast.makeText(this, "Waiting for the computer…", android.widget.Toast.LENGTH_SHORT).show();
            return;
        }
        if (workOrigin != null) {
            showWork();
        } else if (currentDocument != null) {
            discussionsLocation = null;
            openReaderDocument(currentSpecification, currentDocument, currentDocumentTitle, readerOrigin, null);
        } else {
            showDiscussions(currentSpecification, currentSpecificationTitle, threadListPosition);
        }
    }

    private void requestThread(String spec, String discussion, String title, boolean olderPage) {
        long requestAfter = olderPage ? olderCursor : 0;
        JSONObject request = new JSONObject();
        try {
            request.put("op", "thread");
            request.put("spec", spec);
            request.put("id", discussion);
            // Omitting after asks the host for the latest bounded page. Polls use that same
            // bounded page so revisions and withdrawals of visible messages are reconciled.
            // Older pages are opt-in and walk forward from the beginning of the transcript.
            if (olderPage) {
                request.put("after", requestAfter);
            }
        } catch (JSONException error) {
            showError(error, () -> requestThread(spec, discussion, title, olderPage));
            return;
        }
        requestFromSavedComputer(request, response -> {
            try {
                JSONObject data = responseData(response);
                String positionKey = readingMemoryKey(spec + ":" + discussion);
                String threadTitle = data.optString("title", title);
                boolean firstLoad = messageList == null;
                boolean wasAtLatest = firstLoad ? !discussionPositions.containsKey(positionKey) : isNearLatest();
                int previousPosition = firstLoad ? discussionPositions.getOrDefault(positionKey, 0) : screenScroll.getScrollY();
                if (firstLoad) {
                    clearScreen();
                    configureThreadToolbar(threadTitle);
                } else if (!threadTitle.contentEquals(toolbarTitle.getText())) {
                    toolbarTitle.setText(threadTitle);
                }
                TranscriptPage snapshot = threadPage(data);
                renderMessages(data.getJSONArray("messages"), snapshot, olderPage);
                renderComposer(spec, discussion);
                if (!olderPage) {
                    latestPage = snapshot;
                } else if (snapshot.lastOrdinal != null) {
                    olderCursor = snapshot.lastOrdinal;
                }
                boolean hasMoreOlder = latestPage != null && latestPage.hasUnloadedHistory(olderCursor)
                        && (!olderPage || snapshot.hasMore);
                updateOlderMessagesButton(spec, discussion, threadTitle, hasMoreOlder);
                if (!olderPage) {
                    updateApprovalStatus(data);
                    updateRunControl(data);
                    renderPendingQuestion(data.optJSONObject("question"));
                    updateThreadState(data.getString("status"), data.optJSONObject("agent_activity"));
                }
                clearStatusActions();
                if (!sending) setStatus("Ready");
                ThreadAnchor anchor = restoringThreadAnchor;
                if (!olderPage && anchor != null && !messageViews.containsKey(anchor.key())
                        && anchor.ordinal() <= snapshot.after) {
                    restoreEarlierMessage(spec, discussion, threadTitle, anchor);
                    return;
                }
                long generation = screenGeneration;
                screenScroll.post(() -> {
                    if (screenGeneration != generation) return;
                    // A background refresh must not move keyboard focus out of the composer.
                    if (anchor != null) scrollToThreadAnchor(anchor);
                    else screenScroll.scrollTo(0, !olderPage && wasAtLatest ? screen.getHeight() : previousPosition);
                });
                if (!sending) schedulePoll(() -> requestThread(spec, discussion, threadTitle, false), 2_000);
            } catch (Exception error) {
                showError(error, () -> requestThread(spec, discussion, title, olderPage));
            }
        }, () -> requestThread(spec, discussion, title, olderPage));
    }

    private void updateRunControl(JSONObject data) throws JSONException {
        // A desktop predating Stop can still return a complete transcript and agent activity.
        stoppableRun = stoppingRun = null;
        if (!data.has("stop_requested")) return;
        boolean requested = data.getBoolean("stop_requested");
        stoppableRun = data.isNull("run_id") ? null : data.getString("run_id");
        if (requested) stoppingRun = stoppableRun;
    }

    private static TranscriptPage threadPage(JSONObject data) throws JSONException {
        return new TranscriptPage(data.getLong("after"), data.isNull("next_after") ? null : data.getLong("next_after"),
                data.getBoolean("has_more"));
    }

    private ThreadAnchor visibleThreadAnchor() {
        if (restoringThreadAnchor != null) return restoringThreadAnchor;
        if (messageList == null || isNearLatest()) return null;
        int top = screenScroll.getScrollY() - messageList.getTop();
        ThreadAnchor first = null;
        for (Map.Entry<String, MessageRow> entry : messageViews.entrySet()) {
            MessageRow row = entry.getValue();
            if (row.ordinal != null && row.container.getBottom() > top
                    && (first == null || row.ordinal < first.ordinal())) {
                first = new ThreadAnchor(entry.getKey(), row.ordinal, top - row.container.getTop());
            }
        }
        return first;
    }

    private void scrollToThreadAnchor(ThreadAnchor anchor) {
        restoringThreadAnchor = null;
        MessageRow row = messageViews.get(anchor.key());
        // A withdrawn message can disappear between rotation and the authenticated read.
        if (row != null) {
            int offset = Math.min(anchor.offset(), Math.max(0, row.container.getHeight() - 1));
            screenScroll.scrollTo(0, messageList.getTop() + row.container.getTop() + offset);
        }
    }

    private void restoreEarlierMessage(String spec, String discussion, String title, ThreadAnchor anchor)
            throws JSONException {
        // Fetch only the visible page. Long discussions can have hundreds of previously loaded pages.
        JSONObject request = new JSONObject().put("op", "thread").put("spec", spec).put("id", discussion)
                .put("after", Math.max(0, anchor.ordinal() - 1));
        Runnable retry = () -> requestThread(spec, discussion, title, false);
        requestFromSavedComputer(request, response -> {
            try {
                JSONObject data = responseData(response);
                renderMessages(data.getJSONArray("messages"), threadPage(data), true);
                long generation = screenGeneration;
                screenScroll.post(() -> {
                    if (generation == screenGeneration) scrollToThreadAnchor(anchor);
                });
                schedulePoll(() -> requestThread(spec, discussion, title, false), 2_000);
            } catch (Exception error) {
                showError(error, retry);
            }
        }, retry);
    }

    private void updateOlderMessagesButton(
            String spec, String discussion, String title, boolean available) {
        if (!available) {
            if (moreMessagesButton != null) {
                screen.removeView(moreMessagesButton);
                moreMessagesButton = null;
            }
            return;
        }
        if (moreMessagesButton != null) {
            return;
        }
        moreMessagesButton = button("Load older messages");
        moreMessagesButton.setOnClickListener(view -> {
            screen.removeView(view);
            moreMessagesButton = null;
            cancelPolling();
            requestThread(spec, discussion, title, true);
        });
        screen.addView(moreMessagesButton, 0, matchWrap());
    }

    private static final class MessageRow {
        final LinearLayout container;
        final TextView text;
        final Long ordinal;
        final List<MessageImagePreview> attachments = new ArrayList<>();
        long version;

        MessageRow(LinearLayout container, TextView text, Long ordinal, long version) {
            this.container = container;
            this.text = text;
            this.ordinal = ordinal;
            this.version = version;
        }
    }

    private void renderMessages(JSONArray messages, TranscriptPage snapshot, boolean olderPage) throws JSONException {
        if (messageList == null) {
            messageList = vertical();
            messageList.setPadding(dp(4), dp(4), dp(4), dp(12));
            screen.addView(messageList, matchWrap());
        }
        for (int i = 0; i < messages.length(); i++) {
            JSONObject message = messages.getJSONObject(i);
            String author = readableAuthor(message.optString("author", "PeerSpec"));
            boolean withdrawn = message.optBoolean("withdrawn", false);
            String body = withdrawn ? "Message withdrawn" : message.optString("text", "");
            String key = message.optString("id", "").trim();
            Long ordinal = null;
            if (message.has("ordinal") && !message.isNull("ordinal")) {
                ordinal = message.optLong("ordinal");
            }
            if (key.isEmpty()) {
                key = ordinal == null ? "page:" + snapshot.after + ":" + i : "ordinal:" + ordinal;
            } else {
                key = "id:" + key;
            }
            long version = message.has("version") && !message.isNull("version")
                    ? message.optLong("version") : 0;
            snapshot.record(key);
            MessageRow existing = messageViews.get(key);
            if (existing == null) {
                boolean fromYou = "You".equals(author);
                LinearLayout messageRow = horizontal();
                messageRow.setGravity(fromYou ? Gravity.END : Gravity.START);
                messageRow.setTag(ordinal);

                LinearLayout messageColumn = vertical();
                messageColumn.setGravity(fromYou ? Gravity.END : Gravity.START);
                TextView authorLabel = text(author, 12);
                authorLabel.setTextColor(secondaryTextColor());
                authorLabel.setGravity(fromYou ? Gravity.END : Gravity.START);
                authorLabel.setPadding(dp(4), 0, dp(4), dp(4));
                messageColumn.addView(authorLabel, new LinearLayout.LayoutParams(
                        ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT));

                TextView row = text(body, 16);
                row.setTextIsSelectable(true);
                row.setLineSpacing(dp(2), 1.06f);
                row.setPadding(dp(fromYou ? 14 : 4), dp(fromYou ? 9 : 1), dp(fromYou ? 14 : 4), dp(fromYou ? 9 : 3));
                row.setMaxWidth(dp(320));
                if (fromYou) row.setBackground(roundBackground(cardColor()));
                messageColumn.addView(row, new LinearLayout.LayoutParams(
                        ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT));
                messageRow.addView(messageColumn, new LinearLayout.LayoutParams(
                        ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT));
                LinearLayout.LayoutParams params = matchWrap();
                params.setMargins(0, 0, 0, dp(12));
                existing = new MessageRow(messageRow, row, ordinal, version);
                messageViews.put(key, existing);
                messageList.addView(messageRow, insertionIndex(ordinal, olderPage), params);
            } else if (version >= existing.version) {
                if (!body.contentEquals(existing.text.getText())) existing.text.setText(body);
                existing.version = version;
            } else {
                continue;
            }
            JSONArray attachments = withdrawn ? null : message.optJSONArray("attachments");
            int count = attachments == null ? 0 : attachments.length();
            LinearLayout column = (LinearLayout) existing.text.getParent();
            while (existing.attachments.size() > count) {
                column.removeView(existing.attachments.remove(existing.attachments.size() - 1));
            }
            for (int index = 0; index < count; index++) {
                if (index == existing.attachments.size()) {
                    MessageImagePreview preview = new MessageImagePreview(this, readerImages,
                            MessageImagePreview.source(client, saved, currentSpecification, currentDiscussion),
                            message.optString("id", "").trim());
                    column.addView(preview, matchWrapInline());
                    existing.attachments.add(preview);
                }
                existing.attachments.get(index).bind(attachments.getJSONObject(index), false);
            }
        }
        messageViews.entrySet().removeIf(entry -> {
            MessageRow row = entry.getValue();
            if (!snapshot.withdrew(entry.getKey(), row.ordinal)) return false;
            messageList.removeView(row.container);
            return true;
        });
    }

    private QuestionScope questionScope() {
        return saved == null || currentSpecification == null || currentDiscussion == null ? null
                : new QuestionScope(saved.hostPin, currentSpecification, currentDiscussion);
    }

    private void renderPendingQuestion(JSONObject wire) throws JSONException {
        QuestionScope scope = questionScope();
        if (scope == null || wire == null || wire.has("approval")) {
            // The host omits approvals and secret answers. Never retain or present them here.
            questionDrafts.remove(scope);
            detachPendingQuestion();
            return;
        }
        String runId = wire.getString("run_id");
        String requestId = wire.getString("request_id");
        long revision = wire.getLong("revision");
        JSONArray rawQuestions = wire.getJSONArray("questions");
        if (runId.trim().isEmpty() || requestId.trim().isEmpty()
                || revision < 0 || rawQuestions.length() == 0) {
            throw new JSONException("Invalid pending question");
        }
        ArrayList<PendingQuestion.Item> questions = new ArrayList<>();
        HashSet<String> questionIds = new HashSet<>();
        for (int index = 0; index < rawQuestions.length(); index++) {
            JSONObject rawQuestion = rawQuestions.getJSONObject(index);
            if (rawQuestion.optBoolean("is_secret", false)) {
                renderPendingQuestion(null);
                return;
            }
            String id = rawQuestion.getString("id");
            if (id.trim().isEmpty() || !questionIds.add(id)) {
                throw new JSONException("Invalid pending question id");
            }
            JSONArray rawOptions = rawQuestion.optJSONArray("options");
            ArrayList<PendingQuestion.Option> options = new ArrayList<>();
            HashSet<String> optionLabels = new HashSet<>();
            if (rawOptions != null) {
                for (int optionIndex = 0; optionIndex < rawOptions.length(); optionIndex++) {
                    JSONObject rawOption = rawOptions.getJSONObject(optionIndex);
                    String label = rawOption.optString("label", "");
                    if (label.trim().isEmpty() || !optionLabels.add(label)) {
                        throw new JSONException("Invalid pending question option");
                    }
                    options.add(new PendingQuestion.Option(
                            label, rawOption.optString("description", "")));
                }
            }
            questions.add(new PendingQuestion.Item(
                    id,
                    rawQuestion.optString("header", ""),
                    rawQuestion.getString("question"),
                    rawQuestion.optBoolean("is_other", false),
                    options));
        }
        if (scope.equals(pendingQuestionScope) && pendingQuestion.isSameRequest(runId, requestId, revision)) {
            // A turn can finish while its asynchronous question stays open. Keep keyboard focus.
            String heading = questionHeading();
            if (!heading.contentEquals(pendingQuestionHeading.getText())) pendingQuestionHeading.setText(heading);
            return;
        }
        PendingQuestion draft = questionDrafts.get(scope);
        if (draft != null && !draft.isSameRequest(runId, requestId, revision)) {
            questionDrafts.remove(scope);
            draft = null;
        }
        pendingQuestionScope = scope;
        pendingQuestion = draft != null ? draft : new PendingQuestion(runId, requestId, revision, questions);
        pendingQuestionFailure = null;
        answeringQuestion = false;
        renderPendingQuestionView(null);
    }

    private String questionHeading() {
        return pendingQuestion.runId.equals(stoppableRun)
                ? "Your agent has a question" : "Question from an earlier run";
    }

    private void rememberQuestionAnswer() {
        questionDrafts.put(pendingQuestionScope, pendingQuestion);
        pendingQuestionFailure = null;
    }

    private void detachPendingQuestion() {
        pendingQuestionHeading = null;
        pendingQuestionScope = null;
        pendingQuestion = null;
        pendingQuestionFailure = null;
        answeringQuestion = false;
        pendingQuestionDock.removeAllViews();
        pendingQuestionPanel.setVisibility(View.GONE);
    }

    private void renderPendingQuestionView(PendingQuestion.Item focusAnswer) {
        PendingQuestion question = pendingQuestion;
        if (question == null) return;
        pendingQuestionDock.removeAllViews();
        pendingQuestionPanel.setVisibility(View.VISIBLE);

        TextView heading = text(questionHeading(), 16);
        pendingQuestionHeading = heading;
        heading.setTextColor(primaryTextColor());
        heading.setTypeface(Typeface.DEFAULT, Typeface.BOLD);
        heading.setPadding(dp(14), dp(10), dp(14), dp(4));
        pendingQuestionDock.addView(heading, matchWrap());

        for (PendingQuestion.Item item : question.items) {
            if (!item.header.isEmpty()) {
                TextView header = text(item.header, 13);
                header.setTextColor(secondaryTextColor());
                header.setPadding(dp(14), dp(8), dp(14), 0);
                pendingQuestionDock.addView(header, matchWrap());
            }
            TextView prompt = text(item.question, 15);
            prompt.setPadding(dp(14), dp(4), dp(14), dp(4));
            prompt.setTextIsSelectable(true);
            pendingQuestionDock.addView(prompt, matchWrap());

            List<String> values = question.valuesFor(item.id);
            for (PendingQuestion.Option option : item.options) {
                RadioButton choice = new RadioButton(this);
                choice.setTextColor(primaryTextColor());
                choice.setTextSize(15);
                choice.setSingleLine(false);
                choice.setText(option.description.isEmpty()
                        ? option.label : option.label + "\n" + option.description);
                choice.setGravity(Gravity.START | Gravity.CENTER_VERTICAL);
                choice.setMinHeight(dp(48));
                choice.setChecked(values.size() == 1 && option.label.equals(values.get(0)));
                choice.setEnabled(!answeringQuestion);
                choice.setOnClickListener(view -> {
                    if (pendingQuestionHeading != heading || answeringQuestion) return;
                    question.choose(item, option.label);
                    rememberQuestionAnswer();
                    renderPendingQuestionView(null);
                });
                pendingQuestionDock.addView(choice, matchWrap());
            }

            boolean hasOtherAnswer = !values.isEmpty() && (item.options.isEmpty() || !item.offers(values.get(0)));
            if (item.options.isEmpty() || (item.allowsOther && hasOtherAnswer)) {
                EditText answer = edit(item.options.isEmpty() ? "Your answer" : "Other answer", true);
                answer.setSaveEnabled(false);
                answer.setImportantForAutofill(View.IMPORTANT_FOR_AUTOFILL_NO);
                answer.setMinLines(1);
                answer.setMaxLines(4);
                answer.setFilters(new InputFilter[]{utf8LengthFilter(PendingQuestion.MAX_ANSWER_BYTES)});
                answer.setPadding(dp(14), dp(8), dp(14), dp(8));
                answer.setText(values.isEmpty() ? "" : values.get(0));
                answer.setSelection(answer.length());
                answer.setEnabled(!answeringQuestion);
                answer.addTextChangedListener(new TextWatcher() {
                    @Override public void beforeTextChanged(CharSequence s, int start, int count, int after) { }
                    @Override public void onTextChanged(CharSequence s, int start, int before, int count) {
                        if (pendingQuestionHeading != heading || answeringQuestion) return;
                        question.setOther(item, s.toString());
                        rememberQuestionAnswer();
                        pendingQuestionSubmit.setEnabled(question.canSubmit());
                    }
                    @Override public void afterTextChanged(Editable s) { }
                });
                pendingQuestionDock.addView(answer, matchWrap());
                if (focusAnswer == item && answer.requestFocus()) {
                    answer.post(() -> {
                        if (answer.isAttachedToWindow() && answer.hasFocus()) {
                            getSystemService(android.view.inputmethod.InputMethodManager.class)
                                    .showSoftInput(answer, android.view.inputmethod.InputMethodManager.SHOW_IMPLICIT);
                        }
                    });
                }
            }
            if (item.options.size() > 0 && item.allowsOther && !hasOtherAnswer) {
                Button other = inlineButton(primaryTextColor());
                other.setText("Something else…");
                other.setContentDescription("Answer something else");
                other.setEnabled(!answeringQuestion);
                other.setOnClickListener(view -> {
                    if (pendingQuestionHeading != heading || answeringQuestion) return;
                    question.setOther(item, "");
                    rememberQuestionAnswer();
                    renderPendingQuestionView(item);
                });
                pendingQuestionDock.addView(other, matchWrap());
            }
        }

        if (pendingQuestionFailure != null) {
            TextView failure = text(pendingQuestionFailure, 13);
            failure.setTextColor(accentColor());
            failure.setPadding(dp(14), dp(6), dp(14), 0);
            failure.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
            pendingQuestionDock.addView(failure, matchWrap());
        }
        pendingQuestionSubmit.setText(answeringQuestion ? "Sending…" : "Send answers");
        pendingQuestionSubmit.setEnabled(!answeringQuestion && question.canSubmit());
    }

    private void sendPendingQuestion() {
        PendingQuestion submitted = pendingQuestion;
        if (submitted == null || answeringQuestion || !submitted.canSubmit()
                || !pendingQuestionScope.equals(questionScope())) {
            return;
        }
        JSONObject request = new JSONObject();
        try {
            request.put("op", "answer_question");
            request.put("spec", currentSpecification);
            request.put("id", currentDiscussion);
            request.put("run_id", submitted.runId);
            request.put("request_id", submitted.requestId);
            request.put("revision", submitted.revision);
            JSONArray answers = new JSONArray();
            for (PendingQuestion.Answer answer : submitted.answers()) {
                JSONObject value = new JSONObject();
                value.put("question_id", answer.questionId);
                JSONArray texts = new JSONArray();
                for (String text : answer.values) texts.put(text);
                value.put("answers", texts);
                answers.put(value);
            }
            request.put("answers", answers);
        } catch (JSONException error) {
            finishQuestionSubmission(submitted, "Could not prepare these answers. Review the question and try again.");
            return;
        }
        answeringQuestion = true;
        pendingQuestionFailure = null;
        renderPendingQuestionView(null);
        setStatus("Sending answer…");
        PhoneClient.SavedConnection target = saved;
        runSubmission(() -> client.request(target, request), response -> {
            try {
                responseData(response);
                finishQuestionSubmission(submitted, null);
            } catch (IOException error) {
                finishQuestionSubmission(submitted, safeMessage(error));
            }
        }, error -> finishQuestionSubmission(submitted, error instanceof PhoneRequestFrame.TooLarge
                ? error.getMessage() : "Couldn’t send the answer. Check the PC connection, then tap Send answers to retry."));
    }

    private void finishQuestionSubmission(PendingQuestion submitted, String message) {
        // A thread poll can already have shown a different question while this reply was in transit.
        if (pendingQuestion != submitted) return;
        if (message == null) {
            questionDrafts.remove(pendingQuestionScope);
            detachPendingQuestion();
            requestThread(currentSpecification, currentDiscussion, visibleToolbarTitle("Conversation"), false);
            return;
        }
        answeringQuestion = false;
        pendingQuestionFailure = message;
        renderPendingQuestionView(null);
        setStatus("Couldn’t send answer");
        if (currentSpecification != null && currentDiscussion != null) {
            String title = visibleToolbarTitle("Conversation");
            schedulePoll(() -> requestThread(currentSpecification, currentDiscussion, title, false), 2_000);
        }
    }

    private int insertionIndex(Long ordinal, boolean olderPage) {
        if (ordinal == null) {
            return olderPage ? 0 : messageList.getChildCount();
        }
        for (int i = 0; i < messageList.getChildCount(); i++) {
            Object tag = messageList.getChildAt(i).getTag();
            if (tag instanceof Long && ordinal < (Long) tag) {
                return i;
            }
        }
        return messageList.getChildCount();
    }

    private void renderComposer(String spec, String discussion) {
        if (composerView != null) {
            return;
        }
        final long composerInstance = ++composerGeneration;
        composerDock.removeAllViews();
        composerDock.setVisibility(View.VISIBLE);
        composerDock.setPadding(dp(8), dp(2), dp(8), dp(2));
        composerDock.setBackground(roundBackground(cardColor()));
        threadStateView = text("", 13);
        threadStateView.setTextColor(secondaryTextColor());
        threadStateView.setPadding(dp(14), dp(6), dp(14), 0);
        threadStateView.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        threadStateView.setVisibility(View.GONE);
        composerDock.addView(threadStateView, matchWrap());
        approvalNotice = text("Turn off command auto-approval on your PC to send to your agent.", 14);
        approvalNotice.setPadding(dp(14), dp(6), dp(14), 0);
        approvalNotice.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        approvalNotice.setVisibility(View.GONE);
        composerDock.addView(approvalNotice, matchWrap());
        composerFailureView = text("", 13);
        composerFailureView.setPadding(dp(14), dp(6), dp(14), 0);
        composerFailureView.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        composerFailureView.setVisibility(View.GONE);
        composerDock.addView(composerFailureView, matchWrap());
        final String draftKey = draftKey(spec, discussion);
        PhoneIconButton attach = composerImages.bind(draftKey, composerDock);
        attach.setTooltipText("Add attachment");
        composerMode = ComposerMode.restored(getPreferences(MODE_PRIVATE).getInt("mode:" + draftKey, 0));
        chatAvailable = true;
        editingAllowed = true;
        composerOptionsLoaded = false;
        composerView = new EditText(this) {
            @Override public boolean onTextContextMenuItem(int id) {
                if (id == android.R.id.paste && pasteImage()) return true;
                return super.onTextContextMenuItem(id);
            }

            @Override public boolean onKeyShortcut(int keyCode, android.view.KeyEvent event) {
                if (keyCode == android.view.KeyEvent.KEYCODE_V && event.hasModifiers(android.view.KeyEvent.META_CTRL_ON)
                        && pasteImage()) return true;
                return super.onKeyShortcut(keyCode, event);
            }

            private boolean pasteImage() {
                return android.os.Build.VERSION.SDK_INT < 31 && composerInstance == composerGeneration
                        && !sending && composerImages.pasteImage();
            }
        };
        composerImages.enableImagePaste(composerView);
        composerView.setTextSize(16);
        composerView.setSingleLine(false);
        String draft = getPreferences(MODE_PRIVATE).getString(draftKey, "");
        String contextKey = documentContextKey(draftKey);
        String passageKey = passageContextKey(draftKey);
        composerPassage = discussion == null ? getPreferences(MODE_PRIVATE).getString(passageKey, null) : null;
        if (composerPassage != null) {
            LinearLayout preview = contextPreview(composerPassage, "Remove selected passage", () -> {
                getPreferences(MODE_PRIVATE).edit().remove(passageKey).apply();
                composerPassage = null;
                clearComposerFailure();
            });
            composerDock.addView(preview, matchWrap());
        }
        composerDocumentPath = discussion == null
                ? getPreferences(MODE_PRIVATE).getString(contextKey, null) : null;
        if (composerDocumentPath != null) {
            composerContext = contextPreview("Agent context · " + composerDocumentPath, "Remove document context", () -> {
                getPreferences(MODE_PRIVATE).edit().remove(contextKey).apply();
                composerDocumentPath = null;
                clearComposerFailure();
            });
            composerDock.addView(composerContext, matchWrap());
        }
        composerView.setText(draft);
        composerView.setMinLines(1);
        composerView.setMaxLines(5);
        composerView.setGravity(Gravity.TOP | Gravity.START);
        composerView.setBackgroundColor(android.graphics.Color.TRANSPARENT);
        composerView.setPadding(dp(12), dp(9), dp(12), dp(9));
        composerView.setContentDescription("Message");
        composerView.addTextChangedListener(new TextWatcher() {
            @Override public void beforeTextChanged(CharSequence s, int start, int count, int after) { }
            @Override public void onTextChanged(CharSequence s, int start, int before, int count) {
                getPreferences(MODE_PRIVATE).edit().putString(draftKey, s.toString()).apply();
                clearComposerFailure();
                updateSendButton();
            }
            @Override public void afterTextChanged(Editable s) { }
        });
        getPreferences(MODE_PRIVATE).edit().putString(draftKey, draft).apply();
        composerDock.addView(composerView, matchWrap());

        messageModeButton = inlineButton(primaryTextColor());
        messageModeButton.setOnClickListener(v -> showMessageModes(draftKey));
        Button modelButton = inlineButton(secondaryTextColor());
        modelPicker = new ComposerModelPicker(this, getPreferences(MODE_PRIVATE), draftKey,
                modelButton, () -> {
                    if (composerInstance == composerGeneration) updateSendButton();
                });
        modelButton.setOnClickListener(v -> refreshComposerOptions(spec, discussion, true));
        sendButton = new PhoneIconButton(
                this, PhoneIconButton.Kind.SEND, "Send", getColor(R.color.phone_surface));
        sendButton.setOnClickListener(v -> sendMessage(spec, discussion, composerView));
        microphoneButton = new PhoneIconButton(this, PhoneIconButton.Kind.DICTATE, "Dictate", secondaryTextColor());
        PhoneIconButton cancel = new PhoneIconButton(this, PhoneIconButton.Kind.CANCEL,
                "Cancel dictation", secondaryTextColor());
        PhoneIconButton stop = new PhoneIconButton(this, PhoneIconButton.Kind.STOP,
                "Stop dictation and keep the text", accentColor());
        ComposerFooter footer = new ComposerFooter(this, attach, microphoneButton, modelButton, messageModeButton,
                sendButton, cancel, stop);
        dictation = new ComposerDictation(this, composerView, this::showComposerFailure,
                phase -> {
                    footer.showDictation(phase);
                    updateSendButton();
                }, footer::showSoundLevel);
        cancel.setOnClickListener(v -> dictation.discard());
        stop.setOnClickListener(v -> dictation.finish());
        microphoneButton.setTooltipText("Dictate · Hold to choose language");
        microphoneButton.setOnLongClickListener(v -> {
            if (!sending && microphonePermissionOwner == null) dictation.chooseLanguage(v);
            return true;
        });
        microphoneButton.setOnClickListener(v -> {
            if (sending || microphonePermissionOwner != null) return;
            clearComposerFailure();
            dictation.begin(() -> {
                microphonePermissionOwner = dictation;
                requestPermissions(new String[]{android.Manifest.permission.RECORD_AUDIO}, REQUEST_DICTATION_MICROPHONE);
            });
        });
        composerDock.addView(footer, matchWrap());
        updateComposerControls();
        refreshComposerOptions(spec, discussion, false, composerInstance);
    }

    private LinearLayout contextPreview(String value, String removeLabel, Runnable clear) {
        long generation = composerGeneration;
        LinearLayout row = new LinearLayout(this);
        row.setGravity(Gravity.CENTER_VERTICAL);
        TextView context = text(value, 13);
        context.setTextColor(secondaryTextColor());
        context.setPaddingRelative(dp(12), dp(4), dp(8), dp(4));
        context.setMaxLines(2);
        context.setEllipsize(TextUtils.TruncateAt.END);
        row.addView(context, new LinearLayout.LayoutParams(0, -2, 1f));
        PhoneIconButton remove = new PhoneIconButton(this, PhoneIconButton.Kind.CANCEL, removeLabel, secondaryTextColor());
        remove.setOnClickListener(v -> {
            if (sending || generation != composerGeneration) return;
            clear.run();
            row.setVisibility(View.GONE);
        });
        row.addView(remove, dp(48), dp(48));
        return row;
    }

    private Button inlineButton(int textColor) {
        Button option = new Button(this, null, android.R.attr.borderlessButtonStyle);
        option.setAllCaps(false);
        option.setMinHeight(dp(48));
        option.setMinWidth(dp(48));
        option.setPaddingRelative(dp(8), 0, dp(8), 0);
        option.setGravity(Gravity.START | Gravity.CENTER_VERTICAL);
        option.setTextSize(13);
        option.setTextColor(textColor);
        option.setSingleLine(true);
        option.setEllipsize(TextUtils.TruncateAt.END);
        return option;
    }

    @Override public void onRequestPermissionsResult(int code, String[] permissions, int[] results) {
        super.onRequestPermissionsResult(code, permissions, results);
        if (code != REQUEST_DICTATION_MICROPHONE) return;
        if (results.length > 0 && results[0] == android.content.pm.PackageManager.PERMISSION_GRANTED) {
            microphoneJustGranted = true;
            resumeDictationAfterPermission();
        } else {
            if (microphonePermissionOwner != null && microphonePermissionOwner == dictation) {
                showComposerFailure("Allow microphone access to dictate. You can change it in Android app settings.");
            }
            microphonePermissionOwner = null;
        }
    }

    private void resumeDictationAfterPermission() {
        if (!microphoneJustGranted || !resumed) return;
        ComposerDictation requested = microphonePermissionOwner;
        microphonePermissionOwner = null;
        microphoneJustGranted = false;
        if (requested != null && requested == dictation && composerView != null && !sending) {
            requested.listen();
        }
    }

    private void refreshComposerOptions(String spec, String discussion, boolean openPicker) {
        refreshComposerOptions(spec, discussion, openPicker, composerGeneration);
    }

    private void refreshComposerOptions(String spec, String discussion, boolean openPicker,
            long composerInstance) {
        PhoneClient.SavedConnection target = saved;
        if (target == null || sending || modelPicker == null) return;
        modelPicker.refresh(network, () -> client.request(target, new JSONObject()
                        .put("op", "composer_options").put("spec", spec)
                        .put("id", discussion == null ? JSONObject.NULL : discussion)),
                options -> {
                    if (composerInstance != composerGeneration || modelPicker == null
                            || composerView == null) return;
                    composerOptionsLoaded = true;
                    updateApprovalStatus(options);
                    chatAvailable = options.optBoolean("chat_available", false);
                    editingAllowed = options.isNull("editing_allowed") || options.optBoolean("editing_allowed");
                    if (!editingAllowed && composerMode == ComposerMode.REQUEST_EDIT) {
                        composerMode = ComposerMode.ANSWER_ONLY;
                        getPreferences(MODE_PRIVATE).edit().putInt("mode:" + draftKey(spec, discussion),
                                composerMode.stored).apply();
                    }
                    boolean chatUnavailable = !chatAvailable && composerMode == ComposerMode.CHAT;
                    updateComposerControls();
                    if (chatUnavailable) {
                        showComposerFailure("Update PeerSpec on your PC to send to Chat from this phone.");
                    }
                }, openPicker);
    }

    private void updateApprovalStatus(JSONObject data) {
        Boolean next = data.opt("commands_allowed") instanceof Boolean value ? value : null;
        if (Objects.equals(commandsAllowed, next)) return;
        commandsAllowed = next;
        updateComposerControls();
    }

    private boolean agentBlocked() {
        return composerMode != ComposerMode.CHAT && Boolean.TRUE.equals(commandsAllowed);
    }

    private void showMessageModes(String draftKey) {
        PopupMenu popup = new PopupMenu(this, messageModeButton);
        Menu menu = popup.getMenu();
        menu.add(1, 1, 0, "Chat").setEnabled(chatAvailable).setChecked(composerMode == ComposerMode.CHAT)
                .setOnMenuItemClickListener(item -> { chooseComposerMode(ComposerMode.CHAT, draftKey); return true; });
        menu.add(1, 2, 1, "Your agent").setChecked(composerMode != ComposerMode.CHAT)
                .setOnMenuItemClickListener(item -> {
                    if (composerMode == ComposerMode.CHAT) chooseComposerMode(ComposerMode.ANSWER_ONLY, draftKey);
                    return true;
                });
        menu.setGroupCheckable(1, true, true);
        if (composerMode != ComposerMode.CHAT) {
            menu.add(2, 3, 2, "Answer only").setCheckable(true).setChecked(composerMode == ComposerMode.ANSWER_ONLY)
                    .setEnabled(editingAllowed).setOnMenuItemClickListener(item -> {
                        chooseComposerMode(composerMode == ComposerMode.ANSWER_ONLY
                                ? ComposerMode.REQUEST_EDIT : ComposerMode.ANSWER_ONLY, draftKey);
                        return true;
                    });
            String policy = commandsAllowed == null ? "Approvals on PC"
                    : commandsAllowed ? "Auto-approval on · PC" : "Auto-approval off · PC";
            menu.add(3, 4, 3, policy).setOnMenuItemClickListener(item -> {
                String detail = Boolean.TRUE.equals(commandsAllowed)
                        ? "Turn off command auto-approval in this discussion on your PC. You can still send to Chat."
                        : "Commands that need approval must be reviewed on your PC. Phone requests can’t use auto-approval.";
                new android.app.AlertDialog.Builder(this).setTitle("Command approvals")
                        .setMessage(detail).setPositiveButton("OK", null).show();
                return true;
            });
        }
        popup.show();
    }

    private boolean modeAvailable(ComposerMode mode) {
        return switch (mode) {
            case ANSWER_ONLY -> true;
            case REQUEST_EDIT -> !composerOptionsLoaded || editingAllowed;
            case CHAT -> !composerOptionsLoaded || chatAvailable;
        };
    }

    private void chooseComposerMode(ComposerMode mode, String draftKey) {
        if (sending || !modeAvailable(mode)) return;
        composerMode = mode;
        getPreferences(MODE_PRIVATE).edit().putInt("mode:" + draftKey, mode.stored).apply();
        clearComposerFailure();
        updateComposerControls();
    }

    private void updateComposerControls() {
        if (composerView == null || messageModeButton == null || sendButton == null || modelPicker == null) {
            return;
        }
        boolean chat = composerMode == ComposerMode.CHAT;
        approvalNotice.setVisibility(agentBlocked() ? View.VISIBLE : View.GONE);
        if (composerContext != null) {
            composerContext.setVisibility(chat || composerDocumentPath == null ? View.GONE : View.VISIBLE);
        }
        messageModeButton.setText(switch (composerMode) {
            case CHAT -> "Chat";
            case ANSWER_ONLY -> "Ask";
            case REQUEST_EDIT -> "Edit";
        });
        messageModeButton.setContentDescription("Send to " + composerMode.label
                + (composerMode == ComposerMode.ANSWER_ONLY ? ", answer only" : ""));
        messageModeButton.setTooltipText(messageModeButton.getContentDescription());
        messageModeButton.setEnabled(!sending);
        composerView.setHint(chat ? "Write a message…" : "Message your agent…");
        modelPicker.setVisible(!chat);
        modelPicker.setEnabled(!sending);
        if (microphoneButton != null) microphoneButton.setEnabled(!sending);
        composerImages.setSending(sending);
        updateSendButton();
    }

    private String readableAuthor(String actor) {
        if (actor == null || actor.trim().isEmpty() || "local-human".equals(actor)) {
            return "You";
        }
        if (actor.startsWith("codex:") || actor.startsWith("claude:") || actor.startsWith("opencode:")) {
            return "Your agent";
        }
        return "Participant";
    }

    private void sendMessage(String spec, String discussion, EditText composer) {
        if (composer == null || !canSend(composer.getText())) {
            return;
        }
        String body = PhoneText.messageBody(composer.getText().toString().trim(), composerPassage);
        String messageError = PhoneText.messageError(body);
        if (messageError != null) {
            showComposerFailure(messageError);
            return;
        }
        String key = draftKey(spec, discussion);
        ComposerMode operation = composerMode;
        ComposerModelChoice choice = operation == ComposerMode.CHAT ? null : modelPicker.pending();
        String documentPath = discussion == null && operation != ComposerMode.CHAT
                ? composerDocumentPath : null;
        long sendGeneration = screenGeneration;
        List<ChatAttachment> attachments = composerImages.selected();
        StringJoiner revisions = new StringJoiner(",");
        for (ChatAttachment part : attachments) {
            String name = part.name();
            revisions.add(name == null ? part.revision() : part.revision() + ":" + name.length() + ":" + name);
        }
        String payload = ComposerModelChoice.retryPayload(operation.wire, body, choice, documentPath,
                attachments.isEmpty() ? null : revisions.toString());
        String prior = getPreferences(MODE_PRIVATE).getString("payload:" + key, null);
        // Keep a pre-upgrade retry bound to its original ID. The PC validates the entire submission.
        boolean legacy = attachments.isEmpty() && ComposerModelChoice.retryPayload(operation.wire, body, choice, documentPath)
                .equals(prior);
        String requestId = payload.equals(prior) || legacy
                ? getPreferences(MODE_PRIVATE).getString(requestKey(key), null) : null;
        if (requestId == null) requestId = UUID.randomUUID().toString();
        // A failed commit can still update Android's in-memory map. Check the disk write
        // on every attempt before relying on the receipt across a process restart.
        if (!getPreferences(MODE_PRIVATE).edit().putString(requestKey(key), requestId)
                .putString("payload:" + key, payload).commit()) {
            showComposerFailure("Could not save this draft for a safe retry.");
            return;
        }
        JSONObject request = new JSONObject();
        try {
            request.put("op", "send");
            request.put("spec", spec);
            request.put("id", discussion == null ? JSONObject.NULL : discussion);
            request.put("request_id", requestId);
            request.put("text", body);
            request.put("mode", operation.wire);
            if (choice != null) request.put("choice", ComposerModelPicker.toJson(choice));
            if (documentPath != null && !documentPath.isEmpty()) request.put("document_path", documentPath);
        } catch (JSONException error) {
            showComposerFailure("Could not prepare this message. Your draft is still here.");
            return;
        }
        clearComposerFailure();
        cancelPolling();
        setSending(true);
        setStatus("Sending…");
        PhoneClient.SavedConnection target = saved;
        runSubmission(() -> client.send(target, request, attachments), response -> {
            if (sendGeneration != screenGeneration) return;
            try {
                JSONObject data = responseData(response);
                String newDiscussion = data.getString("id");
                if (newDiscussion.trim().isEmpty() || discussion != null && !discussion.equals(newDiscussion)) {
                    throw new JSONException("Mismatched conversation receipt");
                }
                android.content.SharedPreferences.Editor cleanup = getPreferences(MODE_PRIVATE).edit()
                        .remove(key).remove(requestKey(key)).remove("payload:" + key)
                        .remove(documentContextKey(key)).remove(passageContextKey(key));
                if (!attachments.isEmpty()) composerImages.clearAfterSend(cleanup);
                if (operation != ComposerMode.CHAT || discussion == null) modelPicker.clearAfterSend(cleanup);
                if (discussion == null) {
                    cleanup.remove("mode:" + key).putInt("mode:" + draftKey(spec, newDiscussion), operation.stored);
                }
                cleanup.apply();
                if (discussion == null) {
                    showThread(spec, newDiscussion, "Conversation", threadListPosition);
                } else {
                    composer.setText("");
                    setSending(false);
                    setStatus("Sent");
                    requestThread(spec, discussion, visibleToolbarTitle("Conversation"), false);
                }
            } catch (IOException error) {
                String message = "invalid request".equals(error.getMessage())
                        ? "The PC rejected this message. Check the text and attachments."
                        : safeMessage(error);
                sendFailed(spec, discussion, message);
            } catch (JSONException error) {
                sendFailed(spec, discussion, "Couldn’t confirm delivery. Tap Send to retry safely.");
            }
        }, error -> {
            if (sendGeneration == screenGeneration) {
                sendFailed(spec, discussion, error instanceof PhoneRequestFrame.TooLarge
                        ? error.getMessage() : "Couldn’t confirm delivery. Check the PC connection, then tap Send to retry safely.");
            }
        });
    }

    private void sendFailed(String spec, String discussion, String message) {
        setSending(false);
        setStatus("Couldn’t confirm delivery");
        showComposerFailure(message);
        if (discussion != null) {
            String title = visibleToolbarTitle("Conversation");
            schedulePoll(() -> requestThread(spec, discussion, title, false), 2_000);
        }
    }

    private void showComposerFailure(String message) {
        if (composerFailureView == null) return;
        composerFailureView.setText(message);
        composerFailureView.setVisibility(View.VISIBLE);
    }

    private void clearComposerFailure() {
        if (composerFailureView == null) return;
        composerFailureView.setText("");
        composerFailureView.setVisibility(View.GONE);
    }

    private void setSending(boolean value) {
        sending = value;
        if (composerView != null) composerView.setEnabled(!value);
        if (messageModeButton != null) updateComposerControls();
    }

    private void updateSendButton() {
        if (sendButton == null) return;
        sendButton.setEnabled(composerView != null && canSend(composerView.getText()));
        sendButton.setContentDescription(sending ? "Sending message" : "Send");
    }

    private boolean canSend(CharSequence draft) {
        if (draft == null || sending || saved == null || modelPicker == null) return false;
        if (agentBlocked() || composerImages.blocksSend()) return false;
        if (dictation != null && dictation.active()) return false;
        if (composerMode == ComposerMode.CHAT ? !chatAvailable : modelPicker.blocksSend()) return false;
        for (int i = 0; i < draft.length(); i++) {
            char c = draft.charAt(i);
            if (!Character.isWhitespace(c) && !Character.isSpaceChar(c) && !Character.isISOControl(c)) return true;
        }
        return false;
    }

    private boolean isNearLatest() {
        if (screenScroll == null || screenScroll.getChildCount() == 0) {
            return true;
        }
        View content = screenScroll.getChildAt(0);
        int range = Math.max(0, content.getHeight() - screenScroll.getHeight());
        return range <= dp(4) || screenScroll.getScrollY() >= range - dp(64);
    }

    private void updateThreadState(String runStatus, JSONObject activity) {
        String phase = activity == null ? "" : activity.optString("phase");
        String provider = activity == null ? "" : activity.optString("provider");
        String message = AgentWork.phaseLabel(phase);
        if (stoppingRun != null) message = "Stopping…";
        else if (pendingQuestion != null && pendingQuestion.runId.equals(stoppableRun)
                && "waiting_for_answer".equals(phase)) message = "";
        else if (message.isEmpty()) message = switch (runStatus) {
            case "waiting_on_pc" -> "Waiting for you on your PC";
            case "working" -> "Working…";
            case "resolved" -> "Resolved";
            default -> "";
        };
        if (!message.isEmpty() && !provider.isEmpty()) message += " · " + provider;
        if (!message.contentEquals(threadStateView.getText())) {
            threadStateView.setText(message);
        }
        threadStateView.setVisibility(message.isEmpty() ? View.GONE : View.VISIBLE);
    }

    private void requestFromSavedComputer(JSONObject request, Consumer<JSONObject> success, Runnable retry) {
        // Bind the request to the PC selected on the UI thread, including while it waits in the queue.
        PhoneClient.SavedConnection target = saved;
        runRequest(() -> client.request(target, request), success, retry);
    }

    private void runRequest(Callable<JSONObject> request, Consumer<JSONObject> success, Runnable retry) {
        runRequestWithFailure(request, success, error -> showError(error, retry));
    }

    // A queued write must reach the PC before navigation invalidates this screen's network work.
    private void runSubmission(Callable<JSONObject> request, Consumer<JSONObject> success,
            Consumer<Exception> failure) {
        pendingSubmissions++;
        workbenchTabs.setNavigationEnabled(false);
        runRequestWithFailure(request, response -> {
            submissionFinished();
            success.accept(response);
        }, error -> {
            submissionFinished();
            failure.accept(error);
        });
    }

    private void submissionFinished() {
        pendingSubmissions--;
        workbenchTabs.setNavigationEnabled(pendingSubmissions == 0);
    }

    private void runRequestWithFailure(Callable<JSONObject> request, Consumer<JSONObject> success,
            Consumer<Exception> failure) {
        if (connectionState != Connection.ONLINE && !sending) {
            connectionState = Connection.CONNECTING;
            setStatus("Connecting to the computer…");
        }
        runScreenWork(request, response -> {
            if (response.optBoolean("ok") && page != Page.PAIR) {
                connectionState = Connection.ONLINE;
                stopDiscovery();
                cancelReconnect();
            }
            success.accept(response);
        }, failure);
    }

    private <T> void runScreenWork(Callable<T> request, Consumer<T> success, Consumer<Exception> failure) {
        long generation = screenGeneration;
        network.submit(() -> {
            if (generation != screenGeneration) return;
            try {
                T response = request.call();
                main.post(() -> {
                    if (generation == screenGeneration) success.accept(response);
                });
            } catch (Exception error) {
                main.post(() -> {
                    if (generation == screenGeneration) {
                        failure.accept(error);
                    }
                });
            }
        });
    }

    private static final class PhoneLimit extends IOException {
        PhoneLimit() { super("This exceeds the phone’s size limit. Open it on your PC."); }
    }

    private JSONObject responseData(JSONObject response) throws IOException {
        if (!response.optBoolean("ok", false)) {
            if ("limit reached".equals(response.optString("error"))) throw new PhoneLimit();
            throw new IOException(response.optString("error", "The computer rejected the request."));
        }
        JSONObject data = response.optJSONObject("data");
        if (data == null) {
            throw new IOException("The computer returned no data.");
        }
        return data;
    }

    private void showError(Exception error, Runnable retry) {
        closeDesignPreview();
        closeReview();
        if (error instanceof PhoneLimit) {
            connectionState = Connection.ONLINE;
            cancelReconnect();
            stopDiscovery();
        } else {
            connectionState = Connection.ERROR;
        }
        setStatus(safeMessage(error));
        clearStatusActions();
        TextView detail = text(safeMessage(error), 14);
        detail.setPadding(dp(8), dp(8), dp(8), dp(8));
        statusActions.addView(detail, new LinearLayout.LayoutParams(0, -2, 1f));
        if (error instanceof PhoneLimit) return;
        if (retry != null) {
            Button retryButton = button("Retry");
            retryButton.setOnClickListener(v -> {
                cancelReconnect();
                retry.run();
            });
            statusActions.addView(retryButton, matchWrapInline());
        }
        if (error instanceof IOException && !computerPaused) {
            // The hotspot interface can keep its name when Android assigns a different IPv4 prefix.
            if (hotspotLinks != null) hotspotLinks.refresh();
            refreshDiscovery();
            scheduleReconnect();
        }
    }

    private void addErrorDetails(Exception error) {
        screen.addView(text(safeMessage(error), 14), matchWrap());
    }

    private String safeMessage(Exception error) {
        String message = error.getMessage();
        return message == null || message.trim().isEmpty() ? "Connection failed." : message;
    }

    private void forgetConnection(PhoneClient.SavedConnection expected) {
        if (!sameSavedConnection(saved, expected)) return;
        invalidateComputerWork();
        if (client != null) {
            try {
                client.forget(expected);
            } catch (IOException error) {
                showForgetFailure(expected, error);
                return;
            }
        }
        showUnpairedHome();
    }

    private void showUnpairedHome() {
        if (saved != null) {
            computerLocations.remove(saved.hostPin);
            questionDrafts.keySet().removeIf(scope -> scope.pcPin().equals(saved.hostPin));
        }
        // Composer drafts are keyed by the approved host pin and remain available if this
        // computer is paired again. Forgetting a connection must not destroy work in progress.
        if (saved != null) {
            readingPositions.keySet().removeIf(key -> key.startsWith(saved.hostPin + ":"));
            discussionPositions.keySet().removeIf(key -> key.startsWith(saved.hostPin + ":"));
        }
        saved = null;
        pendingUnpair = null;
        computerPaused = false;
        unpairing = false;
        pairingInvite = null;
        connectionState = Connection.IDLE;
        showHome();
    }

    private void showForgetFailure(PhoneClient.SavedConnection expected, Exception error) {
        showHome();
        connectionState = Connection.ERROR;
        setStatus("Couldn’t forget this computer");
        clearStatusActions();
        statusActions.addView(text(safeMessage(error), 14),
                new LinearLayout.LayoutParams(0, -2, 1f));
        Button retry = button("Retry");
        retry.setOnClickListener(v -> forgetConnection(expected));
        statusActions.addView(retry, matchWrapInline());
    }

    private void schedulePoll(Runnable action, long delayMs) {
        cancelPolling();
        delayedPoll = () -> { delayedPoll = null; action.run(); };
        if (pollingActive && canPoll()) main.postDelayed(delayedPoll, delayMs);
    }

    private boolean canPoll() {
        return !computerPaused || page == Page.PAIR || page == Page.PAIR_RECOVERY || page == Page.LINK;
    }

    private void cancelPolling() {
        if (delayedPoll != null) {
            main.removeCallbacks(delayedPoll);
            delayedPoll = null;
        }
    }

    private void scheduleReconnect() {
        // Recovery is deliberately foreground-only and bounded; it never replays a mutation.
        if (computerPaused || !pollingActive || sending || !canReconnectToSavedComputer() || !isReadOnlyPage()
                || (addressDialog != null && addressDialog.isShowing())
                || reconnectCheck != null || reconnectAttempt >= MAX_RECONNECT_ATTEMPTS) {
            return;
        }
        final long generation = screenGeneration;
        long delay = Math.min(
                RECONNECT_MAX_DELAY_MS,
                RECONNECT_FIRST_DELAY_MS * (1L << Math.min(reconnectAttempt, 5)));
        reconnectCheck = () -> {
            reconnectCheck = null;
            if (!pollingActive || generation != screenGeneration || !canReconnectToSavedComputer()
                    || !isReadOnlyPage()) {
                return;
            }
            if (addressDialog != null && addressDialog.isShowing()) {
                return;
            }
            reconnectAttempt++;
            refreshVisibleReadOnlyScreen();
        };
        main.postDelayed(reconnectCheck, delay);
    }

    private boolean canReconnectToSavedComputer() {
        return saved != null && (currentWifiLink != null || hotspotLinks.linkFor(saved.host) != null);
    }

    private void cancelReconnect() {
        removePendingReconnect();
        reconnectAttempt = 0;
    }

    private void removePendingReconnect() {
        if (reconnectCheck != null) {
            main.removeCallbacks(reconnectCheck);
            reconnectCheck = null;
        }
    }

    private boolean isReadOnlyPage() {
        return page.catalog() || page == Page.WORK
                || page == Page.SPECIFICATION
                || page == Page.DOCUMENT
                || page == Page.DISCUSSIONS
                || (page == Page.THREAD && currentDiscussion != null);
    }

    private void refreshVisibleReadOnlyScreen() {
        if (computerPaused || !pollingActive || saved == null || !isReadOnlyPage()
                || (addressDialog != null && addressDialog.isShowing())) {
            return;
        }
        clearStatusActions();
        switch (page) {
            case CATALOG:
            case DISCUSSION_CATALOG:
                loadCatalog();
                break;
            case WORK:
                loadWork();
                break;
            case SPECIFICATION:
                showSpecification(currentSpecification,
                        currentSpecificationTitle == null ? "Specification" : currentSpecificationTitle);
                break;
            case DOCUMENT:
                requestDocument(currentSpecification, currentDocument,
                        visibleToolbarTitle("Document"));
                break;
            case DISCUSSIONS:
                if (pendingDiscussionCursor != null) {
                    // Rediscovery can change the address while an earlier page request is still in flight.
                    screenGeneration++;
                    loadDiscussions(currentSpecification, pendingDiscussionCursor);
                } else {
                    showDiscussions(currentSpecification, currentSpecificationTitle, discussionListPosition());
                }
                break;
            case THREAD:
                requestThread(currentSpecification, currentDiscussion,
                        visibleToolbarTitle("Discussion"), false);
                break;
            default:
                break;
        }
    }

    private String visibleToolbarTitle(String fallback) {
        if (toolbarTitle == null || toolbarTitle.getText() == null) {
            return fallback;
        }
        String title = toolbarTitle.getText().toString().trim();
        return title.isEmpty() ? fallback : title;
    }

    private void openDesignPreview(Button action) {
        if (documentView == null || !pollingActive) return;
        if (android.webkit.WebView.getCurrentWebViewPackage() == null) {
            previewUnavailable("Android System WebView is unavailable.");
            return;
        }
        final long attempt = ++designPreviewGeneration;
        String source = documentView.getText().toString();
        action.setEnabled(false);
        runScreenWork(() -> HtmlDesign.preview(source), html -> {
            action.setEnabled(true);
            if (attempt == designPreviewGeneration && pollingActive) {
                try {
                    designPreview = HtmlDesignPreview.open(this, currentDocumentTitle, html);
                } catch (RuntimeException providerFailure) {
                    previewUnavailable("Android System WebView couldn’t open this design.");
                }
            }
        }, error -> {
            action.setEnabled(true);
            if (attempt == designPreviewGeneration && pollingActive) {
                previewUnavailable(error instanceof IllegalArgumentException ? "This design exceeds the preview limits."
                        : "The design is available as source.");
            }
        });
    }

    private void previewUnavailable(String message) {
        new android.app.AlertDialog.Builder(this).setTitle("Preview unavailable")
                .setMessage(message).setPositiveButton("OK", null).show();
    }

    private void closeDesignPreview() {
        designPreviewGeneration++;
        if (designPreview != null) {
            designPreview.dismiss();
            designPreview = null;
        }
    }

    private void clearScreen() {
        if (connectionsDialog != null) connectionsDialog.dismiss();
        closeDesignPreview();
        if (dictation != null) dictation.cancel();
        microphonePermissionOwner = null;
        dictation = null;
        microphoneButton = null;
        composerGeneration++;
        screenGeneration++;
        cancelOpening();
        nearbySearchRequested = false;
        pendingDiscussionCursor = null;
        pendingListPosition = null;
        readerImages.clear();
        fileImageView = null;
        clearPendingScannedPairing();
        if (modelPicker != null) {
            modelPicker.close();
            modelPicker = null;
        }
        stopDiscovery();
        if (nearbyAttempt != null) {
            withdrawNearbyAttempt(nearbyAttempt);
            nearbyAttempt = null;
        }
        nearbyList = null;
        nearbyHint = null;
        // Only the per-computer presentation choices outlive this catalog screen.
        dismissCatalogSearchField();
        cancelCatalogRead();
        displayedCatalog = null;
        catalogGroups = null;
        catalogRecent = null;
        workEntry = null;
        activeWork = null;
        stoppableRun = stoppingRun = null;
        closeReview();
        catalogEmpty = null;
        // A failed automatic read can rebuild this screen. Keep its retry budget across redraws.
        removePendingReconnect();
        clearStatusActions();
        sending = false;
        sendButton = null;
        composerImages.unbind();
        screen.removeAllViews();
        pairingAddress = null;
        pairingHeading = null;
        pairingInstruction = null;
        pairingLinkInput = null;
        composerDock.removeAllViews();
        composerDock.setVisibility(View.GONE);
        detachPendingQuestion();
        threadStateView = null;
        commandsAllowed = null;
        approvalNotice = null;
        composerFailureView = null;
        messageModeButton = null;
        composerOptionsLoaded = false;
        documentView = null;
        messageList = null;
        latestMessage = null;
        messageViews.clear();
        moreMessagesButton = null;
        latestPage = null;
        olderCursor = 0;
        composerView = null;
        composerDocumentPath = null;
        composerPassage = null;
        composerContext = null;
        pendingSubmissions = 0;
        loadedDocumentRevision = null;
        markdownReader = null;
    }

    private void setStatus(String value) {
        connectionMessage = value == null ? "" : value;
        if (connectionsDeviceStatus != null) connectionsDeviceStatus.setText(workspaceConnectionStatus());
        if (connectionDot == null) return;
        switch (connectionState) {
            case ONLINE:
                connectionDot.setIndicator(connectionState, accentColor(), "Computer connected. Connection details");
                break;
            case CONNECTING:
                connectionDot.setIndicator(connectionState, accentColor(), "Connecting. Connection details");
                break;
            case ERROR:
                connectionDot.setIndicator(connectionState, isDarkMode() ? 0xFFFF9F89 : 0xFFAC3924,
                        "Computer needs attention. Connection details");
                break;
            case IDLE:
                connectionDot.setIndicator(connectionState, secondaryTextColor(), "Computer disconnected. Connection details");
                break;
        }
    }

    private void clearStatusActions() {
        if (statusActions != null) {
            statusActions.removeAllViews();
        }
    }


    private Button addButton(String label, View.OnClickListener listener) {
        Button button = button(label);
        button.setOnClickListener(listener);
        LinearLayout.LayoutParams params = matchWrap();
        params.setMargins(0, dp(4), 0, dp(4));
        screen.addView(button, params);
        return button;
    }

    private LinearLayout addIconRow(LinearLayout container,
            PhoneIconButton.Kind kind, String label, View.OnClickListener listener) {
        return addIconRow(container, kind, label, listener, TextUtils.TruncateAt.END);
    }

    private LinearLayout addIconRow(LinearLayout container,
            PhoneIconButton.Kind kind, String label, View.OnClickListener listener,
            TextUtils.TruncateAt truncation) {
        LinearLayout row = horizontal();
        row.setGravity(Gravity.CENTER_VERTICAL);
        TypedValue ripple = new TypedValue();
        getTheme().resolveAttribute(android.R.attr.selectableItemBackground, ripple, true);
        row.setBackgroundResource(ripple.resourceId);
        row.setOnClickListener(listener);
        row.setContentDescription(label);
        row.setMinimumHeight(dp(56));
        if (kind == PhoneIconButton.Kind.CHEVRON) {
            View indent = new View(this);
            row.addView(indent, new LinearLayout.LayoutParams(dp(48), dp(48)));
        } else {
            PhoneIconButton icon = new PhoneIconButton(this, kind, label, accentColor());
            icon.setClickable(false);
            icon.setFocusable(false);
            icon.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
            row.addView(icon, new LinearLayout.LayoutParams(dp(48), dp(48)));
        }
        TextView caption = text(label, 16);
        caption.setGravity(Gravity.CENTER_VERTICAL);
        caption.setSingleLine(true);
        caption.setEllipsize(truncation);
        caption.setPadding(0, dp(9), dp(8), dp(9));
        row.addView(caption, new LinearLayout.LayoutParams(0, -2, 1f));
        container.addView(row, matchWrap());
        return row;
    }

    private Button button(String label) {
        Button button = new Button(this);
        button.setText(label);
        button.setAllCaps(false);
        button.setMinHeight(dp(48));
        button.setMinWidth(dp(48));
        button.setTextColor(primaryTextColor());
        button.setTextSize(15);
        button.setGravity(Gravity.CENTER);
        button.setPadding(dp(14), 0, dp(14), 0);
        button.setBackground(roundBackground(cardColor()));
        return button;
    }

    private EditText edit(String hint, boolean multiline) {
        EditText edit = new EditText(this);
        edit.setHint(hint);
        edit.setTextSize(16);
        edit.setPadding(dp(12), dp(10), dp(12), dp(10));
        edit.setSingleLine(!multiline);
        return edit;
    }

    private InputFilter utf8LengthFilter(int maxBytes) {
        return (source, start, end, destination, destinationStart, destinationEnd) -> {
            String before = destination.subSequence(0, destinationStart).toString();
            String after = destination.subSequence(destinationEnd, destination.length()).toString();
            StringBuilder accepted = new StringBuilder();
            for (int offset = start; offset < end;) {
                int codePoint = Character.codePointAt(source, offset);
                String candidate = new String(Character.toChars(codePoint));
                String combined = before + accepted + candidate + after;
                if (combined.getBytes(java.nio.charset.StandardCharsets.UTF_8).length > maxBytes) {
                    break;
                }
                accepted.append(candidate);
                offset += Character.charCount(codePoint);
            }
            if (accepted.length() == end - start) return null;
            return accepted;
        };
    }

    private TextView text(String value, float sizeSp) {
        TextView text = new TextView(this);
        text.setText(value);
        text.setTextSize(sizeSp);
        text.setTextColor(primaryTextColor());
        return text;
    }

    private LinearLayout vertical() {
        LinearLayout layout = new LinearLayout(this);
        layout.setOrientation(LinearLayout.VERTICAL);
        return layout;
    }

    private LinearLayout horizontal() {
        LinearLayout layout = new LinearLayout(this);
        layout.setOrientation(LinearLayout.HORIZONTAL);
        return layout;
    }

    /** Shares the space above the composer with the transcript, including when the IME is open. */
    private final class BoundedQuestionPanel extends LinearLayout {
        BoundedQuestionPanel(Context context) {
            super(context);
            setOrientation(VERTICAL);
        }

        @Override protected void onMeasure(int widthSpec, int heightSpec) {
            int available = MeasureSpec.getMode(heightSpec) == MeasureSpec.UNSPECIFIED
                    ? getResources().getDisplayMetrics().heightPixels
                    : MeasureSpec.getSize(heightSpec);
            int cap = Math.max(dp(160), Math.round(available * 0.46f));
            int bounded = Math.min(available - available / 4, cap);
            super.onMeasure(widthSpec, MeasureSpec.makeMeasureSpec(bounded, MeasureSpec.AT_MOST));
        }
    }

    private LinearLayout.LayoutParams matchWrap() {
        return new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT);
    }

    private int dp(int value) {
        return Math.round(value * getResources().getDisplayMetrics().density);
    }


    private String normalizeNativeHtml(String html) {
        return normalizeNativeLists(html)
                // Html.fromHtml in compact mode already separates paragraphs. Adding another
                // break here made every paragraph look like it had an empty line between it.
                .replaceAll("(?i)(</p\\s*>)(?:\\s*<br\\s*/?>)+", "$1")
                .replaceAll("(?i)(<br\\s*/?>\\s*){2,}", "<br>");
    }

    private String normalizeNativeLists(String html) {
        Matcher matcher = LIST_TAG.matcher(html);
        StringBuilder normalized = new StringBuilder(html.length() + 32);
        Deque<Boolean> orderedLists = new ArrayDeque<>();
        Deque<Integer> nextNumbers = new ArrayDeque<>();
        int copiedThrough = 0;
        while (matcher.find()) {
            normalized.append(html, copiedThrough, matcher.start());
            boolean closing = !matcher.group(1).isEmpty();
            String tag = matcher.group(2).toLowerCase(java.util.Locale.ROOT);
            if ("li".equals(tag)) {
                if (closing) {
                    normalized.append("<br>");
                } else if (!orderedLists.isEmpty()) {
                    for (int depth = 1; depth < orderedLists.size(); depth++) {
                        normalized.append("&nbsp;&nbsp;");
                    }
                    if (orderedLists.peek()) {
                        int number = nextNumbers.pop();
                        normalized.append(number).append(". ");
                        nextNumbers.push(number + 1);
                    } else {
                        normalized.append("• ");
                    }
                }
            } else if (closing) {
                if (!orderedLists.isEmpty()) {
                    orderedLists.pop();
                    nextNumbers.pop();
                }
                normalized.append("<br>");
            } else {
                orderedLists.push("ol".equals(tag));
                nextNumbers.push(1);
            }
            copiedThrough = matcher.end();
        }
        normalized.append(html, copiedThrough, html.length());
        return normalized.toString();
    }

    private String draftKey(String spec, String discussion) {
        return "draft:" + saved.hostPin + ":" + spec + ":" + (discussion == null ? "new" : discussion);
    }

    private String documentContextKey(String draftKey) {
        return "document-context:" + draftKey;
    }

    private String passageContextKey(String draftKey) {
        return "passage-context:" + draftKey;
    }

    private void openDocumentDiscussion(String title, String passage, String documentPath) {
        readingLocation = captureWorkbenchLocation();
        discussionsLocation = null;
        String key = draftKey(currentSpecification, null);
        android.content.SharedPreferences drafts = getPreferences(MODE_PRIVATE);
        android.content.SharedPreferences.Editor edit = drafts.edit();
        if (passage != null && !passage.trim().isEmpty()) {
            String previous = drafts.getString(passageContextKey(key), null);
            String selected = passage.trim();
            if (previous != null && !previous.equals(selected)) selected = previous + "\n\n" + selected;
            edit.putString(passageContextKey(key), selected);
        }
        if (documentPath != null && !documentPath.trim().isEmpty()) {
            edit.putString(documentContextKey(key), documentPath.trim());
        }
        edit.apply();
        showThread(currentSpecification, null, title, null);
    }

    private String readingPositionKey(String documentKey) {
        return "reading:" + (saved == null ? "unpaired" : saved.hostPin) + ":" + documentKey;
    }

    private String readingMemoryKey(String documentKey) {
        return (saved == null ? "unpaired" : saved.hostPin) + ":" + documentKey;
    }

    private void rememberReadingPosition(String documentKey, int position) {
        readingPositions.put(readingMemoryKey(documentKey), position);
        if (saved != null) {
            getPreferences(MODE_PRIVATE).edit()
                    .putInt(readingPositionKey(documentKey), position)
                    .apply();
        }
    }

    private int readReadingPosition(String documentKey) {
        Integer memory = readingPositions.get(readingMemoryKey(documentKey));
        if (memory != null) {
            return memory;
        }
        if (saved == null) {
            return 0;
        }
        int position = getPreferences(MODE_PRIVATE).getInt(readingPositionKey(documentKey), 0);
        readingPositions.put(readingMemoryKey(documentKey), position);
        return position;
    }

    private String requestKey(String draftKey) {
        return "request:" + draftKey;
    }

}
