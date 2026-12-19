# Android NSD and pairing on an isolated emulator

The emulator's Wi-Fi router can hide multicast from the Windows host-only adapter. Android advertises and resolves its own temporary NSD service, then checks that the production nearby filter excludes it. The `navigation-queue` mode checks that the filter offers a routed peer. The desktop driver checks the PC's multicast advertisement on its host-only adapter, compares the six digits shown by Android and Windows, and approves on Windows. Testing discovery across a physical Wi-Fi network requires both devices on that network.

Build the debug app first, then run the following from the repository root with a disposable Android Studio emulator running API 34 or later. Both APKs must use the same local debug signing key. The fixture lives outside the production source tree and Android requires the test-install flag.

```powershell
pwsh android/testing/build.ps1
adb -s emulator-5580 install -r -t .build/android/peer-spec-discovery-fixture.apk
```

Run `node android/test-back.mjs emulator-5580` on an unpaired disposable Pixel emulator
with software navigation enabled (`hw.mainKeys=no` before cold boot)
to check Android Back. It opens a pairing-link form, dismisses a dialog and the keyboard,
returns through Add connection and Connections, and leaves the app from its root. It drives both Back-key input in
three-button mode and swipes from the screen edges in gesture mode. The script restores
the emulator’s navigation and keyboard settings. Only the main APK is required.

To check the phone's own NSD advertisement and rejection, start with an unpaired phone.
Success requires Android NSD to discover and resolve the registered service to the
emulator's own Wi-Fi address before the nearby filter rejects it. A missing row alone
does not pass the check.

```powershell
adb -s emulator-5580 shell am instrument -w -e mode self-advertisement app.peerspec.phone.fixture/.NearbyRunner
```

To check that losing the Android Keystore identity clears a saved endpoint and interrupted
pairing receipt, run this on a disposable emulator after installing the fixture. It creates
and replaces the app's test identity, so pair again before using that emulator for other tests.

```powershell
adb -s emulator-5580 shell am instrument -w -e mode identity-reset app.peerspec.phone.fixture/.NearbyRunner
```

To check navigation and reconnect scheduling without a PC, run the queue fixture on a disposable
emulator. It clears that app's saved connection, blocks
the activity's request worker, queues a request, navigates away, then checks that the stale
request never runs. It also checks that waiting for Wi-Fi spends no retries and that
redrawing a read-only screen preserves the limit of six dispatched reads. It also feeds a
resolved on-link peer and the phone's own address through the production Wi-Fi filter, checks
same-name Wi-Fi/hotspot rows and stale callbacks, and verifies that a scanned PC waits for a
route, replaces a failed connecting prompt, and keeps the same candidate on Retry.

```powershell
adb -s emulator-5580 shell am instrument -w -e mode navigation-queue app.peerspec.phone.fixture/.NearbyRunner
```

To inspect the two same-name rows before the fixture exits, use `-e mode collision-preview`.
The preview holds them for 15 seconds and does not attempt pairing.

To check project grouping with a synthetic catalog, run `adb -s emulator-5580 shell am instrument -w
-e mode catalog-projects app.peerspec.phone.fixture/.NearbyRunner`. This checks the five-item limit,
collapse, Show more, search of hidden entries, Continue reading, and in-memory rotation handoff.

To check device names, connect/disconnect switches, Add connection navigation and screen-reader
labels, run `adb -s emulator-5580 shell am instrument -w -e mode connections app.peerspec.phone.fixture/.NearbyRunner`.
The fixture uses a separate preference store and a synthetic catalog. Pass `-e screenshots true`
to write `connections-saved.png` and `connections-active.png` under
`/sdcard/Android/data/app.peerspec.phone/cache/` on the emulator. Retrieve them with `adb pull`.

To exercise the native document reader with a generated local PNG and a SHA-256 revision,
run `adb -s emulator-5580 shell am instrument -w -e mode reader-preview
app.peerspec.phone.fixture/.NearbyRunner`. The fixture starts at the post-authentication
response boundary. It checks table cells, links, standalone decoding, an inline
thumbnail, external and foreign-specification image fallbacks, a stale revision and literal raw HTML.
It does not simulate or claim the authenticated phone-to-PC connection.

For the full flow, use an isolated desktop profile with Remote control bound to the host-only adapter at `192.168.56.1`. Choose **Turn on and pair** or **Start remote control**. If access is already running and pairing has closed, choose **Pair a phone**. Pass the public PC key fingerprint as 64 lowercase hex digits. The runner returns control to the driver to compare the codes and approve on Windows.

```powershell
adb -s emulator-5580 shell am instrument -e host 192.168.56.1 -e pin $publicPcPin app.peerspec.phone.fixture/.NearbyRunner
adb -s emulator-5580 logcat -d -s PeerSpecNearbyE2E:I
```

To run only the paired-phone connection-controls regression, build and install both APKs as above,
then run the production desktop driver with `--nearby --connection-controls`:

```powershell
node android/test-device.mjs emulator-5580 --nearby --connection-controls
```

This flow pairs with the test PC and relaunches Android to check the computer chooser. It opens the
saved PC, cancels with both **Cancel** and Back, stops the desktop listener to check the centered error,
then restores the listener and retries. It also verifies that **Disconnect** survives relaunch and
rotation, **Reconnect** reuses approval, and an interrupted **Unpair** can finish after recovery.
It adds a project while the catalog is open and tests fresh approval after either device removes its record.
Screenshots of the chooser, offline error and connection controls are saved under
`.build/e2e/android-phone/`. Use a disposable emulator and desktop profile.

The self-advertisement check reports `self-advertisement-rejected` only after Android NSD discovers and resolves the phone's own service and the nearby filter rejects it. `self-advertisement-unavailable` leaves that check unverified. Pairing mode logs `pairing-ui-entered` once the encrypted pairing starts. The `--nearby` desktop driver runs the self-advertisement check once before pairing and checks the PC's multicast advertisement. The separate `navigation-queue` mode checks routed-peer projection. At the end, run `adb -s emulator-5580 shell am force-stop app.peerspec.phone` to stop the instrumented app. The pairing runner also expires after 15 minutes.
