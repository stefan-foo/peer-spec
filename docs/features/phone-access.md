# Remote control

Use PeerSpec on Android to read a specification or continue its discussions while your computer is awake and running PeerSpec. Both devices need to be on the same private network. Your projects, files and agents stay on the computer.

## Pair your phone

1. Install the [Android app](../../android/README.md) and open the matching version of PeerSpec on your PC. Join the same home Wi-Fi on both devices. If the PC uses your phone’s mobile hotspot, follow **Use your phone’s hotspot** below.
2. Open **Settings → Remote control** on your computer. Choose **Turn on and pair** for your first phone or **Start remote control** if you’ve paired one before. Both show a QR code and allow new phones to pair for ten minutes. After that, choose **Pair a phone** to reopen pairing. Paired phones can reconnect while remote control is on. If you need a different adapter, stop access and enter its address under **Network**.
3. On Android 12 or later, choose your PC under **Nearby devices**. If your phone already has a saved computer, open **Connections → Add connection** to see nearby devices. If the PC doesn’t appear, choose **Add connection → Scan QR code** on the phone and scan the code on your computer. Compare the digits on both devices. If they match, choose **Codes match** on the PC. If they differ, choose **Decline**.
4. On the phone’s **Connections** screen, turn on the switch beside your paired computer to open its specifications. PeerSpec remembers the name reported by the authenticated PC. An older or unnamed PC appears as **Paired computer**. A new phone, or a reinstallation that loses its device key, needs approval again.

The Android app makes outbound connections and uses Android’s network service discovery to find PCs. While Remote control is on, the PC advertises its name and public key on the selected home network and listens on TCP port 37841 on its private IPv4 address. Devices on that subnet can reach the TLS handshake. A first-time phone has to pair during the ten-minute window opened on the PC. Each screen derives the comparison code from its own connection. The PC requires your approval before granting access. The discovery name, Wi-Fi name and IP address give no device permission to read a specification.

After approval, new desktop and Android versions show the Android device name under **Paired phones**. If Android cannot supply a suitable name, it uses the model or “Android phone”. Existing approvals keep their saved label until the next pairing.

An already paired phone can reconnect with its saved key. If you forgot the PC only on Android, open **Pair a phone** on the PC and pair again. The PC can approve the same phone key again and keeps a single entry for it. If you removed the phone on the PC, start pairing there, choose your saved PC on Android and tap **Pair again**.

Cancelling on Android withdraws the pending request while connected. If Wi-Fi drops before the PC receives the cancellation, dismiss its prompt on the PC. Windows saves the phone after you approve and the app finishes the same attempt. If the final reply is lost, Android can check the result after both devices reconnect.

If the pairing window is occupied and your phone cannot show a matching code, choose **Stop remote control** and start pairing again. Previously approved phones can reconnect when access resumes.

The QR code contains the PC’s local address and its public key fingerprint. Scanning it starts the same comparison and approval flow as choosing a nearby PC. On Android 10 or 11, or if the camera is unavailable, use **Use a pairing link** with Remote control stopped. On the phone’s pairing-link screen, tap **Show phone address**. Enter that address on the PC and choose **Create pairing link**. Transfer the link privately, open PeerSpec on your phone, and paste it into the pairing field. The link contains a secret, so avoid opening it through another app’s link handler. Match the PC fingerprint on both screens, then check the phone fingerprint in the desktop approval dialog. A link expires after ten minutes. If you leave the link flow after its request reaches the PC, choose **Decline** on the PC.

Pairing requires no account or router port forwarding. PeerSpec does not change your firewall. If Windows asks where to allow the app, choose your private home network only. Hotels and other shared networks can use the same private address ranges as your home. Keep Remote control off on those networks.

Discovery uses multicast DNS on the home network. If the PC cannot announce its address, **Pair a phone** still opens a QR code. Scan it and approve the phone on the PC. When the PC starts access at a new address, a paired Android 12+ phone can rediscover it and verify its saved key. If your router blocks discovery, tap the device name in **Connections** and choose **Change address**. The phone verifies the same saved key before remembering that address.

While the phone opens a saved computer, **Cancel** or Android’s Back gesture returns to **Connections** and stops that attempt. If the connection fails, the phone shows the reason. Choose **Retry** when the PC is ready or **Back to connections** to leave.

If Wi-Fi drops while you are reading or using a discussion, the phone can reconnect when Android uses that Wi-Fi as its default network again. On Wi-Fi without internet access, Android may ask whether to stay connected.

On macOS 15 or later, allow PeerSpec to use the local network when prompted. If your phone cannot discover the Mac after you declined, enable PeerSpec in **System Settings → Privacy & Security → Local Network** and start Remote control again.

### Use your phone’s hotspot

On Android 16 or later, connect the PC to your phone’s Wi-Fi hotspot. The phone can use mobile data for internet while PeerSpec connects locally to the PC.

1. With the PC connected to the hotspot, open **Settings → Remote control** on the PC and start pairing. Check that the displayed address belongs to the PC’s Wi-Fi adapter.
2. Open PeerSpec on the phone. It searches the active hotspot for up to 30 seconds and checks joined Wi-Fi when available. Tap your PC or choose **Add connection → Scan QR code**, then compare the pairing codes. To search again, tap the refresh button beside **Nearby devices**. A hotspot result must belong to one current hotspot subnet and have an unambiguous local route.
3. Approve the phone on the PC. If the PC does not appear in the search, use its QR code. This works over the same local connection even when multicast discovery is blocked.

When both devices reconnect to the hotspot, the phone uses the saved computer key while Remote control is on. If the PC gets a different address, tap the device name in **Connections** and choose **Change address**. An active VPN pauses hotspot connections. A Windows firewall rule limited to specific addresses must match the current phone and PC addresses.

## Switch computers

Choose **Add connection** and approve each PC separately. An existing pairing stays saved
when you add another. The phone checks each computer’s verified key, even when names match.
Matching names show a short fingerprint to distinguish the devices.

With several computers saved, the current name appears below the toolbar. Tap the monitor
icon (**Computers**) and choose the next PC. Only the selected PC
receives workbench requests. Switching closes the old connection and leaves its agents running.
Active work shows the selected computer only. The phone checks access again before restoring
your previous screen. Navigation is kept in memory. Message drafts and attachment copies are stored
separately for each PC.

Disconnect, forget and unpair affect only the selected computer. After removing it, choose
another saved PC explicitly. Complete any interrupted pairing or removal first. Older Android
builds only understand the selected computer and cannot manage the other saved pairings.

Scanning the QR code of a saved computer switches to it without a second pairing. A
disconnected computer asks you to choose **Reconnect** first. A new address is saved only
after the PC proves its identity. If the final pairing response was interrupted, you can
continue checking or explicitly discard the attempt. Check the approved phone list on
the PC if you discard it.

## Read and discuss

Choose **Active work** above the specification list to see running agent turns and questions
across open projects. The list refreshes every five seconds while visible. Tap a conversation
to continue it. Back returns to the overview. An approval or secret still requires the PC.
Closing a project or making its specification unavailable blocks new phone requests,
including requests that reuse previously saved IDs. A request already admitted can finish.

In a conversation, open **Conversation actions → Review changes** to see files grouped by change.
Tap a file for a read-only comparison of the saved versions. Added and removed lines use
both color and a plus or minus sign. Large comparisons and unsupported files need the PC.
Accepting, discarding and undoing changes stay on the PC.

If the PC supports stopping an active turn, **Conversation actions → Stop agent** asks for confirmation. It only
targets the turn you saw. Changes already made remain. If the connection drops, refresh to
check the result. Stop is never repeated automatically. When reading earlier messages,
tap **Jump to latest message** in the toolbar to return to the bottom.

Tap **+** (**Add attachment**) beside your message. Choose **Upload photo** for pictures,
**Upload file** for local documents or **Camera** to take a picture. Camera uses the phone’s
camera permission and keeps the picture in the private draft, outside the gallery.
To attach a copied picture, hold the message field and choose **Paste**. The picture
appears beside your draft. On Android 12 and later you can also insert a picture from
a compatible keyboard. PeerSpec reads the clipboard only when you paste.

Use **+** again to add more. Tap an attachment to preview a picture or check a file’s
name and size. Hold it and choose **Remove attachment** to remove just that item.
The preview also offers removal. Include some text with your attachments.

Choose still PNG, JPEG or WebP files up to 8 MiB each, 8,000 pixels per side and
16,777,216 pixels total per image. Android strips the original metadata and scales the long
side to at most 2,048 pixels, reducing it further if needed to fit 3.75 MiB per copy.
Pictures chosen through **Upload file** also go through photo preparation. Other files can
be up to 20 MiB each and retain their original filenames. Choose a nonempty file with
a valid filename. Each message accepts up to ten attachments and 32 MiB in total after
photo preparation. If a selection exceeds a limit, the existing draft stays intact.

Private copies stay with the draft until sent or removed. The PC keeps the attachments
in message order. **Your agent** can send them to the configured provider. **Chat** posts
them without starting an agent. Tap **View image** in history to open a supported picture.
Other files show their name and size on the phone. Open them on the PC.
Update both apps together because the phone protocol now uses one ordered attachment list.

Message text can take up to 32 KiB in UTF-8. If the phone flags a pasted message, shorten
it or remove unsupported formatting. Your draft remains editable. Large conversations
load in smaller pages. If one reply exceeds the phone’s response limit, read it on the PC.
This does not require reconnecting or pairing again.

Reopening a draft from Discussions keeps its document context. Choose **Remove document context**
to send without it. Quoting text into a draft with text or an attachment keeps the existing recipient.
Ordinary question answers stay in memory while you change screens or rotate the phone. A new
question revision replaces the old draft. Closing the Android process discards unsent answers.

When you add a project on the PC, it appears on the open phone catalog at its next refresh. While the catalog is visible, Android checks again five seconds after each successful read. Returning to the catalog also refreshes it. A new project can appear before its first specification is available.

Use the book (**Specifications**) and speech bubbles (**Discussions**) at the bottom of the screen to switch between reading and conversation. Hold an icon to see its name. With a specification open, **Discussions** shows its conversations. From a fresh catalog, choose a specification first. Switching tabs keeps your place in the document or discussion list and preserves the conversation and draft you were working on. The bar hides while the keyboard is open.

**Your specifications** groups specifications by project. Each project starts open with its first five specifications; choose **Show more** for the rest or tap the project name to collapse it. The project options menu can collapse or expand all groups without opening their full lists. Search includes specifications hidden by a collapsed or compact group. Clearing search restores your choices. The phone keeps these view choices in memory per computer while you browse and rotate; it does not save the catalog to phone storage. **Continue reading** stays above the groups when a recently read document is available.

Open a specification to browse its files. The root documents `requirements.md`, `design.md` and `tasks.md` appear first when present. Tap a folder to expand its contents. Back from a document preserves the folders you opened.

Use the magnifying glass to find a specification. **Continue reading** reopens your last document at its saved scroll position. The reader toolbar offers **Outline** and **Discuss this document**. When space is tight, open **Document actions** to find both. Select a passage and choose **Chat** or **Your agent**. The passage appears above your message and stays with the draft. Use **Remove selected passage** to leave it out, or send to include it as a quote. Back from that conversation reopens the source document. Rotating the phone or changing system text size keeps the current document or chat open. Returning from a specification restores the catalog search and your place in the results.

Swipe inward from either edge or press Android’s Back button. Back closes the keyboard or dialog first. From a document, it returns to the specification’s file list or directly to the catalog if you used **Continue reading**. From a conversation, it returns to the document or conversation list where you opened it.

The menu on the left of the composer shows **Ask** for an answer, **Edit** for a change request or **Chat** for a message to the discussion. Choose **Your agent** and clear **Answer only** to request changes where editing is available. Use **Send** on the right to send the message. The message field keeps your draft if delivery cannot be confirmed.

Tap **Ask** or **Edit** to check the discussion’s command auto-approval status. The status is
read-only. When auto-approval is on, the PC blocks phone agent requests. Turn it off in
the discussion on the PC or switch to **Chat**. Review individual command requests on the PC.

Tap the microphone to dictate into the draft. When the microphone is ready, **Listening** appears beside a level indicator. The bars respond when the on-device recognizer reports volume and system animations are enabled. Tap the highlighted stop square to finish and keep your words for review. Tap the X to discard this recording and restore any text it replaced. Touch and hold either control to read its label. Sending is available again when dictation ends.

Hold the microphone to choose **Device language** or **Serbian (srpski)** for the current composer.
Choosing a language does not start recording. Tap the microphone when ready. The Serbian option
requests `sr-RS`. Script and recognition quality depend on the installed speech service.

Android asks for microphone access on first use. PeerSpec uses Android’s [on-device recognizer](https://developer.android.com/reference/android/speech/SpeechRecognizer#createOnDeviceSpeechRecognizer(android.content.Context))
on Android 12 or later. The phone must have a compatible recognition service and local language pack.
PeerSpec does not bundle speech models or fall back to a cloud transcription service. Review the
transcript before sending it. On Android 13 and later, PeerSpec requests punctuation, capitalization
and unmasked words. The installed speech service determines which [recognition options](https://developer.android.com/reference/android/speech/RecognizerIntent#EXTRA_ENABLE_FORMATTING)
it honors. Some recognizers report only a final transcript.

In either agent mode, the composer loads your PC’s model list as you open the conversation. Tap the model next to the mode menu to see the choices. If the list is still loading, it appears in the same picker when the PC responds. Models with multiple reasoning levels let you choose a level and tap **Apply**. Sending to your agent saves the choice for this conversation. **Use PC setting** clears a pending phone choice. Other conversations and the PC’s defaults keep their own settings. If the choices are empty, check the agent and model settings on the PC.

Your phone can ask the agent to use skills, installed extensions and external tools enabled for its desktop provider. For example, a diagram extension may start a program on the PC. These tools retain the access you gave them on the PC. Commands that need your approval appear on the PC for an individual decision.

The conversation shows when an agent retries, stops, fails or is interrupted. Open the run in the desktop conversation for its diagnostic. Update both apps to see these outcomes on Android. An older app can still open the discussion.

When an agent asks a question, open its discussion, choose an option or type an answer, then tap **Send answers**. Longer choices scroll above the button. The current turn’s question comes first. Earlier unanswered questions that still accept replies appear afterward. Both devices must run a version that supports phone answers. Requests for command approval or secret input stay on the PC. While an answer is sending, its fields are locked. If delivery fails, you can edit and retry the same answer.

Swipe a wide Markdown table sideways to read its other columns. Tap a document link to open its file or heading within the same specification. Back returns to the document you came from. Tap a web or email link to see its address and choose **Copy link** to use it in another app. Tables inside lists or quotations, and tables beyond the native grid budget of 512 cells per document, display as selectable rows of text.

The native reader displays Markdown with previews of local PNG, JPEG and WebP images. Open an image directly from the file list for a larger view. Previews use the specification’s inventory and require a matching content revision across reads. The phone accepts images up to 8 MiB, 8192 pixels per side and 16,777,216 pixels total. Each document shows up to eight inline previews within a 16 MiB transfer budget. Unavailable images have a text label. Images stay in memory.

Open an HTML design and tap **Preview HTML** to see its static layout. PeerSpec cleans the markup locally and opens it in Android System WebView. Embedded styles can shape the page. Scripts, remote resources, forms and access to phone files are blocked. **Close** returns to selectable source. Designs over 262,144 UTF-16 code units or 8,192 elements remain available as source. Canvas files open as text. Use the desktop for interactive extension viewers.

To change the phone app’s appearance, tap the half-shaded circle in the top bar on the start screen or **Your specifications**. Choose **Light**, **Dark**, or **System default**. The phone remembers your choice across restarts.

## Disconnect or unpair

Tap the computer icon while reading or chatting to open **Connections**. Turn the switch beside the device off to disconnect. PeerSpec remembers that choice across restarts and Wi-Fi changes. Turn the switch on to reconnect. Work already submitted to the PC continues there. Back from **Add connection** returns to the workspace you opened it from. Scanning the QR for a disconnected computer asks before reconnecting.

From the device menu, choose **Unpair both devices** to have the PC remove this phone from its approved devices. Once the PC confirms removal, Android forgets the pairing. You will need approval on the PC to connect again. If this was the last approved phone and no pairing window is open, the PC also stops Remote control. Unpairing from Android requires a desktop build that supports it.

Tap the device name in **Connections** for **Change address**, **Unpair both devices**, or **Forget on this phone**. Local removal works offline. To revoke that phone’s existing grant afterwards, use **Remove access** on the computer.

If Android cannot confirm removal, check **Settings → Remote control** on the PC. Choose **Remove access** if the phone is still listed. You can then forget the PC locally on Android. Windows can also remove approval if you lose the phone.

Phone access starts off on a new installation. In Windows, **Start remote control** for a paired phone remembers the current Private network and its adapter. After first pairing, you can also choose **Keep on for this network**. Opening PeerSpec or returning to that network restores access to paired phones. The PC follows a changed local IP address on that adapter. If the network or adapter changes, Windows marks it Public, or the network identity is ambiguous, access waits. Windows Firewall rules with fixed IP addresses still need to match both devices.

Quitting PeerSpec closes the listener. **Stop remote control** also clears the saved network, including while waiting away from home. Removing the last paired phone clears this choice too. Switching devices or opening Settings never opens a first-pairing window. Remembered access stays available while idle. A temporary pairing session, including sessions on macOS and Linux, stops after 15 minutes without approved activity. Sharing individual specifications has separate network controls under [Collaboration](collaboration.md).

If **Remove access** reports a storage error, fix the storage problem and repeat the removal before restarting PeerSpec. A running PC blocks the device while the removal is pending. The on-disk list determines access after a process restart.

## Focused checks

- Build both APKs with `pwsh android/build.ps1` and `pwsh android/testing/build.ps1`.
  After installing them on a disposable emulator, replace `DEVICE_SERIAL` with its serial and run
  `adb -s DEVICE_SERIAL shell am instrument -w -e mode work-review app.peerspec.phone.fixture/.NearbyRunner`.
  Repeat with `chat-images` and `thread-navigation` for mixed attachments, approval status and long conversations.
  On a disposable emulator with an emulated rear camera, run
  `adb -s DEVICE_SERIAL shell pm grant app.peerspec.phone android.permission.CAMERA`
  and repeat with `photo-capture` for private camera capture.
  On an unpaired disposable emulator, run `computer-store` and `switch-computer` to check
  migration, paused connections, switching and draft isolation with two synthetic PCs.
  These fixtures use synthetic replies. The Rust phone tests below cover the corresponding
  authorization, storage, cancellation and retry behavior.

- With the debug APK installed on a disposable Pixel emulator, run `node android/test-theme.mjs DEVICE_SERIAL` using its serial. The check exercises forced Light and Dark, process restart, and switching back to the system theme.
- Core pairing, permission checks and phone requests: `pwsh scripts/test-core.ps1 -p peer-spec-core --lib phone`.
- Desktop pairing controls, from `desktop/`: `npx vitest run src/features/settings/PhoneSettings.test.ts`.
- Real desktop Remote control layout, keyboard access, and pairing-link form: `node scripts/e2e/run.mjs remote-control`.
- Native Android build and signature: `pwsh android/build.ps1`.
- Phone disconnect, explicit reconnect and two-sided unpairing: `node android/test-device.mjs DEVICE_SERIAL --nearby --connection-controls` with the matching debug desktop, Android app and emulator fixture installed. This uses a disposable pairing.
- Android Back button and edge gestures: `node android/test-back.mjs DEVICE_SERIAL` on an unpaired disposable emulator.
- For saved and connected device rows, name persistence, and address disclosure, run `adb -s DEVICE_SERIAL shell am instrument -w -e mode connections app.peerspec.phone.fixture/.NearbyRunner` with the emulator fixture installed.
- For table columns, selectable links, native image decoding, source rendering, HTML sandbox rendering and cancellation on navigation, run `adb -s DEVICE_SERIAL shell am instrument -w -e mode reader-preview app.peerspec.phone.fixture/.NearbyRunner` with the emulator fixture installed.
- For long agent questions, radio choices, keyboard navigation and the pinned submit button, run `adb -s DEVICE_SERIAL shell am instrument -w -e mode question-layout app.peerspec.phone.fixture/.NearbyRunner` with the emulator software keyboard enabled.
- For the model picker with cached, loading and changing PC choices, run `adb -s DEVICE_SERIAL shell am instrument -w -e mode model-picker app.peerspec.phone.fixture/.NearbyRunner`.
- For the recording footer, run `adb -s DEVICE_SERIAL shell am instrument -w -e mode dictation-controls -e screenshots true app.peerspec.phone.fixture/.NearbyRunner`. This drives the production controls with simulated recognition states and volume samples. On-device transcription quality requires a local language pack and audio input.
- Android project grouping, search and retained choices: `adb -s DEVICE_SERIAL shell am instrument -w -e mode catalog-projects app.peerspec.phone.fixture/.NearbyRunner` after building and installing the [emulator fixture](../../android/testing/README.md).
- Hotspot pairing form and address changes: on a disposable emulator with the [Android test fixture](../../android/testing/README.md), run `adb -s DEVICE_SERIAL shell am instrument -w -e mode navigation-queue app.peerspec.phone.fixture/.NearbyRunner`. The fixture supplies interface changes. A phone hosting a real hotspot is needed to check the network path itself.
- Normal desktop startup, with all sharing off, from Windows: `pwsh android/test-disabled.ps1`. This checks the running desktop process tree for TCP listeners and bound UDP ports without enabling the test debugger.
- With the Windows debug desktop, fake Codex provider and signed APK built, install the APK on a disposable Android emulator and run `node android/test-device.mjs DEVICE_SERIAL` using that emulator’s serial. The check pairs the emulator, opens a specification, checks the command policy, requests an edit, declines a command on the PC and reads the saved diff, answer and revised document on the phone. It also picks a generated document from Downloads, removes its source, posts the private copy to Chat, checks the name and content digest on Windows and revokes access.
- For nearby pairing, install the [emulator fixture](../../android/testing/README.md) and run `node android/test-device.mjs DEVICE_SERIAL --nearby`. The emulator and PC occupy distinct multicast networks. The test observes the PC advertisement on its adapter, verifies Android resolves and excludes its own advertisement, then supplies the PC endpoint to the ordinary pairing screen. It checks both comparison codes, cancellation, rotation, enlarged text, recovery after a lost pairing reply, and access revocation. Testing that the PC appears by name on a particular hotspot requires both devices on that hotspot.
