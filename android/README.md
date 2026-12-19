# PeerSpec for Android

PeerSpec runs on your computer and on your phone. The Android app connects over your home Wi-Fi, reads specifications from the desktop workbench, and sends questions and edit requests to its configured agent.

Use desktop and Android builds from the same revision. The [Remote control guide](../docs/features/phone-access.md) covers pairing, photos and files, Active work, read-only diffs and stopping a specific turn. Remote control stays local to your network. The computer still contacts the configured provider for agent requests.

## Install the APK

[Download PeerSpec for Android 10 or later](https://github.com/stefan-foo/peer-spec/releases/download/v0.0.2/PeerSpec_0.1.1_android.apk) and open the APK on your phone. Android companion 0.1.1 updates the 0.1.0 release in place and pairs with PeerSpec 0.0.2 for Windows. Verify the file against the [release checksums](https://github.com/stefan-foo/peer-spec/releases/tag/v0.0.2).

A locally signed debug build has a different signing identity. Android cannot upgrade it in place to the release APK. Uninstalling clears the phone's local drafts and pairings. Save any drafts first and pair again after installation.

## Build and install

On Windows, install Android SDK Platform 36, Build Tools 36.0.0 and a JDK 17 or later. Android Studio includes a suitable JDK. From the repository root run:

```powershell
pwsh android/build.ps1
```

The script uses the installed SDK, signs a local debug build and verifies its signature. You can supply `-Sdk` and `-Jdk` to select different installation directories. The APK is written to `.build/android/peer-spec-debug.apk`. Transfer it to your phone and open it, or install it on a selected development device:

```powershell
adb -s DEVICE_SERIAL install -r .build/android/peer-spec-debug.apk
```

Opening **Connections** searches for nearby PCs on shared Wi-Fi (Android 12+) and on the phone’s own active Wi-Fi hotspot (Android 16+). The refresh button beside **Nearby devices** repeats the search. A hotspot search lasts up to 30 seconds and stops when you leave the screen. To open a paired computer, turn on the switch next to its name. Tap its name for device options.

Use **Add connection** to keep another approved PC. When several PCs are saved,
tap the monitor icon (**Computers**) to switch. Only the selected computer receives workbench requests. Switching
leaves work running on the previous PC. Hold the microphone to choose the device language
or Serbian for the current composer. Dictation requires Android 12 or later and a compatible
on-device speech service with the appropriate language pack.

Choose **+** (**Add attachment**) for **Upload photo**, **Upload file** or **Camera**.
To paste a copied picture, hold the message field and choose **Paste**.
Tap a thumbnail to preview it or hold it to remove just that item. The phone keeps a private
draft per computer and conversation. Camera captures stay out of the gallery. Photos can be
up to 8 MiB before preparation and other files up to 20 MiB each. Prepared photos and files
share the desktop’s limit of ten attachments and 32 MiB per message. Use matching builds.

Tap **Ask** or **Edit** to see the command auto-approval status. Turn auto-approval off on the
PC before sending an agent request from the phone. **Chat** remains available. Hold an
icon in the bottom bar to see its destination.

On Android 12 or later, **Add connection → Scan QR code** reads the code displayed on your PC. The scanner requests camera access when opened and processes frames in memory. The QR contains the PC's local address, port and public key fingerprint. Compare the six digits on both devices and approve the phone on the PC. The pairing-link form is also available on Android 10 and 11.

The offline build checks SHA-256 for both Android libraries before compiling. ZXing Core 3.5.4 is compiled from reviewed source with annotation processing disabled. jsoup 1.24.1 is packaged from the verified release JAR for the HTML preview. The APK includes both licenses under `assets/licenses/`. [ZXing review](../supply-chain/reviews/2026-12-06-zxing-core.md) · [jsoup review](../supply-chain/reviews/2026-12-06-jsoup.md)

Use `pwsh android/build.ps1 -Unsigned` to run the same Java tests and prepare `.build/android/peer-spec-unsigned.apk` for release signing. CI checks that output without access to the release key. For distribution, sign the aligned APK offline with the existing Android release key and verify the result using `apksigner verify --verbose --print-certs`. Keep the same signing identity and increase the manifest version code for updates.

Keep the debug signing key under `.build/android` to install later debug builds over the same installation. The build uses Android framework views and the system Android Keystore.

See [Remote control](../docs/features/phone-access.md) for desktop setup, pairing and use.

## Where to review pairing changes

The [pairing layout](res/layout/pairing_prompt.xml) displays the comparison code while the phone waits for approval on the PC. Cancel or use Android Back to withdraw the request.

[MainActivity](src/main/java/app/peerspec/phone/MainActivity.java) handles taps, navigation and rotation. [PhoneClient](src/main/java/app/peerspec/phone/PhoneClient.java) owns the encrypted exchange and saved PC identity. The [desktop phone-access module](../crates/peer-spec-core/src/phone_access.rs) decides whether a phone key can access the workbench and persists approved keys.

The comparison code stays in memory. Immediately before sending final confirmation, Android records the selected PC’s public key, address and attempt ID. After a process restart it can ask that PC for the result of that attempt. Recovery grants no access and never sends a new finish request. The PC keeps the matching attempt ID with its approved phone key. Removing the phone also removes the receipt.
